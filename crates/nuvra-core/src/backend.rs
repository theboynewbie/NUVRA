use crate::models::{
    BackupConfig, CronJob, FileEntry, FirewallRule, ServerSettings, ServiceStatus, Site, SslCertificate,
};
use crate::templates::{render_php_fpm_pool, render_varnish_vcl};
use crate::validation::safe_join_path;
use crate::wordpress;
use chrono::Utc;
use flate2::read::GzDecoder;
use flate2::write::GzEncoder;
use flate2::Compression;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use thiserror::Error;
use uuid::Uuid;
use walkdir::WalkDir;

#[derive(Debug, Error)]
pub enum BackendError {
    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),
    #[error("Validation error: {0}")]
    Validation(#[from] crate::validation::ValidationError),
    #[error("System command failed: {0}")]
    CommandFailed(String),
    #[error("Archive error: {0}")]
    Archive(String),
}

pub type BackendResult<T> = Result<T, BackendError>;

/// A destination is resolved by the panel per operation, never serialized in a snapshot.
pub struct SqlEndpoint {
    pub host: String,
    pub port: u16,
    pub username: String,
    pub password: String,
}

pub struct RestoredUser {
    pub database: String,
    pub account: crate::models::BackupAccount,
    pub password: String,
}

pub trait SqlDirectory: Send + Sync {
    fn commit_restore(&self, entries: &[crate::models::BackupSiteManifestEntry],
        users: &[RestoredUser]) -> BackendResult<()>;
    fn resolve(&self, name: &str, server: Option<&str>) -> BackendResult<Option<SqlEndpoint>>;
}

pub trait SystemBackend: Send + Sync {
    fn remote_db_address(&self, _name: &str) -> BackendResult<Option<String>> { Ok(None) }
    fn init_restore_site(&self, site: &Site) -> BackendResult<()> {
        self.init_site_filesystem(site)
    }
    fn create_restore_database(&self, _name: &str) -> BackendResult<()> {
        Err(BackendError::CommandFailed("Database restore requires Linux".into()))
    }
    fn create_restore_user(&self, _user: &RestoredUser) -> BackendResult<()> {
        Err(BackendError::CommandFailed("User restore requires Linux".into()))
    }
    fn commit_restore(&self, _entries: &[crate::models::BackupSiteManifestEntry],
        _users: &[RestoredUser]) -> BackendResult<()> {
        Err(BackendError::CommandFailed("Missing restore repository".into()))
    }
    fn on_database_server(&self, _id: &str) -> BackendResult<std::sync::Arc<dyn SystemBackend>> {
        Err(BackendError::CommandFailed("Remote databases require Linux production mode".into()))
    }
    fn dump_database(&self, name: &str, path: &Path) -> BackendResult<()> {
        self.export_db(name, path).map(|_| ())
    }
    fn load_dump(&self, name: &str, path: &Path) -> BackendResult<()> {
        self.import_db(name, path).map(|_| ())
    }
    fn drop_database_user(&self, _name: &str, username: &str) -> BackendResult<String> {
        self.drop_db_user(username)
    }
    fn mode_name(&self) -> &'static str;
    fn resolve_php_version(&self, preferred: &str) -> String {
        preferred.to_string()
    }
    fn site_root(&self, site_user: &str, domain: &str) -> PathBuf;
    fn init_site_filesystem(&self, site: &Site) -> BackendResult<()>;
    fn delete_site_filesystem(&self, site: &Site) -> BackendResult<()>;
    fn configure_app(&self, _site: &Site) -> BackendResult<()> { Ok(()) }
    fn set_site_app_running(&self, _site: &Site, _enabled: bool) -> BackendResult<()> {
        Ok(())
    }
    fn write_vhost_and_reload(&self, domain: &str, content: &str) -> BackendResult<String>;
    fn write_php_pool(&self, site: &Site) -> BackendResult<()>;
    fn write_varnish_config(&self, site: &Site) -> BackendResult<()>;
    fn purge_varnish(&self, domain: &str, target: &str) -> BackendResult<String>;
    fn issue_letsencrypt_ssl(&self, site: &Site) -> BackendResult<SslCertificate>;
    fn refresh_certificate_dates(&self, _site: &Site, _cert: &mut SslCertificate) -> BackendResult<()> {
        Ok(())
    }
    fn activate_certificate(&self, site: &Site, cert: &mut SslCertificate) -> BackendResult<String> {
        let (chain, key) = self.write_ssl_files(&site.domain, &cert.cert_pem, &cert.key_pem, cert.chain_pem.as_deref())?;
        let vhost = crate::templates::render_vhost(site, Some((&chain, &key)));
        self.write_vhost_and_reload(&site.domain, &vhost)?;
        Ok(vhost)
    }
    fn sync_firewall(&self, rules: &[FirewallRule]) -> BackendResult<String>;
    fn get_services_status(&self) -> Vec<ServiceStatus>;
    fn restart_service(&self, service_name: &str) -> BackendResult<String>;
    fn reboot_server(&self) -> BackendResult<String>;
    fn run_backup(&self, config: &BackupConfig) -> BackendResult<(u64, String)>;
    fn test_backup_destination(&self, _config: &BackupConfig, target: &str) -> BackendResult<String> {
        Ok(format!("Sandbox: {} connection OK", target))
    }
    fn run_full_backup(
        &self,
        config: &BackupConfig,
        _sites: &[Site],
        _db_records: &[crate::models::Database],
    ) -> BackendResult<(u64, String)> {
        self.run_backup(config)
    }
    fn run_full_backup_with_progress(
        &self,
        config: &BackupConfig,
        sites: &[Site],
        db_records: &[crate::models::Database],
        _on_progress: Option<&(dyn Fn(u8, &str) + Send + Sync)>,
    ) -> BackendResult<(u64, String)> {
        self.run_full_backup(config, sites, db_records)
    }
    fn run_site_backup_with_progress(
        &self,
        _config: &BackupConfig,
        site: &Site,
        _db_records: &[crate::models::Database],
        _remote_ids: &[String],
        _include_databases: bool,
        _retention_days: u32,
        _custom_folder: Option<&str>,
        _on_progress: Option<&(dyn Fn(u8, &str) + Send + Sync)>,
    ) -> BackendResult<(u64, String, String)> {
        let name = format!("{}-sandbox.tar.gz", site.domain);
        Ok((0, name.clone(), format!("Sandbox backup {} OK", name)))
    }
    fn probe_backup_remotes(
        &self,
        config: &BackupConfig,
    ) -> BackendResult<Vec<crate::models::BackupRemoteStatus>> {
        Ok(crate::backup::effective_remotes(config)
            .into_iter()
            .map(|r| crate::models::BackupRemoteStatus {
                remote_id: r.id,
                name: r.name,
                kind: r.kind,
                enabled: r.enabled,
                connected: r.enabled,
                base_path: r.base_path,
                total_bytes: None,
                used_bytes: None,
                free_bytes: None,
                snapshot_count: 0,
                error: None,
            })
            .collect())
    }
    fn list_backup_snapshots(
        &self,
        _config: &BackupConfig,
    ) -> BackendResult<Vec<crate::models::BackupSnapshotInfo>> {
        Ok(Vec::new())
    }
    fn inspect_backup_snapshot(
        &self,
        _config: &BackupConfig,
        source: &str,
        snapshot_name: &str,
    ) -> BackendResult<crate::models::BackupManifest> {
        Err(BackendError::CommandFailed(format!(
            "Inspecting {} ({}) is only available on Linux production servers",
            source, snapshot_name
        )))
    }
    fn restore_backup_snapshot(
        &self,
        _config: &BackupConfig,
        source: &str,
        snapshot_name: &str,
        _target_domains: Option<&[String]>,
        _existing: &[Site],
        _databases: &[crate::models::Database],
    ) -> BackendResult<Vec<crate::models::BackupSiteManifestEntry>> {
        Err(BackendError::CommandFailed(format!(
            "Restore from {} ({}) is only available on Linux production servers",
            source, snapshot_name
        )))
    }
    fn restore_backup_snapshot_with_progress(
        &self,
        config: &BackupConfig,
        source: &str,
        snapshot_name: &str,
        target_domains: Option<&[String]>,
        existing: &[Site],
        databases: &[crate::models::Database],
        _on_progress: Option<&(dyn Fn(u8, &str) + Send + Sync)>,
    ) -> BackendResult<Vec<crate::models::BackupSiteManifestEntry>> {
        self.restore_backup_snapshot(config, source, snapshot_name, target_domains, existing, databases)
    }
    fn sync_cloudflare_ips(&self) -> BackendResult<Vec<String>>;
    fn reset_permissions(&self, path: &Path, dir_mode: u32, file_mode: u32) -> BackendResult<String>;
    fn apply_panel_settings(&self, settings: &ServerSettings) -> BackendResult<String>;
    fn test_db_server(&self, host: &str, port: u16, user: &str, password: &str) -> BackendResult<String>;
    fn read_site_log(&self, site: &Site, log_type: &str, filter: Option<&str>) -> BackendResult<String>;

    // WordPress & Database provisioning
    fn install_wordpress(
        &self,
        site: &Site,
        db_name: &str,
        db_user: &str,
        db_pass: &str,
        wp_title: &str,
        wp_admin_user: &str,
        wp_admin_pass: &str,
        wp_admin_email: &str,
    ) -> BackendResult<String>;
    fn install_wordpress_with_mode(
        &self,
        site: &Site,
        db_name: &str,
        db_user: &str,
        db_pass: &str,
        wp_title: &str,
        wp_admin_user: &str,
        wp_admin_pass: &str,
        wp_admin_email: &str,
        _wp_multisite: Option<&str>,
    ) -> BackendResult<String> {
        self.install_wordpress(
            site,
            db_name,
            db_user,
            db_pass,
            wp_title,
            wp_admin_user,
            wp_admin_pass,
            wp_admin_email,
        )
    }
    fn reinit_wordpress_db(&self, _site: &Site, _db_name: &str, _db_user: &str, _db_pass: &str) -> BackendResult<()> {
        Ok(())
    }
    fn create_db_and_user(&self, db_name: &str, db_user: Option<&str>, db_pass: Option<&str>) -> BackendResult<String>;
    fn drop_db(&self, db_name: &str) -> BackendResult<String>;
    fn create_db_user(&self, db_name: &str, db_user: &str, db_pass: &str, read_only: bool) -> BackendResult<String>;
    fn drop_db_user(&self, db_user: &str) -> BackendResult<String>;
    fn create_pma_sso_session(&self, db_name: &str, read_only: bool) -> BackendResult<Option<(String, String)>>;
    fn export_db(&self, db_name: &str, dest_path: &Path) -> BackendResult<String>;
    fn import_db(&self, db_name: &str, src_path: &Path) -> BackendResult<String>;
    fn import_db_with_progress(
        &self,
        db_name: &str,
        src_path: &Path,
        _on_progress: Option<&(dyn Fn(u8, &str) + Send + Sync)>,
    ) -> BackendResult<String> {
        self.import_db(db_name, src_path)
    }

    // Site Security, SSH keys, Crons, SSL files
    fn write_ssl_files(
        &self,
        domain: &str,
        cert_pem: &str,
        key_pem: &str,
        chain_pem: Option<&str>,
    ) -> BackendResult<(String, String)>;
    fn write_htpasswd(&self, site: &Site, user: &str, password_hash: &str) -> BackendResult<()>;
    fn hash_htpasswd(&self, password: &str) -> BackendResult<String>;
    fn sync_ssh_keys(&self, site: &Site, keys: &[String]) -> BackendResult<()>;
    fn create_os_ssh_user(&self, site_user: &str, username: &str, password: &str, home_dir: &str) -> BackendResult<()>;
    fn create_os_ftp_user(&self, site_user: &str, username: &str, password: &str, home_dir: &str) -> BackendResult<()>;
    fn delete_os_user(&self, username: &str) -> BackendResult<()>;
    fn sync_crons(&self, site: &Site, crons: &[CronJob]) -> BackendResult<()>;

    // File Manager operations
    fn list_files(&self, site: &Site, rel: &str) -> BackendResult<Vec<FileEntry>>;
    fn read_file(&self, site: &Site, rel: &str) -> BackendResult<String>;
    fn read_file_bytes(&self, site: &Site, rel: &str) -> BackendResult<Vec<u8>>;
    fn write_file(&self, site: &Site, rel: &str, content: &[u8]) -> BackendResult<()>;
    fn mkdir(&self, site: &Site, rel: &str) -> BackendResult<()>;
    fn delete_path(&self, site: &Site, rel: &str) -> BackendResult<()>;
    fn rename_path(&self, site: &Site, from_rel: &str, to_rel: &str) -> BackendResult<()>;
    fn copy_path(&self, site: &Site, from_rel: &str, to_rel: &str) -> BackendResult<()>;
    fn chmod_path(&self, site: &Site, rel: &str, mode: u32, recursive: bool) -> BackendResult<()>;
    fn compress_paths(&self, site: &Site, rel_paths: &[String], dest_rel: &str, format: &str) -> BackendResult<()>;
    fn extract_archive(&self, site: &Site, archive_rel: &str, dest_rel: &str) -> BackendResult<()>;
    fn fix_file_ownership(&self, _site: &Site, _rel: &str) -> BackendResult<()> {
        Ok(())
    }
}

// --- Shared Real Filesystem Helpers ---

pub fn write_starter_files(site: &Site, htdocs: &Path) -> BackendResult<()> {
    use crate::models::SiteType;
    fs::create_dir_all(htdocs)?;

    match site.site_type {
        SiteType::WordPress => {}
        SiteType::Php => {
            let sub = match site.vhost_template.public_subdir() {
                Some(dir) => htdocs.join(dir),
                None => htdocs.to_path_buf(),
            };
            fs::create_dir_all(&sub)?;
            let idx = sub.join("index.php");
            if !idx.exists() {
                fs::write(
                    idx,
                    format!(
                        "<?php\nheader('Content-Type: text/html; charset=utf-8');\necho '<h1>{}</h1><p>Template: {} | PHP ' . phpversion() . '</p>';\n",
                        site.domain,
                        site.vhost_template.as_str()
                    ),
                )?;
            }
        }
        SiteType::NodeJs => {
            let port = site.app_port.unwrap_or(3000);
            let pkg = htdocs.join("package.json");
            if !pkg.exists() {
                fs::write(
                    pkg,
                    format!(
                        "{{\n  \"name\": \"{}\",\n  \"version\": \"1.0.0\",\n  \"main\": \"server.js\",\n  \"scripts\": {{ \"start\": \"node server.js\" }}\n}}\n",
                        site.site_user
                    ),
                )?;
            }
            let srv = htdocs.join("server.js");
            if !srv.exists() {
                fs::write(
                    srv,
                    format!(
                        "const http = require('http');\nconst port = process.env.PORT || {};\nhttp.createServer((req, res) => {{\n  res.writeHead(200, {{ 'Content-Type': 'text/plain' }});\n  res.end('Node.js app for {} running on port ' + port + '\\n');\n}}).listen(port, '127.0.0.1');\n",
                        port, site.domain
                    ),
                )?;
            }
        }
        SiteType::Python => {
            let port = site.app_port.unwrap_or(3000);
            let req = htdocs.join("requirements.txt");
            if !req.exists() {
                fs::write(req, "# Add Python dependencies here\n")?;
            }
            let app = htdocs.join("app.py");
            if !app.exists() {
                fs::write(
                    app,
                    format!(
                        "import os\nfrom http.server import BaseHTTPRequestHandler, HTTPServer\n\nclass Handler(BaseHTTPRequestHandler):\n    def do_GET(self):\n        self.send_response(200)\n        self.end_headers()\n        self.wfile.write(f'Python app for {} running on port {{self.server.server_port}}\\n'.encode())\n\nif __name__ == '__main__':\n    HTTPServer(('127.0.0.1', int(os.environ.get('PORT', '{}'))), Handler).serve_forever()\n",
                        site.domain, port
                    ),
                )?;
            }
        }
        SiteType::StaticHtml => {
            let idx = htdocs.join("index.html");
            if !idx.exists() {
                fs::write(
                    idx,
                    format!(
                        "<!doctype html><html><head><meta charset=\"utf-8\"><title>{}</title><link rel=\"stylesheet\" href=\"styles.css\"></head><body><main><h1>{}</h1><p>Static site served by NUVRA &amp; NGINX.</p></main></body></html>\n",
                        site.domain, site.domain
                    ),
                )?;
            }
            let css = htdocs.join("styles.css");
            if !css.exists() {
                fs::write(css, "body{font-family:system-ui,sans-serif;max-width:48rem;margin:4rem auto;padding:0 1rem;color:#0f172a}\n")?;
            }
        }
        SiteType::ReverseProxy => {
            let readme = htdocs.join("README.txt");
            if !readme.exists() {
                fs::write(
                    readme,
                    format!(
                        "Reverse Proxy site for {} -> {}\n",
                        site.domain,
                        site.proxy_url.as_deref().unwrap_or("http://127.0.0.1:8080")
                    ),
                )?;
            }
        }
    }
    Ok(())
}

pub const CLOUDFLARE_IPV4_DEFAULT: &[&str] = &[
    "173.245.48.0/20",
    "103.21.244.0/22",
    "103.22.200.0/22",
    "103.31.4.0/22",
    "141.101.64.0/18",
    "108.162.192.0/18",
    "190.93.240.0/20",
    "188.114.96.0/20",
    "197.234.240.0/22",
    "198.41.128.0/17",
    "162.158.0.0/15",
    "104.16.0.0/13",
    "104.24.0.0/14",
    "172.64.0.0/13",
    "131.0.72.0/22",
];

pub fn fetch_cloudflare_ips_live(nginx_conf_dir: &Path) -> BackendResult<Vec<String>> {
    let fallback: Vec<String> = CLOUDFLARE_IPV4_DEFAULT.iter().map(|s| (*s).to_string()).collect();

    let agent = ureq::AgentBuilder::new()
        .timeout(std::time::Duration::from_secs(5))
        .build();
    let ips = match agent.get("https://www.cloudflare.com/ips-v4").call() {
        Ok(resp) => {
            let body = resp.into_string().unwrap_or_default();
            let parsed: Vec<String> = body
                .lines()
                .map(|l| l.trim().to_string())
                .filter(|l| !l.is_empty() && l.contains('/'))
                .collect();
            if parsed.is_empty() { fallback } else { parsed }
        }
        Err(_) => fallback,
    };

    fs::create_dir_all(nginx_conf_dir)?;
    let mut conf = String::from("# Cloudflare Real IP configuration managed by NUVRA\n");
    for cidr in &ips {
        conf.push_str(&format!("set_real_ip_from {};\n", cidr));
    }
    conf.push_str("real_ip_header CF-Connecting-IP;\n");
    fs::write(nginx_conf_dir.join("cloudflare-real-ip.conf"), conf)?;
    Ok(ips)
}

pub fn fs_read_log(path: &Path, filter: Option<&str>) -> BackendResult<String> {
    use std::io::{Seek, SeekFrom};
    if !path.exists() {
        return Ok(String::new());
    }
    const MAX_LOG_BYTES: u64 = 256 * 1024;
    let mut file = fs::File::open(path)?;
    let len = file.metadata()?.len();
    let mut truncated = false;
    if len > MAX_LOG_BYTES {
        file.seek(SeekFrom::Start(len - MAX_LOG_BYTES))?;
        truncated = true;
    }
    let mut buf = Vec::with_capacity(len.min(MAX_LOG_BYTES) as usize);
    file.read_to_end(&mut buf)?;
    let mut raw = String::from_utf8_lossy(&buf).into_owned();
    if truncated {
        if let Some(pos) = raw.find('\n') {
            raw = raw[pos + 1..].to_string();
        }
    }
    if let Some(q) = filter {
        if !q.is_empty() {
            let q_lower = q.to_lowercase();
            let filtered: Vec<&str> = raw
                .lines()
                .filter(|l| l.to_lowercase().contains(&q_lower))
                .collect();
            return Ok(filtered.join("\n"));
        }
    }
    Ok(raw)
}

#[cfg(unix)]
fn load_unix_id_map(file: &str) -> std::collections::HashMap<u32, String> {
    let mut map = std::collections::HashMap::new();
    if let Ok(content) = fs::read_to_string(file) {
        for line in content.lines() {
            let mut parts = line.split(':');
            if let (Some(name), Some(_), Some(id_str)) = (parts.next(), parts.next(), parts.next()) {
                if let Ok(id) = id_str.parse::<u32>() {
                    map.entry(id).or_insert_with(|| name.to_string());
                }
            }
        }
    }
    map
}

pub fn fs_list_files(root: &Path, rel: &str) -> BackendResult<Vec<FileEntry>> {
    fs::create_dir_all(root)?;
    let target = safe_join_path(root, rel)?;
    #[cfg(unix)]
    let uid_map = load_unix_id_map("/etc/passwd");
    #[cfg(unix)]
    let gid_map = load_unix_id_map("/etc/group");
    let mut entries = Vec::new();
    for entry in fs::read_dir(&target)? {
        let entry = entry?;
        let meta = entry.metadata()?;
        let name = entry.file_name().to_string_lossy().to_string();
        let rel_entry = if rel.trim_matches('/').is_empty() {
            name.clone()
        } else {
            format!("{}/{}", rel.trim_matches('/'), name)
        };
        let modified = meta
            .modified()
            .ok()
            .map(|t| {
                let dt: chrono::DateTime<Utc> = t.into();
                dt.to_rfc3339()
            })
            .unwrap_or_default();
        #[cfg(unix)]
        let (permissions, owner) = {
            use std::os::unix::fs::MetadataExt;
            let mode = meta.mode() & 0o7777;
            let uid = meta.uid();
            let gid = meta.gid();
            let u = uid_map.get(&uid).cloned().unwrap_or_else(|| uid.to_string());
            let g = gid_map.get(&gid).cloned().unwrap_or_else(|| gid.to_string());
            (format!("{:04o}", mode), format!("{}:{}", u, g))
        };
        #[cfg(not(unix))]
        let (permissions, owner) = (
            if meta.is_dir() { "0755".into() } else { "0644".into() },
            "www-data:www-data".into(),
        );
        entries.push(FileEntry {
            name,
            path: rel_entry,
            is_dir: meta.is_dir(),
            size: meta.len(),
            modified,
            permissions,
            owner,
        });
    }
    entries.sort_by(|a, b| b.is_dir.cmp(&a.is_dir).then(a.name.cmp(&b.name)));
    Ok(entries)
}

pub fn fs_read_file(root: &Path, rel: &str) -> BackendResult<String> {
    let target = safe_join_path(root, rel)?;
    Ok(fs::read_to_string(target)?)
}

pub fn fs_read_file_bytes(root: &Path, rel: &str) -> BackendResult<Vec<u8>> {
    let target = safe_join_path(root, rel)?;
    Ok(fs::read(target)?)
}

pub fn fs_write_file(root: &Path, rel: &str, content: &[u8]) -> BackendResult<()> {
    let target = safe_join_path(root, rel)?;
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(target, content)?;
    Ok(())
}

pub fn fs_mkdir(root: &Path, rel: &str) -> BackendResult<()> {
    let target = safe_join_path(root, rel)?;
    fs::create_dir_all(target)?;
    Ok(())
}

pub fn fs_delete_path(root: &Path, rel: &str) -> BackendResult<()> {
    let target = safe_join_path(root, rel)?;
    if target.is_dir() {
        fs::remove_dir_all(target)?;
    } else if target.exists() {
        fs::remove_file(target)?;
    }
    Ok(())
}

pub fn fs_rename_path(root: &Path, from_rel: &str, to_rel: &str) -> BackendResult<()> {
    let from = safe_join_path(root, from_rel)?;
    let to = safe_join_path(root, to_rel)?;
    fs::rename(from, to)?;
    Ok(())
}

pub fn fs_copy_path(root: &Path, from_rel: &str, to_rel: &str) -> BackendResult<()> {
    let from = safe_join_path(root, from_rel)?;
    let to = safe_join_path(root, to_rel)?;
    if let Some(parent) = to.parent() {
        fs::create_dir_all(parent)?;
    }
    if from.is_dir() {
        for entry in WalkDir::new(&from) {
            let entry = entry.map_err(|e| BackendError::Archive(e.to_string()))?;
            let rel = entry.path().strip_prefix(&from).unwrap();
            let dest = to.join(rel);
            if entry.file_type().is_dir() {
                fs::create_dir_all(&dest)?;
            } else {
                fs::copy(entry.path(), &dest)?;
            }
        }
    } else {
        fs::copy(from, to)?;
    }
    Ok(())
}

pub fn fs_chmod_path(root: &Path, rel: &str, mode: u32, recursive: bool) -> BackendResult<()> {
    let target = safe_join_path(root, rel)?;
    if !target.exists() {
        return Err(BackendError::Io(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            "Target path not found",
        )));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if recursive && target.is_dir() {
            for entry in WalkDir::new(&target) {
                let entry = entry.map_err(|e| BackendError::Archive(e.to_string()))?;
                fs::set_permissions(entry.path(), fs::Permissions::from_mode(mode))?;
            }
        } else {
            fs::set_permissions(&target, fs::Permissions::from_mode(mode))?;
        }
    }
    #[cfg(not(unix))]
    {
        let _ = (mode, recursive);
    }
    Ok(())
}

pub fn fs_compress_paths(
    root: &Path,
    rel_paths: &[String],
    dest_rel: &str,
    format: &str,
) -> BackendResult<()> {
    let dest = safe_join_path(root, dest_rel)?;
    if format == "tar.gz" {
        let tar_gz = fs::File::create(&dest)?;
        let enc = GzEncoder::new(tar_gz, Compression::default());
        let mut tar = tar::Builder::new(enc);
        for rel in rel_paths {
            let p = safe_join_path(root, rel)?;
            if p.is_dir() {
                tar.append_dir_all(rel.trim_start_matches('/'), &p)?;
            } else if p.exists() {
                tar.append_path_with_name(&p, rel.trim_start_matches('/'))?;
            }
        }
        tar.finish()?;
    } else {
        let file = fs::File::create(&dest)?;
        let mut zip = zip::ZipWriter::new(file);
        let options = zip::write::SimpleFileOptions::default();
        for rel in rel_paths {
            let p = safe_join_path(root, rel)?;
            if p.is_dir() {
                for entry in WalkDir::new(&p).into_iter().filter_map(|e| e.ok()) {
                    let ep = entry.path();
                    let name = ep.strip_prefix(root).unwrap().to_string_lossy().replace('\\', "/");
                    if ep.is_file() {
                        zip.start_file(name, options).map_err(|e| BackendError::Archive(e.to_string()))?;
                        let mut f = fs::File::open(ep)?;
                        std::io::copy(&mut f, &mut zip)?;
                    }
                }
            } else if p.is_file() {
                let name = p.strip_prefix(root).unwrap().to_string_lossy().replace('\\', "/");
                zip.start_file(name, options).map_err(|e| BackendError::Archive(e.to_string()))?;
                let mut f = fs::File::open(&p)?;
                std::io::copy(&mut f, &mut zip)?;
            }
        }
        zip.finish().map_err(|e| BackendError::Archive(e.to_string()))?;
    }
    Ok(())
}

pub fn fs_extract_archive(root: &Path, archive_rel: &str, dest_rel: &str) -> BackendResult<()> {
    let archive = safe_join_path(root, archive_rel)?;
    let dest = safe_join_path(root, dest_rel)?;
    fs::create_dir_all(&dest)?;

    if archive_rel.ends_with(".tar.gz") || archive_rel.ends_with(".tgz") {
        let tar_gz = fs::File::open(&archive)?;
        let dec = GzDecoder::new(tar_gz);
        let mut tar = tar::Archive::new(dec);
        for entry_res in tar.entries()? {
            let mut entry = entry_res?;
            let et = entry.header().entry_type();
            if !(et.is_file() || et.is_dir()) {
                // Skip symlinks, hardlinks, FIFOs, and device nodes to prevent symlink/tar-slip attacks
                continue;
            }
            let rel_path = entry.path()?.into_owned();
            let rel_str = rel_path.to_string_lossy();
            let out_path = safe_join_path(&dest, &rel_str)?;
            if et.is_dir() {
                fs::create_dir_all(&out_path)?;
            } else {
                if let Some(parent) = out_path.parent() {
                    fs::create_dir_all(parent)?;
                }
                let mut out_file = fs::File::create(&out_path)?;
                std::io::copy(&mut entry, &mut out_file)?;
            }
        }
    } else {
        let file = fs::File::open(&archive)?;
        let mut zip = zip::ZipArchive::new(file).map_err(|e| BackendError::Archive(e.to_string()))?;
        for i in 0..zip.len() {
            let mut entry = zip.by_index(i).map_err(|e| BackendError::Archive(e.to_string()))?;
            if entry.unix_mode().map(|m| (m & 0o170000) == 0o120000).unwrap_or(false) {
                continue;
            }
            let Some(enclosed) = entry.enclosed_name().map(|p| p.to_path_buf()) else {
                continue;
            };
            let rel_str = enclosed.to_string_lossy();
            let out_path = safe_join_path(&dest, &rel_str)?;
            if entry.is_dir() {
                fs::create_dir_all(&out_path)?;
            } else {
                if let Some(parent) = out_path.parent() {
                    fs::create_dir_all(parent)?;
                }
                let mut out_file = fs::File::create(&out_path)?;
                std::io::copy(&mut entry, &mut out_file)?;
            }
        }
    }
    Ok(())
}

// --- LocalSandboxBackend (Windows / Dev Mode) ---

pub struct LocalSandboxBackend {
    base_dir: PathBuf,
}

impl LocalSandboxBackend {
    pub fn new(base_dir: PathBuf) -> Self {
        let _ = fs::create_dir_all(base_dir.join("sites"));
        let _ = fs::create_dir_all(base_dir.join("nginx/sites-enabled"));
        let _ = fs::create_dir_all(base_dir.join("php-fpm"));
        let _ = fs::create_dir_all(base_dir.join("varnish"));
        let _ = fs::create_dir_all(base_dir.join("cache"));
        Self { base_dir }
    }

    fn site_base(&self, site: &Site) -> PathBuf {
        self.base_dir.join("sites").join(&site.site_user).join(&site.domain)
    }

    fn site_htdocs(&self, site: &Site) -> PathBuf {
        self.site_base(site).join("htdocs")
    }
}

impl SystemBackend for LocalSandboxBackend {
    fn mode_name(&self) -> &'static str {
        if cfg!(windows) {
            "sandbox-windows"
        } else {
            "sandbox-local"
        }
    }

    fn site_root(&self, site_user: &str, domain: &str) -> PathBuf {
        self.base_dir.join("sites").join(site_user).join(domain).join("htdocs")
    }

    fn init_site_filesystem(&self, site: &Site) -> BackendResult<()> {
        let htdocs = self.site_htdocs(site);
        let logs = self.site_base(site).join("logs");
        fs::create_dir_all(&htdocs)?;
        fs::create_dir_all(&logs)?;

        write_starter_files(site, &htdocs)?;

        let access_log = logs.join("nginx_access.log");
        if !access_log.exists() {
            fs::write(
                &access_log,
                format!(
                    "127.0.0.1 - - [{}] \"GET / HTTP/2.0\" 200 512 \"-\" \"NUVRA-HealthCheck/0.1\"\n",
                    Utc::now().to_rfc3339()
                ),
            )?;
        }
        for name in ["nginx_error.log", "php_error.log"] {
            let p = logs.join(name);
            if !p.exists() {
                fs::write(&p, "")?;
            }
        }

        self.write_vhost_and_reload(&site.domain, &site.vhost_content)?;
        if site.php_settings.is_some() {
            self.write_php_pool(site)?;
        }
        if site.varnish.enabled {
            self.write_varnish_config(site)?;
        }
        Ok(())
    }

    fn delete_site_filesystem(&self, site: &Site) -> BackendResult<()> {
        let base = self.site_base(site);
        if base.exists() {
            fs::remove_dir_all(base)?;
        }
        let vhost = self.base_dir.join("nginx/sites-enabled").join(format!("{}.conf", site.domain));
        if vhost.exists() {
            let _ = fs::remove_file(vhost);
        }
        Ok(())
    }

    fn write_vhost_and_reload(&self, domain: &str, content: &str) -> BackendResult<String> {
        let opens = content.matches('{').count();
        let closes = content.matches('}').count();
        if opens != closes {
            return Err(BackendError::CommandFailed(format!(
                "NGINX config syntax error: unbalanced braces ({{ = {}, }} = {})",
                opens, closes
            )));
        }
        let target = self
            .base_dir
            .join("nginx/sites-enabled")
            .join(format!("{}.conf", domain));
        let tmp = target.with_extension("conf.tmp");
        fs::write(&tmp, content)?;
        fs::rename(&tmp, &target)?;
        Ok(format!("NGINX config validated and saved to {}", target.display()))
    }

    fn write_php_pool(&self, site: &Site) -> BackendResult<()> {
        if let Some(php) = &site.php_settings {
            let content = render_php_fpm_pool(&site.site_user, php);
            let target = self.base_dir.join("php-fpm").join(format!("{}.conf", site.site_user));
            fs::write(target, content)?;
        }
        Ok(())
    }

    fn write_varnish_config(&self, site: &Site) -> BackendResult<()> {
        let vcl = render_varnish_vcl(&site.domain, &site.varnish);
        let target = self.base_dir.join("varnish").join(format!("{}.vcl", site.domain));
        fs::write(target, vcl)?;
        Ok(())
    }

    fn purge_varnish(&self, domain: &str, target: &str) -> BackendResult<String> {
        Ok(format!("Purged Varnish cache for {} (target: {})", domain, target))
    }

    fn issue_letsencrypt_ssl(&self, site: &Site) -> BackendResult<SslCertificate> {
        let now = Utc::now();
        let until = now + chrono::Duration::days(90);
        let mut sans = vec![site.domain.clone()];
        sans.extend(site.aliases.clone());
        Ok(SslCertificate {
            id: Uuid::new_v4().to_string(),
            site_id: site.id.clone(),
            issuer: "Let's Encrypt R10 (ACME)".to_string(),
            valid_from: now.to_rfc3339(),
            valid_until: until.to_rfc3339(),
            sans,
            is_letsencrypt: true,
            cert_pem: format!("-----BEGIN CERTIFICATE-----\n# Issued for {}\n-----END CERTIFICATE-----", site.domain),
            key_pem: "-----BEGIN PRIVATE KEY-----\n# Managed by NUVRA\n-----END PRIVATE KEY-----".to_string(),
            chain_pem: None,
            created_at: now.to_rfc3339(),
        })
    }

    fn sync_firewall(&self, rules: &[FirewallRule]) -> BackendResult<String> {
        let active = rules.iter().filter(|r| r.enabled).count();
        Ok(format!("Synchronized {} active firewall rules", active))
    }

    fn get_services_status(&self) -> Vec<ServiceStatus> {
        vec![
            ServiceStatus { name: "nginx".into(), display_name: "NGINX Web Server".into(), status: "active".into(), version: "1.26.2".into() },
            ServiceStatus { name: "php8.4-fpm".into(), display_name: "PHP 8.4 FPM".into(), status: "active".into(), version: "8.4.4".into() },
            ServiceStatus { name: "php8.3-fpm".into(), display_name: "PHP 8.3 FPM".into(), status: "active".into(), version: "8.3.17".into() },
            ServiceStatus { name: "mariadb".into(), display_name: "MariaDB Server".into(), status: "active".into(), version: "11.4.4".into() },
            ServiceStatus { name: "redis-server".into(), display_name: "Redis Cache".into(), status: "active".into(), version: "7.4.1".into() },
            ServiceStatus { name: "varnish".into(), display_name: "Varnish Cache".into(), status: "active".into(), version: "7.6.0".into() },
            ServiceStatus { name: "memcached".into(), display_name: "Memcached".into(), status: "inactive".into(), version: "1.6.29".into() },
        ]
    }

    fn restart_service(&self, service_name: &str) -> BackendResult<String> {
        Ok(format!("Service '{}' restarted successfully", service_name))
    }

    fn reboot_server(&self) -> BackendResult<String> {
        Ok("Server reboot scheduled (sandbox mode: skipped actual OS reboot)".to_string())
    }

    fn run_backup(&self, config: &BackupConfig) -> BackendResult<(u64, String)> {
        Ok((1024 * 512, format!("Backup completed via rclone to {:?}", config.provider)))
    }

    fn sync_cloudflare_ips(&self) -> BackendResult<Vec<String>> {
        fetch_cloudflare_ips_live(&self.base_dir.join("nginx/conf.d"))
    }

    fn reset_permissions(&self, path: &Path, dir_mode: u32, file_mode: u32) -> BackendResult<String> {
        Ok(format!(
            "Permissions reset under {} (dirs: {:o}, files: {:o})",
            path.display(),
            dir_mode,
            file_mode
        ))
    }

    fn read_site_log(&self, site: &Site, log_type: &str, filter: Option<&str>) -> BackendResult<String> {
        let filename = match log_type {
            "nginx_access" => "nginx_access.log",
            "nginx_error" => "nginx_error.log",
            "php_error" => "php_error.log",
            _ => "nginx_access.log",
        };
        fs_read_log(&self.site_base(site).join("logs").join(filename), filter)
    }

    fn install_wordpress(
        &self,
        site: &Site,
        db_name: &str,
        db_user: &str,
        db_pass: &str,
        _wp_title: &str,
        _wp_admin_user: &str,
        _wp_admin_pass: &str,
        _wp_admin_email: &str,
    ) -> BackendResult<String> {
        let htdocs = self.site_htdocs(site);
        let cache_dir = self.base_dir.join("cache");
        wordpress::download_and_extract_wordpress(&htdocs, &cache_dir)?;

        let placeholder = htdocs.join("index.html");
        if placeholder.exists() {
            let _ = fs::remove_file(placeholder);
        }

        let wp_config = wordpress::generate_wp_config(db_name, db_user, db_pass, "127.0.0.1");
        fs::write(htdocs.join("wp-config.php"), wp_config)?;
        Ok(format!("WordPress extracted and wp-config.php generated in {}", htdocs.display()))
    }

    fn create_db_and_user(&self, db_name: &str, _db_user: Option<&str>, _db_pass: Option<&str>) -> BackendResult<String> {
        Ok(format!("Database '{}' registered (sandbox mode)", db_name))
    }

    fn drop_db(&self, db_name: &str) -> BackendResult<String> {
        Ok(format!("Database '{}' dropped (sandbox mode)", db_name))
    }

    fn create_db_user(&self, db_name: &str, db_user: &str, _db_pass: &str, _read_only: bool) -> BackendResult<String> {
        Ok(format!("DB user '{}' granted on '{}' (sandbox mode)", db_user, db_name))
    }

    fn drop_db_user(&self, db_user: &str) -> BackendResult<String> {
        Ok(format!("DB user '{}' dropped (sandbox mode)", db_user))
    }

    fn create_pma_sso_session(&self, _db_name: &str, _read_only: bool) -> BackendResult<Option<(String, String)>> {
        Ok(None)
    }

    fn export_db(&self, db_name: &str, dest_path: &Path) -> BackendResult<String> {
        let dump = format!("-- NUVRA SQL Dump for {}\n-- Generated at {}\n", db_name, Utc::now().to_rfc3339());
        fs::write(dest_path, &dump)?;
        Ok(dump)
    }

    fn import_db(&self, db_name: &str, _src_path: &Path) -> BackendResult<String> {
        Ok(format!("Imported SQL into '{}' (sandbox mode)", db_name))
    }

    fn write_ssl_files(
        &self,
        domain: &str,
        cert_pem: &str,
        key_pem: &str,
        chain_pem: Option<&str>,
    ) -> BackendResult<(String, String)> {
        let dir = self.base_dir.join("ssl").join(domain);
        fs::create_dir_all(&dir)?;
        let cert_path = dir.join("fullchain.pem");
        let key_path = dir.join("privkey.pem");
        let full = match chain_pem {
            Some(c) if !c.trim().is_empty() => format!("{}\n{}\n", cert_pem.trim(), c.trim()),
            _ => format!("{}\n", cert_pem.trim()),
        };
        fs::write(&cert_path, full)?;
        fs::write(&key_path, key_pem)?;
        Ok((
            cert_path.to_string_lossy().to_string(),
            key_path.to_string_lossy().to_string(),
        ))
    }

    fn write_htpasswd(&self, site: &Site, user: &str, password_hash: &str) -> BackendResult<()> {
        let path = self.site_base(site).join(".htpasswd");
        fs::write(path, format!("{}:{}\n", user, password_hash))?;
        Ok(())
    }

    fn hash_htpasswd(&self, password: &str) -> BackendResult<String> {
        Ok(format!("{{PLAIN}}{}", password))
    }

    fn sync_ssh_keys(&self, site: &Site, keys: &[String]) -> BackendResult<()> {
        let ssh_dir = self.site_base(site).join(".ssh");
        fs::create_dir_all(&ssh_dir)?;
        fs::write(ssh_dir.join("authorized_keys"), format!("{}\n", keys.join("\n")))?;
        Ok(())
    }

    fn create_os_ssh_user(&self, _site_user: &str, _username: &str, _password: &str, _home_dir: &str) -> BackendResult<()> {
        Ok(())
    }

    fn create_os_ftp_user(&self, _site_user: &str, _username: &str, _password: &str, _home_dir: &str) -> BackendResult<()> {
        Ok(())
    }

    fn delete_os_user(&self, _username: &str) -> BackendResult<()> {
        Ok(())
    }

    fn sync_crons(&self, site: &Site, crons: &[CronJob]) -> BackendResult<()> {
        let lines: Vec<String> = crons
            .iter()
            .filter(|c| c.enabled)
            .map(|c| format!("{} {}", c.schedule, c.command))
            .collect();
        fs::write(self.site_base(site).join("crontab.txt"), format!("{}\n", lines.join("\n")))?;
        Ok(())
    }

    fn list_files(&self, site: &Site, rel: &str) -> BackendResult<Vec<FileEntry>> {
        fs_list_files(&self.site_htdocs(site), rel)
    }
    fn read_file(&self, site: &Site, rel: &str) -> BackendResult<String> {
        fs_read_file(&self.site_htdocs(site), rel)
    }
    fn read_file_bytes(&self, site: &Site, rel: &str) -> BackendResult<Vec<u8>> {
        fs_read_file_bytes(&self.site_htdocs(site), rel)
    }
    fn write_file(&self, site: &Site, rel: &str, content: &[u8]) -> BackendResult<()> {
        fs_write_file(&self.site_htdocs(site), rel, content)
    }
    fn mkdir(&self, site: &Site, rel: &str) -> BackendResult<()> {
        fs_mkdir(&self.site_htdocs(site), rel)
    }
    fn delete_path(&self, site: &Site, rel: &str) -> BackendResult<()> {
        fs_delete_path(&self.site_htdocs(site), rel)
    }
    fn rename_path(&self, site: &Site, from_rel: &str, to_rel: &str) -> BackendResult<()> {
        fs_rename_path(&self.site_htdocs(site), from_rel, to_rel)
    }
    fn copy_path(&self, site: &Site, from_rel: &str, to_rel: &str) -> BackendResult<()> {
        fs_copy_path(&self.site_htdocs(site), from_rel, to_rel)
    }
    fn chmod_path(&self, site: &Site, rel: &str, mode: u32, recursive: bool) -> BackendResult<()> {
        fs_chmod_path(&self.site_htdocs(site), rel, mode, recursive)
    }
    fn compress_paths(&self, site: &Site, rel_paths: &[String], dest_rel: &str, format: &str) -> BackendResult<()> {
        fs_compress_paths(&self.site_htdocs(site), rel_paths, dest_rel, format)
    }
    fn extract_archive(&self, site: &Site, archive_rel: &str, dest_rel: &str) -> BackendResult<()> {
        fs_extract_archive(&self.site_htdocs(site), archive_rel, dest_rel)
    }
    fn apply_panel_settings(&self, _settings: &ServerSettings) -> BackendResult<String> {
        Ok("Panel settings applied (sandbox mode)".to_string())
    }
    fn test_db_server(&self, host: &str, port: u16, _user: &str, _password: &str) -> BackendResult<String> {
        Ok(format!("Connected to {}:{} (sandbox mode)", host, port))
    }
}

pub fn create_backend(data_dir: PathBuf) -> std::sync::Arc<dyn SystemBackend> {
    #[cfg(target_os = "linux")]
    if std::env::var("NUVRA_MODE").as_deref() == Ok("linux") {
        return std::sync::Arc::new(crate::linux_backend::LinuxSystemBackend::new(data_dir));
    }
    std::sync::Arc::new(LocalSandboxBackend::new(data_dir.join("sandbox")))
}
