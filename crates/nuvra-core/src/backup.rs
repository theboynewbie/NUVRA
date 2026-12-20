use crate::backend::{BackendError, BackendResult, SystemBackend};
use crate::models::{
    BackupConfig, BackupDump, BackupManifest, BackupRemote, BackupRemoteStatus, BackupSiteManifestEntry,
    BackupSnapshotInfo, Database, Site, SiteType,
};
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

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

    let mut seen_sections = std::collections::HashSet::new();
    for remote in &effective_remotes(config) {
        let sec = rclone_section_name(&remote.id);
        if seen_sections.insert(sec.clone()) {
            append_remote_ini(&mut content, rclone_bin, &sec, remote)?;
        }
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

fn format_bytes_human(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    let b = bytes as f64;
    if b >= GB {
        format!("{:.2} GB", b / GB)
    } else if b >= MB {
        format!("{:.1} MB", b / MB)
    } else if b >= KB {
        format!("{:.0} KB", b / KB)
    } else {
        format!("{} B", bytes)
    }
}

fn run_rclone_download_with_progress(
    rclone_bin: &str,
    conf_path: &Path,
    src_spec: &str,
    dst_path: &str,
    on_stats: &dyn Fn(Option<u8>, &str),
) -> BackendResult<()> {
    let conf_str = conf_path.to_string_lossy().to_string();
    let args: Vec<&str> = vec![
        "--config",
        &conf_str,
        "copyto",
        src_spec,
        dst_path,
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
        "--multi-thread-streams",
        "4",
        "--stats",
        "1s",
        "--stats-one-line",
        "--stats-log-level",
        "NOTICE",
    ];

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
            format!("rclone download failed with exit code {:?}", status.code())
        } else {
            last_errors.join(" | ")
        };
        Err(BackendError::CommandFailed(err_msg))
    }
}

fn extract_tar_gz_with_progress(
    archive_path: &Path,
    extract_dir: &Path,
    on_progress: &dyn Fn(u8, &str),
) -> BackendResult<()> {
    let total_bytes = fs::metadata(archive_path)?.len().max(1);
    let mut file = fs::File::open(archive_path)?;
    let mut child = Command::new("tar")
        .args([
            "-xzf",
            "-",
            "-C",
            &extract_dir.to_string_lossy(),
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()?;

    let stderr_handle = child.stderr.take().map(|stderr| {
        std::thread::spawn(move || {
            let mut buf = String::new();
            let mut reader = BufReader::new(stderr);
            let _ = reader.read_to_string(&mut buf);
            buf
        })
    });

    on_progress(
        50,
        &format!("Extracting archive — 0 B / {} (0%)", format_bytes_human(total_bytes)),
    );

    let mut bytes_read: u64 = 0;
    let mut last_report = Instant::now();
    let mut buf = vec![0u8; 512 * 1024];
    let mut write_err: Option<std::io::Error> = None;

    if let Some(mut stdin) = child.stdin.take() {
        loop {
            match file.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    if let Err(e) = stdin.write_all(&buf[..n]) {
                        if e.kind() != std::io::ErrorKind::BrokenPipe {
                            write_err = Some(e);
                        }
                        break;
                    }
                    bytes_read = bytes_read.saturating_add(n as u64);
                    if last_report.elapsed() >= Duration::from_millis(350) {
                        let raw_pct = ((bytes_read.saturating_mul(100)) / total_bytes).min(100) as u8;
                        let mapped = 50 + (((raw_pct as u16) * 18) / 100) as u8;
                        on_progress(
                            mapped.min(68),
                            &format!(
                                "Extracting archive — {} / {} ({}%)",
                                format_bytes_human(bytes_read),
                                format_bytes_human(total_bytes),
                                raw_pct
                            ),
                        );
                        last_report = Instant::now();
                    }
                }
                Err(e) => {
                    write_err = Some(e);
                    break;
                }
            }
        }
        drop(stdin);
    }

    let status = child.wait()?;
    let stderr_text = stderr_handle
        .and_then(|h| h.join().ok())
        .unwrap_or_default();

    if let Some(e) = write_err {
        return Err(BackendError::Io(e));
    }
    if !status.success() {
        let detail = stderr_text.trim();
        let msg = if detail.is_empty() {
            "Failed to extract backup snapshot archive".to_string()
        } else {
            let short: String = detail.chars().take(300).collect();
            format!("Failed to extract backup snapshot archive: {}", short)
        };
        return Err(BackendError::CommandFailed(msg));
    }

    on_progress(
        68,
        &format!(
            "Extracting archive — {} / {} (100%)",
            format_bytes_human(total_bytes),
            format_bytes_human(total_bytes)
        ),
    );
    Ok(())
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

fn digest(path: &Path) -> BackendResult<String> {
    use sha2::{Digest, Sha256};
    let mut hash = Sha256::new();
    if std::io::copy(&mut fs::File::open(path)?, &mut hash)? == 0 {
        return Err(BackendError::Archive(format!("Empty dump: {}", path.display())));
    }
    Ok(format!("{:x}", hash.finalize()))
}

fn dump_path(dir: &Path, index: usize) -> PathBuf {
    if index == 0 { dir.join("database.sql") } else { dir.join(format!("database-{index}.sql")) }
}

fn prepare_site(backend: &dyn SystemBackend, site: &Site, dir: &Path, records: &[Database], include_db: bool)
    -> BackendResult<BackupSiteManifestEntry>
{
    let mut entry = prepare_with_dump(site, dir, records, include_db, |name, path| backend.dump_database(name, path))?;
    for dump in &mut entry.dumps {
        if backend.remote_db_address(&dump.name)?.is_some() {
            let record = records.iter().find(|r| r.site_id == site.id && r.name == dump.name)
                .ok_or_else(|| BackendError::Archive("Unregistered external DB".into()))?;
            dump.remote_server = Some(record.db_server_id.clone());
        }
    }
    Ok(entry)
}

fn prepare_with_dump(
    site: &Site, dir: &Path, records: &[Database], include_db: bool,
    mut dump: impl FnMut(&str, &Path) -> BackendResult<()>,
) -> BackendResult<BackupSiteManifestEntry> {
    if !Path::new(&site.root_dir).is_dir() {
        return Err(BackendError::Archive(format!("Missing website directory for {}", site.domain)));
    }
    let mut names: Vec<_> = records.iter().filter(|db| db.site_id == site.id)
        .map(|db| db.name.clone()).collect();
    if names.is_empty() && site.site_type == SiteType::WordPress {
        names.push(format!("wp_{}", site.site_user.replace('-', "_")));
    }
    let mut dumps = Vec::new();
    if include_db {
        for (index, name) in names.into_iter().enumerate() {
            crate::validation::validate_db_name(&name)?;
            let path = dump_path(dir, index);
            dump(&name, &path)?;
            let accounts = records.iter().find(|r| r.site_id == site.id && r.name == name)
                .map(|r| r.users.iter().map(|u| crate::models::BackupAccount {
                    username: u.username.clone(), privilege: u.privilege.clone(),
                }).collect()).unwrap_or_default();
            dumps.push(BackupDump { name, sha256: digest(&path)?, accounts, remote_server: None });
        }
    }
    Ok(BackupSiteManifestEntry {
        site: site.clone(),
        db_name: dumps.first().map(|d| d.name.clone()),
        db_user: None, db_pass: None,
        has_db_dump: !dumps.is_empty(), has_files: true, dumps,
    })
}

fn verify_upload(bin: &str, conf: &Path, dst: &str, size: u64) -> BackendResult<()> {
    let output = run_rclone(bin, conf, &["lsjson", dst, "--stat"])?;
    let info: serde_json::Value = serde_json::from_str(&output)
        .map_err(|e| BackendError::Archive(e.to_string()))?;
    if size == 0 || info["Size"].as_u64() != Some(size) {
        return Err(BackendError::Archive("Remote archive size mismatch, retention skipped".into()));
    }
    Ok(())
}

fn append_site_files_to_tar(
    raw_tar_path: &Path,
    domain: &str,
    htdocs: &Path,
    excludes: &[String],
) -> BackendResult<()> {
    let mut tar_args: Vec<String> = vec![
        "-rf".into(),
        raw_tar_path.to_string_lossy().to_string(),
        "--warning=no-file-changed".into(),
        "--warning=no-file-removed".into(),
    ];
    for excl in excludes {
        let e = excl.trim();
        if !e.is_empty() {
            tar_args.push(format!("--exclude={}", e));
        }
    }
    tar_args.push(format!("--transform=s,^\\.,sites/{}/files,", domain));
    tar_args.push("-C".into());
    tar_args.push(htdocs.to_string_lossy().to_string());
    tar_args.push(".".into());
    let out = Command::new("tar").args(&tar_args).output()?;
    let code = out.status.code();
    // GNU tar exit code 1 means non-fatal "file changed/removed as we read it" on live websites;
    // exit code 2 (or any other failure) is a fatal archive/IO/permission/disk-full error.
    if out.status.success() || code == Some(1) {
        if code == Some(1) {
            let msg = String::from_utf8_lossy(&out.stderr);
            if !msg.trim().is_empty() {
                eprintln!("[nuvra-backup] tar live-file warning for {}: {}", domain, msg.trim());
            }
        }
        return Ok(());
    }
    let stderr = String::from_utf8_lossy(&out.stderr);
    let detail = stderr.trim();
    if detail.is_empty() {
        Err(BackendError::Archive(format!(
            "Failed to append website files (tar exit {:?})",
            code
        )))
    } else {
        let short: String = detail.chars().take(300).collect();
        Err(BackendError::Archive(format!(
            "Failed to append website files (tar exit {:?}): {}",
            code, short
        )))
    }
}

pub fn run_site_backup_with_progress(
    backend: &dyn SystemBackend,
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
    report(18, "Preparing database dumps...");
    let entry = prepare_site(backend, site, &site_dir, db_records, include_databases)?;
    let has_files = entry.has_files;
    let manifest = BackupManifest {
        created_at: chrono::Utc::now().to_rfc3339(),
        nuvra_version: env!("CARGO_PKG_VERSION").to_string(),
        sites: vec![entry],
    };
    fs::write(
        staging.join("manifest.json"),
        serde_json::to_string_pretty(&manifest).map_err(|e| BackendError::Archive(e.to_string()))?,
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
        .output()?;
    if !init_tar.status.success() {
        let detail = String::from_utf8_lossy(&init_tar.stderr);
        return Err(BackendError::CommandFailed(format!(
            "Failed to initialize site backup archive: {}",
            detail.trim()
        )));
    }
    drop(_staging_guard);

    if has_files {
        append_site_files_to_tar(&raw_tar_path, &site.domain, htdocs, &config.excludes)?;
    }

    let comp_bin = resolve_parallel_gzip();
    report(58, &format!("[{}] Compressing ({})...", site.domain, comp_bin));
    let gzip_out = Command::new(comp_bin)
        .args(["-f", &raw_tar_path.to_string_lossy()])
        .output()?;
    if !gzip_out.status.success() {
        let detail = String::from_utf8_lossy(&gzip_out.stderr);
        return Err(BackendError::CommandFailed(format!(
            "Failed to compress site backup archive: {}",
            detail.trim()
        )));
    }
    let size_bytes = fs::metadata(&archive_path)?.len();
    if !Command::new("tar").arg("-tzf").arg(&archive_path).stdout(Stdio::null()).status()?.success() {
        return Err(BackendError::Archive("Archive integrity check failed".into()));
    }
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
        verify_upload(&rclone_bin, &conf.0, &dst, size_bytes)?;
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
    backend: &dyn SystemBackend,
    config: &BackupConfig,
    sites: &[Site],
    db_records: &[Database],
) -> BackendResult<(u64, String)> {
    run_full_backup_with_progress(backend, config, sites, db_records, None)
}

pub fn run_full_backup_with_progress(
    backend: &dyn SystemBackend,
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

        manifest_sites.push(prepare_site(backend, site, &site_dir, db_records, config.include_databases)?);
    }

    let manifest = BackupManifest {
        created_at: chrono::Utc::now().to_rfc3339(),
        nuvra_version: env!("CARGO_PKG_VERSION").to_string(),
        sites: manifest_sites.clone(),
    };
    fs::write(
        staging.join("manifest.json"),
        serde_json::to_string_pretty(&manifest).map_err(|e| BackendError::Archive(e.to_string()))?,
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
        .output()?;
    if !init_tar.status.success() {
        let detail = String::from_utf8_lossy(&init_tar.stderr);
        return Err(BackendError::CommandFailed(format!(
            "Failed to initialize backup archive: {}",
            detail.trim()
        )));
    }
    drop(_staging_guard);

    for entry in &manifest_sites {
        if !entry.has_files {
            continue;
        }
        let htdocs = Path::new(&entry.site.root_dir);
        append_site_files_to_tar(&raw_tar_path, &entry.site.domain, htdocs, &config.excludes)?;
    }

    let comp_bin = resolve_parallel_gzip();
    report(60, &format!("Compressing archive ({})...", comp_bin));
    let gzip_out = Command::new(comp_bin)
        .args(["-f", &raw_tar_path.to_string_lossy()])
        .output()?;
    if !gzip_out.status.success() {
        let detail = String::from_utf8_lossy(&gzip_out.stderr);
        return Err(BackendError::CommandFailed(format!(
            "Failed to compress backup archive: {}",
            detail.trim()
        )));
    }
    let size_bytes = fs::metadata(&archive_path)?.len();
    if !Command::new("tar").arg("-tzf").arg(&archive_path).stdout(Stdio::null()).status()?.success() {
        return Err(BackendError::Archive("Archive integrity check failed".into()));
    }
    let archive_str = archive_path.to_string_lossy().to_string();

    let mut uploaded_targets = Vec::new();
    let age_filter = format!("{}d", config.retention_days.max(1));

    if config.ftp_enabled {
        report(78, "Uploading archive to FTP/SFTP...");
        let dir_spec = remote_spec("ftp_remote", &config.ftp_path, None);
        let _ = run_rclone(&rclone_bin, &conf.0, &["mkdir", &dir_spec]);
        let dst = remote_spec("ftp_remote", &config.ftp_path, Some(&archive_name));
        run_rclone(&rclone_bin, &conf.0, &["copyto", &archive_str, &dst])?;
        verify_upload(&rclone_bin, &conf.0, &dst, size_bytes)?;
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
        verify_upload(&rclone_bin, &conf.0, &dst, size_bytes)?;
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

    for remote in effective_remotes(config) {
        if !remote.enabled {
            continue;
        }
        let sec = rclone_section_name(&remote.id);
        let spec = remote_spec(&sec, &remote.base_path, None);
        let json_out = run_rclone(
            &rclone_bin,
            &conf.0,
            &["lsjson", &spec, "-R", "--files-only", "--include", "*.tar.gz"],
        )?;
        let items: Vec<serde_json::Value> = serde_json::from_str(&json_out)
            .map_err(|e| BackendError::Archive(format!("Invalid listing from {}: {e}", remote.name)))?;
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

fn check_dumps(dir: &Path, dumps: &[BackupDump]) -> BackendResult<()> {
    for (i, db) in dumps.iter().enumerate() {
        crate::validation::validate_db_name(&db.name)?;
        let actual = digest(&dump_path(dir, i))?;
        if actual != db.sha256 {
            return Err(BackendError::Archive(format!("Invalid dump for {}", db.name)));
        }
    }
    Ok(())
}

pub fn restore_backup_snapshot(
    backend: &dyn SystemBackend,
    config: &BackupConfig,
    source: &str,
    snapshot_name: &str,
    target_domains: Option<&[String]>,
    existing: &[Site],
    databases: &[Database],
) -> BackendResult<Vec<BackupSiteManifestEntry>> {
    restore_backup_snapshot_with_progress(
        backend,
        config,
        source,
        snapshot_name,
        target_domains,
        existing,
        databases,
        None,
    )
}

pub fn restore_backup_snapshot_with_progress(
    backend: &dyn SystemBackend,
    config: &BackupConfig,
    source: &str,
    snapshot_name: &str,
    target_domains: Option<&[String]>,
    existing: &[Site],
    databases: &[Database],
    on_progress: Option<&(dyn Fn(u8, &str) + Send + Sync)>,
) -> BackendResult<Vec<BackupSiteManifestEntry>> {
    let report = |pct: u8, msg: &str| {
        if let Some(cb) = on_progress {
            cb(pct, msg);
        }
    };

    report(3, &format!("Preparing download for {}...", snapshot_name));
    let rclone_bin = ensure_rclone()?;
    let conf = build_rclone_conf(&rclone_bin, config)?;

    let (remote_name, remote_path) = resolve_remote_for_source(config, source)?;

    let tmp_archive = PathBuf::from(format!("/tmp/nuvra-restore-{}.tar.gz", uuid::Uuid::new_v4()));
    let _arch_guard = TempFileGuard(tmp_archive.clone());
    let src_spec = remote_spec(&remote_name, &remote_path, Some(snapshot_name));
    report(5, &format!("Downloading {}...", snapshot_name));
    run_rclone_download_with_progress(
        &rclone_bin,
        &conf.0,
        &src_spec,
        &tmp_archive.to_string_lossy(),
        &|dl_pct, stats_line| {
            let mapped = if let Some(dp) = dl_pct {
                5 + (((dp as u16) * 45) / 100) as u8
            } else {
                5
            };
            report(
                mapped.min(50),
                &format!("Downloading {} — {}", snapshot_name, stats_line),
            );
        },
    )?;

    let extract_dir = PathBuf::from(format!("/tmp/nuvra-restore-dir-{}", uuid::Uuid::new_v4()));
    let _dir_guard = TempDirGuard(extract_dir.clone());
    fs::create_dir_all(&extract_dir)?;

    extract_tar_gz_with_progress(&tmp_archive, &extract_dir, &|p, m| report(p, m))?;

    report(69, "Reading manifest.json & validating snapshot...");
    let manifest_raw = fs::read_to_string(extract_dir.join("manifest.json"))?;
    let manifest: BackupManifest = serde_json::from_str(&manifest_raw)
        .map_err(|e| BackendError::CommandFailed(format!("Invalid manifest.json: {}", e)))?;

    let mut selected = manifest.sites;
    if let Some(filters) = target_domains.filter(|list| !list.is_empty()) {
        if filters.iter().any(|domain| !selected.iter().any(|e| e.site.domain.eq_ignore_ascii_case(domain))) {
            return Err(BackendError::Archive("Requested site missing from snapshot".into()));
        }
        selected.retain(|e| filters.iter().any(|d| e.site.domain.eq_ignore_ascii_case(d)));
    }
    if selected.is_empty() {
        return Err(BackendError::Archive("No sites to restore".into()));
    }
    // Validate the entire selection before touching any live site.
    let mut seen_users = std::collections::HashSet::new();
    let mut seen_dbs = std::collections::HashSet::new();
    for entry in &mut selected {
        if let Some(current) = existing.iter().find(|s| s.domain.eq_ignore_ascii_case(&entry.site.domain)) {
            // A data restore must not replace the live vhost or runtime settings.
            entry.site = current.clone();
        } else if existing.iter().any(|s| s.site_user == entry.site.site_user || s.id == entry.site.id) {
            return Err(BackendError::Archive(format!("Site identity conflict for {}", entry.site.domain)));
        }
        if !seen_users.insert(entry.site.site_user.clone()) {
            return Err(BackendError::Archive("Multiple sites share a destination".into()));
        }
        crate::validation::validate_domain(&entry.site.domain)?;
        crate::validation::validate_username(&entry.site.site_user)?;
        let dir = crate::validation::safe_join_path(&extract_dir.join("sites"), &entry.site.domain)?;
        if entry.has_files && !dir.join("files").is_dir() && !dir.join("files.tar.gz").is_file() {
            return Err(BackendError::Archive(format!("Missing files for {}", entry.site.domain)));
        }
        if !entry.has_db_dump && !entry.dumps.is_empty() {
            return Err(BackendError::Archive("Inconsistent database manifest".into()));
        }
        if !entry.has_files && !entry.has_db_dump {
            return Err(BackendError::Archive(format!("Empty snapshot for {}", entry.site.domain)));
        }
        if entry.has_db_dump && entry.dumps.is_empty() {
            let name = entry.db_name.clone().ok_or_else(|| BackendError::Archive("Missing legacy DB name".into()))?;
            entry.dumps.push(BackupDump { name, sha256: digest(&dump_path(&dir, 0))?, accounts: vec![], remote_server: None });
        }
        for dump in &entry.dumps {
            for account in &dump.accounts {
                crate::validation::validate_db_name(&account.username)?;
            }
            let current = databases.iter().find(|d| d.name == dump.name);
            if let Some(id) = &dump.remote_server {
                if current.is_some_and(|d| d.db_server_id != *id)
                    || backend.on_database_server(id)?.remote_db_address(&dump.name)?.is_none() {
                    return Err(BackendError::Archive(format!("External destination mismatch for {}", dump.name)));
                }
            } else if backend.remote_db_address(&dump.name)?.is_some() {
                return Err(BackendError::Archive(format!("Expected local DB for {}", dump.name)));
            }
            if !seen_dbs.insert(dump.name.clone()) || databases.iter().any(|db|
                db.name == dump.name && db.site_id != entry.site.id) {
                return Err(BackendError::Archive(format!("Database conflict for {}", dump.name)));
            }
        }
        report(72, &format!("[{}] Verifying database checksums...", entry.site.domain));
        check_dumps(&dir, &entry.dumps)?;
    }
    let mut undo: Vec<Box<dyn FnOnce() -> BackendResult<()> + '_>> = Vec::new();
    let mut old_roots = Vec::new();
    let mut users = Vec::new();
    let total_sites = selected.len().max(1);
    let result = (|| -> BackendResult<()> {
        for (site_idx, entry) in selected.iter_mut().enumerate() {
            let site_start = 74 + ((site_idx * 20) / total_sites) as u8;
            let site_span = (20 / total_sites).max(1) as u8;
            let known = existing.iter().any(|s| s.id == entry.site.id);
            let root = backend.site_root(&entry.site.site_user, &entry.site.domain);
            entry.site.root_dir = root.to_string_lossy().into_owned();
            if !known {
                // Certificates are machine-specific. Start a new installation with the plain template.
                entry.site.vhost_content = crate::templates::render_vhost(&entry.site, None);
                backend.init_restore_site(&entry.site)?;
                let created = entry.site.clone();
                undo.push(Box::new(move || backend.delete_site_filesystem(&created)));
            }
            let dir = extract_dir.join("sites").join(&entry.site.domain);
            let staging = root.with_file_name(format!(".restore-{}", uuid::Uuid::new_v4()));
            let _cleanup = TempDirGuard(staging.clone());
            if entry.has_files {
                report(site_start.min(94), &format!("[{}] Staging & merging website files...", entry.site.domain));
                stage_files(&dir, &root, &staging, known)?;
            }
            let total_dbs = entry.dumps.len().max(1);
            for (index, db) in entry.dumps.iter().enumerate() {
                let db_pct = site_start + (((index + 1) as u16 * (site_span as u16 * 6 / 10)) / total_dbs as u16) as u8;
                let scoped = db.remote_server.as_ref().map(|s| backend.on_database_server(s)).transpose()?;
                let sql = scoped.as_deref().unwrap_or(backend);
                let name = db.name.clone();
                if databases.iter().any(|d| d.name == name) {
                    report(
                        site_start.saturating_add(1).min(94),
                        &format!("[{}] Backing up current DB '{}' before import...", entry.site.domain, name),
                    );
                    let path = extract_dir.join(format!("before-{}.sql", uuid::Uuid::new_v4()));
                    sql.dump_database(&name, &path)?;
                    digest(&path)?;
                    undo.push(Box::new(move || backend.load_dump(&name, &path)));
                } else {
                    sql.create_restore_database(&name)?;
                    let target = scoped.clone();
                    undo.push(Box::new(move || target.as_deref().unwrap_or(backend).drop_db(&name).map(|_| ())));
                }
                let dump_file = dump_path(&dir, index);
                let dump_size = fs::metadata(&dump_file).map(|m| m.len()).unwrap_or(0);
                report(
                    db_pct.min(94),
                    &format!(
                        "[{}] Importing database '{}' ({}/{}, {})...",
                        entry.site.domain,
                        db.name,
                        index + 1,
                        entry.dumps.len(),
                        format_bytes_human(dump_size)
                    ),
                );
                sql.load_dump(&db.name, &dump_file)?;
                if !databases.iter().any(|d| d.name == db.name) {
                    for account in &db.accounts {
                        let user = crate::backend::RestoredUser {
                            database: db.name.clone(), account: account.clone(),
                            password: uuid::Uuid::new_v4().simple().to_string(),
                        };
                        sql.create_restore_user(&user)?;
                        let target = scoped.clone();
                        let name = db.name.clone();
                        let username = account.username.clone();
                        undo.push(Box::new(move || target.as_deref().unwrap_or(backend)
                            .drop_database_user(&name, &username).map(|_| ())));
                        users.push(user);
                    }
                }
            }
            if entry.has_files {
                let fin_pct = (site_start + (site_span * 8 / 10)).min(95);
                report(
                    fin_pct,
                    &format!("[{}] Applying permissions & finalizing website files...", entry.site.domain),
                );
                configure_restored_app(backend, entry, &users, &staging, &root)?;
                if !Command::new("chown").arg("-R")
                    .arg(format!("{}:{}", entry.site.site_user, entry.site.site_user))
                    .arg(&staging).status()?.success() {
                    return Err(BackendError::Archive(format!("Ownership failed for {}", entry.site.domain)));
                }
                let previous = root.with_file_name(format!(".previous-{}", uuid::Uuid::new_v4()));
                if root.try_exists()? {
                    fs::rename(&root, &previous)?;
                    old_roots.push(previous.clone());
                }
                let site = entry.site.clone();
                let dest = root.clone();
                undo.push(Box::new(move || {
                    let failed = dest.with_file_name(format!(".failed-{}", uuid::Uuid::new_v4()));
                    if dest.try_exists()? { fs::rename(&dest, &failed)?; }
                    if previous.try_exists()? { fs::rename(&previous, &dest)?; }
                    if failed.try_exists()? { fs::remove_dir_all(failed)?; }
                    if known { backend.configure_app(&site)?; }
                    Ok(())
                }));
                fs::rename(&staging, &root)?;
                if matches!(entry.site.site_type, SiteType::NodeJs | SiteType::Python) {
                    backend.configure_app(&entry.site)?;
                }
            }
        }
        report(96, "Saving restored site & database metadata...");
        backend.commit_restore(&selected, &users)
    })();
    if let Err(error) = result {
        let failures: Vec<_> = undo.into_iter().rev().filter_map(|action| action().err())
            .map(|e| e.to_string()).collect();
        if !failures.is_empty() {
            std::mem::forget(_dir_guard);
            return Err(BackendError::Archive(format!("{error}. Recovery failed: {}. Check {}",
                failures.join(", "), extract_dir.display())));
        }
        return Err(error);
    }
    for old in old_roots {
        if let Err(e) = fs::remove_dir_all(&old) {
            eprintln!("Restore committed. Cleanup needed at {}: {e}", old.display());
        }
    }
    Ok(selected)
}

fn stage_files(dir: &Path, root: &Path, staging: &Path, merge: bool) -> BackendResult<()> {
    fs::create_dir(staging)?;
    if merge && root.is_dir() && !Command::new("cp").arg("-a").arg(root.join(".")).arg(staging).status()?.success() {
        return Err(BackendError::Archive("Cannot stage current website".into()));
    }
    let files = dir.join("files");
    let copy = if files.is_dir() {
        Command::new("cp").arg("-a").arg(files.join(".")).arg(staging).status()?
    } else {
        Command::new("tar").arg("-xzf").arg(dir.join("files.tar.gz")).arg("-C").arg(staging).status()?
    };
    if !copy.success() { return Err(BackendError::Archive("Cannot stage snapshot".into())); }
    Ok(())
}

fn configure_restored_app(backend: &dyn SystemBackend, entry: &BackupSiteManifestEntry,
    users: &[crate::backend::RestoredUser], staging: &Path, root: &Path) -> BackendResult<()> {
    if entry.site.site_type != SiteType::WordPress { return Ok(()); }
    let path = staging.join("wp-config.php");
    if !path.is_file() || path.is_symlink() { return Ok(()); }
    let mut config = fs::read_to_string(&path)?;
    if !config.contains("WordPress configuration generated by NUVRA Control Panel.") { return Ok(()); }
    for dump in &entry.dumps {
        if !config.contains(&format!("define( 'DB_NAME', '{}' );", dump.name)) { continue; }
        let account = users.iter().find(|u| u.database == dump.name &&
            config.contains(&format!("define( 'DB_USER', '{}' );", u.account.username)));
        if let Some(account) = account {
            let destination = dump.remote_server.as_ref().map(|s| backend.on_database_server(s)).transpose()?;
            let host = destination.as_deref().unwrap_or(backend).remote_db_address(&dump.name)?
                .unwrap_or_else(|| "127.0.0.1".to_string());
            config = crate::wordpress::update_db_config(&config, &account.password, &host)?;
            fs::write(&path, config)?;
        } else {
            let live = root.join("wp-config.php");
            if live.is_file() && !live.is_symlink() { fs::copy(live, &path)?; }
        }
        break;
    }
    Ok(())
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
mod backup_tests {
    use super::*;

    #[test]
    fn backup_includes_all_site_databases_and_propagates_dump_failure() {
        let dir = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        fs::create_dir(&dir).unwrap();
        let _guard = TempDirGuard(dir.clone());
        let mut site = crate::templates::tests::sample_site(SiteType::Php, crate::models::VhostTemplate::GenericPhp);
        site.root_dir = dir.to_string_lossy().into_owned();
        let make_db = |name: &str, id: &str| Database {
            id: name.into(), site_id: id.into(), db_server_id: "local".into(),
            name: name.into(), charset: "utf8mb4".into(), created_at: String::new(), users: vec![],
        };
        let records = [make_db("blog", &site.id), make_db("other", "2"), make_db("store", &site.id)];
        let entry = prepare_with_dump(&site, &dir, &records, true, |name, path| Ok(fs::write(path, name)?)).unwrap();
        assert_eq!(entry.dumps.iter().map(|d| d.name.as_str()).collect::<Vec<_>>(), ["blog", "store"]);
        check_dumps(&dir, &entry.dumps).unwrap();
        let failed = prepare_with_dump(&site, &dir, &records, true, |name, path| {
            if name == "store" { return Err(BackendError::Archive("simulated failure".into())); }
            Ok(fs::write(path, name)?)
        });
        assert!(failed.is_err());
        let files = prepare_with_dump(&site, &dir, &records, false, |_, _| panic!()).unwrap();
        assert!(files.dumps.is_empty() && !files.has_db_dump);
        let mut legacy = serde_json::to_value(entry).unwrap();
        legacy.as_object_mut().unwrap().remove("dumps");
        let parsed: BackupSiteManifestEntry = serde_json::from_value(legacy).unwrap();
        assert_eq!(parsed.db_name.as_deref(), Some("blog"));
    }

    #[test]
    fn restore_requires_every_dump_to_match() {
        let dir = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        fs::create_dir(&dir).unwrap();
        let _guard = TempDirGuard(dir.clone());
        let mut dumps = Vec::new();
        for (index, name) in ["blog", "shop"].iter().enumerate() {
            let path = dump_path(&dir, index);
            fs::write(&path, name).unwrap();
            dumps.push(BackupDump { name: name.to_string(), sha256: digest(&path).unwrap(), accounts: vec![], remote_server: None });
        }
        check_dumps(&dir, &dumps).unwrap();
        let second = dump_path(&dir, 1);
        fs::write(&second, "changed").unwrap();
        assert!(check_dumps(&dir, &dumps).is_err());
        fs::write(&second, "").unwrap();
        assert!(check_dumps(&dir, &dumps).is_err());
        fs::remove_file(second).unwrap();
        assert!(check_dumps(&dir, &dumps).is_err());
    }

    #[test]
    fn legacy_snapshots_keep_the_original_dump_name() {
        let dir = Path::new("example");
        assert_eq!(dump_path(dir, 0), dir.join("database.sql"));
        assert_ne!(dump_path(dir, 0), dump_path(dir, 1));
    }
}
