use axum::{
    extract::{ConnectInfo, State},
    http::{header, HeaderMap, StatusCode},
    response::IntoResponse,
    Json,
};
use nuvra_core::models::UserRole;
use serde::Deserialize;
use serde_json::{json, Value};
use std::net::SocketAddr;

use crate::auth::{
    build_clear_session_cookie, build_session_cookie, extract_client_ip, generate_totp_secret,
    is_https_request, verify_password, verify_totp, AuthUser,
};
use crate::routes::{err, ApiError, ApiResult};
use crate::state::AppState;

pub async fn setup_status(State(state): State<AppState>) -> ApiResult<Value> {
    let count = state
        .db
        .count_users()
        .map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(Json(json!({ "needs_setup": count == 0 })))
}

#[derive(Deserialize)]
pub struct InitialSetupReq {
    pub username: String,
    pub email: String,
    pub first_name: String,
    pub last_name: String,
    pub password: String,
    pub timezone: Option<String>,
    pub setup_token: Option<String>,
}

pub async fn initial_setup(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(req): Json<InitialSetupReq>,
) -> Result<impl IntoResponse, ApiError> {
    let client_ip = extract_client_ip(&headers, peer.ip());
    let count = state
        .db
        .count_users()
        .map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    if count > 0 {
        return Err(err(
            StatusCode::CONFLICT,
            "Initial setup has already been completed",
        ));
    }

    if let Ok(expected_tok) = std::env::var("NUVRA_SETUP_TOKEN") {
        let expected = expected_tok.trim();
        if !expected.is_empty() {
            let provided = req.setup_token.as_deref().map(str::trim).unwrap_or("");
            if provided != expected {
                return Err(err(StatusCode::FORBIDDEN, "Invalid or missing setup token"));
            }
        }
    }

    let username = req.username.trim();
    nuvra_core::validation::validate_username(username)
        .map_err(|e| err(StatusCode::BAD_REQUEST, e.to_string()))?;

    let email = req.email.trim();
    if email.is_empty() || !email.contains('@') {
        return Err(err(StatusCode::BAD_REQUEST, "Valid email is required"));
    }

    let password = req.password.trim();
    if password.len() < 8 {
        return Err(err(
            StatusCode::BAD_REQUEST,
            "Password must be at least 8 characters",
        ));
    }

    let tz = req
        .timezone
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("UTC");

    let user = state
        .db
        .create_user(
            username,
            email,
            req.first_name.trim(),
            req.last_name.trim(),
            password,
            &nuvra_core::models::UserRole::Admin,
            &[],
            tz,
            true,
        )
        .map_err(|e| err(StatusCode::BAD_REQUEST, e.to_string()))?;

    let token = state
        .db
        .create_session(&user.id)
        .map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

    let _ = state.db.log_event(
        Some(&user.id),
        &user.username,
        "auth.setup",
        "panel",
        "Initial administrator account created",
        &client_ip,
    );

    let mut resp_headers = HeaderMap::new();
    resp_headers.insert(
        header::SET_COOKIE,
        build_session_cookie(&token, is_https_request(&headers, peer.ip())),
    );

    Ok((
        resp_headers,
        Json(json!({
            "token": token,
            "user": user,
            "requires_2fa_setup": true
        })),
    ))
}

#[derive(Deserialize)]
pub struct LoginRequest {
    pub username: String,
    pub password: String,
    pub totp_code: Option<String>,
}

pub async fn login(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(req): Json<LoginRequest>,
) -> Result<impl IntoResponse, ApiError> {
    let client_ip = extract_client_ip(&headers, peer.ip());
    if let Err(retry_secs) = state.login_limiter.check(&client_ip, &req.username) {
        let _ = state.db.log_event(
            None,
            &req.username,
            "auth.login.locked",
            "panel",
            &format!("Login rate-limited ({}s remaining)", retry_secs),
            &client_ip,
        );
        return Err(err(
            StatusCode::TOO_MANY_REQUESTS,
            format!("Too many failed login attempts. Try again in {} seconds.", retry_secs),
        ));
    }

    let (user, hash, totp_secret) = match state.db.get_user_auth(&req.username) {
        Ok(res) => res,
        Err(_) => {
            state.login_limiter.record_failure(&client_ip, &req.username);
            let _ = state.db.log_event(
                None,
                &req.username,
                "auth.login.failed",
                "panel",
                "Failed login: unknown username",
                &client_ip,
            );
            return Err(err(StatusCode::UNAUTHORIZED, "Invalid username or password"));
        }
    };

    if !user.active {
        state.login_limiter.record_failure(&client_ip, &req.username);
        let _ = state.db.log_event(
            Some(&user.id),
            &user.username,
            "auth.login.failed",
            "panel",
            "Failed login: account disabled",
            &client_ip,
        );
        return Err(err(StatusCode::FORBIDDEN, "Account is disabled"));
    }

    let pw_input = req.password.clone();
    let hash_clone = hash.clone();
    let pw_ok = tokio::task::spawn_blocking(move || verify_password(&pw_input, &hash_clone))
        .await
        .unwrap_or(false);
    if !pw_ok {
        state.login_limiter.record_failure(&client_ip, &req.username);
        let _ = state.db.log_event(
            Some(&user.id),
            &user.username,
            "auth.login.failed",
            "panel",
            "Failed login: invalid password",
            &client_ip,
        );
        return Err(err(StatusCode::UNAUTHORIZED, "Invalid username or password"));
    }

    if user.totp_enabled {
        let code = match &req.totp_code {
            Some(c) if !c.trim().is_empty() => c,
            _ => {
                return Ok((
                    HeaderMap::new(),
                    Json(json!({
                        "requires_2fa": true,
                        "message": "2FA code required"
                    })),
                ));
            }
        };
        let secret = totp_secret.unwrap_or_default();
        if !verify_totp(&secret, code) {
            state.login_limiter.record_failure(&client_ip, &req.username);
            let _ = state.db.log_event(
                Some(&user.id),
                &user.username,
                "auth.login.failed",
                "panel",
                "Failed login: invalid 2FA code",
                &client_ip,
            );
            return Err(err(StatusCode::UNAUTHORIZED, "Invalid 2FA code"));
        }
    }

    state.login_limiter.record_success(&client_ip, &req.username);
    let token = state
        .db
        .create_session(&user.id)
        .map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

    let _ = state.db.log_event(
        Some(&user.id),
        &user.username,
        "auth.login",
        "panel",
        "User logged in",
        &client_ip,
    );

    let mut resp_headers = HeaderMap::new();
    resp_headers.insert(
        header::SET_COOKIE,
        build_session_cookie(&token, is_https_request(&headers, peer.ip())),
    );
    let requires_2fa_setup = user.role == UserRole::Admin && !user.totp_enabled;

    Ok((
        resp_headers,
        Json(json!({
            "token": token,
            "user": user,
            "requires_2fa": false,
            "requires_2fa_setup": requires_2fa_setup
        })),
    ))
}

pub async fn logout(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    auth: AuthUser,
) -> Result<impl IntoResponse, ApiError> {
    let _ = state.db.delete_session(&auth.token);
    let _ = state.db.log_event(
        Some(&auth.user.id),
        &auth.user.username,
        "auth.logout",
        "panel",
        "User logged out",
        &auth.ip,
    );
    let mut resp_headers = HeaderMap::new();
    resp_headers.insert(
        header::SET_COOKIE,
        build_clear_session_cookie(is_https_request(&headers, peer.ip())),
    );
    Ok((resp_headers, Json(json!({ "ok": true }))))
}

pub async fn me(auth: AuthUser) -> ApiResult<Value> {
    let requires_2fa_setup = auth.user.role == UserRole::Admin && !auth.user.totp_enabled;
    Ok(Json(json!({
        "user": auth.user,
        "requires_2fa_setup": requires_2fa_setup
    })))
}

pub async fn setup_2fa(State(state): State<AppState>, auth: AuthUser) -> ApiResult<Value> {
    let secret = generate_totp_secret();
    state
        .db
        .set_user_totp(&auth.user.id, false, Some(&secret))
        .map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    let otpauth = format!(
        "otpauth://totp/NUVRA:{}?secret={}&issuer=NUVRA",
        auth.user.username, secret
    );
    Ok(Json(json!({ "secret": secret, "otpauth_url": otpauth })))
}

#[derive(Deserialize)]
pub struct Verify2faReq {
    pub code: String,
}

pub async fn enable_2fa(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(req): Json<Verify2faReq>,
) -> ApiResult<Value> {
    let (_, _, secret) = state
        .db
        .get_user_by_id(&auth.user.id)
        .map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    let secret = secret.ok_or_else(|| err(StatusCode::BAD_REQUEST, "Call setup_2fa first"))?;
    if !verify_totp(&secret, &req.code) {
        return Err(err(StatusCode::BAD_REQUEST, "Invalid 2FA verification code"));
    }
    state
        .db
        .set_user_totp(&auth.user.id, true, Some(&secret))
        .map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    let _ = state.db.log_event(
        Some(&auth.user.id),
        &auth.user.username,
        "auth.2fa.enable",
        &auth.user.username,
        "Enabled Two-Factor Authentication",
        &auth.ip,
    );
    Ok(Json(json!({ "enabled": true })))
}

pub async fn disable_2fa(State(state): State<AppState>, auth: AuthUser) -> ApiResult<Value> {
    if auth.user.role == UserRole::Admin {
        return Err(err(
            StatusCode::BAD_REQUEST,
            "Two-Factor Authentication is mandatory and cannot be disabled for Admin accounts",
        ));
    }
    state
        .db
        .set_user_totp(&auth.user.id, false, None)
        .map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    let _ = state.db.log_event(
        Some(&auth.user.id),
        &auth.user.username,
        "auth.2fa.disable",
        &auth.user.username,
        "Disabled Two-Factor Authentication",
        &auth.ip,
    );
    Ok(Json(json!({ "enabled": false })))
}

#[derive(Deserialize)]
pub struct UpdateProfileReq {
    pub username: String,
    pub email: String,
    pub first_name: String,
    pub last_name: String,
    pub timezone: String,
    pub current_password: Option<String>,
    pub new_password: Option<String>,
}

pub async fn update_profile(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(req): Json<UpdateProfileReq>,
) -> ApiResult<nuvra_core::models::PanelUser> {
    let username = req.username.trim();
    nuvra_core::validation::validate_username(username)
        .map_err(|e| err(StatusCode::BAD_REQUEST, e.to_string()))?;

    let email = req.email.trim();
    if email.is_empty() || !email.contains('@') {
        return Err(err(StatusCode::BAD_REQUEST, "Valid email is required"));
    }

    let new_pw = req
        .new_password
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());

    if let Some(pw) = new_pw {
        if pw.len() < 8 {
            return Err(err(
                StatusCode::BAD_REQUEST,
                "New password must be at least 8 characters",
            ));
        }
        let cur = req
            .current_password
            .as_deref()
            .filter(|s| !s.is_empty())
            .ok_or_else(|| err(StatusCode::BAD_REQUEST, "Current password is required to set a new password"))?;
        let (_, hash, _) = state
            .db
            .get_user_by_id(&auth.user.id)
            .map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
        if !verify_password(cur, &hash) {
            return Err(err(StatusCode::UNAUTHORIZED, "Current password is incorrect"));
        }
    }

    let timezone = req.timezone.trim();
    let tz = if timezone.is_empty() { "UTC" } else { timezone };

    let updated = state
        .db
        .update_profile(
            &auth.user.id,
            username,
            email,
            req.first_name.trim(),
            req.last_name.trim(),
            tz,
            new_pw,
        )
        .map_err(|e| err(StatusCode::BAD_REQUEST, e.to_string()))?;

    if new_pw.is_some() {
        let _ = state.db.delete_other_user_sessions(&auth.user.id, &auth.token);
    }

    let _ = state.db.log_event(
        Some(&auth.user.id),
        &updated.username,
        "auth.profile.update",
        &updated.username,
        "Updated own profile",
        &auth.ip,
    );

    Ok(Json(updated))
}
