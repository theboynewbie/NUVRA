use crate::backend::{BackendError, BackendResult, SystemBackend};
use crate::models::{
    BackupConfig, BackupDatabaseDumpEntry, BackupManifest, BackupRemote, BackupRemoteStatus,
    BackupSiteManifestEntry, BackupSnapshotInfo, Database, Site, SiteType,
};
use std::collections::HashMap;
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

struct TempFileGuard(PathBuf);
impl Drop for TempFileGuard {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

struct TempDirGuard(PathBuf);
impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

pub fn ensure_rclone() -> BackendResult<String> {
    for candidate in ["/usr/bin/rclone", "/usr/local/bin/rclone", "rclone"] {
        if Command::new(candidate)
            .arg("--version")
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false)
        {
            return Ok(candidate.to_string());
        }
    }
    let _ = Command::new("apt-get")
        .env("DEBIAN_FRONTEND", "noninteractive")
        .args(["update", "-qq"])
        .status();
    let st = Command::new("apt-get")
        .env("DEBIAN_FRONTEND", "noninteractive")
        .args(["install", "-y", "--no-install-recommends", "rclone"])
        .status()?;
    if !st.success() {
        let _ = Command::new("bash")
            .args(["-c", "curl -fsSL https://rclone.org/install.sh | bash"])
            .status();
    }
    for candidate in ["/usr/bin/rclone", "/usr/local/bin/rclone", "rclone"] {
        if Command::new(candidate)
            .arg("--version")
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false)
        {
            return Ok(candidate.to_string());
        }
    }
    Err(BackendError::CommandFailed(
        "rclone is not installed and automatic installation failed".into(),
    ))
}

fn rclone_obscure(rclone_bin: &str, plain: &str) -> BackendResult<String> {
    if plain.is_empty() {
        return Ok(String::new());
    }
    let out = Command::new(rclone_bin)
        .args(["obscure", plain])
        .output()?;
    if !out.status.success() {
        return Err(BackendError::CommandFailed(
            String::from_utf8_lossy(&out.stderr).to_string(),
        ));
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

fn sanitize_ini_value(val: &str) -> String {
    val.chars()
        .filter(|&c| c != '\n' && c != '\r' && c != '\0')
        .collect::<String>()
        .trim()
        .to_string()
}

fn rclone_section_name(id: &str) -> String {
    let cleaned: String = id
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    if cleaned.is_empty() {
        "r_default".to_string()
    } else {
        format!("r_{}", cleaned)
    }
}

pub fn effective_remotes(config: &BackupConfig) -> Vec<BackupRemote> {
    if !config.remotes.is_empty() {
        return config.remotes.clone();
    }
    let mut list = Vec::new();
    if config.gdrive_enabled || !config.gdrive_token_json.trim().is_empty() {
        list.push(BackupRemote {
            id: "legacy-gdrive".to_string(),
            name: "Google Drive Utama".to_string(),
            kind: "gdrive".to_string(),
            enabled: config.gdrive_enabled,
            base_path: if config.gdrive_path.trim().is_empty() || config.gdrive_path.trim() == "nuvra-backups" {
                "NUVRA".to_string()
            } else {
                config.gdrive_path.clone()
            },
            ftp_protocol: String::new(),
            ftp_host: String::new(),
            ftp_port: 0,
            ftp_user: String::new(),
            ftp_password: String::new(),
            gdrive_auth_mode: config.gdrive_auth_mode.clone(),
            gdrive_client_id: config.gdrive_client_id.clone(),
            gdrive_client_secret: config.gdrive_client_secret.clone(),
            gdrive_token_json: config.gdrive_token_json.clone(),
        });
    }
    if config.ftp_enabled || !config.ftp_host.trim().is_empty() {
        list.push(BackupRemote {
            id: "legacy-ftp".to_string(),
            name: format!("{} ({})", config.ftp_protocol.to_uppercase(), config.ftp_host),
            kind: "ftp".to_string(),
            enabled: config.ftp_enabled,
            base_path: if config.ftp_path.trim().is_empty() || config.ftp_path.trim() == "/nuvra-backups" {
                "NUVRA".to_string()
            } else {
                config.ftp_path.clone()
            },
            ftp_protocol: config.ftp_protocol.clone(),
            ftp_host: config.ftp_host.clone(),
            ftp_port: config.ftp_port,
            ftp_user: config.ftp_user.clone(),
            ftp_password: config.ftp_password.clone(),
            gdrive_auth_mode: String::new(),
            gdrive_client_id: String::new(),
            gdrive_client_secret: String::new(),
            gdrive_token_json: String::new(),
        });
    }
    list
}

fn append_remote_ini(
    content: &mut String,
    rclone_bin: &str,
    section: &str,
    remote: &BackupRemote,
) -> BackendResult<()> {
    if remote.kind == "ftp" {
        let proto = remote.ftp_protocol.trim().to_lowercase();
        let port = if remote.ftp_port == 0 {
            if proto == "sftp" { 22 } else { 21 }
        } else {
            remote.ftp_port
        };
        let obscured = rclone_obscure(rclone_bin, &remote.ftp_password)?;
        let safe_host = sanitize_ini_value(&remote.ftp_host);
        let safe_user = sanitize_ini_value(&remote.ftp_user);
        let safe_pass = sanitize_ini_value(&obscured);
        if proto == "sftp" {
            content.push_str(&format!(
                "[{}]\ntype = sftp\nhost = {}\nport = {}\nuser = {}\npass = {}\n\n",
                section, safe_host, port, safe_user, safe_pass
            ));
        } else {
            content.push_str(&format!(
                "[{}]\ntype = ftp\nhost = {}\nport = {}\nuser = {}\npass = {}\n",
                section, safe_host, port, safe_user, safe_pass
            ));
            if proto == "ftps" {
                content.push_str("explicit_tls = true\n");
            }
            content.push('\n');
        }
    } else if remote.kind == "gdrive" {
        let single_line_token = sanitize_ini_value(
            &remote
                .gdrive_token_json
                .lines()
                .map(str::trim)
                .collect::<Vec<_>>()
                .join(""),
        );
        content.push_str(&format!("[{}]\ntype = drive\nscope = drive\n", section));
        let safe_cid = sanitize_ini_value(&remote.gdrive_client_id);
        let safe_csec = sanitize_ini_value(&remote.gdrive_client_secret);
        if !safe_cid.is_empty() {
            content.push_str(&format!("client_id = {}\n", safe_cid));
        }
        if !safe_csec.is_empty() {
            content.push_str(&format!("client_secret = {}\n", safe_csec));
        }
        if !single_line_token.is_empty() {
            content.push_str(&format!("token = {}\n", single_line_token));
        }
        content.push('\n');
    }
    Ok(())
}

fn build_rclone_conf(rclone_bin: &str, config: &BackupConfig) -> BackendResult<TempFileGuard> {
    let conf_path = PathBuf::from(format!("/tmp/nuvra-rclone-{}.conf", uuid::Uuid::new_v4()));
    let mut content = String::new();

    if config.ftp_enabled || !config.ftp_host.trim().is_empty() {
        let proto = config.ftp_protocol.trim().to_lowercase();
        let port = if config.ftp_port == 0 {
            if proto == "sftp" { 22 } else { 21 }
        } else {
            config.ftp_port
        };
        let obscured = rclone_obscure(rclone_bin, &config.ftp_password)?;
        let safe_host = sanitize_ini_value(&config.ftp_host);
        let safe_user = sanitize_ini_value(&config.ftp_user);
        let safe_pass = sanitize_ini_value(&obscured);
        if proto == "sftp" {
            content.push_str(&format!(
                "[ftp_remote]\ntype = sftp\nhost = {}\nport = {}\nuser = {}\npass = {}\n\n",
                safe_host, port, safe_user, safe_pass
            ));
        } else {
            content.push_str(&format!(
                "[ftp_remote]\ntype = ftp\nhost = {}\nport = {}\nuser = {}\npass = {}\n",
                safe_host, port, safe_user, safe_pass
            ));
            if proto == "ftps" {
                content.push_str("explicit_tls = true\n");
            }
            content.push('\n');
        }
    }

    if config.gdrive_enabled || !config.gdrive_token_json.trim().is_empty() {
        let single_line_token = sanitize_ini_value(
            &config
                .gdrive_token_json
                .lines()
                .map(str::trim)
                .collect::<Vec<_>>()
                .join(""),
        );
        content.push_str("[gdrive_remote]\ntype = drive\nscope = drive\n");
        let safe_cid = sanitize_ini_value(&config.gdrive_client_id);
        let safe_csec = sanitize_ini_value(&config.gdrive_client_secret);
        if !safe_cid.is_empty() {
            content.push_str(&format!("client_id = {}\n", safe_cid));
        }
        if !safe_csec.is_empty() {
            content.push_str(&format!("client_secret = {}\n", safe_csec));
        }
        if !single_line_token.is_empty() {
            content.push_str(&format!("token = {}\n", single_line_token));
        }
        content.push('\n');
    }

    for remote in &effective_remotes(config) {
        let sec = rclone_section_name(&remote.id);
        append_remote_ini(&mut content, rclone_bin, &sec, remote)?;
    }

    fs::write(&conf_path, content)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&conf_path, fs::Permissions::from_mode(0o600));
    }
    Ok(TempFileGuard(conf_path))
}

fn resolve_remote_for_source(config: &BackupConfig, source: &str) -> BackendResult<(String, String)> {
    match source {
        "ftp" => Ok(("ftp_remote".to_string(), config.ftp_path.clone())),
        "gdrive" => Ok(("gdrive_remote".to_string(), config.gdrive_path.clone())),
        other => {
            let clean_id = other.strip_prefix("remote:").unwrap_or(other);
            let remotes = effective_remotes(config);
            if let Some(r) = remotes.into_iter().find(|r| r.id == clean_id) {
                Ok((rclone_section_name(&r.id), r.base_path))
            } else {
                Err(BackendError::CommandFailed(format!(
                    "Unknown backup remote '{}'",
                    source
                )))
            }
        }
    }
}

pub fn site_backup_subfolder(domain: &str, custom_folder: Option<&str>) -> String {
    let custom = custom_folder
        .unwrap_or("")
        .trim()
        .trim_matches('/')
        .replace("..", "");
    if !custom.is_empty() {
        custom
    } else {
        format!("BACKUP WEB/{}", domain.trim())
    }
}

fn join_remote_dir(base_path: &str, sub: &str) -> String {
    let b = base_path.trim().trim_matches('/');
    let s = sub.trim().trim_matches('/');
    match (b.is_empty(), s.is_empty()) {
        (true, true) => String::new(),
        (true, false) => s.to_string(),
        (false, true) => b.to_string(),
        (false, false) => format!("{}/{}", b, s),
    }
}

fn remote_spec(remote_name: &str, path: &str, filename: Option<&str>) -> String {
    let clean_path = path.trim().trim_matches('/');
    match (clean_path.is_empty(), filename) {
        (true, None) => format!("{}:", remote_name),
        (true, Some(f)) => format!("{}:{}", remote_name, f),
        (false, None) => format!("{}:{}", remote_name, clean_path),
        (false, Some(f)) => format!("{}:{}/{}", remote_name, clean_path, f),
    }
}

fn resolve_site_remote_dir(base_path: &str, domain: &str, custom_folder: Option<&str>) -> String {
    let custom = custom_folder
        .unwrap_or("")
        .trim()
        .trim_matches('/')
        .replace("..", "");
    if !custom.is_empty() {
        return join_remote_dir(base_path, &custom);
    }
    let clean_base = base_path.trim().trim_matches('/');
    let clean_domain = domain.trim().trim_matches('/');
    if clean_base.to_ascii_uppercase().contains("BACKUP WEB") {
        join_remote_dir(clean_base, clean_domain)
    } else {
        join_remote_dir(clean_base, &format!("BACKUP WEB/{}", clean_domain))
    }
}

fn parse_rclone_stats_percent(line: &str) -> Option<u8> {
    for part in line.split(',') {
        let trimmed = part.trim();
        if let Some(num_str) = trimmed.strip_suffix('%') {
            if let Ok(v) = num_str.trim().parse::<f32>() {
                return Some(v.clamp(0.0, 100.0) as u8);
            }
        }
    }
    None
}

fn run_rclone_upload_with_progress(
    rclone_bin: &str,
    conf_path: &Path,
    remote_kind: &str,
    archive_str: &str,
    dst_spec: &str,
    on_stats: &dyn Fn(Option<u8>, &str),
) -> BackendResult<()> {
    let conf_str = conf_path.to_string_lossy().to_string();
    let mut args: Vec<&str> = vec![
        "--config",
        &conf_str,
        "copyto",
        archive_str,
        dst_spec,
        "--retries",
        "10",
        "--low-level-retries",
        "20",
        "--retries-sleep",
        "10s",
        "--timeout",
        "10m",
        "--contimeout",
        "60s",
        "--stats",
        "2s",
        "--stats-one-line",
        "--stats-log-level",
        "NOTICE",
    ];
    if remote_kind == "gdrive" {
        args.extend_from_slice(&[
            "--drive-chunk-size",
            "64M",
            "--drive-pacer-min-sleep",
            "10ms",
        ]);
    }

    let mut child = Command::new(rclone_bin)
        .args(&args)
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()?;

    let mut last_errors: Vec<String> = Vec::new();
    if let Some(stderr) = child.stderr.take() {
        let reader = BufReader::new(stderr);
        for line in reader.lines().map_while(Result::ok) {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            if trimmed.contains('%') && (trimmed.contains("ETA") || trimmed.contains("/s")) {
                let pct = parse_rclone_stats_percent(trimmed);
                // Strip leading timestamp/NOTICE prefix if present
                let clean = trimmed
                    .split("NOTICE:")
                    .last()
                    .unwrap_or(trimmed)
                    .trim();
                on_stats(pct, clean);
            } else {
                if last_errors.len() >= 8 {
                    last_errors.remove(0);
                }
                last_errors.push(trimmed.to_string());
            }
        }
    }

    let status = child.wait()?;
    if status.success() {
        Ok(())
    } else {
        let err_msg = if last_errors.is_empty() {
            format!("rclone upload failed with exit code {:?}", status.code())
        } else {
            last_errors.join(" | ")
        };
        Err(BackendError::CommandFailed(err_msg))
    }
}

fn run_rclone(rclone_bin: &str, conf_path: &Path, args: &[&str]) -> BackendResult<String> {
    let conf_str = conf_path.to_string_lossy().to_string();
    let mut full_args = vec!["--config", &conf_str];
    full_args.extend_from_slice(args);
    let out = Command::new(rclone_bin).args(&full_args).output()?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).to_string())
    } else {
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
        let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
        Err(BackendError::CommandFailed(if stderr.is_empty() {
            stdout
        } else {
            stderr
        }))
    }
}

fn resolve_parallel_gzip() -> &'static str {
    let has_pigz = |bin: &str| {
        Command::new(bin)
            .arg("--version")
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false)
    };
    for bin in ["/usr/bin/pigz", "/usr/local/bin/pigz", "pigz"] {
        if has_pigz(bin) {
            return bin;
        }
    }
    let _ = Command::new("apt-get")
        .env("DEBIAN_FRONTEND", "noninteractive")
        .args(["install", "-y", "--no-install-recommends", "pigz"])
        .status();
    for bin in ["/usr/bin/pigz", "/usr/local/bin/pigz", "pigz"] {
        if has_pigz(bin) {
            return bin;
        }
    }
    "gzip"
}

pub fn test_backup_destination(config: &BackupConfig, target: &str) -> BackendResult<String> {
    let rclone_bin = ensure_rclone()?;
    let conf = build_rclone_conf(&rclone_bin, config)?;
    match target {
        "ftp" => {
            if config.ftp_host.trim().is_empty() {
                return Err(BackendError::CommandFailed("FTP host is required".into()));
            }
            let spec = remote_spec("ftp_remote", &config.ftp_path, None);
            let _ = run_rclone(&rclone_bin, &conf.0, &["mkdir", &spec]);
            run_rclone(&rclone_bin, &conf.0, &["lsd", &spec])?;
            Ok(format!(
                "{} connection to {} succeeded",
                config.ftp_protocol.to_uppercase(),
                config.ftp_host
            ))
        }
        "gdrive" => {
            if config.gdrive_token_json.trim().is_empty() {
                return Err(BackendError::CommandFailed(
                    "Google Drive token JSON is required. Paste rclone token or connect via OAuth.".into(),
                ));
            }
            let spec = remote_spec("gdrive_remote", &config.gdrive_path, None);
            let _ = run_rclone(&rclone_bin, &conf.0, &["mkdir", &spec]);
            run_rclone(&rclone_bin, &conf.0, &["lsd", &spec])?;
            Ok("Google Drive connection succeeded".into())
        }
        other => {
            let clean_id = other.strip_prefix("remote:").unwrap_or(other);
            let remotes = effective_remotes(config);
            let remote = remotes
                .into_iter()
                .find(|r| r.id == clean_id)
                .ok_or_else(|| BackendError::CommandFailed(format!("Unknown backup target '{}'", target)))?;
            if remote.kind == "ftp" && remote.ftp_host.trim().is_empty() {
                return Err(BackendError::CommandFailed("FTP/SFTP host is required".into()));
            }
            if remote.kind == "gdrive" && remote.gdrive_token_json.trim().is_empty() {
                return Err(BackendError::CommandFailed(
                    "Google Drive token JSON is required. Paste rclone token or connect via OAuth.".into(),
                ));
            }
            let sec = rclone_section_name(&remote.id);
            let spec = remote_spec(&sec, &remote.base_path, None);
            let _ = run_rclone(&rclone_bin, &conf.0, &["mkdir", &spec]);
            run_rclone(&rclone_bin, &conf.0, &["lsd", &spec])?;
            Ok(format!("{} ({}) connected — folder '{}' ready", remote.name, remote.kind.to_uppercase(), remote.base_path))
        }
    }
}

pub fn probe_backup_remotes(config: &BackupConfig) -> BackendResult<Vec<BackupRemoteStatus>> {
    let remotes = effective_remotes(config);
    if remotes.is_empty() {
        return Ok(Vec::new());
    }
    let rclone_bin = ensure_rclone()?;
    let conf = build_rclone_conf(&rclone_bin, config)?;
    let mut statuses = Vec::new();

    for r in remotes {
        let sec = rclone_section_name(&r.id);
        let base_spec = remote_spec(&sec, &r.base_path, None);
        if !r.enabled {
            statuses.push(BackupRemoteStatus {
                remote_id: r.id,
                name: r.name,
                kind: r.kind,
                enabled: false,
                connected: false,
                base_path: r.base_path,
                total_bytes: None,
                used_bytes: None,
                free_bytes: None,
                snapshot_count: 0,
                error: Some("Disabled".into()),
            });
            continue;
        }
        let _ = run_rclone(&rclone_bin, &conf.0, &["mkdir", &base_spec]);
        match run_rclone(&rclone_bin, &conf.0, &["lsd", &base_spec]) {
            Ok(_) => {
                let mut total_bytes = None;
                let mut used_bytes = None;
                let mut free_bytes = None;
                let root_spec = format!("{}:", sec);
                if let Ok(about_json) = run_rclone(&rclone_bin, &conf.0, &["about", &root_spec, "--json"]) {
                    if let Ok(v) = serde_json::from_str::<serde_json::Value>(&about_json) {
                        total_bytes = v["total"].as_u64();
                        used_bytes = v["used"].as_u64();
                        free_bytes = v["free"].as_u64();
                    }
                }
                let snapshot_count = run_rclone(
                    &rclone_bin,
                    &conf.0,
                    &["lsjson", &base_spec, "-R", "--files-only", "--include", "*.tar.gz"],
                )
                .ok()
                .and_then(|j| serde_json::from_str::<Vec<serde_json::Value>>(&j).ok())
                .map(|v| v.len())
                .unwrap_or(0);

                statuses.push(BackupRemoteStatus {
                    remote_id: r.id,
                    name: r.name,
                    kind: r.kind,
                    enabled: true,
                    connected: true,
                    base_path: r.base_path,
                    total_bytes,
                    used_bytes,
                    free_bytes,
                    snapshot_count,
                    error: None,
                });
            }
            Err(e) => {
                statuses.push(BackupRemoteStatus {
                    remote_id: r.id,
                    name: r.name,
                    kind: r.kind,
                    enabled: true,
                    connected: false,
                    base_path: r.base_path,
                    total_bytes: None,
                    used_bytes: None,
                    free_bytes: None,
                    snapshot_count: 0,
                    error: Some(e.to_string()),
                });
            }
        }
    }

    Ok(statuses)
}

/// Keep only the latest `keep_count` backup archives for `domain` in `full_dir` (FIFO rolling retention).
/// Deletes the oldest archives one by one when the count exceeds `keep_count`.
fn prune_old_site_backups(
    rclone_bin: &str,
    conf_path: &Path,
    sec: &str,
    full_dir: &str,
    domain: &str,
    keep_count: usize,
) -> usize {
    if keep_count == 0 {
        return 0;
    }
    let dir_spec = remote_spec(sec, full_dir, None);
    let include_pattern = format!("{}-*.tar.gz", domain);
    let Ok(json_out) = run_rclone(
        rclone_bin,
        conf_path,
        &["lsjson", &dir_spec, "--files-only", "--include", &include_pattern],
    ) else {
        return 0;
    };
    let Ok(items) = serde_json::from_str::<Vec<serde_json::Value>>(&json_out) else {
        return 0;
    };
    let prefix = format!("{}-", domain);
    let mut files: Vec<(String, String)> = items
        .into_iter()
        .filter_map(|v| {
            let name = v["Name"].as_str()?.to_string();
            if !name.starts_with(&prefix) || !name.ends_with(".tar.gz") {
                return None;
            }
            let mod_time = v["ModTime"].as_str().unwrap_or("").to_string();
            Some((mod_time, name))
        })
        .collect();

    if files.len() <= keep_count {
        return 0;
    }
    // Sort descending (newest first) by ModTime then Name (YYYY-MM-DD_HHMMSS)
    files.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.cmp(&a.1)));

    let mut deleted = 0usize;
    for (_, old_name) in files.into_iter().skip(keep_count) {
        let target_spec = remote_spec(sec, full_dir, Some(&old_name));
        if run_rclone(rclone_bin, conf_path, &["deletefile", &target_spec]).is_ok() {
            deleted += 1;
        }
    }
    deleted
}

fn sha256_bytes_hex(data: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
        0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
        0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
        0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
        0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
        0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
        0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a,
        0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19,
    ];
    let bit_len = (data.len() as u64) * 8;
    let mut padded = data.to_vec();
    padded.push(0x80);
    while (padded.len() % 64) != 56 {
        padded.push(0);
    }
    padded.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in padded.chunks_exact(64) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([chunk[i * 4], chunk[i * 4 + 1], chunk[i * 4 + 2], chunk[i * 4 + 3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = hh.wrapping_add(s1).wrapping_add(ch).wrapping_add(K[i]).wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }
    let mut out = String::with_capacity(64);
    for word in h {
        out.push_str(&format!("{:08x}", word));
    }
    out
}

fn sha256_file_hex(path: &Path) -> BackendResult<String> {
    let data = fs::read(path)?;
    Ok(sha256_bytes_hex(&data))
}

fn collect_site_databases(site: &Site, db_records: &[Database]) -> Vec<(String, Vec<String>)> {
    let mut list: Vec<(String, Vec<String>)> = db_records
        .iter()
        .filter(|d| d.site_id == site.id)
        .map(|d| {
            let users: Vec<String> = d.users.iter().map(|u| u.username.clone()).collect();
            (d.name.clone(), users)
        })
        .collect();

    if list.is_empty() && site.site_type == SiteType::WordPress {
        let wp_db = format!("wp_{}", site.site_user.replace('-', "_"));
        let wp_user = site.site_user.replace('-', "_");
        list.push((wp_db, vec![wp_user]));
    }
    list
}

fn dump_site_databases(
    site: &Site,
    site_dir: &Path,
    db_records: &[Database],
    include_databases: bool,
    on_db: &dyn Fn(&str),
) -> BackendResult<(Option<String>, Option<String>, bool, Vec<BackupDatabaseDumpEntry>)> {
    let dbs = collect_site_databases(site, db_records);
    let first_db = dbs.first().map(|(n, _)| n.clone());
    let first_user = dbs
        .first()
        .and_then(|(_, u)| u.first().cloned())
        .or_else(|| Some(site.site_user.replace('-', "_")));

    if !include_databases {
        let entries = dbs
            .into_iter()
            .map(|(name, users)| BackupDatabaseDumpEntry {
                dump_path: format!("databases/{}.sql", name),
                name,
                users,
                size_bytes: 0,
                sha256: String::new(),
                status: "excluded".to_string(),
            })
            .collect();
        return Ok((first_db, first_user, false, entries));
    }

    if dbs.is_empty() {
        return Ok((None, first_user, false, Vec::new()));
    }

    let db_dir = site_dir.join("databases");
    fs::create_dir_all(&db_dir)?;
    let mut entries = Vec::with_capacity(dbs.len());
    let mut any_dumped = false;

    for (idx, (db_name, users)) in dbs.into_iter().enumerate() {
        crate::validation::validate_db_name(&db_name)?;
        on_db(&db_name);
        let rel_dump = format!("databases/{}.sql", db_name);
        let dump_path = site_dir.join(&rel_dump);
        let dump_file = fs::File::create(&dump_path)?;
        let out = Command::new("mysqldump")
            .args([
                "-u",
                "root",
                "--single-transaction",
                "--routines",
                "--triggers",
                &db_name,
            ])
            .stdout(Stdio::from(dump_file))
            .stderr(Stdio::piped())
            .output()?;

        let size_bytes = fs::metadata(&dump_path).map(|m| m.len()).unwrap_or(0);
        if !out.status.success() || size_bytes == 0 {
            let _ = fs::remove_file(&dump_path);
            let err_txt = String::from_utf8_lossy(&out.stderr).trim().to_string();
            return Err(BackendError::CommandFailed(format!(
                "mysqldump failed for '{}' (site '{}'): {}",
                db_name,
                site.domain,
                if err_txt.is_empty() { "empty dump output".to_string() } else { err_txt }
            )));
        }

        let sha256 = sha256_file_hex(&dump_path)?;
        if idx == 0 {
            // Keep legacy database.sql path populated for v1 tools/inspectors
            let _ = fs::copy(&dump_path, site_dir.join("database.sql"));
        }
        any_dumped = true;
        entries.push(BackupDatabaseDumpEntry {
            name: db_name,
            users,
            dump_path: rel_dump,
            size_bytes,
            sha256,
            status: "dumped".to_string(),
        });
    }

    Ok((first_db, first_user, any_dumped, entries))
}

fn verify_archive_matches_manifest(archive_path: &Path, manifest: &BackupManifest) -> BackendResult<()> {
    let f = fs::File::open(archive_path)?;
    let gz = flate2::read::GzDecoder::new(BufReader::with_capacity(256 * 1024, f));
    let mut tar = tar::Archive::new(gz);
    let mut archived_entries: HashMap<String, u64> = HashMap::new();
    for entry_res in tar.entries()? {
        let entry = entry_res?;
        let path_str = entry
            .path()?
            .to_string_lossy()
            .trim_start_matches("./")
            .trim_start_matches('/')
            .to_string();
        archived_entries.insert(path_str, entry.size());
    }

    if !archived_entries.contains_key("manifest.json") {
        return Err(BackendError::CommandFailed(
            "Archive integrity check failed: missing manifest.json".into(),
        ));
    }
    for site_entry in &manifest.sites {
        for db in &site_entry.databases {
            if db.status == "dumped" {
                let expected_path = format!("sites/{}/{}", site_entry.site.domain, db.dump_path);
                let got_size = archived_entries.get(&expected_path).copied();
                if got_size != Some(db.size_bytes) || db.size_bytes == 0 {
                    return Err(BackendError::CommandFailed(format!(
                        "Archive integrity check failed for DB '{}' ({}): expected {} bytes, got {:?}",
                        db.name, expected_path, db.size_bytes, got_size
                    )));
                }
            }
        }
        if site_entry.has_files && site_entry.files_status == "included" {
            let prefix = format!("sites/{}/files", site_entry.site.domain);
            let has_any_file = archived_entries
                .keys()
                .any(|k| k == &prefix || k.starts_with(&format!("{}/", prefix)));
            if !has_any_file {
                return Err(BackendError::CommandFailed(format!(
                    "Archive integrity check failed: missing web files under {}",
                    prefix
                )));
            }
        }
    }
    Ok(())
}

fn verify_remote_uploaded_file(
    rclone_bin: &str,
    conf_path: &Path,
    dst_spec: &str,
    expected_size: u64,
) -> BackendResult<()> {
    if expected_size == 0 {
        return Err(BackendError::CommandFailed(
            "Refusing to verify empty backup archive".into(),
        ));
    }
    let json_out = run_rclone(rclone_bin, conf_path, &["lsjson", dst_spec])?;
    let items: Vec<serde_json::Value> = serde_json::from_str(&json_out).map_err(|e| {
        BackendError::CommandFailed(format!("Failed to verify remote upload '{}': {}", dst_spec, e))
    })?;
    let remote_size = items.first().and_then(|v| v["Size"].as_u64());
    if remote_size != Some(expected_size) {
        return Err(BackendError::CommandFailed(format!(
            "Remote verification failed for '{}': expected {} bytes, found {:?}",
            dst_spec, expected_size, remote_size
        )));
    }
    Ok(())
}

pub fn run_site_backup_with_progress(
    config: &BackupConfig,
    site: &Site,
    db_records: &[Database],
    remote_ids: &[String],
    include_databases: bool,
    retention_count: u32,
    custom_folder: Option<&str>,
    on_progress: Option<&(dyn Fn(u8, &str) + Send + Sync)>,
) -> BackendResult<(u64, String, String)> {
    let report = |pct: u8, msg: &str| {
        if let Some(cb) = on_progress {
            cb(pct, msg);
        }
    };

    let all_remotes = effective_remotes(config);
    let target_remotes: Vec<BackupRemote> = if remote_ids.is_empty() {
        all_remotes.into_iter().filter(|r| r.enabled).collect()
    } else {
        all_remotes
            .into_iter()
            .filter(|r| r.enabled && remote_ids.iter().any(|id| id == &r.id))
            .collect()
    };

    if target_remotes.is_empty() {
        return Err(BackendError::CommandFailed(format!(
            "No enabled remote storage assigned for site '{}'",
            site.domain
        )));
    }

    report(8, &format!("[{}] Preparing rclone & staging...", site.domain));
    let rclone_bin = ensure_rclone()?;
    let conf = build_rclone_conf(&rclone_bin, config)?;

    let local_ts = chrono::Local::now().format("%Y-%m-%d_%H%M%S").to_string();
    let uid_suffix = uuid::Uuid::new_v4().simple().to_string();
    let staging = PathBuf::from(format!("/tmp/nuvra-site-staging-{}", uid_suffix));
    let _staging_guard = TempDirGuard(staging.clone());
    let site_dir = staging.join("sites").join(&site.domain);
    fs::create_dir_all(&site_dir)?;

    let raw_tar_path = PathBuf::from(format!("/tmp/nuvra-site-{}.tar", uid_suffix));
    let _raw_tar_guard = TempFileGuard(raw_tar_path.clone());
    let archive_name = format!("{}-{}.tar.gz", site.domain, local_ts);
    let archive_path = PathBuf::from(format!("/tmp/nuvra-site-{}.tar.gz", uid_suffix));
    let _archive_guard = TempFileGuard(archive_path.clone());

    let htdocs = Path::new(&site.root_dir);
    let has_files = htdocs.exists();
    let (db_name, db_user, has_db_dump, db_entries) = dump_site_databases(
        site,
        &site_dir,
        db_records,
        include_databases,
        &|name| {
            report(18, &format!("[{}] Dumping database '{}'...", site.domain, name));
        },
    )?;

    let files_status = if has_files { "included" } else { "missing" }.to_string();
    let files_count = if has_files {
        walkdir::WalkDir::new(htdocs)
            .into_iter()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_type().is_file())
            .count() as u64
    } else {
        0
    };

    let entry = BackupSiteManifestEntry {
        site: site.clone(),
        db_name,
        db_user,
        db_pass: None,
        has_db_dump,
        has_files,
        databases: db_entries,
        files_status,
        files_count,
    };
    let manifest = BackupManifest {
        manifest_version: 2,
        created_at: chrono::Utc::now().to_rfc3339(),
        nuvra_version: env!("CARGO_PKG_VERSION").to_string(),
        sites: vec![entry],
    };
    fs::write(
        staging.join("manifest.json"),
        serde_json::to_string_pretty(&manifest).unwrap_or_default(),
    )?;

    report(32, &format!("[{}] Archiving web files...", site.domain));
    let init_tar = Command::new("tar")
        .args([
            "-cf",
            &raw_tar_path.to_string_lossy(),
            "-C",
            &staging.to_string_lossy(),
            ".",
        ])
        .status()?;
    if !init_tar.success() {
        return Err(BackendError::CommandFailed("Failed to initialize site backup archive".into()));
    }
    drop(_staging_guard);

    if has_files {
        let mut tar_args: Vec<String> = vec!["-rf".into(), raw_tar_path.to_string_lossy().to_string()];
        for excl in &config.excludes {
            let e = excl.trim();
            if !e.is_empty() {
                tar_args.push(format!("--exclude={}", e));
            }
        }
        tar_args.push(format!("--transform=s,^\\.,sites/{}/files,", site.domain));
        tar_args.push("-C".into());
        tar_args.push(htdocs.to_string_lossy().to_string());
        tar_args.push(".".into());
        let files_tar_out = Command::new("tar").args(&tar_args).output()?;
        if !files_tar_out.status.success() {
            return Err(BackendError::CommandFailed(format!(
                "Failed to archive web files for '{}': {}",
                site.domain,
                String::from_utf8_lossy(&files_tar_out.stderr).trim()
            )));
        }
    }

    let comp_bin = resolve_parallel_gzip();
    report(58, &format!("[{}] Compressing ({})...", site.domain, comp_bin));
    let gzip_status = Command::new(comp_bin)
        .args(["-f", &raw_tar_path.to_string_lossy()])
        .status()?;
    if !gzip_status.success() {
        return Err(BackendError::CommandFailed("Failed to compress site backup archive".into()));
    }
    report(66, &format!("[{}] Verifying archive integrity...", site.domain));
    verify_archive_matches_manifest(&archive_path, &manifest)?;
    let size_bytes = fs::metadata(&archive_path).map(|m| m.len()).unwrap_or(0);
    let archive_str = archive_path.to_string_lossy().to_string();

    let keep_count = retention_count as usize;

    let mut uploaded_labels = Vec::new();
    let total_remotes = target_remotes.len().max(1);
    for (idx, remote) in target_remotes.iter().enumerate() {
        let slice_start = 70u8 + ((idx * 28) / total_remotes) as u8;
        let slice_span = (28 / total_remotes).max(1) as u8;
        let full_dir = resolve_site_remote_dir(&remote.base_path, &site.domain, custom_folder);
        report(
            slice_start,
            &format!("[{}] Uploading to {} ({})...", site.domain, remote.name, full_dir),
        );
        let sec = rclone_section_name(&remote.id);
        let base_spec = remote_spec(&sec, &remote.base_path, None);
        let _ = run_rclone(&rclone_bin, &conf.0, &["mkdir", &base_spec]);
        if !remote.base_path.to_ascii_uppercase().contains("BACKUP WEB")
            && custom_folder.map(|s| s.trim().is_empty()).unwrap_or(true)
        {
            let parent_dir = join_remote_dir(&remote.base_path, "BACKUP WEB");
            let parent_spec = remote_spec(&sec, &parent_dir, None);
            let _ = run_rclone(&rclone_bin, &conf.0, &["mkdir", &parent_spec]);
        }
        let dir_spec = remote_spec(&sec, &full_dir, None);
        let _ = run_rclone(&rclone_bin, &conf.0, &["mkdir", &dir_spec]);
        let dst = remote_spec(&sec, &full_dir, Some(&archive_name));
        run_rclone_upload_with_progress(
            &rclone_bin,
            &conf.0,
            &remote.kind,
            &archive_str,
            &dst,
            &|upload_pct, stats_line| {
                let p = if let Some(up) = upload_pct {
                    slice_start + (((up as u16) * (slice_span as u16)) / 100) as u8
                } else {
                    slice_start
                };
                report(
                    p.min(98),
                    &format!("[{}] {} — {}", site.domain, remote.name, stats_line),
                );
            },
        )?;
        verify_remote_uploaded_file(&rclone_bin, &conf.0, &dst, size_bytes)?;
        let pruned = prune_old_site_backups(
            &rclone_bin,
            &conf.0,
            &sec,
            &full_dir,
            &site.domain,
            keep_count,
        );
        if pruned > 0 {
            uploaded_labels.push(format!(
                "{}: {}/{} (pruned {} oldest)",
                remote.name, full_dir, archive_name, pruned
            ));
        } else {
            uploaded_labels.push(format!("{}: {}/{}", remote.name, full_dir, archive_name));
        }
    }

    report(100, &format!("[{}] Backup completed ({})", site.domain, archive_name));
    let summary = format!(
        "Site {} ({}) → {}",
        site.domain,
        archive_name,
        uploaded_labels.join(" | ")
    );
    Ok((size_bytes, archive_name, summary))
}

pub fn run_full_backup(
    config: &BackupConfig,
    sites: &[Site],
    db_records: &[Database],
) -> BackendResult<(u64, String)> {
    run_full_backup_with_progress(config, sites, db_records, None)
}

pub fn run_full_backup_with_progress(
    config: &BackupConfig,
    sites: &[Site],
    db_records: &[Database],
    on_progress: Option<&(dyn Fn(u8, &str) + Send + Sync)>,
) -> BackendResult<(u64, String)> {
    let report = |pct: u8, msg: &str| {
        if let Some(cb) = on_progress {
            cb(pct, msg);
        }
    };
    if !config.ftp_enabled && !config.gdrive_enabled {
        return Err(BackendError::CommandFailed(
            "Enable at least one destination (FTP/SFTP or Google Drive) before running backup".into(),
        ));
    }

    report(10, "Preparing rclone & staging...");
    let rclone_bin = ensure_rclone()?;
    let conf = build_rclone_conf(&rclone_bin, config)?;

    let ts = chrono::Utc::now().format("%Y%m%d-%H%M%S").to_string();
    let staging = PathBuf::from(format!("/tmp/nuvra-backup-staging-{}", ts));
    let _staging_guard = TempDirGuard(staging.clone());
    fs::create_dir_all(staging.join("sites"))?;

    let raw_tar_path = PathBuf::from(format!("/tmp/nuvra-backup-{}.tar", ts));
    let _raw_tar_guard = TempFileGuard(raw_tar_path.clone());
    let archive_name = format!("nuvra-backup-{}.tar.gz", ts);
    let archive_path = PathBuf::from(format!("/tmp/{}", archive_name));
    let _archive_guard = TempFileGuard(archive_path.clone());

    let mut manifest_sites = Vec::new();
    for site in sites {
        let site_dir = staging.join("sites").join(&site.domain);
        fs::create_dir_all(&site_dir)?;

        let htdocs = Path::new(&site.root_dir);
        let has_files = htdocs.exists();

        let (db_name, db_user, has_db_dump, db_entries) = dump_site_databases(
            site,
            &site_dir,
            db_records,
            config.include_databases,
            &|name| {
                report(18, &format!("[{}] Dumping database '{}'...", site.domain, name));
            },
        )?;

        let files_status = if has_files { "included" } else { "missing" }.to_string();
        let files_count = if has_files {
            walkdir::WalkDir::new(htdocs)
                .into_iter()
                .filter_map(|e| e.ok())
                .filter(|e| e.file_type().is_file())
                .count() as u64
        } else {
            0
        };

        manifest_sites.push(BackupSiteManifestEntry {
            site: site.clone(),
            db_name,
            db_user,
            db_pass: None,
            has_db_dump,
            has_files,
            databases: db_entries,
            files_status,
            files_count,
        });
    }

    let manifest = BackupManifest {
        manifest_version: 2,
        created_at: chrono::Utc::now().to_rfc3339(),
        nuvra_version: env!("CARGO_PKG_VERSION").to_string(),
        sites: manifest_sites.clone(),
    };
    fs::write(
        staging.join("manifest.json"),
        serde_json::to_string_pretty(&manifest).unwrap_or_default(),
    )?;

    // Pack manifest & SQL dumps first, then append each site's webroot directly (avoids 2x staging copies on disk)
    report(30, &format!("Archiving {} website(s)...", manifest_sites.len()));
    let init_tar = Command::new("tar")
        .args([
            "-cf",
            &raw_tar_path.to_string_lossy(),
            "-C",
            &staging.to_string_lossy(),
            ".",
        ])
        .status()?;
    if !init_tar.success() {
        return Err(BackendError::CommandFailed(
            "Failed to initialize backup archive".into(),
        ));
    }
    drop(_staging_guard);

    for entry in &manifest_sites {
        if !entry.has_files {
            continue;
        }
        let htdocs = Path::new(&entry.site.root_dir);
        let mut tar_args: Vec<String> = vec![
            "-rf".into(),
            raw_tar_path.to_string_lossy().to_string(),
        ];
        for excl in &config.excludes {
            let e = excl.trim();
            if !e.is_empty() {
                tar_args.push(format!("--exclude={}", e));
            }
        }
        tar_args.push(format!(
            "--transform=s,^\\.,sites/{}/files,",
            entry.site.domain
        ));
        tar_args.push("-C".into());
        tar_args.push(htdocs.to_string_lossy().to_string());
        tar_args.push(".".into());
        let tar_out = Command::new("tar").args(&tar_args).output()?;
        if !tar_out.status.success() {
            return Err(BackendError::CommandFailed(format!(
                "Failed to archive web files for '{}': {}",
                entry.site.domain,
                String::from_utf8_lossy(&tar_out.stderr).trim()
            )));
        }
    }

    let comp_bin = resolve_parallel_gzip();
    report(60, &format!("Compressing archive ({})...", comp_bin));
    let gzip_status = Command::new(comp_bin)
        .args(["-f", &raw_tar_path.to_string_lossy()])
        .status()?;
    if !gzip_status.success() {
        return Err(BackendError::CommandFailed(
            "Failed to compress backup archive".into(),
        ));
    }
    report(68, "Verifying backup archive integrity...");
    verify_archive_matches_manifest(&archive_path, &manifest)?;
    let size_bytes = fs::metadata(&archive_path).map(|m| m.len()).unwrap_or(0);
    let archive_str = archive_path.to_string_lossy().to_string();

    let mut uploaded_targets = Vec::new();
    let age_filter = format!("{}d", config.retention_days.max(1));

    if config.ftp_enabled {
        report(78, "Uploading archive to FTP/SFTP...");
        let dir_spec = remote_spec("ftp_remote", &config.ftp_path, None);
        let _ = run_rclone(&rclone_bin, &conf.0, &["mkdir", &dir_spec]);
        let dst = remote_spec("ftp_remote", &config.ftp_path, Some(&archive_name));
        run_rclone(&rclone_bin, &conf.0, &["copyto", &archive_str, &dst])?;
        verify_remote_uploaded_file(&rclone_bin, &conf.0, &dst, size_bytes)?;
        if config.retention_days > 0 {
            let _ = run_rclone(
                &rclone_bin,
                &conf.0,
                &["delete", &dir_spec, "--min-age", &age_filter, "--include", "nuvra-backup-*.tar.gz"],
            );
        }
        uploaded_targets.push(config.ftp_protocol.to_uppercase());
    }

    if config.gdrive_enabled {
        report(85, "Uploading archive to Google Drive...");
        let dir_spec = remote_spec("gdrive_remote", &config.gdrive_path, None);
        let _ = run_rclone(&rclone_bin, &conf.0, &["mkdir", &dir_spec]);
        let dst = remote_spec("gdrive_remote", &config.gdrive_path, Some(&archive_name));
        run_rclone(&rclone_bin, &conf.0, &["copyto", &archive_str, &dst])?;
        verify_remote_uploaded_file(&rclone_bin, &conf.0, &dst, size_bytes)?;
        if config.retention_days > 0 {
            let _ = run_rclone(
                &rclone_bin,
                &conf.0,
                &["delete", &dir_spec, "--min-age", &age_filter, "--include", "nuvra-backup-*.tar.gz"],
            );
        }
        uploaded_targets.push("Google Drive".into());
    }

    Ok((
        size_bytes,
        format!(
            "Backed up {} site(s) ({}) to {}",
            sites.len(),
            archive_name,
            uploaded_targets.join(" & ")
        ),
    ))
}

pub fn list_backup_snapshots(config: &BackupConfig) -> BackendResult<Vec<BackupSnapshotInfo>> {
    let rclone_bin = ensure_rclone()?;
    let conf = build_rclone_conf(&rclone_bin, config)?;
    let mut results = Vec::new();
    let mut errors = Vec::new();
    let mut enabled_count = 0usize;

    for remote in effective_remotes(config) {
        if !remote.enabled {
            continue;
        }
        enabled_count += 1;
        let sec = rclone_section_name(&remote.id);
        let spec = remote_spec(&sec, &remote.base_path, None);
        match run_rclone(
            &rclone_bin,
            &conf.0,
            &["lsjson", &spec, "-R", "--files-only", "--include", "*.tar.gz"],
        ) {
            Ok(json_out) => match serde_json::from_str::<Vec<serde_json::Value>>(&json_out) {
                Ok(items) => {
                    for item in items {
                        let name = item["Name"].as_str().unwrap_or("").to_string();
                        let rel_path = item["Path"].as_str().unwrap_or(&name).to_string();
                        if name.is_empty() {
                            continue;
                        }
                        // Extract site domain from "BACKUP WEB/<domain>/...", legacy "BACKUP WEB (<domain>)/...", or "<domain>-YYYY-..."
                        let site_domain = if let Some(start) = rel_path.find("BACKUP WEB/") {
                            let rest = &rel_path[start + 11..];
                            rest.split('/').next().unwrap_or("").to_string()
                        } else if let Some(start) = rel_path.find("BACKUP WEB (") {
                            let rest = &rel_path[start + 12..];
                            rest.split(')').next().unwrap_or("").to_string()
                        } else if let Some((prefix, _)) = name.split_once("-20") {
                            if prefix == "nuvra-backup" {
                                "Full Server".to_string()
                            } else {
                                prefix.to_string()
                            }
                        } else {
                            String::new()
                        };
                        results.push(BackupSnapshotInfo {
                            name,
                            source: remote.id.clone(),
                            remote_name: remote.name.clone(),
                            remote_kind: remote.kind.clone(),
                            site_domain,
                            rel_path,
                            size_bytes: item["Size"].as_u64().unwrap_or(0),
                            modified_at: item["ModTime"].as_str().unwrap_or("").to_string(),
                        });
                    }
                }
                Err(e) => {
                    errors.push(format!("{}: invalid snapshot list JSON ({})", remote.name, e));
                }
            },
            Err(e) => {
                errors.push(format!("{}: {}", remote.name, e));
            }
        }
    }

    if enabled_count > 0 && results.is_empty() && !errors.is_empty() {
        return Err(BackendError::CommandFailed(format!(
            "Failed to list backup snapshots: {}",
            errors.join(" | ")
        )));
    }
    if !errors.is_empty() {
        eprintln!("Warning: partial snapshot listing errors: {}", errors.join(" | "));
    }

    results.sort_by(|a, b| b.modified_at.cmp(&a.modified_at));
    Ok(results)
}

pub fn inspect_backup_snapshot(
    config: &BackupConfig,
    source: &str,
    snapshot_name: &str,
) -> BackendResult<BackupManifest> {
    let rclone_bin = ensure_rclone()?;
    let conf = build_rclone_conf(&rclone_bin, config)?;
    let (remote_name, remote_path) = resolve_remote_for_source(config, source)?;

    let tmp_archive = PathBuf::from(format!("/tmp/nuvra-inspect-{}.tar.gz", uuid::Uuid::new_v4()));
    let _arch_guard = TempFileGuard(tmp_archive.clone());
    let src_spec = remote_spec(&remote_name, &remote_path, Some(snapshot_name));
    run_rclone(
        &rclone_bin,
        &conf.0,
        &["copyto", &src_spec, &tmp_archive.to_string_lossy()],
    )?;

    let extract_dir = PathBuf::from(format!("/tmp/nuvra-inspect-dir-{}", uuid::Uuid::new_v4()));
    let _dir_guard = TempDirGuard(extract_dir.clone());
    fs::create_dir_all(&extract_dir)?;

    let st = Command::new("tar")
        .args([
            "-xzf",
            &tmp_archive.to_string_lossy(),
            "-C",
            &extract_dir.to_string_lossy(),
            "./manifest.json",
        ])
        .status()?;
    if !st.success() {
        let _ = Command::new("tar")
            .args([
                "-xzf",
                &tmp_archive.to_string_lossy(),
                "-C",
                &extract_dir.to_string_lossy(),
                "manifest.json",
            ])
            .status()?;
    }

    let manifest_raw = fs::read_to_string(extract_dir.join("manifest.json"))?;
    serde_json::from_str(&manifest_raw)
        .map_err(|e| BackendError::CommandFailed(format!("Invalid manifest.json: {}", e)))
}

pub fn restore_backup_snapshot(
    backend: &dyn SystemBackend,
    config: &BackupConfig,
    source: &str,
    snapshot_name: &str,
    target_domains: Option<&[String]>,
) -> BackendResult<Vec<BackupSiteManifestEntry>> {
    let rclone_bin = ensure_rclone()?;
    let conf = build_rclone_conf(&rclone_bin, config)?;

    let (remote_name, remote_path) = resolve_remote_for_source(config, source)?;

    let tmp_archive = PathBuf::from(format!("/tmp/nuvra-restore-{}.tar.gz", uuid::Uuid::new_v4()));
    let _arch_guard = TempFileGuard(tmp_archive.clone());
    let src_spec = remote_spec(&remote_name, &remote_path, Some(snapshot_name));
    run_rclone(
        &rclone_bin,
        &conf.0,
        &["copyto", &src_spec, &tmp_archive.to_string_lossy()],
    )?;

    let extract_dir = PathBuf::from(format!("/tmp/nuvra-restore-dir-{}", uuid::Uuid::new_v4()));
    let _dir_guard = TempDirGuard(extract_dir.clone());
    fs::create_dir_all(&extract_dir)?;

    let st = Command::new("tar")
        .args([
            "-xzf",
            &tmp_archive.to_string_lossy(),
            "-C",
            &extract_dir.to_string_lossy(),
        ])
        .status()?;
    if !st.success() {
        return Err(BackendError::CommandFailed(
            "Failed to extract backup snapshot archive".into(),
        ));
    }

    let manifest_raw = fs::read_to_string(extract_dir.join("manifest.json"))?;
    let manifest: BackupManifest = serde_json::from_str(&manifest_raw)
        .map_err(|e| BackendError::CommandFailed(format!("Invalid manifest.json: {}", e)))?;

    let mut selected_entries: Vec<BackupSiteManifestEntry> = manifest
        .sites
        .into_iter()
        .filter(|entry| match target_domains {
            Some(filters) if !filters.is_empty() => filters
                .iter()
                .any(|d| d.eq_ignore_ascii_case(&entry.site.domain)),
            _ => true,
        })
        .collect();

    if selected_entries.is_empty() {
        return Err(BackendError::CommandFailed(
            "No matching websites found in backup manifest".into(),
        ));
    }

    // Pre-flight validation before modifying any site or database
    let mut validated_dumps: Vec<Vec<(String, Vec<String>, PathBuf)>> = Vec::with_capacity(selected_entries.len());
    for entry in &mut selected_entries {
        crate::validation::validate_domain(&entry.site.domain)?;
        crate::validation::validate_username(&entry.site.site_user)?;
        entry.site.root_dir = backend
            .site_root(&entry.site.site_user, &entry.site.domain)
            .to_string_lossy()
            .to_string();

        let site_dir = crate::validation::safe_join_path(&extract_dir.join("sites"), &entry.site.domain)?;
        if entry.has_files && entry.files_status == "included" {
            let files_dir = site_dir.join("files");
            let files_tar = site_dir.join("files.tar.gz");
            if !files_dir.exists() && !files_tar.exists() {
                return Err(BackendError::CommandFailed(format!(
                    "Snapshot missing promised web files for '{}'",
                    entry.site.domain
                )));
            }
        }

        let mut site_dumps = Vec::new();
        if !entry.databases.is_empty() {
            for db in &entry.databases {
                if db.status != "dumped" {
                    continue;
                }
                crate::validation::validate_db_name(&db.name)?;
                for u in &db.users {
                    if !u.is_empty() {
                        crate::validation::validate_db_name(u)?;
                    }
                }
                let sql_path = crate::validation::safe_join_path(&site_dir, &db.dump_path)?;
                let meta = fs::metadata(&sql_path).map_err(|_| {
                    BackendError::CommandFailed(format!(
                        "Snapshot missing promised SQL dump '{}' for '{}'",
                        db.dump_path, db.name
                    ))
                })?;
                if meta.len() == 0 {
                    return Err(BackendError::CommandFailed(format!(
                        "Snapshot SQL dump '{}' is empty",
                        db.name
                    )));
                }
                if !db.sha256.is_empty() {
                    let got = sha256_file_hex(&sql_path)?;
                    if got != db.sha256 {
                        return Err(BackendError::CommandFailed(format!(
                            "SQL checksum mismatch for '{}': expected {}, got {}",
                            db.name, db.sha256, got
                        )));
                    }
                }
                site_dumps.push((db.name.clone(), db.users.clone(), sql_path));
            }
        } else if entry.has_db_dump {
            let sql_path = site_dir.join("database.sql");
            let db_name = entry.db_name.clone().ok_or_else(|| {
                BackendError::CommandFailed(format!(
                    "Snapshot promises DB dump for '{}' without db_name",
                    entry.site.domain
                ))
            })?;
            crate::validation::validate_db_name(&db_name)?;
            if let Some(ref u) = entry.db_user {
                if !u.is_empty() {
                    crate::validation::validate_db_name(u)?;
                }
            }
            if !sql_path.is_file() || fs::metadata(&sql_path).map(|m| m.len() == 0).unwrap_or(true) {
                return Err(BackendError::CommandFailed(format!(
                    "Snapshot missing promised database.sql for '{}'",
                    db_name
                )));
            }
            let users = entry.db_user.clone().into_iter().filter(|u| !u.is_empty()).collect();
            site_dumps.push((db_name, users, sql_path));
        }
        validated_dumps.push(site_dumps);
    }

    let mut restored = Vec::new();
    for (mut entry, site_dumps) in selected_entries.into_iter().zip(validated_dumps.into_iter()) {
        backend.init_site_filesystem(&entry.site)?;

        let site_dir = crate::validation::safe_join_path(&extract_dir.join("sites"), &entry.site.domain)?;
        let files_dir = site_dir.join("files");
        let files_tar = site_dir.join("files.tar.gz");
        let root_path = PathBuf::from(&entry.site.root_dir);
        let mut prev_backup_path: Option<PathBuf> = None;

        if files_dir.exists() || files_tar.exists() {
            let stage_root = PathBuf::from(format!("{}.staging-{}", entry.site.root_dir, uuid::Uuid::new_v4().simple()));
            fs::create_dir_all(&stage_root)?;
            let unpack_res: BackendResult<()> = if files_dir.exists() {
                let st = Command::new("cp")
                    .args([
                        "-a",
                        &format!("{}/.", files_dir.to_string_lossy()),
                        &stage_root.to_string_lossy(),
                    ])
                    .status()?;
                if !st.success() {
                    Err(BackendError::CommandFailed(format!(
                        "Failed to copy restored web files for '{}'",
                        entry.site.domain
                    )))
                } else {
                    Ok(())
                }
            } else {
                let st = Command::new("tar")
                    .args([
                        "-xzf",
                        &files_tar.to_string_lossy(),
                        "-C",
                        &stage_root.to_string_lossy(),
                    ])
                    .status()?;
                if !st.success() {
                    Err(BackendError::CommandFailed(format!(
                        "Failed to extract files.tar.gz for '{}'",
                        entry.site.domain
                    )))
                } else {
                    Ok(())
                }
            };
            if let Err(e) = unpack_res {
                let _ = fs::remove_dir_all(&stage_root);
                return Err(e);
            }

            if root_path.exists() {
                let old_bak = PathBuf::from(format!("{}.pre-restore-{}", entry.site.root_dir, uuid::Uuid::new_v4().simple()));
                fs::rename(&root_path, &old_bak)?;
                prev_backup_path = Some(old_bak);
            }
            if let Err(e) = fs::rename(&stage_root, &root_path) {
                if let Some(ref old_bak) = prev_backup_path {
                    let _ = fs::rename(old_bak, &root_path);
                }
                let _ = fs::remove_dir_all(&stage_root);
                return Err(BackendError::Io(e));
            }
            let chown_st = Command::new("chown")
                .args([
                    "-R",
                    &format!("{}:{}", entry.site.site_user, entry.site.site_user),
                    &entry.site.root_dir,
                ])
                .status()?;
            if !chown_st.success() {
                rollback_restored_root(&root_path, prev_backup_path.as_deref());
                return Err(BackendError::CommandFailed(format!(
                    "Failed to set ownership on '{}'",
                    entry.site.root_dir
                )));
            }
        }

        let db_pass = entry
            .db_pass
            .clone()
            .unwrap_or_else(|| format!("Nvr!{}", uuid::Uuid::new_v4().simple()));
        if !site_dumps.is_empty() {
            entry.db_pass = Some(db_pass.clone());
        }

        for (idx, (db_name, users, sql_file)) in site_dumps.iter().enumerate() {
            let primary_user = users
                .first()
                .map(|s| s.as_str())
                .or(entry.db_user.as_deref());
            if let Err(e) = backend.create_db_and_user(db_name, primary_user, Some(&db_pass)) {
                rollback_restored_root(&root_path, prev_backup_path.as_deref());
                return Err(e);
            }
            for extra_u in users.iter().skip(1) {
                if !extra_u.is_empty() {
                    if let Err(e) = backend.create_db_user(db_name, extra_u, &db_pass, false) {
                        rollback_restored_root(&root_path, prev_backup_path.as_deref());
                        return Err(e);
                    }
                }
            }
            let in_file = fs::File::open(sql_file)?;
            let out = Command::new("mysql")
                .args(["-u", "root", db_name])
                .stdin(Stdio::from(in_file))
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .output()?;
            if !out.status.success() {
                rollback_restored_root(&root_path, prev_backup_path.as_deref());
                return Err(BackendError::CommandFailed(format!(
                    "Database import failed for {}: {}",
                    db_name,
                    String::from_utf8_lossy(&out.stderr)
                )));
            }
            let check = Command::new("mysql")
                .args(["-u", "root", "-Nse", "SELECT 1;", db_name])
                .output()?;
            if !check.status.success() {
                rollback_restored_root(&root_path, prev_backup_path.as_deref());
                return Err(BackendError::CommandFailed(format!(
                    "Post-restore DB verification failed for '{}'",
                    db_name
                )));
            }
            if idx == 0 {
                if let Some(u) = primary_user {
                    if !u.is_empty() {
                        sync_wp_config_db(&root_path, db_name, u, &db_pass, &entry.site.site_user);
                    }
                }
            }
        }

        if let Some(ref old_bak) = prev_backup_path {
            let _ = fs::remove_dir_all(old_bak);
        }

        restored.push(entry);
    }

    Ok(restored)
}

fn rollback_restored_root(root_path: &Path, prev_backup_path: Option<&Path>) {
    if let Some(old_bak) = prev_backup_path {
        if root_path.exists() {
            let _ = fs::remove_dir_all(root_path);
        }
        let _ = fs::rename(old_bak, root_path);
    }
}

fn sync_wp_config_db(root_path: &Path, db_name: &str, db_user: &str, db_pass: &str, site_user: &str) {
    let wp_cfg = root_path.join("wp-config.php");
    if !wp_cfg.is_file() {
        return;
    }
    let Ok(content) = fs::read_to_string(&wp_cfg) else {
        return;
    };
    let mut out_lines = Vec::new();
    let esc = |s: &str| s.replace('\\', "\\\\").replace('\'', "\\'");
    for line in content.lines() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("define(") && trimmed.contains("'DB_NAME'") {
            out_lines.push(format!("define( 'DB_NAME', '{}' );", esc(db_name)));
        } else if trimmed.starts_with("define(") && trimmed.contains("'DB_USER'") {
            out_lines.push(format!("define( 'DB_USER', '{}' );", esc(db_user)));
        } else if trimmed.starts_with("define(") && trimmed.contains("'DB_PASSWORD'") {
            out_lines.push(format!("define( 'DB_PASSWORD', '{}' );", esc(db_pass)));
        } else {
            out_lines.push(line.to_string());
        }
    }
    let updated = format!("{}\n", out_lines.join("\n"));
    if fs::write(&wp_cfg, updated).is_ok() {
        let owner = format!("{}:{}", site_user, site_user);
        let cfg_str = wp_cfg.to_string_lossy().to_string();
        let _ = Command::new("chown")
            .args([owner.as_str(), cfg_str.as_str()])
            .status();
    }
}

fn percent_encode_component(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char);
            }
            _ => {
                out.push_str(&format!("%{:02X}", b));
            }
        }
    }
    out
}

pub fn gdrive_oauth_authorize_url(client_id: &str, redirect_uri: &str, state: &str) -> String {
    format!(
        "https://accounts.google.com/o/oauth2/v2/auth?client_id={}&redirect_uri={}&response_type=code&scope={}&access_type=offline&prompt=consent&state={}",
        percent_encode_component(client_id.trim()),
        percent_encode_component(redirect_uri.trim()),
        percent_encode_component("https://www.googleapis.com/auth/drive"),
        percent_encode_component(state)
    )
}

pub fn gdrive_oauth_exchange_code(
    client_id: &str,
    client_secret: &str,
    redirect_uri: &str,
    code: &str,
) -> BackendResult<String> {
    let agent = ureq::AgentBuilder::new()
        .timeout(std::time::Duration::from_secs(20))
        .build();
    let resp = agent
        .post("https://oauth2.googleapis.com/token")
        .send_form(&[
            ("code", code.trim()),
            ("client_id", client_id.trim()),
            ("client_secret", client_secret.trim()),
            ("redirect_uri", redirect_uri.trim()),
            ("grant_type", "authorization_code"),
        ])
        .map_err(|e| BackendError::CommandFailed(format!("Google OAuth token exchange failed: {}", e)))?;

    let raw_body = resp
        .into_string()
        .map_err(|e| BackendError::CommandFailed(format!("Failed reading OAuth response: {}", e)))?;
    let val: serde_json::Value = serde_json::from_str(&raw_body)
        .map_err(|e| BackendError::CommandFailed(format!("Invalid OAuth JSON response: {}", e)))?;

    let access_token = val["access_token"]
        .as_str()
        .ok_or_else(|| BackendError::CommandFailed("Missing access_token in Google response".into()))?;
    let refresh_token = val["refresh_token"].as_str().unwrap_or("");
    let token_type = val["token_type"].as_str().unwrap_or("Bearer");
    let expires_in = val["expires_in"].as_i64().unwrap_or(3600);
    let expiry = (chrono::Utc::now() + chrono::Duration::seconds(expires_in)).to_rfc3339();

    let rclone_token = serde_json::json!({
        "access_token": access_token,
        "token_type": token_type,
        "refresh_token": refresh_token,
        "expiry": expiry,
    });
    Ok(rclone_token.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{DbPrivilege, DbUser, SiteSecurity, VarnishConfig, VhostTemplate};

    fn sample_site(id: &str, domain: &str, site_type: SiteType) -> Site {
        Site {
            id: id.to_string(),
            domain: domain.to_string(),
            aliases: Vec::new(),
            site_type,
            vhost_template: VhostTemplate::WordPress,
            site_user: "sample".to_string(),
            root_dir: "/home/sample/htdocs".to_string(),
            app_port: None,
            proxy_url: None,
            runtime_version: None,
            enabled: true,
            pagespeed_enabled: false,
            http3_enabled: false,
            php_settings: None,
            security: SiteSecurity::default(),
            varnish: VarnishConfig::default(),
            vhost_content: String::new(),
            wp_title: None,
            wp_admin_user: None,
            created_at: "2026-12-16T00:00:00Z".to_string(),
            updated_at: "2026-12-16T00:00:00Z".to_string(),
        }
    }

    #[test]
    fn sha256_matches_nist_vectors() {
        assert_eq!(
            sha256_bytes_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_bytes_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn collect_site_databases_handles_multi_db_and_empty_site() {
        let wp_site = sample_site("s1", "wp.example.com", SiteType::WordPress);
        let php_site = sample_site("s2", "php.example.com", SiteType::Php);
        let dbs = vec![
            Database {
                id: "d1".into(),
                site_id: "s1".into(),
                db_server_id: "local".into(),
                name: "wp_main".into(),
                charset: "utf8mb4".into(),
                created_at: String::new(),
                users: vec![DbUser {
                    id: "u1".into(),
                    database_id: "d1".into(),
                    username: "wp_user".into(),
                    privilege: DbPrivilege::ReadWrite,
                    created_at: String::new(),
                }],
            },
            Database {
                id: "d2".into(),
                site_id: "s1".into(),
                db_server_id: "local".into(),
                name: "wp_analytics".into(),
                charset: "utf8mb4".into(),
                created_at: String::new(),
                users: Vec::new(),
            },
        ];

        let multi = collect_site_databases(&wp_site, &dbs);
        assert_eq!(multi.len(), 2);
        assert_eq!(multi[0].0, "wp_main");
        assert_eq!(multi[1].0, "wp_analytics");

        let none = collect_site_databases(&php_site, &dbs);
        assert!(none.is_empty());
    }

    #[test]
    fn sync_wp_config_updates_db_credentials_only() {
        let tmp = std::env::temp_dir().join(format!("nuvra-wp-cfg-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&tmp).unwrap();
        let cfg_path = tmp.join("wp-config.php");
        fs::write(
            &cfg_path,
            "<?php\ndefine( 'DB_NAME', 'old_db' );\ndefine( 'DB_USER', 'old_user' );\ndefine( 'DB_PASSWORD', 'old_pass' );\ndefine( 'DB_HOST', 'localhost' );\n",
        )
        .unwrap();

        sync_wp_config_db(&tmp, "new_db", "new_user", "Nvr!Pass'1", "sample");
        let updated = fs::read_to_string(&cfg_path).unwrap();
        assert!(updated.contains("define( 'DB_NAME', 'new_db' );"));
        assert!(updated.contains("define( 'DB_USER', 'new_user' );"));
        assert!(updated.contains("define( 'DB_PASSWORD', 'Nvr!Pass\\'1' );"));
        assert!(updated.contains("define( 'DB_HOST', 'localhost' );"));

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn verify_archive_detects_missing_promised_sql_dump() {
        let tmp = std::env::temp_dir().join(format!("nuvra-arch-test-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&tmp).unwrap();
        let archive_path = tmp.join("test.tar.gz");

        let site = sample_site("s1", "example.com", SiteType::WordPress);
        let manifest = BackupManifest {
            manifest_version: 2,
            created_at: "2026-12-16T00:00:00Z".into(),
            nuvra_version: "1.0.31".into(),
            sites: vec![BackupSiteManifestEntry {
                site,
                db_name: Some("wp_example".into()),
                db_user: Some("example".into()),
                db_pass: None,
                has_db_dump: true,
                has_files: false,
                databases: vec![BackupDatabaseDumpEntry {
                    name: "wp_example".into(),
                    users: vec!["example".into()],
                    dump_path: "databases/wp_example.sql".into(),
                    size_bytes: 25,
                    sha256: "abc".into(),
                    status: "dumped".into(),
                }],
                files_status: "missing".into(),
                files_count: 0,
            }],
        };

        // Write archive with only manifest.json (missing databases/wp_example.sql)
        {
            let f = fs::File::create(&archive_path).unwrap();
            let gz = flate2::write::GzEncoder::new(f, flate2::Compression::default());
            let mut tar = tar::Builder::new(gz);
            let bytes = serde_json::to_vec(&manifest).unwrap();
            let mut header = tar::Header::new_gnu();
            header.set_size(bytes.len() as u64);
            header.set_mode(0o644);
            header.set_cksum();
            tar.append_data(&mut header, "manifest.json", bytes.as_slice()).unwrap();
            tar.into_inner().unwrap().finish().unwrap();
        }

        assert!(verify_archive_matches_manifest(&archive_path, &manifest).is_err());

        // Now write archive containing both manifest.json and databases/wp_example.sql
        {
            let f = fs::File::create(&archive_path).unwrap();
            let gz = flate2::write::GzEncoder::new(f, flate2::Compression::default());
            let mut tar = tar::Builder::new(gz);
            let bytes = serde_json::to_vec(&manifest).unwrap();
            let mut header = tar::Header::new_gnu();
            header.set_size(bytes.len() as u64);
            header.set_mode(0o644);
            header.set_cksum();
            tar.append_data(&mut header, "manifest.json", bytes.as_slice()).unwrap();

            let sql = b"CREATE TABLE t (id INT);\n";
            let mut sql_hdr = tar::Header::new_gnu();
            sql_hdr.set_size(sql.len() as u64);
            sql_hdr.set_mode(0o644);
            sql_hdr.set_cksum();
            tar.append_data(&mut sql_hdr, "sites/example.com/databases/wp_example.sql", &sql[..]).unwrap();
            tar.into_inner().unwrap().finish().unwrap();
        }

        assert!(verify_archive_matches_manifest(&archive_path, &manifest).is_ok());
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn v1_manifest_deserializes_cleanly_with_defaults() {
        let v1_json = r#"{
            "created_at": "2026-12-01T00:00:00Z",
            "nuvra_version": "1.0.20",
            "sites": [{
                "site": {
                    "id": "s1",
                    "domain": "legacy.example.com",
                    "aliases": [],
                    "site_type": "wordpress",
                    "vhost_template": "wordpress",
                    "site_user": "legacy",
                    "root_dir": "/home/legacy/htdocs",
                    "app_port": null,
                    "proxy_url": null,
                    "runtime_version": null,
                    "pagespeed_enabled": false,
                    "http3_enabled": false,
                    "php_settings": null,
                    "security": {
                        "basic_auth_enabled": false,
                        "basic_auth_user": null,
                        "basic_auth_password_hash": null,
                        "ip_blocklist": [],
                        "bot_blocklist": []
                    },
                    "varnish": {
                        "enabled": false,
                        "cache_lifetime": 3600,
                        "excluded_params": [],
                        "excludes": []
                    },
                    "vhost_content": "",
                    "wp_title": null,
                    "wp_admin_user": null,
                    "created_at": "2026-12-01T00:00:00Z",
                    "updated_at": "2026-12-01T00:00:00Z"
                },
                "db_name": "wp_legacy",
                "db_user": "legacy",
                "db_pass": null,
                "has_db_dump": true,
                "has_files": true
            }]
        }"#;
        let parsed: BackupManifest = serde_json::from_str(v1_json).unwrap();
        assert_eq!(parsed.manifest_version, 1);
        assert_eq!(parsed.sites.len(), 1);
        assert!(parsed.sites[0].databases.is_empty());
        assert_eq!(parsed.sites[0].db_name.as_deref(), Some("wp_legacy"));
    }
}
