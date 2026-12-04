use regex::Regex;
use std::net::IpAddr;
use std::path::{Component, Path, PathBuf};
use std::sync::OnceLock;
use thiserror::Error;

static DOMAIN_RE: OnceLock<Regex> = OnceLock::new();
static USERNAME_RE: OnceLock<Regex> = OnceLock::new();
static DB_NAME_RE: OnceLock<Regex> = OnceLock::new();

#[derive(Debug, Error)]
pub enum ValidationError {
    #[error("Invalid domain name: {0}")]
    InvalidDomain(String),
    #[error("Invalid username: {0}")]
    InvalidUsername(String),
    #[error("Invalid database name: {0}")]
    InvalidDbName(String),
    #[error("Invalid port number: {0}")]
    InvalidPort(u16),
    #[error("Invalid IP or CIDR: {0}")]
    InvalidIpOrCidr(String),
    #[error("Invalid cron expression: {0}")]
    InvalidCron(String),
    #[error("Invalid or restricted proxy URL: {0}")]
    InvalidProxyUrl(String),
    #[error("Path traversal detected or invalid path")]
    PathTraversal,
}

pub fn validate_domain(domain: &str) -> Result<(), ValidationError> {
    let re = DOMAIN_RE.get_or_init(|| Regex::new(r"^(\*\.)?([a-zA-Z0-9-]{1,63}\.)+[a-zA-Z]{2,63}$").unwrap());
    if domain == "localhost" || re.is_match(domain) {
        Ok(())
    } else {
        Err(ValidationError::InvalidDomain(domain.to_string()))
    }
}

pub fn validate_username(username: &str) -> Result<(), ValidationError> {
    let re = USERNAME_RE.get_or_init(|| Regex::new(r"^[a-z][a-z0-9_-]{2,31}$").unwrap());
    if re.is_match(username) {
        Ok(())
    } else {
        Err(ValidationError::InvalidUsername(username.to_string()))
    }
}

pub fn validate_db_name(name: &str) -> Result<(), ValidationError> {
    let re = DB_NAME_RE.get_or_init(|| Regex::new(r"^[a-zA-Z][a-zA-Z0-9_-]{1,62}$").unwrap());
    if re.is_match(name) {
        Ok(())
    } else {
        Err(ValidationError::InvalidDbName(name.to_string()))
    }
}

pub fn validate_port(port: u16) -> Result<(), ValidationError> {
    if port >= 1024 {
        Ok(())
    } else {
        Err(ValidationError::InvalidPort(port))
    }
}

pub fn validate_ip_or_cidr(input: &str) -> Result<(), ValidationError> {
    let trimmed = input.trim();
    if let Some((ip_part, prefix_part)) = trimmed.split_once('/') {
        let ip = ip_part
            .parse::<IpAddr>()
            .map_err(|_| ValidationError::InvalidIpOrCidr(input.to_string()))?;
        let prefix = prefix_part
            .parse::<u8>()
            .map_err(|_| ValidationError::InvalidIpOrCidr(input.to_string()))?;
        let max_prefix = match ip {
            IpAddr::V4(_) => 32,
            IpAddr::V6(_) => 128,
        };
        if prefix <= max_prefix {
            Ok(())
        } else {
            Err(ValidationError::InvalidIpOrCidr(input.to_string()))
        }
    } else if trimmed.parse::<IpAddr>().is_ok() {
        Ok(())
    } else {
        Err(ValidationError::InvalidIpOrCidr(input.to_string()))
    }
}

pub fn validate_cron(expr: &str) -> Result<(), ValidationError> {
    let parts: Vec<&str> = expr.split_whitespace().collect();
    if parts.len() == 5 {
        Ok(())
    } else {
        Err(ValidationError::InvalidCron(expr.to_string()))
    }
}

fn is_restricted_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            let oct = v4.octets();
            v4.is_loopback()
                || v4.is_private()
                || v4.is_link_local()
                || v4.is_unspecified()
                || v4.is_broadcast()
                || v4.is_multicast()
                || (oct[0] == 100 && (oct[1] & 0b1100_0000) == 64) // 100.64.0.0/10 CGNAT
        }
        IpAddr::V6(v6) => {
            if let Some(v4) = v6.to_ipv4_mapped() {
                return is_restricted_ip(IpAddr::V4(v4));
            }
            let seg = v6.segments();
            v6.is_loopback()
                || v6.is_unspecified()
                || v6.is_multicast()
                || (seg[0] & 0xfe00) == 0xfc00 // fc00::/7 ULA
                || (seg[0] & 0xffc0) == 0xfe80 // fe80::/10 link-local
        }
    }
}

pub fn validate_proxy_url(raw: &str) -> Result<(), ValidationError> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.chars().any(|c| c.is_whitespace() || c.is_control() || c == ';')
    {
        return Err(ValidationError::InvalidProxyUrl(raw.to_string()));
    }
    let rest = trimmed
        .strip_prefix("http://")
        .or_else(|| trimmed.strip_prefix("https://"))
        .ok_or_else(|| ValidationError::InvalidProxyUrl(raw.to_string()))?;
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.is_empty() || authority.contains('@') {
        return Err(ValidationError::InvalidProxyUrl(raw.to_string()));
    }
    let host = if authority.starts_with('[') {
        authority
            .split(']')
            .next()
            .unwrap_or("")
            .trim_start_matches('[')
    } else {
        authority.split(':').next().unwrap_or("")
    };
    let host_lower = host.to_ascii_lowercase();
    if host_lower.is_empty()
        || host_lower == "localhost"
        || host_lower.ends_with(".localhost")
        || host_lower.ends_with(".internal")
        || host_lower.ends_with(".local")
        || host_lower == "metadata.google.internal"
    {
        return Err(ValidationError::InvalidProxyUrl(raw.to_string()));
    }
    if let Ok(ip) = host.parse::<IpAddr>() {
        if is_restricted_ip(ip) {
            return Err(ValidationError::InvalidProxyUrl(raw.to_string()));
        }
    }
    Ok(())
}

pub fn safe_join_path(root: &Path, rel: &str) -> Result<PathBuf, ValidationError> {
    let cleaned = rel.trim_start_matches(['/', '\\']);
    let rel_path = Path::new(cleaned);
    for comp in rel_path.components() {
        match comp {
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(ValidationError::PathTraversal);
            }
            _ => {}
        }
    }
    let joined = root.join(rel_path);
    if let Ok(canon_root) = root.canonicalize() {
        // Reject dangling or escaping symlinks on the target path or any existing ancestor
        let mut cur = joined.as_path();
        loop {
            if let Ok(meta) = std::fs::symlink_metadata(cur) {
                if meta.file_type().is_symlink() {
                    let target = cur.canonicalize().map_err(|_| ValidationError::PathTraversal)?;
                    if !target.starts_with(&canon_root) {
                        return Err(ValidationError::PathTraversal);
                    }
                } else {
                    let canon_cur = cur.canonicalize().map_err(|_| ValidationError::PathTraversal)?;
                    if !canon_cur.starts_with(&canon_root) {
                        return Err(ValidationError::PathTraversal);
                    }
                }
                break;
            }
            match cur.parent() {
                Some(p) if p != cur => cur = p,
                _ => break,
            }
        }
    }
    Ok(joined)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_domain_validation() {
        assert!(validate_domain("example.com").is_ok());
        assert!(validate_domain("sub.example.co.id").is_ok());
        assert!(validate_domain("invalid;rm -rf /").is_err());
    }

    #[test]
    fn test_path_traversal_blocked() {
        let root = Path::new("/home/siteuser/htdocs");
        assert!(safe_join_path(root, "public/index.php").is_ok());
        assert!(safe_join_path(root, "../../etc/passwd").is_err());
        assert!(safe_join_path(root, "../secret").is_err());
    }

    #[test]
    fn test_proxy_url_ssrf_blocked() {
        assert!(validate_proxy_url("https://api.example.com/v1").is_ok());
        assert!(validate_proxy_url("http://169.254.169.254/latest/meta-data/").is_err());
        assert!(validate_proxy_url("http://127.0.0.1:8080").is_err());
        assert!(validate_proxy_url("http://10.0.0.5:3000").is_err());
        assert!(validate_proxy_url("http://localhost:8443").is_err());
        assert!(validate_proxy_url("http://[::ffff:127.0.0.1]:8080").is_err());
        assert!(validate_proxy_url("file:///etc/passwd").is_err());
    }

    #[test]
    fn test_ip_or_cidr_v4_and_v6() {
        assert!(validate_ip_or_cidr("192.168.1.1").is_ok());
        assert!(validate_ip_or_cidr("10.0.0.0/24").is_ok());
        assert!(validate_ip_or_cidr("2001:db8::/32").is_ok());
        assert!(validate_ip_or_cidr("::1").is_ok());
        assert!(validate_ip_or_cidr("999.1.1.1").is_err());
        assert!(validate_ip_or_cidr("10.0.0.0/33").is_err());
        assert!(validate_ip_or_cidr("2001:db8::/129").is_err());
    }
}
