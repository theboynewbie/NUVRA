use axum::{
    extract::FromRequestParts,
    http::{header, request::Parts, StatusCode},
    Json,
};
use argon2::{Argon2, PasswordHash, PasswordVerifier};
use data_encoding::BASE32_NOPAD;
use hmac::{Hmac, Mac};
use nuvra_core::models::{PanelUser, UserRole};
use rand::RngCore;
use serde_json::json;
use sha1::Sha1;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::state::AppState;

pub fn verify_password(password: &str, hash: &str) -> bool {
    let parsed = match PasswordHash::new(hash) {
        Ok(h) => h,
        Err(_) => return false,
    };
    Argon2::default()
        .verify_password(password.as_bytes(), &parsed)
        .is_ok()
}

pub fn generate_totp_secret() -> String {
    let mut buf = [0u8; 20];
    rand::thread_rng().fill_bytes(&mut buf);
    BASE32_NOPAD.encode(&buf)
}

pub fn verify_totp(secret_b32: &str, code: &str) -> bool {
    let secret = match BASE32_NOPAD.decode(secret_b32.trim().as_bytes()) {
        Ok(s) => s,
        Err(_) => return false,
    };
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let step = now / 30;
    for delta in [-1i64, 0, 1] {
        let ctr = (step as i64 + delta) as u64;
        if compute_totp(&secret, ctr) == code.trim() {
            return true;
        }
    }
    false
}

fn compute_totp(secret: &[u8], counter: u64) -> String {
    type HmacSha1 = Hmac<Sha1>;
    let mut mac = HmacSha1::new_from_slice(secret).expect("HMAC key");
    mac.update(&counter.to_be_bytes());
    let result = mac.finalize().into_bytes();
    let offset = (result[19] & 0x0f) as usize;
    let code = ((u32::from(result[offset]) & 0x7f) << 24)
        | ((u32::from(result[offset + 1]) & 0xff) << 16)
        | ((u32::from(result[offset + 2]) & 0xff) << 8)
        | (u32::from(result[offset + 3]) & 0xff);
    format!("{:06}", code % 1_000_000)
}

pub struct AuthUser {
    pub user: PanelUser,
    pub token: String,
    pub ip: String,
}

#[axum::async_trait]
impl FromRequestParts<AppState> for AuthUser {
    type Rejection = (StatusCode, Json<serde_json::Value>);

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let mut token = parts
            .headers
            .get(header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.strip_prefix("Bearer "))
            .map(|s| s.to_string());

        if token.is_none() {
            if let Some(q) = parts.uri.query() {
                for pair in q.split('&') {
                    if let Some(t) = pair.strip_prefix("token=") {
                        token = Some(t.to_string());
                    }
                }
            }
        }

        let token = token.ok_or_else(|| {
            (
                StatusCode::UNAUTHORIZED,
                Json(json!({ "error": "Authentication required" })),
            )
        })?;

        let user = state
            .db
            .get_session_user(&token)
            .ok()
            .flatten()
            .ok_or_else(|| {
                (
                    StatusCode::UNAUTHORIZED,
                    Json(json!({ "error": "Invalid or expired session" })),
                )
            })?;

        if !user.active {
            return Err((
                StatusCode::FORBIDDEN,
                Json(json!({ "error": "User account is disabled" })),
            ));
        }

        let ip = parts
            .headers
            .get("x-forwarded-for")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("127.0.0.1")
            .to_string();

        Ok(AuthUser { user, token, ip })
    }
}

pub fn require_admin(auth: &AuthUser) -> Result<(), (StatusCode, Json<serde_json::Value>)> {
    if auth.user.role == UserRole::Admin {
        Ok(())
    } else {
        Err((
            StatusCode::FORBIDDEN,
            Json(json!({ "error": "Admin privileges required" })),
        ))
    }
}

pub fn can_access_site(auth: &AuthUser, site_id: &str) -> bool {
    match auth.user.role {
        UserRole::Admin | UserRole::SiteManager => true,
        UserRole::User => auth.user.assigned_sites.iter().any(|s| s == site_id),
    }
}
