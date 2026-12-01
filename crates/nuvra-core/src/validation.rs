use regex::Regex;
use std::path::{Component, Path, PathBuf};
use thiserror::Error;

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
    #[error("Path traversal detected or invalid path")]
    PathTraversal,
}

pub fn validate_domain(domain: &str) -> Result<(), ValidationError> {
    let re = Regex::new(r"^(\*\.)?([a-zA-Z0-9-]{1,63}\.)+[a-zA-Z]{2,63}$").unwrap();
    if domain == "localhost" || re.is_match(domain) {
        Ok(())
    } else {
        Err(ValidationError::InvalidDomain(domain.to_string()))
    }
}

pub fn validate_username(username: &str) -> Result<(), ValidationError> {
    let re = Regex::new(r"^[a-z][a-z0-9_-]{2,31}$").unwrap();
    if re.is_match(username) {
        Ok(())
    } else {
        Err(ValidationError::InvalidUsername(username.to_string()))
    }
}

pub fn validate_db_name(name: &str) -> Result<(), ValidationError> {
    let re = Regex::new(r"^[a-zA-Z][a-zA-Z0-9_-]{1,62}$").unwrap();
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
    let re = Regex::new(r"^([0-9]{1,3}\.){3}[0-9]{1,3}(/[0-9]{1,2})?$").unwrap();
    if re.is_match(input.trim()) {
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
    Ok(root.join(rel_path))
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
}
