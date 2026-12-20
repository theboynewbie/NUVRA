#[cfg(unix)]
use crate::backend::{
    fetch_cloudflare_ips_live, fs_chmod_path, fs_compress_paths, fs_copy_path, fs_delete_path,
    fs_extract_archive, fs_list_files, fs_mkdir, fs_read_file, fs_read_file_bytes, fs_read_log,
    fs_rename_path, fs_write_file, write_starter_files, BackendError, BackendResult,
    SystemBackend,
};
#[cfg(unix)]
use crate::models::{
    BackupConfig, CronJob, FileEntry, FirewallRule, FirewallSourceType, ServerSettings,
    ServiceStatus, Site, SiteType, SslCertificate,
};
#[cfg(unix)]
use crate::templates::{render_php_fpm_pool, render_varnish_vcl};
#[cfg(unix)]
use crate::validation::{safe_join_path, validate_db_name, validate_domain, validate_username};
#[cfg(unix)]
use crate::wordpress;
#[cfg(unix)]
use std::fs;
#[cfg(unix)]
use std::io::{BufRead, BufReader, BufWriter, Read, Write};
#[cfg(unix)]
use std::os::unix::fs::{MetadataExt, PermissionsExt};
#[cfg(unix)]
use std::path::{Path, PathBuf};
#[cfg(unix)]
use std::process::{Command, Stdio};

#[cfg(unix)]
#[derive(Clone)]
pub struct LinuxSystemBackend {
    directory: Option<std::sync::Arc<dyn crate::backend::SqlDirectory>>,
    destination: Option<String>,
    data_dir: PathBuf,
}

#[cfg(unix)]
impl LinuxSystemBackend {
    pub fn new(data_dir: PathBuf) -> Self {
        Self {
            directory: None,
            destination: None,
            data_dir,
        }
    }

    pub fn with_directory(mut self, directory: std::sync::Arc<dyn crate::backend::SqlDirectory>) -> Self {
        self.directory = Some(directory);
        self
    }

    fn sql_endpoint(&self, name: &str) -> BackendResult<Option<crate::backend::SqlEndpoint>> {
        match &self.directory {
            Some(directory) => directory.resolve(name, self.destination.as_deref()),
            None if self.destination.is_some() => Err(BackendError::CommandFailed("Missing SQL directory".into())),
            None => Ok(None),
        }
    }

    fn client(&self, bin: &str, name: &str) -> BackendResult<Command> {
        let mut cmd = Command::new(Self::resolve_trusted_bin(bin));
        if let Some(endpoint) = self.sql_endpoint(name)? {
            // MariaDB mysqldump rejects the interactive client timeout option.
            if bin == "mysql" { cmd.arg("--connect-timeout=10"); }
            cmd.args(["--protocol=TCP", "-h", &endpoint.host,
                "-P", &endpoint.port.to_string(), "-u", &endpoint.username]);
            cmd.env("MYSQL_PWD", endpoint.password);
        } else {
            cmd.args(["-u", "root"]);
        }
        Ok(cmd)
    }

    fn account_hosts(&self, name: &str) -> BackendResult<Vec<String>> {
        if self.sql_endpoint(name)?.is_none() {
            return Ok(vec!["localhost".into(), "127.0.0.1".into()]);
        }
        let value = self.run_mysql_sql(name, "SELECT SUBSTRING_INDEX(USER(),'@',-1);")?;
        let host = value.trim();
        if host.is_empty() || !host.bytes().all(|b| b.is_ascii_alphanumeric() || b".:-".contains(&b)) {
            return Err(BackendError::CommandFailed("Cannot determine the application host".into()));
        }
        Ok(vec![host.to_owned()])
    }

    fn resolve_trusted_bin(bin: &str) -> String {
        if bin.starts_with('/') {
            return bin.to_string();
        }
        for dir in ["/usr/local/sbin", "/usr/local/bin", "/usr/sbin", "/usr/bin", "/sbin", "/bin"] {
            let candidate = format!("{}/{}", dir, bin);
            if Path::new(&candidate).exists() {
                return candidate;
            }
        }
        bin.to_string()
    }

    fn run_cmd(bin: &str, args: &[&str]) -> BackendResult<String> {
        let resolved = Self::resolve_trusted_bin(bin);
        let out = Command::new(&resolved).args(args).output()?;
        if out.status.success() {
            Ok(String::from_utf8_lossy(&out.stdout).to_string())
        } else {
            Err(BackendError::CommandFailed(
                String::from_utf8_lossy(&out.stderr).to_string(),
            ))
        }
    }

    fn escape_mysql_literal(val: &str) -> BackendResult<String> {
        if val.contains('\0') || val.contains('\n') || val.contains('\r') {
            return Err(BackendError::CommandFailed(
                "Invalid control character in database credential".into(),
            ));
        }
        Ok(val.replace('\\', "\\\\").replace('\'', "\\'"))
    }

    fn run_mysql_sql(&self, name: &str, sql: &str) -> BackendResult<String> {
        let mut child = self.client("mysql", name)?
            .args(["-N", "-B"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        if let Some(mut stdin) = child.stdin.take() {
            stdin.write_all(sql.as_bytes())?;
        }
        let out = child.wait_with_output()?;
        if out.status.success() {
            Ok(String::from_utf8_lossy(&out.stdout).to_string())
        } else {
            Err(BackendError::CommandFailed(
                String::from_utf8_lossy(&out.stderr).to_string(),
            ))
        }
    }

    fn detect_php_version(preferred: &str) -> String {
        let preferred_dir = format!("/etc/php/{}/fpm/pool.d", preferred);
        if Path::new(&preferred_dir).exists() {
            return preferred.to_string();
        }
        // On-demand install if a site requests an uninstalled PHP 8.x version
        if matches!(preferred, "8.2" | "8.3" | "8.4" | "8.5" | "8.6") {
            let fpm = format!("php{}-fpm", preferred);
            let pkg_available = Command::new("apt-cache")
                .args(["show", fpm.as_str()])
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status()
                .map(|s| s.success())
                .unwrap_or(false);
            if pkg_available {
                let mysql = format!("php{}-mysql", preferred);
                let curl = format!("php{}-curl", preferred);
                let gd = format!("php{}-gd", preferred);
                let mb = format!("php{}-mbstring", preferred);
                let xml = format!("php{}-xml", preferred);
                let zip = format!("php{}-zip", preferred);
                let intl = format!("php{}-intl", preferred);
                let bc = format!("php{}-bcmath", preferred);
                let _ = Command::new("apt-get")
                    .env("DEBIAN_FRONTEND", "noninteractive")
                    .args([
                        "install",
                        "-y",
                        "--no-install-recommends",
                        fpm.as_str(),
                        mysql.as_str(),
                        curl.as_str(),
                        gd.as_str(),
                        mb.as_str(),
                        xml.as_str(),
                        zip.as_str(),
                        intl.as_str(),
                        bc.as_str(),
                    ])
                    .status();
                let _ = Self::run_cmd("systemctl", &["enable", "--now", &fpm]);
                if Path::new(&preferred_dir).exists() {
                    return preferred.to_string();
                }
            }
        }
        for ver in ["8.6", "8.5", "8.4", "8.3", "8.2", "8.1", "8.0", "7.4"] {
            if Path::new(&format!("/etc/php/{}/fpm/pool.d", ver)).exists() {
                return ver.to_string();
            }
        }
        preferred.to_string()
    }

    fn ensure_linux_user(site_user: &str) -> BackendResult<()> {
        if Self::run_cmd("id", &["-u", site_user]).is_ok() {
            return Ok(());
        }
        let bin = if Path::new("/usr/sbin/useradd").exists() {
            "/usr/sbin/useradd"
        } else {
            "useradd"
        };
        if Self::run_cmd("getent", &["group", site_user]).is_ok() {
            Self::run_cmd(bin, &["-m", "-s", "/bin/bash", "-g", site_user, site_user])?;
        } else {
            Self::run_cmd(bin, &["-m", "-s", "/bin/bash", "-U", site_user])?;
        }
        Ok(())
    }

    fn chown_site(site_user: &str) {
        let owner = format!("{}:{}", site_user, site_user);
        let home = format!("/home/{}", site_user);
        let _ = Self::run_cmd("chown", &["-R", &owner, &home]);
    }

    fn chown_rel_path(site: &Site, rel: &str) {
        let owner = format!("{}:{}", site.site_user, site.site_user);
        let htdocs = Self::site_htdocs(site);
        let target = if rel.trim().is_empty() {
            htdocs.clone()
        } else {
            match safe_join_path(&htdocs, rel) {
                Ok(p) => p,
                Err(_) => return,
            }
        };
        if let Some(p) = target.to_str() {
            let _ = Self::run_cmd("chown", &["-Rh", &owner, "--", p]);
        }
        // Also fix any newly created intermediate directories between target and htdocs owned by root
        let mut cur = target.parent();
        while let Some(dir) = cur {
            if dir == htdocs.as_path() || !dir.starts_with(&htdocs) {
                break;
            }
            let owned_by_root = fs::symlink_metadata(dir)
                .map(|m| m.uid() == 0)
                .unwrap_or(false);
            if !owned_by_root {
                break;
            }
            if let Some(d) = dir.to_str() {
                let _ = Self::run_cmd("chown", &["-h", &owner, "--", d]);
            }
            cur = dir.parent();
        }
    }

    fn site_htdocs(site: &Site) -> PathBuf {
        PathBuf::from(&site.root_dir)
    }

    fn detect_service_version(svc: &str) -> String {
        let out = if svc == "nginx" {
            Command::new("nginx").arg("-v").output().ok()
        } else if let Some(ver) = svc.strip_prefix("php").and_then(|s| s.strip_suffix("-fpm")) {
            Command::new(format!("php{}", ver))
                .args(["-r", "echo PHP_VERSION;"])
                .output()
                .ok()
        } else if svc == "mariadb" {
            Command::new("mariadb").arg("--version").output().ok()
        } else if svc == "redis-server" {
            Command::new("redis-server").arg("--version").output().ok()
        } else if svc == "varnish" {
            Command::new("varnishd").arg("-V").output().ok()
        } else {
            None
        };

        if let Some(o) = out {
            let combined = format!(
                "{} {}",
                String::from_utf8_lossy(&o.stdout),
                String::from_utf8_lossy(&o.stderr)
            );
            for token in combined.split(|c: char| !c.is_ascii_digit() && c != '.') {
                let t = token.trim_matches('.');
                if t.contains('.') && t.chars().next().map(|c| c.is_ascii_digit()).unwrap_or(false) {
                    return t.to_string();
                }
            }
        }
        if Self::run_cmd("systemctl", &["cat", svc]).is_ok() {
            "installed".to_string()
        } else {
            "not installed".to_string()
        }
    }
}

#[cfg(unix)]
impl SystemBackend for LinuxSystemBackend {
    fn commit_restore(&self, entries: &[crate::models::BackupSiteManifestEntry],
        users: &[crate::backend::RestoredUser]) -> BackendResult<()> {
        self.directory.as_ref().ok_or_else(|| BackendError::CommandFailed("Missing SQL directory".into()))?
            .commit_restore(entries, users)
    }

    fn remote_db_address(&self, name: &str) -> BackendResult<Option<String>> {
        Ok(self.sql_endpoint(name)?.map(|e| format!("{}:{}", e.host, e.port)))
    }

    fn init_restore_site(&self, site: &Site) -> BackendResult<()> {
        let home = PathBuf::from(format!("/home/{}", site.site_user));
        if home.try_exists()? {
            return Err(BackendError::CommandFailed(format!("Existing home for {}", site.site_user)));
        }
        Self::run_cmd("useradd", &["-m", "-U", "-s", "/bin/bash", &site.site_user])?;
        if let Err(error) = self.init_site_filesystem(site) {
            self.delete_site_filesystem(site)?;
            return Err(error);
        }
        Ok(())
    }

    fn create_restore_database(&self, name: &str) -> BackendResult<()> {
        validate_db_name(name)?;
        self.run_mysql_sql(name, &format!("CREATE DATABASE `{name}` CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci;"))?;
        Ok(())
    }

    fn create_restore_user(&self, user: &crate::backend::RestoredUser) -> BackendResult<()> {
        let name = &user.database;
        let username = &user.account.username;
        validate_db_name(name)?;
        validate_db_name(username)?;
        let password = Self::escape_mysql_literal(&user.password)?;
        let hosts = self.account_hosts(name)?;
        let specs = hosts.iter().map(|host| format!("'{username}'@'{host}' IDENTIFIED BY '{password}'"))
            .collect::<Vec<_>>().join(", ");
        self.run_mysql_sql(name, &format!("CREATE USER {specs};"))?;
        let ro = user.account.privilege == crate::models::DbPrivilege::ReadOnly;
        if let Err(e) = self.create_db_user(name, username, &user.password, ro) {
            self.drop_database_user(name, username)?;
            return Err(e);
        }
        Ok(())
    }

    fn on_database_server(&self, id: &str) -> BackendResult<std::sync::Arc<dyn SystemBackend>> {
        let mut scoped = self.clone();
        scoped.destination = Some(id.to_string());
        scoped.sql_endpoint("")?;
        Ok(std::sync::Arc::new(scoped))
    }

    fn dump_database(&self, name: &str, path: &Path) -> BackendResult<()> {
        validate_db_name(name)?;
        let status = self.client("mysqldump", name)?
            .args(["--single-transaction", "--routines", "--triggers", name])
            .stdout(Stdio::from(fs::File::create(path)?)).status()?;
        if !status.success() {
            return Err(BackendError::CommandFailed(format!("Dump failed for {name}: {status}")));
        }
        Ok(())
    }

    fn load_dump(&self, name: &str, path: &Path) -> BackendResult<()> {
        validate_db_name(name)?;
        let status = self.client("mysql", name)?.arg(name)
            .stdin(Stdio::from(fs::File::open(path)?)).status()?;
        if !status.success() {
            return Err(BackendError::CommandFailed(format!("Import failed for {name}: {status}")));
        }
        Ok(())
    }

    fn mode_name(&self) -> &'static str {
        "linux-production"
    }

    fn resolve_php_version(&self, preferred: &str) -> String {
        Self::detect_php_version(preferred)
    }

    fn site_root(&self, site_user: &str, _domain: &str) -> PathBuf {
        PathBuf::from(format!("/home/{}/htdocs", site_user))
    }

    fn init_site_filesystem(&self, site: &Site) -> BackendResult<()> {
        Self::ensure_linux_user(&site.site_user)?;
        let htdocs = Self::site_htdocs(site);
        fs::create_dir_all(&htdocs)?;
        fs::create_dir_all(format!("/home/{}/logs/nginx", site.site_user))?;
        fs::create_dir_all(format!("/home/{}/logs/php", site.site_user))?;

        write_starter_files(site, &htdocs)?;

        // Allow www-data (nginx) to traverse /home/<site_user> immediately without needing nginx restart
        let _ = Self::run_cmd("usermod", &["-aG", &site.site_user, "www-data"]);
        Self::chown_site(&site.site_user);
        let _ = Self::run_cmd("chmod", &["751", &format!("/home/{}", site.site_user)]);
        let _ = Self::run_cmd("chmod", &["755", &htdocs.to_string_lossy()]);

        self.configure_app(site)?;
        self.write_vhost_and_reload(&site.domain, &site.vhost_content)?;
        if site.php_settings.is_some() {
            self.write_php_pool(site)?;
        }
        if site.varnish.enabled {
            self.write_varnish_config(site)?;
        }
        Ok(())
    }

    fn configure_app(&self, site: &Site) -> BackendResult<()> {
        let htdocs = Self::site_htdocs(site);
        // For Node.js / Python sites, register & start a systemd service
        if matches!(site.site_type, SiteType::NodeJs | SiteType::Python) {
            let port = site.app_port.unwrap_or(3000);
            let (exec_cmd, extra_path) = if site.site_type == SiteType::NodeJs {
                let raw_ver = site.runtime_version.as_deref().unwrap_or("22").trim();
                let major = raw_ver.trim_start_matches('v').split('.').next().unwrap_or("22");
                let versioned_bin = format!("/usr/local/bin/node-{}", major);
                let node_dir = format!("/usr/local/nuvra-node/{}/bin", major);
                if !Path::new(&versioned_bin).exists() && matches!(major, "20" | "22" | "24") {
                    let cmd = format!(
                        "arch=$(uname -m); na=linux-x64; [ \"$arch\" = aarch64 ] || [ \"$arch\" = arm64 ] && na=linux-arm64; \
                        td=$(mktemp -d); curl -fsSL -o \"$td/SHASUMS256.txt\" https://nodejs.org/dist/latest-v{m}.x/SHASUMS256.txt && \
                        nt=$(awk \"/${{na}}\\.tar\\.xz$/ {{print \\$2; exit}}\" \"$td/SHASUMS256.txt\"); \
                        if [ -n \"$nt\" ]; then curl -fsSL -o \"$td/$nt\" \"https://nodejs.org/dist/latest-v{m}.x/$nt\" && \
                        (cd \"$td\" && grep \" $nt$\" SHASUMS256.txt | sha256sum -c - >/dev/null 2>&1) && \
                        mkdir -p /usr/local/nuvra-node/{m} && tar -xJf \"$td/$nt\" -C /usr/local/nuvra-node/{m} --strip-components=1 && \
                        ln -sf /usr/local/nuvra-node/{m}/bin/node /usr/local/bin/node-{m} && \
                        ln -sf /usr/local/nuvra-node/{m}/bin/npm /usr/local/bin/npm-{m}; fi; rm -rf \"$td\"",
                        m = major
                    );
                    let _ = Command::new("bash").args(["-c", &cmd]).status();
                }
                let bin = if Path::new(&versioned_bin).exists() {
                    versioned_bin
                } else {
                    "/usr/bin/node".to_string()
                };
                (
                    format!("{} server.js", bin),
                    if Path::new(&node_dir).exists() {
                        format!("Environment=PATH={}:/usr/local/bin:/usr/bin:/bin\n", node_dir)
                    } else {
                        String::new()
                    },
                )
            } else {
                let raw_ver = site.runtime_version.as_deref().unwrap_or("3.14").trim();
                let ver_bin = format!("/usr/bin/python{}", raw_ver);
                let py_bin = if Path::new(&ver_bin).exists() {
                    ver_bin
                } else {
                    "/usr/bin/python3".to_string()
                };
                (format!("{} app.py", py_bin), String::new())
            };
            let mem_max = std::env::var("NUVRA_APP_MEMORY_MAX").unwrap_or_else(|_| "512M".to_string());
            let unit = format!(
                "[Unit]\nDescription=NUVRA App ({domain})\nAfter=network.target\n\n[Service]\nType=simple\nUser={user}\nWorkingDirectory={htdocs}\n{extra_path}Environment=PORT={port}\nExecStart={exec_cmd}\nRestart=always\nMemoryMax={mem_max}\nCPUQuota=100%\nTasksMax=128\nNoNewPrivileges=true\nPrivateTmp=true\nProtectSystem=strict\nReadWritePaths={htdocs}\n\n[Install]\nWantedBy=multi-user.target\n",
                domain = site.domain,
                user = site.site_user,
                htdocs = htdocs.display(),
                extra_path = extra_path,
                port = port,
                exec_cmd = exec_cmd,
                mem_max = mem_max
            );
            let svc_name = format!("nuvra-app-{}", site.site_user);
            fs::write(format!("/etc/systemd/system/{}.service", svc_name), unit)?;
            Self::run_cmd("systemctl", &["daemon-reload"])?;
            if site.enabled {
                Self::run_cmd("systemctl", &["enable", &svc_name])?;
                Self::run_cmd("systemctl", &["restart", &svc_name])?;
                let address = std::net::SocketAddr::from(([127, 0, 0, 1], port));
                let wait = std::time::Duration::from_millis(100);
                for _ in 0..50 {
                    if std::net::TcpStream::connect_timeout(&address, wait).is_ok() {
                        Self::run_cmd("systemctl", &["is-active", &svc_name])?;
                        return Ok(());
                    }
                    std::thread::sleep(wait);
                }
                return Err(BackendError::CommandFailed(format!("App did not start on port {port}")));
            } else {
                Self::run_cmd("systemctl", &["disable", "--now", &svc_name])?;
            }
        }

        Ok(())
    }

    fn delete_site_filesystem(&self, site: &Site) -> BackendResult<()> {
        if site.varnish.enabled {
            let mut disabled = site.clone();
            disabled.varnish.enabled = false;
            self.write_varnish_config(&disabled)?;
        }
        let svc_name = format!("nuvra-app-{}", site.site_user);
        let svc_path = format!("/etc/systemd/system/{}.service", svc_name);
        if Path::new(&svc_path).exists() {
            Self::run_cmd("systemctl", &["disable", "--now", &svc_name])?;
            fs::remove_file(&svc_path)?;
            Self::run_cmd("systemctl", &["daemon-reload"])?;
        }
        let vhost = format!("/etc/nginx/sites-enabled/{}.conf", site.domain);
        if Path::new(&vhost).try_exists()? { fs::remove_file(vhost)?; }
        for ver in ["8.6", "8.5", "8.4", "8.3", "8.2", "8.1", "8.0", "7.4"] {
            let pool_file = format!("/etc/php/{}/fpm/pool.d/{}.conf", ver, site.site_user);
            if Path::new(&pool_file).exists() {
                fs::remove_file(&pool_file)?;
                Self::run_cmd("systemctl", &["reload", &format!("php{}-fpm", ver)])?;
            }
        }
        Self::run_cmd("systemctl", &["reload", "nginx"])?;
        let _ = Self::run_cmd("gpasswd", &["-d", "www-data", &site.site_user]);
        let userdel_bin = if Path::new("/usr/sbin/userdel").exists() {
            "/usr/sbin/userdel"
        } else {
            "userdel"
        };
        if Self::run_cmd("id", &["-u", &site.site_user]).is_ok() {
            Self::run_cmd(userdel_bin, &["-r", "-f", &site.site_user])?;
        }
        if Path::new(&site.root_dir).try_exists()? {
            return Err(BackendError::CommandFailed("Site files still exist after deletion".into()));
        }
        let groupdel_bin = if Path::new("/usr/sbin/groupdel").exists() {
            "/usr/sbin/groupdel"
        } else {
            "groupdel"
        };
        let _ = Self::run_cmd(groupdel_bin, &[&site.site_user]);
        Ok(())
    }

    fn set_site_app_running(&self, site: &Site, enabled: bool) -> BackendResult<()> {
        if matches!(site.site_type, SiteType::NodeJs | SiteType::Python) {
            let svc_name = format!("nuvra-app-{}", site.site_user);
            let svc_path = format!("/etc/systemd/system/{}.service", svc_name);
            if !Path::new(&svc_path).try_exists()? {
                return Err(BackendError::CommandFailed(format!("Missing service {svc_name}")));
            }
            let action = if enabled { "enable" } else { "disable" };
            Self::run_cmd("systemctl", &[action, "--now", &svc_name])?;
        }
        Ok(())
    }

    fn write_vhost_and_reload(&self, domain: &str, content: &str) -> BackendResult<String> {
        let target = PathBuf::from(format!("/etc/nginx/sites-enabled/{}.conf", domain));
        static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let _lock = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let backup = if target.try_exists()? { Some(fs::read(&target)?) } else { None };
        let tmp = target.with_extension("conf.tmp");
        fs::write(&tmp, content)?;
        fs::rename(&tmp, &target)?;
        if let Err(e) = Self::run_cmd("nginx", &["-t"])
            .and_then(|_| Self::run_cmd("systemctl", &["reload", "nginx"])) {
            if let Some(prev) = backup {
                fs::write(&tmp, prev)?;
                fs::rename(&tmp, &target)?;
            } else {
                fs::remove_file(&target)?;
            }
            Self::run_cmd("systemctl", &["reload", "nginx"])
                .map_err(|rollback| BackendError::CommandFailed(format!("{e}. Rollback failed: {rollback}")))?;
            return Err(e);
        }
        Ok("NGINX config validated and reloaded".into())
    }

    fn write_php_pool(&self, site: &Site) -> BackendResult<()> {
        if let Some(php) = &site.php_settings {
            Self::ensure_linux_user(&site.site_user)?;
            let ver = Self::detect_php_version(&php.version);
            let mut adjusted = php.clone();
            adjusted.version = ver.clone();
            let pool = render_php_fpm_pool(&site.site_user, &adjusted);
            let path = format!("/etc/php/{}/fpm/pool.d/{}.conf", ver, site.site_user);
            let old_pool = if Path::new(&path).try_exists()? { Some(fs::read(&path)?) } else { None };
            fs::write(&path, pool)?;
            if let Err(error) = Self::run_cmd(&format!("php-fpm{ver}"), &["-t"]) {
                if let Some(old) = old_pool { fs::write(&path, old)?; } else { fs::remove_file(&path)?; }
                return Err(error);
            }
            let svc = format!("php{}-fpm", ver);
            let sock = format!("/run/php/php{}-fpm-{}.sock", ver, site.site_user);
            let reload_ok = Self::run_cmd("systemctl", &["reload", &svc]).is_ok();
            if reload_ok {
                for _ in 0..15 {
                    if Path::new(&sock).exists() {
                        break;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(50));
                }
            }
            if !reload_ok || !Path::new(&sock).exists() {
                Self::run_cmd("systemctl", &["restart", &svc])?;
                if !Path::new(&sock).exists() {
                    return Err(BackendError::CommandFailed(format!("Missing PHP-FPM socket: {sock}")));
                }
            }
        }
        Ok(())
    }

    fn write_varnish_config(&self, site: &Site) -> BackendResult<()> {
        static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let _lock = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let dir = Path::new("/etc/varnish/sites");
        fs::create_dir_all(dir)?;
        let target = dir.join(format!("{}.vcl", site.domain));
        let default = Path::new("/etc/varnish/default.vcl");
        let old = if default.try_exists()? { Some(fs::read(default)?) } else { None };
        let mut config = String::from("vcl 4.1;\nbackend default { .host = \"127.0.0.1\"; .port = \"8080\"; }\n");
        let mut paths = fs::read_dir(dir)?.map(|e| e.map(|f| f.path())).collect::<Result<Vec<_>, _>>()?;
        paths.sort();
        for path in paths {
            if path != target && path.extension().is_some_and(|s| s == "vcl") {
                let content = fs::read_to_string(path)?;
                if content.starts_with("# Nuvra site ") { config.push_str(&content); }
            }
        }
        let mut rules = String::new();
        if site.varnish.enabled {
            for host in std::iter::once(&site.domain).chain(site.aliases.iter()) {
                rules.push_str(&render_varnish_vcl(host, &site.varnish));
            }
        }
        config.push_str(&rules);
        let tmp = default.with_extension("vcl.tmp");
        fs::write(&tmp, config)?;
        Self::run_cmd("varnishd", &["-C", "-f", "/etc/varnish/default.vcl.tmp"])?;
        fs::rename(&tmp, default)?;
        let result = Self::run_cmd("systemctl", &["reload", "varnish"])
            .and_then(|_| Ok(fs::write(&target, rules)?));
        if let Err(e) = result {
            if let Some(content) = old {
                fs::write(default, content)?;
                Self::run_cmd("systemctl", &["reload", "varnish"])?;
            } else {
                fs::remove_file(default)?;
            }
            return Err(e);
        }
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

    fn refresh_certificate_dates(&self, site: &Site, cert: &mut SslCertificate) -> BackendResult<()> {
        let path = format!("/etc/nginx/ssl/{}/fullchain.pem", site.domain);
        let text = Self::run_cmd("openssl", &["x509", "-in", &path, "-noout", "-dates"])?;
        let parse = |prefix: &str| -> BackendResult<String> {
            let value = text.lines().find_map(|s| s.strip_prefix(prefix))
                .ok_or_else(|| BackendError::CommandFailed("Missing certificate date".into()))?;
            let date = chrono::NaiveDateTime::parse_from_str(value, "%b %e %H:%M:%S %Y GMT")
                .map_err(|e| BackendError::CommandFailed(e.to_string()))?;
            Ok(date.and_utc().to_rfc3339())
        };
        cert.valid_from = parse("notBefore=")?;
        cert.valid_until = parse("notAfter=")?;
        Ok(())
    }

    fn activate_certificate(&self, site: &Site, cert: &mut SslCertificate) -> BackendResult<String> {
        static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let _lock = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let dir = PathBuf::from(format!("/etc/nginx/ssl/{}", site.domain));
        fs::create_dir_all(&dir)?;
        let names = ["fullchain.pem", "privkey.pem"];
        let backup = dir.join(uuid::Uuid::new_v4().to_string());
        fs::create_dir(&backup)?;
        for name in names {
            let path = dir.join(name);
            if path.is_symlink() {
                std::os::unix::fs::symlink(fs::read_link(&path)?, backup.join(name))?;
            } else if path.try_exists()? {
                fs::hard_link(&path, backup.join(name))?;
            }
        }
        let result = (|| {
            if cert.is_letsencrypt {
                let live = PathBuf::from(format!("/etc/letsencrypt/live/{}", site.domain));
                for name in names {
                    let tmp = backup.join("next");
                    std::os::unix::fs::symlink(live.join(name), &tmp)?;
                    fs::rename(tmp, dir.join(name))?;
                }
            } else {
                self.write_ssl_files(&site.domain, &cert.cert_pem, &cert.key_pem, cert.chain_pem.as_deref())?;
            }
            self.refresh_certificate_dates(site, cert)?;
            let chain = dir.join(names[0]);
            let key = dir.join(names[1]);
            let vhost = crate::templates::render_vhost(site, Some((&chain.to_string_lossy(), &key.to_string_lossy())));
            self.write_vhost_and_reload(&site.domain, &vhost)?;
            Ok(vhost)
        })();
        if result.is_err() {
            for name in names {
                let prev = backup.join(name);
                if prev.is_symlink() || prev.try_exists()? {
                    fs::rename(prev, dir.join(name))?;
                } else if dir.join(name).is_symlink() || dir.join(name).try_exists()? {
                    fs::remove_file(dir.join(name))?;
                }
            }
            Self::run_cmd("systemctl", &["reload", "nginx"])?;
        }
        fs::remove_dir_all(backup)?;
        result
    }

    fn issue_letsencrypt_ssl(&self, site: &Site) -> BackendResult<SslCertificate> {
        Self::run_cmd(
            "certbot",
            &[
                "certonly",
                "--nginx",
                "--non-interactive",
                "--agree-tos",
                "--register-unsafely-without-email",
                "--cert-name", &site.domain,
                "--deploy-hook", "nginx -t && systemctl reload nginx",
                "-d",
                &site.domain,
            ],
        )?;
        let le_dir = PathBuf::from(format!("/etc/letsencrypt/live/{}", site.domain));
        let cert_pem = fs::read_to_string(le_dir.join("fullchain.pem"))?;
        let key_pem = fs::read_to_string(le_dir.join("privkey.pem"))?;
        let now = chrono::Utc::now();
        Ok(SslCertificate {
            id: uuid::Uuid::new_v4().to_string(),
            site_id: site.id.clone(),
            issuer: "Let's Encrypt".to_string(),
            valid_from: now.to_rfc3339(),
            valid_until: (now + chrono::Duration::days(90)).to_rfc3339(),
            sans: vec![site.domain.clone()],
            is_letsencrypt: true,
            cert_pem,
            key_pem,
            chain_pem: None,
            created_at: now.to_rfc3339(),
        })
    }

    fn sync_firewall(&self, rules: &[FirewallRule]) -> BackendResult<String> {
        let _ = Self::run_cmd("ufw", &["--force", "reset"]);
        let _ = Self::run_cmd("ufw", &["default", "deny", "incoming"]);
        let _ = Self::run_cmd("ufw", &["default", "allow", "outgoing"]);
        for r in rules.iter().filter(|r| r.enabled) {
            let proto = r.protocol.trim().to_lowercase();
            let port = r.port_range.trim();
            if port.is_empty() {
                continue;
            }
            match r.source_type {
                FirewallSourceType::Anyone => {
                    let rule_spec = if proto == "tcp" || proto == "udp" {
                        format!("{}/{}", port, proto)
                    } else {
                        port.to_string()
                    };
                    let _ = Self::run_cmd("ufw", &["allow", &rule_spec]);
                }
                FirewallSourceType::CustomIp => {
                    let src = r.source_value.trim();
                    if !src.is_empty() {
                        let _ = Self::run_cmd(
                            "ufw",
                            &["allow", "from", src, "to", "any", "port", port, "proto", &proto],
                        );
                    }
                }
                FirewallSourceType::Cloudflare => {
                    for cidr in crate::backend::CLOUDFLARE_IPV4_DEFAULT {
                        let _ = Self::run_cmd(
                            "ufw",
                            &["allow", "from", cidr, "to", "any", "port", port, "proto", &proto],
                        );
                    }
                }
            }
        }
        let _ = Self::run_cmd("ufw", &["--force", "enable"]);
        Ok("UFW rules synchronized".to_string())
    }

    fn get_services_status(&self) -> Vec<ServiceStatus> {
        let candidates = [
            ("nginx", "NGINX Web Server"),
            ("php8.6-fpm", "PHP 8.6 FPM"),
            ("php8.5-fpm", "PHP 8.5 FPM"),
            ("php8.4-fpm", "PHP 8.4 FPM"),
            ("php8.3-fpm", "PHP 8.3 FPM"),
            ("php8.2-fpm", "PHP 8.2 FPM"),
            ("mariadb", "MariaDB Server"),
            ("redis-server", "Redis Cache"),
            ("varnish", "Varnish Cache"),
        ];
        candidates
            .iter()
            .map(|(svc, label)| {
                let active = Self::run_cmd("systemctl", &["is-active", svc])
                    .map(|s| s.trim().to_string())
                    .unwrap_or_else(|_| "inactive".to_string());
                ServiceStatus {
                    name: (*svc).to_string(),
                    display_name: (*label).to_string(),
                    status: active,
                    version: Self::detect_service_version(svc),
                }
            })
            .collect()
    }

    fn restart_service(&self, service_name: &str) -> BackendResult<String> {
        let allowed = [
            "nginx",
            "php8.6-fpm",
            "php8.5-fpm",
            "php8.4-fpm",
            "php8.3-fpm",
            "php8.2-fpm",
            "mariadb",
            "redis-server",
            "varnish",
        ];
        if !allowed.contains(&service_name) {
            return Err(BackendError::CommandFailed(format!(
                "Unsupported service: {}",
                service_name
            )));
        }
        Self::run_cmd("systemctl", &["restart", service_name])?;
        Ok(format!("Restarted {}", service_name))
    }

    fn reboot_server(&self) -> BackendResult<String> {
        Command::new("sh")
            .args(["-c", "sleep 2 && systemctl reboot"])
            .spawn()?;
        Ok("Server rebooting in 2 seconds...".to_string())
    }

    fn run_backup(&self, config: &BackupConfig) -> BackendResult<(u64, String)> {
        crate::backup::run_full_backup(self, config, &[], &[])
    }

    fn test_backup_destination(&self, config: &BackupConfig, target: &str) -> BackendResult<String> {
        crate::backup::test_backup_destination(config, target)
    }

    fn run_full_backup(
        &self,
        config: &BackupConfig,
        sites: &[Site],
        db_records: &[crate::models::Database],
    ) -> BackendResult<(u64, String)> {
        crate::backup::run_full_backup(self, config, sites, db_records)
    }

    fn run_full_backup_with_progress(
        &self,
        config: &BackupConfig,
        sites: &[Site],
        db_records: &[crate::models::Database],
        on_progress: Option<&(dyn Fn(u8, &str) + Send + Sync)>,
    ) -> BackendResult<(u64, String)> {
        crate::backup::run_full_backup_with_progress(self, config, sites, db_records, on_progress)
    }

    fn run_site_backup_with_progress(
        &self,
        config: &BackupConfig,
        site: &Site,
        db_records: &[crate::models::Database],
        remote_ids: &[String],
        include_databases: bool,
        retention_days: u32,
        custom_folder: Option<&str>,
        on_progress: Option<&(dyn Fn(u8, &str) + Send + Sync)>,
    ) -> BackendResult<(u64, String, String)> {
        crate::backup::run_site_backup_with_progress(
            self, config,
            site,
            db_records,
            remote_ids,
            include_databases,
            retention_days,
            custom_folder,
            on_progress,
        )
    }

    fn probe_backup_remotes(
        &self,
        config: &BackupConfig,
    ) -> BackendResult<Vec<crate::models::BackupRemoteStatus>> {
        crate::backup::probe_backup_remotes(config)
    }

    fn list_backup_snapshots(
        &self,
        config: &BackupConfig,
    ) -> BackendResult<Vec<crate::models::BackupSnapshotInfo>> {
        crate::backup::list_backup_snapshots(config)
    }

    fn inspect_backup_snapshot(
        &self,
        config: &BackupConfig,
        source: &str,
        snapshot_name: &str,
    ) -> BackendResult<crate::models::BackupManifest> {
        crate::backup::inspect_backup_snapshot(config, source, snapshot_name)
    }

    fn restore_backup_snapshot(
        &self,
        config: &BackupConfig,
        source: &str,
        snapshot_name: &str,
        target_domains: Option<&[String]>,
        existing: &[Site],
        databases: &[crate::models::Database],
    ) -> BackendResult<Vec<crate::models::BackupSiteManifestEntry>> {
        crate::backup::restore_backup_snapshot(self, config, source, snapshot_name, target_domains, existing, databases)
    }

    fn restore_backup_snapshot_with_progress(
        &self,
        config: &BackupConfig,
        source: &str,
        snapshot_name: &str,
        target_domains: Option<&[String]>,
        existing: &[Site],
        databases: &[crate::models::Database],
        on_progress: Option<&(dyn Fn(u8, &str) + Send + Sync)>,
    ) -> BackendResult<Vec<crate::models::BackupSiteManifestEntry>> {
        crate::backup::restore_backup_snapshot_with_progress(
            self,
            config,
            source,
            snapshot_name,
            target_domains,
            existing,
            databases,
            on_progress,
        )
    }

    fn sync_cloudflare_ips(&self) -> BackendResult<Vec<String>> {
        let ips = fetch_cloudflare_ips_live(Path::new("/etc/nginx/conf.d"))?;
        let _ = Self::run_cmd("systemctl", &["reload", "nginx"]);
        Ok(ips)
    }

    fn reset_permissions(&self, path: &Path, dir_mode: u32, file_mode: u32) -> BackendResult<String> {
        let d_str = format!("{:o}", dir_mode);
        let f_str = format!("{:o}", file_mode);
        let p_str = path.to_string_lossy().to_string();
        let _ = Self::run_cmd("find", &[&p_str, "-type", "d", "-exec", "chmod", &d_str, "{}", "+"]);
        let _ = Self::run_cmd("find", &[&p_str, "-type", "f", "-exec", "chmod", &f_str, "{}", "+"]);
        Ok(format!("Permissions reset under {}", p_str))
    }

    fn apply_panel_settings(&self, settings: &ServerSettings) -> BackendResult<String> {
        let tz = settings.timezone.trim();
        if !tz.is_empty() {
            let _ = Self::run_cmd("timedatectl", &["set-timezone", tz]);
        }

        let vhost_path = Path::new("/etc/nginx/sites-enabled/nuvra-panel.conf");
        if let Some(domain) = settings.custom_domain.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            validate_domain(domain)?;
            let port = std::env::var("NUVRA_PORT").unwrap_or_else(|_| "8443".to_string());
            let conf = format!(
                "server {{\n\
                 \tlisten 80;\n\
                 \tlisten [::]:80;\n\
                 \tserver_name {domain};\n\
                 \tclient_max_body_size 0;\n\
                 \tlocation / {{\n\
                 \t\tproxy_pass http://127.0.0.1:{port};\n\
                 \t\tproxy_http_version 1.1;\n\
                 \t\tproxy_set_header Upgrade $http_upgrade;\n\
                 \t\tproxy_set_header Connection \"upgrade\";\n\
                 \t\tproxy_set_header Host $host;\n\
                 \t\tproxy_set_header X-Real-IP $remote_addr;\n\
                 \t\tproxy_set_header X-Forwarded-For $proxy_add_x_forwarded_for;\n\
                 \t\tproxy_set_header X-Forwarded-Proto $scheme;\n\
                 \t\tproxy_buffering off;\n\
                 \t\tproxy_request_buffering off;\n\
                 \t\tproxy_connect_timeout 60s;\n\
                 \t\tproxy_send_timeout 3600s;\n\
                 \t\tproxy_read_timeout 3600s;\n\
                 \t}}\n\
                 }}\n",
                domain = domain,
                port = port
            );
            fs::write(vhost_path, conf)?;
            Self::run_cmd("nginx", &["-t"])?;
            let _ = Self::run_cmd("systemctl", &["reload", "nginx"]);
            if settings.custom_domain_ssl {
                Self::run_cmd(
                    "certbot",
                    &[
                        "--nginx",
                        "--non-interactive",
                        "--agree-tos",
                        "--register-unsafely-without-email",
                        "--redirect",
                        "-d",
                        domain,
                    ],
                )?;
            }
            Ok(format!("Panel domain '{}' configured", domain))
        } else {
            if vhost_path.exists() {
                let _ = fs::remove_file(vhost_path);
                let _ = Self::run_cmd("systemctl", &["reload", "nginx"]);
            }
            Ok("Panel settings applied".to_string())
        }
    }

    fn test_db_server(&self, host: &str, port: u16, user: &str, password: &str) -> BackendResult<String> {
        let port_str = port.to_string();
        let mut cmd = Command::new("mysql");
        if !password.is_empty() {
            cmd.env("MYSQL_PWD", password);
        }
        let out = cmd
            .args([
                "--connect-timeout=5",
                "-h",
                host,
                "-P",
                &port_str,
                "-u",
                user,
                "-N",
                "-B",
                "-e",
                "SELECT VERSION();",
            ])
            .output()?;
        if out.status.success() {
            let ver = String::from_utf8_lossy(&out.stdout).trim().to_string();
            Ok(format!("Connected ({})", if ver.is_empty() { "OK" } else { &ver }))
        } else {
            Err(BackendError::CommandFailed(
                String::from_utf8_lossy(&out.stderr).trim().to_string(),
            ))
        }
    }

    fn read_site_log(&self, site: &Site, log_type: &str, filter: Option<&str>) -> BackendResult<String> {
        let path = match log_type {
            "nginx_access" => PathBuf::from(format!("/home/{}/logs/nginx/access.log", site.site_user)),
            "nginx_error" => PathBuf::from(format!("/home/{}/logs/nginx/error.log", site.site_user)),
            "php_error" => PathBuf::from(format!("/home/{}/logs/php/error.log", site.site_user)),
            _ => PathBuf::from(format!("/home/{}/logs/nginx/access.log", site.site_user)),
        };
        fs_read_log(&path, filter)
    }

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
    ) -> BackendResult<String> {
        self.install_wordpress_with_mode(
            site,
            db_name,
            db_user,
            db_pass,
            wp_title,
            wp_admin_user,
            wp_admin_pass,
            wp_admin_email,
            None,
        )
    }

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
        wp_multisite: Option<&str>,
    ) -> BackendResult<String> {
        let htdocs = Self::site_htdocs(site);
        let cache_dir = self.data_dir.join("cache");
        wordpress::download_and_extract_wordpress(&htdocs, &cache_dir)?;

        let placeholder = htdocs.join("index.html");
        if placeholder.exists() {
            let _ = fs::remove_file(placeholder);
        }

        let wp_config = wordpress::generate_wp_config(db_name, db_user, db_pass, "127.0.0.1");
        fs::write(htdocs.join("wp-config.php"), wp_config)?;

        // If WP-CLI (`wp`) is installed on the server, complete `wp core install` or `multisite-install` automatically
        let htdocs_str = htdocs.to_string_lossy().to_string();
        let url = format!("http://{}", site.domain);
        if Path::new("/usr/local/bin/wp").exists() || Path::new("/usr/bin/wp").exists() {
            let path_arg = format!("--path={}", htdocs_str);
            let url_arg = format!("--url={}", url);
            let title_arg = format!("--title={}", wp_title);
            let user_arg = format!("--admin_user={}", wp_admin_user);
            let pass_arg = format!("--admin_password={}", wp_admin_pass);
            let email_arg = format!("--admin_email={}", wp_admin_email);

            match wp_multisite {
                Some("subdirectory") => {
                    Self::run_cmd(
                        "wp",
                        &[
                            "core",
                            "multisite-install",
                            &path_arg,
                            &url_arg,
                            &title_arg,
                            &user_arg,
                            &pass_arg,
                            &email_arg,
                            "--skip-email",
                            "--allow-root",
                        ],
                    )?;
                }
                Some("subdomain") => {
                    Self::run_cmd(
                        "wp",
                        &[
                            "core",
                            "multisite-install",
                            "--subdomains",
                            &path_arg,
                            &url_arg,
                            &title_arg,
                            &user_arg,
                            &pass_arg,
                            &email_arg,
                            "--skip-email",
                            "--allow-root",
                        ],
                    )?;
                }
                _ => {
                    Self::run_cmd(
                        "wp",
                        &[
                            "core",
                            "install",
                            &path_arg,
                            &url_arg,
                            &title_arg,
                            &user_arg,
                            &pass_arg,
                            &email_arg,
                            "--skip-email",
                            "--skip-plugins",
                            "--skip-themes",
                            "--allow-root",
                        ],
                    )?;
                }
            }
        }
        Self::chown_site(&site.site_user);

        Ok(format!("WordPress installed at {}", htdocs_str))
    }

    fn reinit_wordpress_db(&self, site: &Site, db_name: &str, db_user: &str, db_pass: &str) -> BackendResult<()> {
        let htdocs = Self::site_htdocs(site);
        if !htdocs.join("wp-settings.php").exists() {
            let cache_dir = self.data_dir.join("cache");
            wordpress::download_and_extract_wordpress(&htdocs, &cache_dir)?;
        }
        let _ = fs::remove_file(htdocs.join(".maintenance"));
        let _ = fs::remove_file(htdocs.join("wp-content/object-cache.php"));
        let wp_config = wordpress::generate_wp_config(db_name, db_user, db_pass,
            &self.sql_endpoint(db_name)?.map(|e| format!("{}:{}", e.host, e.port)).unwrap_or_else(|| "127.0.0.1".into()));
        fs::write(htdocs.join("wp-config.php"), wp_config)?;
        let htdocs_str = htdocs.to_string_lossy().to_string();
        if Path::new("/usr/local/bin/wp").exists() || Path::new("/usr/bin/wp").exists() {
            let path_arg = format!("--path={}", htdocs_str);
            let url = format!("http://{}", site.domain);
            let title = site.wp_title.as_deref().unwrap_or(&site.domain);
            let admin_email = format!("admin@{}", site.domain);
            Self::run_cmd(
                "wp",
                &[
                    "core",
                    "install",
                    &path_arg,
                    &format!("--url={}", url),
                    &format!("--title={}", title),
                    &format!("--admin_user={}", site.site_user),
                    &format!("--admin_password={}", db_pass),
                    &format!("--admin_email={}", admin_email),
                    "--skip-email",
                    "--skip-plugins",
                    "--skip-themes",
                    "--allow-root",
                ],
            )?;
        }
        Self::chown_site(&site.site_user);
        Ok(())
    }

    fn create_db_and_user(&self, db_name: &str, db_user: Option<&str>, db_pass: Option<&str>) -> BackendResult<String> {
        validate_db_name(db_name)?;
        let mut sql = format!("CREATE DATABASE IF NOT EXISTS `{}` CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci;\n", db_name);
        if let (Some(u), Some(p)) = (db_user, db_pass) {
            if !u.is_empty() {
                validate_db_name(u)?;
                let escaped_p = Self::escape_mysql_literal(p)?;
                for host in self.account_hosts(db_name)? {
                    sql.push_str(&format!(
                        "CREATE USER IF NOT EXISTS '{u}'@'{host}' IDENTIFIED BY '{escaped_p}';\n\
                         GRANT ALL PRIVILEGES ON `{db_name}`.* TO '{u}'@'{host}';\n"));
                }
            }
        }
        self.run_mysql_sql(db_name, &sql)?;
        Ok(format!("Created MariaDB/MySQL database '{}'", db_name))
    }

    fn drop_db(&self, db_name: &str) -> BackendResult<String> {
        validate_db_name(db_name)?;
        let sql = format!("DROP DATABASE IF EXISTS `{}`;\n", db_name);
        self.run_mysql_sql(db_name, &sql)?;
        Ok(format!("Dropped database '{}'", db_name))
    }

    fn create_db_user(&self, db_name: &str, db_user: &str, db_pass: &str, read_only: bool) -> BackendResult<String> {
        validate_db_name(db_name)?;
        validate_db_name(db_user)?;
        let privs = if read_only { "SELECT" } else { "ALL PRIVILEGES" };
        let escaped_p = Self::escape_mysql_literal(db_pass)?;
        let mut sql = String::new();
        for host in self.account_hosts(db_name)? {
            sql.push_str(&format!(
                "CREATE USER IF NOT EXISTS '{db_user}'@'{host}' IDENTIFIED BY '{escaped_p}';\n\
                 GRANT {privs} ON `{db_name}`.* TO '{db_user}'@'{host}';\n"));
        }
        self.run_mysql_sql(db_name, &sql)?;
        Ok(format!("Granted {} to '{}' on '{}'", privs, db_user, db_name))
    }

    fn drop_db_user(&self, db_user: &str) -> BackendResult<String> {
        self.drop_database_user("", db_user)
    }

    fn drop_database_user(&self, db_name: &str, db_user: &str) -> BackendResult<String> {
        validate_db_name(db_user)?;
        for host in self.account_hosts(db_name)? {
            self.run_mysql_sql(db_name, &format!("DROP USER IF EXISTS '{db_user}'@'{host}';"))?;
        }
        Ok(format!("Dropped DB user '{db_user}'"))
    }

    fn create_pma_sso_session(&self, db_name: &str, read_only: bool) -> BackendResult<Option<(String, String)>> {
        validate_db_name(db_name)?;
        if self.sql_endpoint(db_name)?.is_some() {
            return Err(BackendError::CommandFailed("phpMyAdmin on this panel supports local databases only".into()));
        }
        // Prune expired SSO users older than 30 minutes
        static PMA_SSO_USERS: std::sync::OnceLock<std::sync::Mutex<Vec<(String, std::time::Instant)>>> =
            std::sync::OnceLock::new();
        let store = PMA_SSO_USERS.get_or_init(|| std::sync::Mutex::new(Vec::new()));
        let mut stale = Vec::new();
        if let Ok(mut guard) = store.lock() {
            let now = std::time::Instant::now();
            guard.retain(|(u, created)| {
                if now.duration_since(*created).as_secs() >= 1800 {
                    stale.push(u.clone());
                    false
                } else {
                    true
                }
            });
        }
        for old_u in stale {
            let _ = self.drop_db_user(&old_u);
        }

        let suffix = &uuid::Uuid::new_v4().simple().to_string()[..10];
        let sso_user = format!("nuvra_sso_{}", suffix);
        let sso_pass = uuid::Uuid::new_v4().simple().to_string();
        let privs = if read_only { "SELECT" } else { "ALL PRIVILEGES" };
        let sql = format!(
            "CREATE USER IF NOT EXISTS '{u}'@'127.0.0.1' IDENTIFIED BY '{p}';\n\
             CREATE USER IF NOT EXISTS '{u}'@'localhost' IDENTIFIED BY '{p}';\n\
             GRANT {privs} ON `{db}`.* TO '{u}'@'127.0.0.1';\n\
             GRANT {privs} ON `{db}`.* TO '{u}'@'localhost';\n\
             FLUSH PRIVILEGES;\n",
            u = sso_user,
            p = sso_pass,
            privs = privs,
            db = db_name
        );
        self.run_mysql_sql(db_name, &sql)?;
        if let Ok(mut guard) = store.lock() {
            guard.push((sso_user.clone(), std::time::Instant::now()));
        }
        Ok(Some((sso_user, sso_pass)))
    }

    fn export_db(&self, db_name: &str, dest_path: &Path) -> BackendResult<String> {
        validate_db_name(db_name)?;
        let out_file = fs::File::create(dest_path)?;
        let out = self.client("mysqldump", db_name)?
            .args(["--single-transaction", db_name])
            .stdout(Stdio::from(out_file))
            .stderr(Stdio::piped())
            .output()?;
        if !out.status.success() {
            let _ = fs::remove_file(dest_path);
            return Err(BackendError::CommandFailed(
                String::from_utf8_lossy(&out.stderr).to_string(),
            ));
        }
        let size = fs::metadata(dest_path).map(|m| m.len()).unwrap_or(0);
        if size <= 2 * 1024 * 1024 {
            Ok(fs::read_to_string(dest_path).unwrap_or_default())
        } else {
            Ok(format!(
                "-- Exported '{}' ({} bytes) to {}. Download it from File Manager.\n",
                db_name,
                size,
                dest_path.display()
            ))
        }
    }

    fn import_db(&self, db_name: &str, src_path: &Path) -> BackendResult<String> {
        self.import_db_with_progress(db_name, src_path, None)
    }

    fn import_db_with_progress(
        &self,
        db_name: &str,
        src_path: &Path,
        on_progress: Option<&(dyn Fn(u8, &str) + Send + Sync)>,
    ) -> BackendResult<String> {
        validate_db_name(db_name)?;
        let meta = fs::metadata(src_path)?;
        let file_size = meta.len().max(1);
        let name_lower = src_path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();

        if let Some(cb) = on_progress {
            cb(1, "Preparing MariaDB session for large import...");
        }
        let mut child = self.client("mysql", db_name)?
            .args([
                "--max_allowed_packet=512M",
                "--default-character-set=utf8mb4",
                "--init-command=SET SESSION sql_mode='NO_AUTO_VALUE_ON_ZERO'; SET SESSION foreign_key_checks=0; SET SESSION unique_checks=0;",
                db_name,
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()?;

        let stderr_pipe = child.stderr.take();
        let stderr_thread = std::thread::spawn(move || {
            let mut buf = String::new();
            if let Some(mut err) = stderr_pipe {
                let _ = err.read_to_string(&mut buf);
            }
            buf
        });

        let write_result: BackendResult<()> = (|| {
            let stdin = child
                .stdin
                .take()
                .ok_or_else(|| BackendError::CommandFailed("Failed to open mysql stdin".into()))?;
            let mut writer = BufWriter::with_capacity(256 * 1024, stdin);
            writer.write_all(
                b"SET SESSION sql_mode='NO_AUTO_VALUE_ON_ZERO';\nSET SESSION foreign_key_checks=0;\nSET SESSION unique_checks=0;\n",
            )?;

            fn stream_sql_lines<R: Read>(
                reader: R,
                writer: &mut BufWriter<std::process::ChildStdin>,
                total_hint: u64,
                on_progress: Option<&(dyn Fn(u8, &str) + Send + Sync)>,
            ) -> BackendResult<()> {
                let mut buf_reader = BufReader::with_capacity(256 * 1024, reader);
                let mut line = Vec::with_capacity(8192);
                let mut processed: u64 = 0;
                let mut last_pct: u8 = 1;
                loop {
                    line.clear();
                    let n = buf_reader.read_until(b'\n', &mut line)?;
                    if n == 0 {
                        break;
                    }
                    processed = processed.saturating_add(n as u64);

                    let needs_norm = line.windows(5).any(|w| w == b"0900_")
                        || line.windows(11).any(|w| w == b"GTID_PURGED")
                        || line.windows(6).any(|w| w == b"999999");

                    if needs_norm {
                        let s = String::from_utf8_lossy(&line);
                        let trimmed = s.trim_start();
                        if trimmed.starts_with("SET @@GLOBAL.GTID_PURGED")
                            || trimmed.starts_with("SET @@SESSION.SQL_LOG_BIN")
                        {
                            continue;
                        }
                        let normalized = s
                            .replace("utf8mb4_0900_ai_ci", "utf8mb4_unicode_ci")
                            .replace("utf8mb4_0900_as_ci", "utf8mb4_unicode_ci")
                            .replace("utf8mb4_0900_as_cs", "utf8mb4_bin")
                            .replace("utf8mb3_0900_ai_ci", "utf8_unicode_ci")
                            .replace("/*M!999999\\- enable the sandbox mode */", "");
                        writer.write_all(normalized.as_bytes())?;
                    } else {
                        writer.write_all(&line)?;
                    }

                    if let Some(cb) = on_progress {
                        let pct = ((processed.saturating_mul(95)) / total_hint.max(1)).clamp(2, 97) as u8;
                        if pct > last_pct {
                            last_pct = pct;
                            cb(pct, &format!("Importing SQL... ({:.1} MB processed)", processed as f64 / (1024.0 * 1024.0)));
                        }
                    }
                }
                Ok(())
            }

            if name_lower.ends_with(".zip") {
                let f = fs::File::open(src_path)?;
                let mut archive = zip::ZipArchive::new(f)
                    .map_err(|e| BackendError::Archive(format!("Invalid zip archive: {}", e)))?;
                let mut sql_idx: Option<(usize, u64)> = None;
                for i in 0..archive.len() {
                    let entry = archive
                        .by_index(i)
                        .map_err(|e| BackendError::Archive(e.to_string()))?;
                    if !entry.is_dir() && entry.name().to_ascii_lowercase().ends_with(".sql") {
                        sql_idx = Some((i, entry.size().max(1)));
                        break;
                    }
                }
                let (idx, uncomp_size) = sql_idx.ok_or_else(|| {
                    BackendError::Archive("No .sql file found inside the zip archive".into())
                })?;
                let entry = archive
                    .by_index(idx)
                    .map_err(|e| BackendError::Archive(e.to_string()))?;
                stream_sql_lines(entry, &mut writer, uncomp_size, on_progress)?;
            } else if name_lower.ends_with(".gz") {
                let f = fs::File::open(src_path)?;
                let dec = flate2::read::GzDecoder::new(f);
                // Compressed gzip is typically ~4-6x smaller than raw SQL
                stream_sql_lines(dec, &mut writer, file_size.saturating_mul(5), on_progress)?;
            } else {
                let f = fs::File::open(src_path)?;
                stream_sql_lines(f, &mut writer, file_size, on_progress)?;
            }

            writer.flush()?;
            Ok(())
        })();

        let status = child.wait()?;
        let stderr_msg = stderr_thread.join().unwrap_or_default();

        write_result?;
        if !status.success() {
            let msg = if stderr_msg.trim().is_empty() {
                format!("mysql exited with status {}", status)
            } else {
                stderr_msg.trim().to_string()
            };
            return Err(BackendError::CommandFailed(msg));
        }
        if let Some(cb) = on_progress {
            cb(100, &format!("Imported into '{}'", db_name));
        }
        Ok(format!("Imported {} into {}", src_path.display(), db_name))
    }

    fn write_ssl_files(
        &self,
        domain: &str,
        cert_pem: &str,
        key_pem: &str,
        chain_pem: Option<&str>,
    ) -> BackendResult<(String, String)> {
        let dir = PathBuf::from(format!("/etc/nginx/ssl/{}", domain));
        fs::create_dir_all(&dir)?;
        let cert_path = dir.join("fullchain.pem");
        let key_path = dir.join("privkey.pem");
        let full = match chain_pem {
            Some(c) if !c.trim().is_empty() => format!("{}\n{}\n", cert_pem.trim(), c.trim()),
            _ => format!("{}\n", cert_pem.trim()),
        };
        use std::os::unix::fs::OpenOptionsExt;
        for (path, data) in [(&cert_path, full.as_bytes()), (&key_path, key_pem.as_bytes())] {
            let tmp = dir.join(uuid::Uuid::new_v4().to_string());
            let mut f = fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&tmp)?;
            f.write_all(data)?;
            fs::rename(tmp, path)?;
        }
        Ok((
            cert_path.to_string_lossy().to_string(),
            key_path.to_string_lossy().to_string(),
        ))
    }

    fn write_htpasswd(&self, site: &Site, user: &str, password_hash: &str) -> BackendResult<()> {
        let path = format!("/home/{}/.htpasswd", site.site_user);
        fs::write(&path, format!("{}:{}\n", user, password_hash))?;
        let _ = Self::run_cmd("chgrp", &["www-data", &path]);
        let _ = fs::set_permissions(&path, fs::Permissions::from_mode(0o640));
        Ok(())
    }

    fn hash_htpasswd(&self, password: &str) -> BackendResult<String> {
        let mut child = Command::new("openssl")
            .args(["passwd", "-6", "-stdin"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        if let Some(mut stdin) = child.stdin.take() {
            stdin.write_all(format!("{}\n", password).as_bytes())?;
        }
        let out = child.wait_with_output()?;
        if out.status.success() {
            Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
        } else {
            Err(BackendError::CommandFailed(
                String::from_utf8_lossy(&out.stderr).trim().to_string(),
            ))
        }
    }

    fn sync_ssh_keys(&self, site: &Site, keys: &[String]) -> BackendResult<()> {
        let ssh_dir = PathBuf::from(format!("/home/{}/.ssh", site.site_user));
        fs::create_dir_all(&ssh_dir)?;
        let _ = fs::set_permissions(&ssh_dir, fs::Permissions::from_mode(0o700));
        let auth_keys = ssh_dir.join("authorized_keys");
        fs::write(&auth_keys, format!("{}\n", keys.join("\n")))?;
        let _ = fs::set_permissions(&auth_keys, fs::Permissions::from_mode(0o600));
        Self::chown_site(&site.site_user);
        Ok(())
    }

    fn create_os_ssh_user(&self, site_user: &str, username: &str, password: &str, home_dir: &str) -> BackendResult<()> {
        validate_username(username)?;
        if Self::run_cmd("id", &["-u", username]).is_err() {
            let bin = if Path::new("/usr/sbin/useradd").exists() { "/usr/sbin/useradd" } else { "useradd" };
            Self::run_cmd(bin, &["-m", "-d", home_dir, "-s", "/bin/bash", "-G", site_user, username])?;
        }
        let mut chp = Command::new(if Path::new("/usr/sbin/chpasswd").exists() { "/usr/sbin/chpasswd" } else { "chpasswd" })
            .stdin(Stdio::piped())
            .spawn()?;
        if let Some(mut stdin) = chp.stdin.take() {
            let _ = stdin.write_all(format!("{}:{}\n", username, password).as_bytes());
        }
        let _ = chp.wait();
        let _ = Self::run_cmd("chmod", &["-R", "g+rwX", home_dir]);
        Ok(())
    }

    fn create_os_ftp_user(&self, site_user: &str, username: &str, password: &str, home_dir: &str) -> BackendResult<()> {
        validate_username(username)?;
        fs::create_dir_all(home_dir)?;
        if Self::run_cmd("id", &["-u", username]).is_err() {
            let bin = if Path::new("/usr/sbin/useradd").exists() { "/usr/sbin/useradd" } else { "useradd" };
            Self::run_cmd(bin, &["-M", "-d", home_dir, "-s", "/usr/sbin/nologin", "-G", site_user, username])?;
        }
        let mut chp = Command::new(if Path::new("/usr/sbin/chpasswd").exists() { "/usr/sbin/chpasswd" } else { "chpasswd" })
            .stdin(Stdio::piped())
            .spawn()?;
        if let Some(mut stdin) = chp.stdin.take() {
            let _ = stdin.write_all(format!("{}:{}\n", username, password).as_bytes());
        }
        let _ = chp.wait();
        let _ = Self::run_cmd("chmod", &["-R", "g+rwX", home_dir]);
        Ok(())
    }

    fn delete_os_user(&self, username: &str) -> BackendResult<()> {
        if Self::run_cmd("id", &["-u", username]).is_ok() {
            let bin = if Path::new("/usr/sbin/userdel").exists() { "/usr/sbin/userdel" } else { "userdel" };
            let _ = Self::run_cmd(bin, &[username]);
        }
        Ok(())
    }

    fn sync_crons(&self, site: &Site, crons: &[CronJob]) -> BackendResult<()> {
        let content: String = crons
            .iter()
            .filter(|c| c.enabled)
            .map(|c| format!("{} {}\n", c.schedule, c.command))
            .collect();
        let mut child = Command::new("crontab")
            .args(["-u", &site.site_user, "-"])
            .stdin(Stdio::piped())
            .spawn()?;
        if let Some(mut stdin) = child.stdin.take() {
            stdin.write_all(content.as_bytes())?;
        }
        if !child.wait()?.success() {
            return Err(BackendError::CommandFailed("Failed to install crontab".into()));
        }
        Ok(())
    }

    fn list_files(&self, site: &Site, rel: &str) -> BackendResult<Vec<FileEntry>> {
        fs_list_files(&Self::site_htdocs(site), rel)
    }
    fn read_file(&self, site: &Site, rel: &str) -> BackendResult<String> {
        fs_read_file(&Self::site_htdocs(site), rel)
    }
    fn read_file_bytes(&self, site: &Site, rel: &str) -> BackendResult<Vec<u8>> {
        fs_read_file_bytes(&Self::site_htdocs(site), rel)
    }
    fn write_file(&self, site: &Site, rel: &str, content: &[u8]) -> BackendResult<()> {
        fs_write_file(&Self::site_htdocs(site), rel, content)?;
        Self::chown_rel_path(site, rel);
        Ok(())
    }
    fn mkdir(&self, site: &Site, rel: &str) -> BackendResult<()> {
        fs_mkdir(&Self::site_htdocs(site), rel)?;
        Self::chown_rel_path(site, rel);
        Ok(())
    }
    fn delete_path(&self, site: &Site, rel: &str) -> BackendResult<()> {
        fs_delete_path(&Self::site_htdocs(site), rel)
    }
    fn rename_path(&self, site: &Site, from_rel: &str, to_rel: &str) -> BackendResult<()> {
        fs_rename_path(&Self::site_htdocs(site), from_rel, to_rel)
    }
    fn copy_path(&self, site: &Site, from_rel: &str, to_rel: &str) -> BackendResult<()> {
        fs_copy_path(&Self::site_htdocs(site), from_rel, to_rel)?;
        Self::chown_rel_path(site, to_rel);
        Ok(())
    }
    fn chmod_path(&self, site: &Site, rel: &str, mode: u32, recursive: bool) -> BackendResult<()> {
        fs_chmod_path(&Self::site_htdocs(site), rel, mode, recursive)
    }
    fn compress_paths(&self, site: &Site, rel_paths: &[String], dest_rel: &str, format: &str) -> BackendResult<()> {
        fs_compress_paths(&Self::site_htdocs(site), rel_paths, dest_rel, format)?;
        Self::chown_rel_path(site, dest_rel);
        Ok(())
    }
    fn extract_archive(&self, site: &Site, archive_rel: &str, dest_rel: &str) -> BackendResult<()> {
        fs_extract_archive(&Self::site_htdocs(site), archive_rel, dest_rel)?;
        Self::chown_rel_path(site, dest_rel);
        Ok(())
    }
    fn fix_file_ownership(&self, site: &Site, rel: &str) -> BackendResult<()> {
        Self::chown_rel_path(site, rel);
        Ok(())
    }
}
