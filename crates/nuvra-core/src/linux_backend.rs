#[cfg(unix)]
use crate::backend::{BackendError, BackendResult, LocalSandboxBackend, SystemBackend};
#[cfg(unix)]
use crate::models::{
    BackupConfig, FileEntry, FirewallRule, FirewallSourceType, ServiceStatus, Site, SslCertificate,
};
#[cfg(unix)]
use crate::templates::{render_php_fpm_pool, render_varnish_vcl};
#[cfg(unix)]
use std::fs;
#[cfg(unix)]
use std::path::{Path, PathBuf};
#[cfg(unix)]
use std::process::Command;

#[cfg(unix)]
pub struct LinuxSystemBackend {
    fs_helper: LocalSandboxBackend,
}

#[cfg(unix)]
impl LinuxSystemBackend {
    pub fn new(data_dir: PathBuf) -> Self {
        Self {
            fs_helper: LocalSandboxBackend::new(data_dir),
        }
    }

    fn run_cmd(bin: &str, args: &[&str]) -> BackendResult<String> {
        let out = Command::new(bin).args(args).output()?;
        if out.status.success() {
            Ok(String::from_utf8_lossy(&out.stdout).to_string())
        } else {
            Err(BackendError::CommandFailed(
                String::from_utf8_lossy(&out.stderr).to_string(),
            ))
        }
    }
}

#[cfg(unix)]
impl SystemBackend for LinuxSystemBackend {
    fn mode_name(&self) -> &'static str {
        "linux-production"
    }

    fn site_root(&self, site_user: &str, _domain: &str) -> PathBuf {
        PathBuf::from(format!("/home/{}/htdocs", site_user))
    }

    fn init_site_filesystem(&self, site: &Site) -> BackendResult<()> {
        let _ = Self::run_cmd("useradd", &["-m", "-s", "/bin/bash", &site.site_user]);
        let htdocs = PathBuf::from(&site.root_dir);
        fs::create_dir_all(&htdocs)?;
        fs::create_dir_all(format!("/home/{}/logs/nginx", site.site_user))?;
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
        let vhost = format!("/etc/nginx/sites-enabled/{}.conf", site.domain);
        let _ = fs::remove_file(vhost);
        let _ = Self::run_cmd("systemctl", &["reload", "nginx"]);
        let _ = Self::run_cmd("userdel", &["-r", &site.site_user]);
        Ok(())
    }

    fn write_vhost_and_reload(&self, domain: &str, content: &str) -> BackendResult<String> {
        let target = PathBuf::from(format!("/etc/nginx/sites-enabled/{}.conf", domain));
        let backup = fs::read_to_string(&target).ok();
        let tmp = target.with_extension("conf.tmp");
        fs::write(&tmp, content)?;
        fs::rename(&tmp, &target)?;

        match Self::run_cmd("nginx", &["-t"]) {
            Ok(_) => {
                Self::run_cmd("systemctl", &["reload", "nginx"])?;
                Ok("NGINX config validated and reloaded".to_string())
            }
            Err(e) => {
                if let Some(prev) = backup {
                    let _ = fs::write(&target, prev);
                } else {
                    let _ = fs::remove_file(&target);
                }
                Err(e)
            }
        }
    }

    fn write_php_pool(&self, site: &Site) -> BackendResult<()> {
        if let Some(php) = &site.php_settings {
            let pool = render_php_fpm_pool(&site.site_user, php);
            let path = format!("/etc/php/{}/fpm/pool.d/{}.conf", php.version, site.site_user);
            fs::write(path, pool)?;
            let _ = Self::run_cmd("systemctl", &["reload", &format!("php{}-fpm", php.version)]);
        }
        Ok(())
    }

    fn write_varnish_config(&self, site: &Site) -> BackendResult<()> {
        let vcl = render_varnish_vcl(&site.domain, &site.varnish);
        fs::write(format!("/etc/varnish/sites/{}.vcl", site.domain), vcl)?;
        let _ = Self::run_cmd("systemctl", &["reload", "varnish"]);
        Ok(())
    }

    fn purge_varnish(&self, domain: &str, target: &str) -> BackendResult<String> {
        let pattern = if target == "all" {
            format!("req.http.host == {}", domain)
        } else {
            format!("req.url ~ {}", target)
        };
        Self::run_cmd("varnishadm", &["ban", &pattern])?;
        Ok(format!("Purged Varnish for {}", domain))
    }

    fn issue_letsencrypt_ssl(&self, site: &Site) -> BackendResult<SslCertificate> {
        Self::run_cmd(
            "certbot",
            &[
                "certonly",
                "--nginx",
                "--non-interactive",
                "--agree-tos",
                "-d",
                &site.domain,
            ],
        )?;
        self.fs_helper.issue_letsencrypt_ssl(site)
    }

    fn sync_firewall(&self, rules: &[FirewallRule]) -> BackendResult<String> {
        for r in rules.iter().filter(|r| r.enabled) {
            let src = match r.source_type {
                FirewallSourceType::Anyone => "any",
                _ => r.source_value.as_str(),
            };
            let _ = Self::run_cmd(
                "ufw",
                &["allow", "from", src, "to", "any", "port", &r.port_range, "proto", &r.protocol],
            );
        }
        Ok("UFW rules synchronized".to_string())
    }

    fn get_services_status(&self) -> Vec<ServiceStatus> {
        self.fs_helper.get_services_status()
    }

    fn restart_service(&self, service_name: &str) -> BackendResult<String> {
        Self::run_cmd("systemctl", &["restart", service_name])?;
        Ok(format!("Restarted {}", service_name))
    }

    fn reboot_server(&self) -> BackendResult<String> {
        Self::run_cmd("systemctl", &["reboot"])?;
        Ok("Server rebooting".to_string())
    }

    fn run_backup(&self, config: &BackupConfig) -> BackendResult<(u64, String)> {
        let _ = Self::run_cmd("rclone", &["sync", "/home", &format!("{:?}:nuvra-backups", config.provider)])?;
        Ok((0, "rclone backup completed".to_string()))
    }

    fn sync_cloudflare_ips(&self) -> BackendResult<Vec<String>> {
        self.fs_helper.sync_cloudflare_ips()
    }

    fn reset_permissions(&self, path: &Path, dir_mode: u32, file_mode: u32) -> BackendResult<String> {
        self.fs_helper.reset_permissions(path, dir_mode, file_mode)
    }

    fn read_site_log(&self, site: &Site, log_type: &str, filter: Option<&str>) -> BackendResult<String> {
        self.fs_helper.read_site_log(site, log_type, filter)
    }

    fn list_files(&self, site: &Site, rel: &str) -> BackendResult<Vec<FileEntry>> {
        self.fs_helper.list_files(site, rel)
    }
    fn read_file(&self, site: &Site, rel: &str) -> BackendResult<String> {
        self.fs_helper.read_file(site, rel)
    }
    fn write_file(&self, site: &Site, rel: &str, content: &[u8]) -> BackendResult<()> {
        self.fs_helper.write_file(site, rel, content)
    }
    fn mkdir(&self, site: &Site, rel: &str) -> BackendResult<()> {
        self.fs_helper.mkdir(site, rel)
    }
    fn delete_path(&self, site: &Site, rel: &str) -> BackendResult<()> {
        self.fs_helper.delete_path(site, rel)
    }
    fn rename_path(&self, site: &Site, from_rel: &str, to_rel: &str) -> BackendResult<()> {
        self.fs_helper.rename_path(site, from_rel, to_rel)
    }
    fn copy_path(&self, site: &Site, from_rel: &str, to_rel: &str) -> BackendResult<()> {
        self.fs_helper.copy_path(site, from_rel, to_rel)
    }
    fn compress_paths(&self, site: &Site, rel_paths: &[String], dest_rel: &str, format: &str) -> BackendResult<()> {
        self.fs_helper.compress_paths(site, rel_paths, dest_rel, format)
    }
    fn extract_archive(&self, site: &Site, archive_rel: &str, dest_rel: &str) -> BackendResult<()> {
        self.fs_helper.extract_archive(site, archive_rel, dest_rel)
    }
}
