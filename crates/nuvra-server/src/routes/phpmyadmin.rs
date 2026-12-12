use crate::state::AppState;
use axum::{
    body::Body,
    extract::{OriginalUri, State},
    http::{header, HeaderName, HeaderValue, Method, Request, Response, StatusCode},
    response::IntoResponse,
};
use std::{
    collections::HashMap,
    sync::{Mutex, OnceLock},
    time::{Duration, Instant},
};

struct PmaSsoEntry {
    db_name: String,
    username: String,
    password: String,
    expires_at: Instant,
}

static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
static SSO_TOKENS: OnceLock<Mutex<HashMap<String, PmaSsoEntry>>> = OnceLock::new();

fn http_client() -> &'static reqwest::Client {
    CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(600))
            .build()
            .expect("reqwest client")
    })
}

fn token_store() -> &'static Mutex<HashMap<String, PmaSsoEntry>> {
    SSO_TOKENS.get_or_init(|| Mutex::new(HashMap::new()))
}

pub fn store_sso_token(db_name: String, username: String, password: String) -> String {
    let token = uuid::Uuid::new_v4().simple().to_string();
    let now = Instant::now();
    let mut map = token_store().lock().unwrap();
    map.retain(|_, v| v.expires_at > now);
    map.insert(
        token.clone(),
        PmaSsoEntry {
            db_name,
            username,
            password,
            expires_at: now + Duration::from_secs(120),
        },
    );
    token
}

fn take_sso_token(token: &str) -> Option<PmaSsoEntry> {
    let now = Instant::now();
    let mut map = token_store().lock().unwrap();
    map.retain(|_, v| v.expires_at > now);
    map.remove(token)
}

fn extract_query_param(query: &str, key: &str) -> Option<String> {
    for pair in query.split('&') {
        if let Some((k, v)) = pair.split_once('=') {
            if k == key && !v.is_empty() {
                return Some(v.to_string());
            }
        }
    }
    None
}

pub async fn proxy_phpmyadmin(
    State(state): State<AppState>,
    OriginalUri(uri): OriginalUri,
    method: Method,
    req: Request<Body>,
) -> Response<Body> {
    let session_token = req
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.strip_prefix("Bearer "))
        .map(|s| s.to_string())
        .or_else(|| crate::auth::extract_cookie_token(req.headers()));

    let authenticated = session_token
        .as_deref()
        .and_then(|tok| state.db.get_session_user(tok).ok().flatten())
        .map(|u| u.active)
        .unwrap_or(false);

    if !authenticated {
        return (
            StatusCode::UNAUTHORIZED,
            axum::response::Html(
                "<!doctype html><html><head><meta charset=\"utf-8\"><title>Authentication Required</title></head><body style=\"font-family:system-ui,sans-serif;padding:2rem\"><h2>NUVRA Authentication Required</h2><p>Please <a href=\"/\">sign in to NUVRA Control Panel</a> first before accessing phpMyAdmin.</p></body></html>",
            ),
        )
            .into_response();
    }

    let path_and_query = uri
        .path_and_query()
        .map(|pq| pq.as_str())
        .unwrap_or("/phpmyadmin/");
    let stripped = path_and_query
        .strip_prefix("/phpmyadmin")
        .unwrap_or(path_and_query);
    let upstream_path = if stripped.is_empty() { "/" } else { stripped };

    let mut sso_entry: Option<PmaSsoEntry> = None;
    if upstream_path.starts_with("/nuvra-sso.php") {
        let token = uri
            .query()
            .and_then(|q| extract_query_param(q, "token"))
            .unwrap_or_default();
        match take_sso_token(&token) {
            Some(entry) => sso_entry = Some(entry),
            None => {
                return (
                    StatusCode::UNAUTHORIZED,
                    axum::response::Html(
                        "<h3>SSO link expired or already used</h3><p>Please close this tab and click <strong>Manage</strong> again in NUVRA.</p>",
                    ),
                )
                    .into_response();
            }
        }
    }

    let target_url = if sso_entry.is_some() {
        "http://127.0.0.1:8449/nuvra-sso.php".to_string()
    } else {
        format!("http://127.0.0.1:8449{}", upstream_path)
    };

    let (parts, body) = req.into_parts();
    let body_bytes = match axum::body::to_bytes(body, 128 * 1024 * 1024).await {
        Ok(b) => b,
        Err(_) => {
            return (
                StatusCode::PAYLOAD_TOO_LARGE,
                axum::response::Html(
                    "<h3>Upload too large for phpMyAdmin (max 128 MB)</h3><p>For large SQL files, please use NUVRA's built-in <strong>Import SQL</strong> button in the <strong>Databases</strong> tab (supports multi-GB streaming import).</p>",
                ),
            )
                .into_response();
        }
    };

    let req_method = match reqwest::Method::from_bytes(method.as_str().as_bytes()) {
        Ok(m) => m,
        Err(_) => return (StatusCode::METHOD_NOT_ALLOWED, "Unsupported method").into_response(),
    };

    let mut builder = http_client().request(req_method, &target_url);
    for (name, value) in &parts.headers {
        let lname = name.as_str().to_ascii_lowercase();
        if name == header::HOST
            || name == header::CONTENT_LENGTH
            || name == header::AUTHORIZATION
            || lname.starts_with("x-nuvra-sso-")
        {
            continue;
        }
        if name == header::COOKIE {
            if let Ok(raw_cookie) = value.to_str() {
                let filtered: Vec<&str> = raw_cookie
                    .split(';')
                    .map(|p| p.trim())
                    .filter(|p| !p.is_empty() && !p.starts_with("nuvra_session="))
                    .collect();
                if !filtered.is_empty() {
                    if let Ok(rval) = reqwest::header::HeaderValue::from_str(&filtered.join("; ")) {
                        builder = builder.header(reqwest::header::COOKIE, rval);
                    }
                }
            }
            continue;
        }
        if let (Ok(rname), Ok(rval)) = (
            reqwest::header::HeaderName::from_bytes(name.as_str().as_bytes()),
            reqwest::header::HeaderValue::from_bytes(value.as_bytes()),
        ) {
            builder = builder.header(rname, rval);
        }
    }
    if let Some(entry) = sso_entry {
        builder = builder
            .header("X-Nuvra-Sso-User", entry.username)
            .header("X-Nuvra-Sso-Pass", entry.password)
            .header("X-Nuvra-Sso-Db", entry.db_name);
    }
    if !body_bytes.is_empty() {
        builder = builder.body(body_bytes);
    }

    let upstream = match builder.send().await {
        Ok(r) => r,
        Err(_) => {
            return (
                StatusCode::SERVICE_UNAVAILABLE,
                axum::response::Html(
                    "<h2>phpMyAdmin is not running on this server</h2><p>Ensure <code>nginx</code> and <code>php-fpm</code> are active and re-run <code>install.sh</code> on your Linux server.</p>",
                ),
            )
                .into_response();
        }
    };

    let status = StatusCode::from_u16(upstream.status().as_u16()).unwrap_or(StatusCode::BAD_GATEWAY);
    let mut resp_builder = Response::builder().status(status);
    if let Some(headers_mut) = resp_builder.headers_mut() {
        for (name, value) in upstream.headers() {
            if name.as_str().eq_ignore_ascii_case("transfer-encoding") {
                continue;
            }
            if let Ok(hname) = HeaderName::from_bytes(name.as_str().as_bytes()) {
                if hname == header::LOCATION {
                    if let Ok(loc) = value.to_str() {
                        let rewritten = if loc.starts_with('/') && !loc.starts_with("/phpmyadmin") {
                            format!("/phpmyadmin{}", loc)
                        } else {
                            loc.to_string()
                        };
                        if let Ok(hv) = HeaderValue::from_str(&rewritten) {
                            headers_mut.append(hname, hv);
                            continue;
                        }
                    }
                }
                if let Ok(hval) = HeaderValue::from_bytes(value.as_bytes()) {
                    headers_mut.append(hname, hval);
                }
            }
        }
    }

    let resp_bytes = match upstream.bytes().await {
        Ok(b) => b,
        Err(e) => {
            return (
                StatusCode::BAD_GATEWAY,
                axum::response::Html(format!(
                    "<h3>phpMyAdmin upstream error</h3><p>{}</p><p>For large SQL imports, please use NUVRA's <strong>Import SQL</strong> button in the <strong>Databases</strong> tab.</p>",
                    e
                )),
            )
                .into_response();
        }
    };
    resp_builder
        .body(Body::from(resp_bytes))
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}
