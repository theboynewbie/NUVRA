use axum::{
    extract::{ConnectInfo, FromRequestParts},
    http::{header, request::Parts, HeaderMap, HeaderValue, StatusCode},
    Json,
};
use argon2::{Argon2, PasswordHash, PasswordVerifier};
use data_encoding::BASE32_NOPAD;
use hmac::{Hmac, Mac};
use nuvra_core::models::{PanelUser, UserRole};
use rand::RngCore;
use serde_json::json;
use sha1::Sha1;
use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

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

static TOTP_LAST_STEP: OnceLock<Mutex<HashMap<String, u64>>> = OnceLock::new();

fn ct_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

pub fn verify_totp(secret_b32: &str, code: &str) -> bool {
    let secret_trimmed = secret_b32.trim();
    let secret = match BASE32_NOPAD.decode(secret_trimmed.as_bytes()) {
        Ok(s) => s,
        Err(_) => return false,
    };
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let step = now / 30;
    let code_bytes = code.trim().as_bytes();
    for delta in [-1i64, 0, 1] {
        let ctr = (step as i64 + delta) as u64;
        let expected = compute_totp(&secret, ctr);
        if ct_eq(expected.as_bytes(), code_bytes) {
            let map = TOTP_LAST_STEP.get_or_init(|| Mutex::new(HashMap::new()));
            if let Ok(mut guard) = map.lock() {
                if let Some(&last_ctr) = guard.get(secret_trimmed) {
                    if ctr <= last_ctr {
                        return false;
                    }
                }
                guard.insert(secret_trimmed.to_string(), ctr);
            }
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

pub fn extract_client_ip(headers: &HeaderMap, peer_ip: IpAddr) -> String {
    if peer_ip.is_loopback() {
        if let Some(ip) = headers
            .get("cf-connecting-ip")
            .or_else(|| headers.get("x-real-ip"))
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.trim().parse::<IpAddr>().ok())
        {
            return ip.to_string();
        }
        if let Some(xff) = headers.get("x-forwarded-for").and_then(|v| v.to_str().ok()) {
            if let Some(first) = xff.split(',').next() {
                if let Ok(ip) = first.trim().parse::<IpAddr>() {
                    return ip.to_string();
                }
            }
        }
    }
    peer_ip.to_string()
}

struct AttemptState {
    failures: u32,
    window_start: Instant,
    locked_until: Option<Instant>,
}

pub struct LoginRateLimiter {
    entries: Mutex<HashMap<String, AttemptState>>,
}

impl LoginRateLimiter {
    pub fn new() -> Self {
        Self {
            entries: Mutex::new(HashMap::new()),
        }
    }

    fn prune_if_large(map: &mut HashMap<String, AttemptState>, now: Instant) {
        if map.len() > 2000 {
            let cutoff = Duration::from_secs(900);
            map.retain(|_, v| {
                v.locked_until.map(|l| l > now).unwrap_or(false)
                    || now.duration_since(v.window_start) < cutoff
            });
        }
    }

    pub fn check(&self, ip: &str, username: &str) -> Result<(), u64> {
        let now = Instant::now();
        let mut map = self.entries.lock().unwrap();
        Self::prune_if_large(&mut map, now);
        for key in [
            format!("user:{}:{}", ip, username.trim().to_lowercase()),
            format!("ip:{}", ip),
        ] {
            if let Some(st) = map.get(&key) {
                if let Some(until) = st.locked_until {
                    if until > now {
                        return Err(until.duration_since(now).as_secs().max(1));
                    }
                }
            }
        }
        Ok(())
    }

    pub fn record_failure(&self, ip: &str, username: &str) {
        let now = Instant::now();
        let window = Duration::from_secs(300);
        let mut map = self.entries.lock().unwrap();
        Self::prune_if_large(&mut map, now);

        let user_key = format!("user:{}:{}", ip, username.trim().to_lowercase());
        let u_entry = map.entry(user_key).or_insert(AttemptState {
            failures: 0,
            window_start: now,
            locked_until: None,
        });
        if now.duration_since(u_entry.window_start) > window {
            u_entry.failures = 0;
            u_entry.window_start = now;
            u_entry.locked_until = None;
        }
        u_entry.failures += 1;
        if u_entry.failures >= 5 {
            let exp = (u_entry.failures - 5).min(4);
            let lock_secs = 60u64 * (1u64 << exp); // 60s, 120s, 240s, 480s, 960s
            u_entry.locked_until = Some(now + Duration::from_secs(lock_secs));
        }

        let ip_key = format!("ip:{}", ip);
        let ip_entry = map.entry(ip_key).or_insert(AttemptState {
            failures: 0,
            window_start: now,
            locked_until: None,
        });
        if now.duration_since(ip_entry.window_start) > window {
            ip_entry.failures = 0;
            ip_entry.window_start = now;
            ip_entry.locked_until = None;
        }
        ip_entry.failures += 1;
        if ip_entry.failures >= 20 {
            ip_entry.locked_until = Some(now + Duration::from_secs(300));
        }
    }

    pub fn record_success(&self, ip: &str, username: &str) {
        let mut map = self.entries.lock().unwrap();
        map.remove(&format!("user:{}:{}", ip, username.trim().to_lowercase()));
    }
}

struct DownloadTicket {
    site_id: String,
    rel_path: String,
    expires_at: Instant,
}

pub struct DownloadTicketStore {
    tickets: Mutex<HashMap<String, DownloadTicket>>,
}

impl DownloadTicketStore {
    pub fn new() -> Self {
        Self {
            tickets: Mutex::new(HashMap::new()),
        }
    }

    pub fn issue(&self, site_id: &str, rel_path: &str) -> String {
        let now = Instant::now();
        let mut map = self.tickets.lock().unwrap();
        map.retain(|_, v| v.expires_at > now);
        let ticket = format!("dl_{}", uuid::Uuid::new_v4().simple());
        map.insert(
            ticket.clone(),
            DownloadTicket {
                site_id: site_id.to_string(),
                rel_path: rel_path.to_string(),
                expires_at: now + Duration::from_secs(60),
            },
        );
        ticket
    }

    pub fn consume(&self, ticket: &str, site_id: &str, rel_path: &str) -> bool {
        let now = Instant::now();
        let mut map = self.tickets.lock().unwrap();
        map.retain(|_, v| v.expires_at > now);
        if let Some(entry) = map.remove(ticket) {
            entry.expires_at > now && entry.site_id == site_id && entry.rel_path == rel_path
        } else {
            false
        }
    }
}

pub fn extract_cookie_token(headers: &HeaderMap) -> Option<String> {
    let cookie_hdr = headers.get(header::COOKIE)?.to_str().ok()?;
    for part in cookie_hdr.split(';') {
        let trimmed = part.trim();
        if let Some(val) = trimmed.strip_prefix("nuvra_session=") {
            let v = val.trim();
            if !v.is_empty() {
                return Some(v.to_string());
            }
        }
    }
    None
}

pub fn is_https_request(headers: &HeaderMap, peer_ip: IpAddr) -> bool {
    if !peer_ip.is_loopback() {
        return false;
    }
    headers
        .get("x-forwarded-proto")
        .and_then(|v| v.to_str().ok())
        .map(|v| v.eq_ignore_ascii_case("https"))
        .unwrap_or(false)
}

pub fn build_session_cookie(token: &str, secure: bool) -> HeaderValue {
    let sec = if secure { "; Secure" } else { "" };
    let val = format!(
        "nuvra_session={}; Path=/; HttpOnly; SameSite=Strict; Max-Age=86400{}",
        token, sec
    );
    HeaderValue::from_str(&val).unwrap_or_else(|_| HeaderValue::from_static("nuvra_session="))
}

pub fn build_clear_session_cookie(secure: bool) -> HeaderValue {
    let sec = if secure { "; Secure" } else { "" };
    let val = format!(
        "nuvra_session=; Path=/; HttpOnly; SameSite=Strict; Max-Age=0{}",
        sec
    );
    HeaderValue::from_str(&val).unwrap_or_else(|_| HeaderValue::from_static("nuvra_session=; Max-Age=0"))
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
        let token = parts
            .headers
            .get(header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.strip_prefix("Bearer "))
            .map(|s| s.to_string())
            .or_else(|| extract_cookie_token(&parts.headers));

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

        let peer_ip = parts
            .extensions
            .get::<ConnectInfo<SocketAddr>>()
            .map(|c| c.0.ip())
            .unwrap_or_else(|| IpAddr::from([127, 0, 0, 1]));
        let ip = extract_client_ip(&parts.headers, peer_ip);

        Ok(AuthUser { user, token, ip })
    }
}

pub fn require_admin(auth: &AuthUser) -> Result<(), (StatusCode, Json<serde_json::Value>)> {
    if auth.user.role != UserRole::Admin {
        return Err((
            StatusCode::FORBIDDEN,
            Json(json!({ "error": "Admin privileges required" })),
        ));
    }
    if !auth.user.totp_enabled {
        return Err((
            StatusCode::FORBIDDEN,
            Json(json!({
                "error": "Two-Factor Authentication (2FA) is mandatory for Admin accounts. Please complete 2FA setup.",
                "requires_2fa_setup": true
            })),
        ));
    }
    Ok(())
}

pub fn can_access_site(auth: &AuthUser, site_id: &str) -> bool {
    match auth.user.role {
        UserRole::Admin | UserRole::SiteManager => true,
        UserRole::User => auth.user.assigned_sites.iter().any(|s| s == site_id),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;

    fn make_auth(role: UserRole, assigned_sites: Vec<&str>) -> AuthUser {
        AuthUser {
            user: PanelUser {
                id: "u1".into(),
                username: "tester".into(),
                email: "tester@example.com".into(),
                first_name: "Test".into(),
                last_name: "User".into(),
                role,
                assigned_sites: assigned_sites.into_iter().map(String::from).collect(),
                timezone: "UTC".into(),
                active: true,
                totp_enabled: true,
                created_at: String::new(),
            },
            token: "tok".into(),
            ip: "127.0.0.1".into(),
        }
    }

    #[test]
    fn test_rbac_can_access_site() {
        let admin = make_auth(UserRole::Admin, vec![]);
        let mgr = make_auth(UserRole::SiteManager, vec![]);
        let user = make_auth(UserRole::User, vec!["site-1"]);

        assert!(can_access_site(&admin, "site-99"));
        assert!(can_access_site(&mgr, "site-99"));
        assert!(can_access_site(&user, "site-1"));
        assert!(!can_access_site(&user, "site-2"));
    }

    #[test]
    fn test_extract_client_ip_trusts_only_loopback_proxy() {
        let mut headers = HeaderMap::new();
        headers.insert("x-forwarded-for", HeaderValue::from_static("203.0.113.10, 10.0.0.1"));
        assert_eq!(
            extract_client_ip(&headers, IpAddr::from([127, 0, 0, 1])),
            "203.0.113.10"
        );
        assert_eq!(
            extract_client_ip(&headers, IpAddr::from([198, 51, 100, 42])),
            "198.51.100.42"
        );
    }

    #[test]
    fn test_login_rate_limiter_locks_and_resets() {
        let limiter = LoginRateLimiter::new();
        for _ in 0..4 {
            assert!(limiter.check("1.2.3.4", "admin").is_ok());
            limiter.record_failure("1.2.3.4", "admin");
        }
        assert!(limiter.check("1.2.3.4", "admin").is_ok());
        limiter.record_failure("1.2.3.4", "admin");
        assert!(limiter.check("1.2.3.4", "admin").is_err());

        limiter.record_success("1.2.3.4", "admin");
        assert!(limiter.check("1.2.3.4", "admin").is_ok());
    }

    #[test]
    fn test_download_ticket_single_use_and_scoped() {
        let store = DownloadTicketStore::new();
        let t = store.issue("site-1", "wp-config.php");
        assert!(!store.consume(&t, "site-2", "wp-config.php"));
        assert!(!store.consume(&t, "site-1", "other.php"));
        // Note: wrong attempts above should not match; valid attempt consumes once
        let t2 = store.issue("site-1", "index.php");
        assert!(store.consume(&t2, "site-1", "index.php"));
        assert!(!store.consume(&t2, "site-1", "index.php"));
    }
}
