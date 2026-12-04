use crate::backend::{BackendError, BackendResult, SystemBackend};
use crate::models::{
    BackupConfig, BackupManifest, BackupSiteManifestEntry, BackupSnapshotInfo, Database, Site,
    SiteType,
};
use std::fs;
use std::io::Write;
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

    fs::write(&conf_path, content)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&conf_path, fs::Permissions::from_mode(0o600));
    }
    Ok(TempFileGuard(conf_path))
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
        _ => Err(BackendError::CommandFailed(format!(
            "Unknown backup target '{}'",
            target
        ))),
    }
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

        let db_rec = db_records.iter().find(|d| d.site_id == site.id);
        let fallback_wp_db = if site.site_type == SiteType::WordPress {
            Some(format!("wp_{}", site.site_user.replace('-', "_")))
        } else {
            None
        };
        let db_name = db_rec.map(|d| d.name.clone()).or(fallback_wp_db);
        let db_user = db_rec
            .and_then(|d| d.users.first().map(|u| u.username.clone()))
            .or_else(|| Some(site.site_user.replace('-', "_")));
        let db_pass = None;

        let mut has_db_dump = false;
        if config.include_databases {
            if let Some(ref name) = db_name {
                let dump_path = site_dir.join("database.sql");
                if let Ok(dump_file) = fs::File::create(&dump_path) {
                    let dump_status = Command::new("mysqldump")
                        .args(["-u", "root", "--single-transaction", "--routines", "--triggers", name])
                        .stdout(Stdio::from(dump_file))
                        .stderr(Stdio::null())
                        .status()?;
                    if dump_status.success() && fs::metadata(&dump_path).map(|m| m.len() > 0).unwrap_or(false) {
                        has_db_dump = true;
                    } else {
                        let _ = fs::remove_file(&dump_path);
                    }
                }
            }
        }

        manifest_sites.push(BackupSiteManifestEntry {
            site: site.clone(),
            db_name,
            db_user,
            db_pass,
            has_db_dump,
            has_files,
        });
    }

    let manifest = BackupManifest {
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
        let _ = Command::new("tar").args(&tar_args).status()?;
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

    for (enabled, remote_name, path, label) in [
        (config.ftp_enabled, "ftp_remote", config.ftp_path.as_str(), "ftp"),
        (
            config.gdrive_enabled,
            "gdrive_remote",
            config.gdrive_path.as_str(),
            "gdrive",
        ),
    ] {
        if !enabled {
            continue;
        }
        let spec = remote_spec(remote_name, path, None);
        if let Ok(json_out) = run_rclone(
            &rclone_bin,
            &conf.0,
            &["lsjson", &spec, "--files-only", "--include", "nuvra-backup-*.tar.gz"],
        ) {
            if let Ok(items) = serde_json::from_str::<Vec<serde_json::Value>>(&json_out) {
                for item in items {
                    let name = item["Name"].as_str().unwrap_or("").to_string();
                    if name.is_empty() {
                        continue;
                    }
                    results.push(BackupSnapshotInfo {
                        name,
                        source: label.to_string(),
                        size_bytes: item["Size"].as_u64().unwrap_or(0),
                        modified_at: item["ModTime"].as_str().unwrap_or("").to_string(),
                    });
                }
            }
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
    let (remote_name, remote_path) = match source {
        "ftp" => ("ftp_remote", config.ftp_path.as_str()),
        "gdrive" => ("gdrive_remote", config.gdrive_path.as_str()),
        _ => {
            return Err(BackendError::CommandFailed(format!(
                "Unknown restore source '{}'",
                source
            )))
        }
    };

    let tmp_archive = PathBuf::from(format!("/tmp/nuvra-inspect-{}.tar.gz", uuid::Uuid::new_v4()));
    let _arch_guard = TempFileGuard(tmp_archive.clone());
    let src_spec = remote_spec(remote_name, remote_path, Some(snapshot_name));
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

    let (remote_name, remote_path) = match source {
        "ftp" => ("ftp_remote", config.ftp_path.as_str()),
        "gdrive" => ("gdrive_remote", config.gdrive_path.as_str()),
        _ => {
            return Err(BackendError::CommandFailed(format!(
                "Unknown restore source '{}'",
                source
            )))
        }
    };

    let tmp_archive = PathBuf::from(format!("/tmp/nuvra-restore-{}.tar.gz", uuid::Uuid::new_v4()));
    let _arch_guard = TempFileGuard(tmp_archive.clone());
    let src_spec = remote_spec(remote_name, remote_path, Some(snapshot_name));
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

    let mut restored = Vec::new();
    for mut entry in manifest.sites {
        if let Some(filters) = target_domains {
            if !filters.is_empty()
                && !filters
                    .iter()
                    .any(|d| d.eq_ignore_ascii_case(&entry.site.domain))
            {
                continue;
            }
        }

        // Re-validate manifest fields before trusting archive metadata
        crate::validation::validate_domain(&entry.site.domain)?;
        crate::validation::validate_username(&entry.site.site_user)?;
        entry.site.root_dir = backend
            .site_root(&entry.site.site_user, &entry.site.domain)
            .to_string_lossy()
            .to_string();

        backend.init_site_filesystem(&entry.site)?;

        let site_dir = crate::validation::safe_join_path(&extract_dir.join("sites"), &entry.site.domain)?;
        let files_dir = site_dir.join("files");
        let files_tar = site_dir.join("files.tar.gz");
        if files_dir.exists() {
            fs::create_dir_all(&entry.site.root_dir)?;
            let _ = Command::new("cp")
                .args([
                    "-a",
                    &format!("{}/.", files_dir.to_string_lossy()),
                    &entry.site.root_dir,
                ])
                .status()?;
            let _ = Command::new("chown")
                .args([
                    "-R",
                    &format!("{}:{}", entry.site.site_user, entry.site.site_user),
                    &format!("/home/{}/htdocs", entry.site.site_user),
                ])
                .status();
        } else if files_tar.exists() {
            fs::create_dir_all(&entry.site.root_dir)?;
            let _ = Command::new("tar")
                .args([
                    "-xzf",
                    &files_tar.to_string_lossy(),
                    "-C",
                    &entry.site.root_dir,
                ])
                .status()?;
            let _ = Command::new("chown")
                .args([
                    "-R",
                    &format!("{}:{}", entry.site.site_user, entry.site.site_user),
                    &format!("/home/{}/htdocs", entry.site.site_user),
                ])
                .status();
        }

        let sql_file = site_dir.join("database.sql");
        if entry.has_db_dump && sql_file.exists() {
            if let Some(ref db_name) = entry.db_name {
                crate::validation::validate_db_name(db_name)?;
                if let Some(ref u) = entry.db_user {
                    if !u.is_empty() {
                        crate::validation::validate_db_name(u)?;
                    }
                }
                let fallback_pw = format!("Nvr!{}", uuid::Uuid::new_v4().simple());
                let db_pass = entry.db_pass.as_deref().unwrap_or(&fallback_pw);
                backend.create_db_and_user(db_name, entry.db_user.as_deref(), Some(db_pass))?;
                let in_file = fs::File::open(&sql_file)?;
                let out = Command::new("mysql")
                    .args(["-u", "root", db_name])
                    .stdin(Stdio::from(in_file))
                    .stdout(Stdio::piped())
                    .stderr(Stdio::piped())
                    .output()?;
                if !out.status.success() {
                    return Err(BackendError::CommandFailed(format!(
                        "Database import failed for {}: {}",
                        db_name,
                        String::from_utf8_lossy(&out.stderr)
                    )));
                }
            }
        }

        restored.push(entry);
    }

    Ok(restored)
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
