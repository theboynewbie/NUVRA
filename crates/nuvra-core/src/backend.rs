use crate::models::{
    BackupConfig, FileEntry, FirewallRule, ServiceStatus, Site, SslCertificate,
};
use crate::templates::{render_php_fpm_pool, render_varnish_vcl};
use crate::validation::safe_join_path;
use chrono::Utc;
use flate2::read::GzDecoder;
use flate2::write::GzEncoder;
use flate2::Compression;
use std::fs;
use std::io::{Read, Write};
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

pub trait SystemBackend: Send + Sync {
    fn mode_name(&self) -> &'static str;
    fn site_root(&self, site_user: &str, domain: &str) -> PathBuf;
    fn init_site_filesystem(&self, site: &Site) -> BackendResult<()>;
    fn delete_site_filesystem(&self, site: &Site) -> BackendResult<()>;
    fn write_vhost_and_reload(&self, domain: &str, content: &str) -> BackendResult<String>;
    fn write_php_pool(&self, site: &Site) -> BackendResult<()>;
    fn write_varnish_config(&self, site: &Site) -> BackendResult<()>;
    fn purge_varnish(&self, domain: &str, target: &str) -> BackendResult<String>;
    fn issue_letsencrypt_ssl(&self, site: &Site) -> BackendResult<SslCertificate>;
    fn sync_firewall(&self, rules: &[FirewallRule]) -> BackendResult<String>;
    fn get_services_status(&self) -> Vec<ServiceStatus>;
    fn restart_service(&self, service_name: &str) -> BackendResult<String>;
    fn reboot_server(&self) -> BackendResult<String>;
    fn run_backup(&self, config: &BackupConfig) -> BackendResult<(u64, String)>;
    fn sync_cloudflare_ips(&self) -> BackendResult<Vec<String>>;
    fn reset_permissions(&self, path: &Path, dir_mode: u32, file_mode: u32) -> BackendResult<String>;
    fn read_site_log(&self, site: &Site, log_type: &str, filter: Option<&str>) -> BackendResult<String>;

    // File Manager operations (shared real FS logic)
    fn list_files(&self, site: &Site, rel: &str) -> BackendResult<Vec<FileEntry>>;
    fn read_file(&self, site: &Site, rel: &str) -> BackendResult<String>;
    fn write_file(&self, site: &Site, rel: &str, content: &[u8]) -> BackendResult<()>;
    fn mkdir(&self, site: &Site, rel: &str) -> BackendResult<()>;
    fn delete_path(&self, site: &Site, rel: &str) -> BackendResult<()>;
    fn rename_path(&self, site: &Site, from_rel: &str, to_rel: &str) -> BackendResult<()>;
    fn copy_path(&self, site: &Site, from_rel: &str, to_rel: &str) -> BackendResult<()>;
    fn compress_paths(&self, site: &Site, rel_paths: &[String], dest_rel: &str, format: &str) -> BackendResult<()>;
    fn extract_archive(&self, site: &Site, archive_rel: &str, dest_rel: &str) -> BackendResult<()>;
}

pub struct LocalSandboxBackend {
    base_dir: PathBuf,
}

impl LocalSandboxBackend {
    pub fn new(base_dir: PathBuf) -> Self {
        let _ = fs::create_dir_all(base_dir.join("sites"));
        let _ = fs::create_dir_all(base_dir.join("nginx/sites-enabled"));
        let _ = fs::create_dir_all(base_dir.join("php-fpm"));
        let _ = fs::create_dir_all(base_dir.join("varnish"));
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

        let index_file = htdocs.join("index.html");
        if !index_file.exists() {
            fs::write(
                &index_file,
                format!(
                    "<!doctype html><html><head><title>{}</title></head><body><h1>{} is live on NUVRA</h1></body></html>\n",
                    site.domain, site.domain
                ),
            )?;
        }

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
        let error_log = logs.join("nginx_error.log");
        if !error_log.exists() {
            fs::write(&error_log, "")?;
        }
        let php_log = logs.join("php_error.log");
        if !php_log.exists() {
            fs::write(&php_log, "")?;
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
        // Basic syntax validation: balanced braces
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
            let target = self
                .base_dir
                .join("php-fpm")
                .join(format!("{}.conf", site.site_user));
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
        let size = 1024 * 512;
        Ok((
            size,
            format!("Backup completed via rclone to {:?}", config.provider),
        ))
    }

    fn sync_cloudflare_ips(&self) -> BackendResult<Vec<String>> {
        Ok(vec![
            "173.245.48.0/20".into(),
            "103.21.244.0/22".into(),
            "103.22.200.0/22".into(),
            "103.31.4.0/22".into(),
            "141.101.64.0/18".into(),
            "108.162.192.0/18".into(),
            "190.93.240.0/20".into(),
            "188.114.96.0/20".into(),
            "197.234.240.0/22".into(),
            "198.41.128.0/17".into(),
            "162.158.0.0/15".into(),
            "104.16.0.0/13".into(),
            "104.24.0.0/14".into(),
            "172.64.0.0/13".into(),
            "131.0.72.0/22".into(),
        ])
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
        let path = self.site_base(site).join("logs").join(filename);
        if !path.exists() {
            return Ok(String::new());
        }
        let raw = fs::read_to_string(path)?;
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

    fn list_files(&self, site: &Site, rel: &str) -> BackendResult<Vec<FileEntry>> {
        let root = self.site_htdocs(site);
        fs::create_dir_all(&root)?;
        let target = safe_join_path(&root, rel)?;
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
                .and_then(|t| {
                    let dt: chrono::DateTime<Utc> = t.into();
                    Some(dt.to_rfc3339())
                })
                .unwrap_or_default();
            entries.push(FileEntry {
                name,
                path: rel_entry,
                is_dir: meta.is_dir(),
                size: meta.len(),
                modified,
                permissions: if meta.is_dir() { "0755".into() } else { "0644".into() },
            });
        }
        entries.sort_by(|a, b| b.is_dir.cmp(&a.is_dir).then(a.name.cmp(&b.name)));
        Ok(entries)
    }

    fn read_file(&self, site: &Site, rel: &str) -> BackendResult<String> {
        let target = safe_join_path(&self.site_htdocs(site), rel)?;
        Ok(fs::read_to_string(target)?)
    }

    fn write_file(&self, site: &Site, rel: &str, content: &[u8]) -> BackendResult<()> {
        let target = safe_join_path(&self.site_htdocs(site), rel)?;
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(target, content)?;
        Ok(())
    }

    fn mkdir(&self, site: &Site, rel: &str) -> BackendResult<()> {
        let target = safe_join_path(&self.site_htdocs(site), rel)?;
        fs::create_dir_all(target)?;
        Ok(())
    }

    fn delete_path(&self, site: &Site, rel: &str) -> BackendResult<()> {
        let target = safe_join_path(&self.site_htdocs(site), rel)?;
        if target.is_dir() {
            fs::remove_dir_all(target)?;
        } else if target.exists() {
            fs::remove_file(target)?;
        }
        Ok(())
    }

    fn rename_path(&self, site: &Site, from_rel: &str, to_rel: &str) -> BackendResult<()> {
        let root = self.site_htdocs(site);
        let from = safe_join_path(&root, from_rel)?;
        let to = safe_join_path(&root, to_rel)?;
        fs::rename(from, to)?;
        Ok(())
    }

    fn copy_path(&self, site: &Site, from_rel: &str, to_rel: &str) -> BackendResult<()> {
        let root = self.site_htdocs(site);
        let from = safe_join_path(&root, from_rel)?;
        let to = safe_join_path(&root, to_rel)?;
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

    fn compress_paths(
        &self,
        site: &Site,
        rel_paths: &[String],
        dest_rel: &str,
        format: &str,
    ) -> BackendResult<()> {
        let root = self.site_htdocs(site);
        let dest = safe_join_path(&root, dest_rel)?;
        if format == "tar.gz" {
            let tar_gz = fs::File::create(&dest)?;
            let enc = GzEncoder::new(tar_gz, Compression::default());
            let mut tar = tar::Builder::new(enc);
            for rel in rel_paths {
                let p = safe_join_path(&root, rel)?;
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
                let p = safe_join_path(&root, rel)?;
                if p.is_dir() {
                    for entry in WalkDir::new(&p).into_iter().filter_map(|e| e.ok()) {
                        let ep = entry.path();
                        let name = ep.strip_prefix(&root).unwrap().to_string_lossy().replace('\\', "/");
                        if ep.is_file() {
                            zip.start_file(name, options).map_err(|e| BackendError::Archive(e.to_string()))?;
                            let mut f = fs::File::open(ep)?;
                            let mut buf = Vec::new();
                            f.read_to_end(&mut buf)?;
                            zip.write_all(&buf)?;
                        }
                    }
                } else if p.is_file() {
                    let name = p.strip_prefix(&root).unwrap().to_string_lossy().replace('\\', "/");
                    zip.start_file(name, options).map_err(|e| BackendError::Archive(e.to_string()))?;
                    let mut f = fs::File::open(&p)?;
                    let mut buf = Vec::new();
                    f.read_to_end(&mut buf)?;
                    zip.write_all(&buf)?;
                }
            }
            zip.finish().map_err(|e| BackendError::Archive(e.to_string()))?;
        }
        Ok(())
    }

    fn extract_archive(&self, site: &Site, archive_rel: &str, dest_rel: &str) -> BackendResult<()> {
        let root = self.site_htdocs(site);
        let archive = safe_join_path(&root, archive_rel)?;
        let dest = safe_join_path(&root, dest_rel)?;
        fs::create_dir_all(&dest)?;

        if archive_rel.ends_with(".tar.gz") || archive_rel.ends_with(".tgz") {
            let tar_gz = fs::File::open(&archive)?;
            let dec = GzDecoder::new(tar_gz);
            let mut tar = tar::Archive::new(dec);
            tar.unpack(&dest)?;
        } else {
            let file = fs::File::open(&archive)?;
            let mut zip = zip::ZipArchive::new(file).map_err(|e| BackendError::Archive(e.to_string()))?;
            zip.extract(&dest).map_err(|e| BackendError::Archive(e.to_string()))?;
        }
        Ok(())
    }
}

pub fn create_backend(data_dir: PathBuf) -> std::sync::Arc<dyn SystemBackend> {
    std::sync::Arc::new(LocalSandboxBackend::new(data_dir.join("sandbox")))
}
