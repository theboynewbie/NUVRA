use crate::backend::{BackendError, BackendResult};
use flate2::read::GzDecoder;
use rand::Rng;
use std::fs::{self, File};
use std::io::{BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;
use tar::Archive;

const WP_TARBALL_URL: &str = "https://wordpress.org/latest.tar.gz";
static WP_CACHE_LOCK: OnceLock<Mutex<()>> = OnceLock::new();

fn extract_tarball_to_dir(tarball: &Path, dest_dir: &Path) -> BackendResult<()> {
    fs::create_dir_all(dest_dir)?;

    #[cfg(unix)]
    {
        let tarball_str = tarball.to_string_lossy();
        let dest_str = dest_dir.to_string_lossy();
        if let Ok(status) = std::process::Command::new("tar")
            .args([
                "-xzf",
                tarball_str.as_ref(),
                "--strip-components=1",
                "-C",
                dest_str.as_ref(),
            ])
            .status()
        {
            if status.success() && dest_dir.join("wp-settings.php").exists() {
                return Ok(());
            }
        }
    }

    let file = File::open(tarball)?;
    let gz = GzDecoder::new(BufReader::with_capacity(256 * 1024, file));
    let mut archive = Archive::new(gz);

    for entry_res in archive.entries()? {
        let mut entry = entry_res?;
        let rel_path = entry.path()?.into_owned();
        let stripped = match rel_path.strip_prefix("wordpress") {
            Ok(p) if !p.as_os_str().is_empty() => p.to_path_buf(),
            _ => continue,
        };
        let dest = dest_dir.join(stripped);
        if entry.header().entry_type().is_dir() {
            fs::create_dir_all(&dest)?;
        } else {
            if let Some(parent) = dest.parent() {
                fs::create_dir_all(parent)?;
            }
            entry.unpack(&dest)?;
        }
    }
    Ok(())
}

/// Ensures `cache_dir/wordpress-unpacked` exists and is ready for instant cloning.
pub fn ensure_wordpress_cache(cache_dir: &Path) -> BackendResult<PathBuf> {
    let lock = WP_CACHE_LOCK.get_or_init(|| Mutex::new(()));
    let _guard = lock.lock().map_err(|_| BackendError::CommandFailed("Cache lock poisoned".into()))?;

    fs::create_dir_all(cache_dir)?;
    let unpacked_dir = cache_dir.join("wordpress-unpacked");
    if unpacked_dir.join("wp-settings.php").exists() {
        return Ok(unpacked_dir);
    }

    let cached_tarball = cache_dir.join("wordpress-latest.tar.gz");
    if !cached_tarball.exists() || fs::metadata(&cached_tarball).map(|m| m.len()).unwrap_or(0) < 1_000_000 {
        let agent = ureq::AgentBuilder::new()
            .timeout(Duration::from_secs(60))
            .build();
        let resp = agent
            .get(WP_TARBALL_URL)
            .call()
            .map_err(|e| BackendError::CommandFailed(format!("Failed to download WordPress: {}", e)))?;

        let tmp_tarball = cache_dir.join("wordpress-latest.tar.gz.tmp");
        let mut reader = resp.into_reader();
        let mut out = File::create(&tmp_tarball)?;
        let mut buf = [0u8; 64 * 1024];
        loop {
            let n = reader.read(&mut buf)?;
            if n == 0 {
                break;
            }
            out.write_all(&buf[..n])?;
        }
        out.flush()?;
        fs::rename(&tmp_tarball, &cached_tarball)?;
    }

    let tmp_unpacked = cache_dir.join("wordpress-unpacked.tmp");
    if tmp_unpacked.exists() {
        let _ = fs::remove_dir_all(&tmp_unpacked);
    }
    extract_tarball_to_dir(&cached_tarball, &tmp_unpacked)?;
    if unpacked_dir.exists() {
        let _ = fs::remove_dir_all(&unpacked_dir);
    }
    fs::rename(&tmp_unpacked, &unpacked_dir)?;
    Ok(unpacked_dir)
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> BackendResult<()> {
    fs::create_dir_all(dst)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let target = dst.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_dir_recursive(&entry.path(), &target)?;
        } else {
            fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}

/// Downloads WordPress (cached & pre-extracted at `cache_dir/wordpress-unpacked`) and
/// copies its contents into `target_dir` for near-instant provisioning.
pub fn download_and_extract_wordpress(target_dir: &Path, cache_dir: &Path) -> BackendResult<()> {
    fs::create_dir_all(target_dir)?;
    let unpacked_dir = ensure_wordpress_cache(cache_dir)?;

    #[cfg(unix)]
    {
        let src_dot = format!("{}/.", unpacked_dir.to_string_lossy());
        let dst_str = target_dir.to_string_lossy().to_string();
        let status = std::process::Command::new("cp")
            .args(["-a", &src_dot, &dst_str])
            .status()?;
        if status.success() {
            return Ok(());
        }
    }

    copy_dir_recursive(&unpacked_dir, target_dir)
}

fn random_salt(len: usize) -> String {
    const CHARSET: &[u8] = b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789!@#$%^&*()-_=+[]{}<>?";
    let mut rng = rand::thread_rng();
    (0..len)
        .map(|_| {
            let idx = rng.gen_range(0..CHARSET.len());
            CHARSET[idx] as char
        })
        .collect()
}

fn escape_php_single(val: &str) -> String {
    val.replace('\\', "\\\\").replace('\'', "\\'")
}

/// Generates a complete `wp-config.php` with 8 random 64-char security salts.
pub fn generate_wp_config(db_name: &str, db_user: &str, db_pass: &str, db_host: &str) -> String {
    format!(
        r#"<?php
/**
 * WordPress configuration generated by NUVRA Control Panel.
 */

define( 'DB_NAME', '{}' );
define( 'DB_USER', '{}' );
define( 'DB_PASSWORD', '{}' );
define( 'DB_HOST', '{}' );
define( 'DB_CHARSET', 'utf8mb4' );
define( 'DB_COLLATE', '' );

define( 'AUTH_KEY',         '{}' );
define( 'SECURE_AUTH_KEY',  '{}' );
define( 'LOGGED_IN_KEY',    '{}' );
define( 'NONCE_KEY',        '{}' );
define( 'AUTH_SALT',        '{}' );
define( 'SECURE_AUTH_SALT', '{}' );
define( 'LOGGED_IN_SALT',   '{}' );
define( 'NONCE_SALT',       '{}' );

$table_prefix = 'wp_';

define( 'WP_DEBUG', false );

if ( isset( $_SERVER['HTTP_X_FORWARDED_PROTO'] ) && strpos( $_SERVER['HTTP_X_FORWARDED_PROTO'], 'https' ) !== false ) {{
    $_SERVER['HTTPS'] = 'on';
}}

if ( ! defined( 'ABSPATH' ) ) {{
    define( 'ABSPATH', __DIR__ . '/' );
}}

require_once ABSPATH . 'wp-settings.php';
"#,
        escape_php_single(db_name),
        escape_php_single(db_user),
        escape_php_single(db_pass),
        escape_php_single(db_host),
        random_salt(64),
        random_salt(64),
        random_salt(64),
        random_salt(64),
        random_salt(64),
        random_salt(64),
        random_salt(64),
        random_salt(64),
    )
}
