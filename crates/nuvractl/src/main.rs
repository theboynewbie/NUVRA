use chrono::Utc;
use clap::{Parser, Subcommand};
use nuvra_core::models::*;
use nuvra_core::templates::render_vhost;
use nuvra_core::{create_backend, SystemBackend};
use nuvra_db::Db;
use std::path::PathBuf;
use std::sync::Arc;
use uuid::Uuid;

#[derive(Parser)]
#[command(name = "nuvractl", about = "NUVRA Server Control Panel CLI", version)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    #[command(name = "user:list")]
    UserList,
    #[command(name = "user:add")]
    UserAdd {
        #[arg(long = "userName")]
        username: String,
        #[arg(long)]
        email: String,
        #[arg(long = "firstName", default_value = "User")]
        first_name: String,
        #[arg(long = "lastName", default_value = "NUVRA")]
        last_name: String,
        #[arg(long)]
        password: String,
        #[arg(long, default_value = "user")]
        role: String,
        #[arg(long, default_value = "UTC")]
        timezone: String,
    },
    #[command(name = "user:delete")]
    UserDelete {
        #[arg(long = "userName")]
        username: String,
    },
    #[command(name = "user:reset-password")]
    UserResetPassword {
        #[arg(long = "userName")]
        username: String,
        #[arg(long)]
        password: String,
    },
    #[command(name = "user:reset-mfa")]
    UserResetMfa {
        #[arg(long = "userName")]
        username: String,
    },
    #[command(name = "site:add:wordpress")]
    SiteAddWordpress {
        #[arg(long = "domainName")]
        domain: String,
        #[arg(long = "siteTitle", default_value = "My WordPress Site")]
        title: String,
        #[arg(long = "siteUser")]
        site_user: String,
        #[arg(long = "siteUserPassword")]
        site_user_password: String,
    },
    #[command(name = "site:add:php")]
    SiteAddPhp {
        #[arg(long = "domainName")]
        domain: String,
        #[arg(long = "phpVersion", default_value = "8.4")]
        php_version: String,
        #[arg(long = "vhostTemplate", default_value = "Generic")]
        vhost_template: String,
        #[arg(long = "siteUser")]
        site_user: String,
        #[arg(long = "siteUserPassword")]
        site_user_password: String,
    },
    #[command(name = "site:add:nodejs")]
    SiteAddNodejs {
        #[arg(long = "domainName")]
        domain: String,
        #[arg(long = "nodejsVersion", default_value = "22")]
        nodejs_version: String,
        #[arg(long = "appPort", default_value_t = 3000)]
        app_port: u16,
        #[arg(long = "siteUser")]
        site_user: String,
        #[arg(long = "siteUserPassword")]
        site_user_password: String,
    },
    #[command(name = "site:add:python")]
    SiteAddPython {
        #[arg(long = "domainName")]
        domain: String,
        #[arg(long = "pythonVersion", default_value = "3.12")]
        python_version: String,
        #[arg(long = "appPort", default_value_t = 8000)]
        app_port: u16,
        #[arg(long = "siteUser")]
        site_user: String,
        #[arg(long = "siteUserPassword")]
        site_user_password: String,
    },
    #[command(name = "site:add:static")]
    SiteAddStatic {
        #[arg(long = "domainName")]
        domain: String,
        #[arg(long = "siteUser")]
        site_user: String,
        #[arg(long = "siteUserPassword")]
        site_user_password: String,
    },
    #[command(name = "site:add:reverse-proxy")]
    SiteAddReverseProxy {
        #[arg(long = "domainName")]
        domain: String,
        #[arg(long = "reverseProxyUrl")]
        reverse_proxy_url: String,
        #[arg(long = "siteUser")]
        site_user: String,
        #[arg(long = "siteUserPassword")]
        site_user_password: String,
    },
    #[command(name = "site:delete")]
    SiteDelete {
        #[arg(long = "domainName")]
        domain: String,
    },
    #[command(name = "site:install:certificate")]
    SiteInstallCert {
        #[arg(long = "domainName")]
        domain: String,
    },
    #[command(name = "db:add")]
    DbAdd {
        #[arg(long = "domainName")]
        domain: String,
        #[arg(long = "databaseName")]
        database_name: String,
        #[arg(long = "databaseUserName")]
        db_user: String,
        #[arg(long = "databaseUserPassword")]
        db_password: String,
    },
    #[command(name = "db:delete")]
    DbDelete {
        #[arg(long = "databaseName")]
        database_name: String,
    },
    #[command(name = "db:export")]
    DbExport {
        #[arg(long = "databaseName")]
        database_name: String,
        #[arg(long)]
        file: String,
    },
    #[command(name = "db:import")]
    DbImport {
        #[arg(long = "databaseName")]
        database_name: String,
        #[arg(long)]
        file: String,
    },
    #[command(name = "db:backup")]
    DbBackup {
        #[arg(long = "databaseName")]
        database_name: String,
    },
    #[command(name = "db:show:master-credentials")]
    DbShowMasterCredentials {
        #[arg(long)]
        reveal: bool,
    },
    #[command(name = "system:permissions:reset")]
    SystemPermissionsReset {
        #[arg(long, default_value_t = 770)]
        directories: u32,
        #[arg(long, default_value_t = 660)]
        files: u32,
        #[arg(long, default_value = ".")]
        path: String,
    },
    #[command(name = "cloudflare:update:ips")]
    CloudflareUpdateIps,
    #[command(name = "panel:enable:basic-auth")]
    PanelEnableBasicAuth {
        #[arg(long = "userName")]
        username: String,
        #[arg(long)]
        password: String,
    },
    #[command(name = "panel:disable:basic-auth")]
    PanelDisableBasicAuth,
    #[command(name = "varnish-cache:purge")]
    VarnishCachePurge {
        #[arg(long = "domainName", default_value = "all")]
        domain: String,
        #[arg(long, default_value = "all")]
        purge: String,
    },
}

fn create_site_cli(
    db: &Db,
    backend: &Arc<dyn SystemBackend>,
    domain: String,
    site_type: SiteType,
    vhost_template: VhostTemplate,
    site_user: String,
    site_user_password: String,
    php_settings: Option<PhpSettings>,
    runtime_version: Option<String>,
    app_port: Option<u16>,
    proxy_url: Option<String>,
    wp_title: Option<String>,
) -> Result<(), String> {
    nuvra_core::validation::validate_domain(&domain).map_err(|e| e.to_string())?;
    nuvra_core::validation::validate_username(&site_user).map_err(|e| e.to_string())?;
    if let Some(ref p_url) = proxy_url {
        if !p_url.trim().is_empty() {
            nuvra_core::validation::validate_proxy_url(p_url).map_err(|e| e.to_string())?;
        }
    }
    let root_dir = backend.site_root(&site_user, &domain).to_string_lossy().to_string();
    let now = Utc::now().to_rfc3339();
    let mut site = Site {
        id: Uuid::new_v4().to_string(),
        domain: domain.clone(),
        aliases: vec![],
        site_type: site_type.clone(),
        vhost_template,
        site_user,
        root_dir,
        app_port,
        proxy_url,
        runtime_version,
        enabled: true,
        pagespeed_enabled: false,
        http3_enabled: false,
        php_settings,
        security: SiteSecurity::default(),
        varnish: VarnishConfig {
            enabled: site_type == SiteType::WordPress,
            ..Default::default()
        },
        vhost_content: String::new(),
        wp_title,
        wp_admin_user: None,
        created_at: now.clone(),
        updated_at: now,
    };
    site.vhost_content = render_vhost(&site, None);
    backend.init_site_filesystem(&site).map_err(|e| e.to_string())?;
    if !site_user_password.trim().is_empty() {
        backend
            .create_os_ssh_user(&site.site_user, &site.site_user, &site_user_password, &site.root_dir)
            .map_err(|e| e.to_string())?;
    }
    db.insert_site(&site).map_err(|e| e.to_string())?;
    if !site_user_password.trim().is_empty() {
        let _ = db.create_ssh_user(&site.id, &site.site_user, &site_user_password, &site.root_dir);
    }
    println!("Site '{}' created successfully (ID: {})", domain, site.id);
    Ok(())
}

fn run_db_export(
    backend: &dyn SystemBackend,
    database_name: &str,
    file: &str,
) -> Result<String, String> {
    nuvra_core::validation::validate_db_name(database_name).map_err(|e| e.to_string())?;
    let dest = PathBuf::from(file);
    if dest.as_os_str().is_empty() {
        return Err("Target export file path cannot be empty".to_string());
    }
    if let Some(parent) = dest.parent() {
        if !parent.as_os_str().is_empty() && !parent.exists() {
            return Err(format!(
                "Target directory '{}' does not exist",
                parent.display()
            ));
        }
    }
    backend.export_db(database_name, &dest).map_err(|e| e.to_string())?;
    let meta = std::fs::metadata(&dest)
        .map_err(|e| format!("Exported file '{}' could not be verified: {}", dest.display(), e))?;
    if !meta.is_file() || meta.len() == 0 {
        return Err(format!("Exported file '{}' is empty", dest.display()));
    }
    Ok(format!(
        "Exported database '{}' to '{}' ({} bytes)",
        database_name,
        dest.display(),
        meta.len()
    ))
}

fn run_db_import(
    backend: &dyn SystemBackend,
    database_name: &str,
    file: &str,
) -> Result<String, String> {
    nuvra_core::validation::validate_db_name(database_name).map_err(|e| e.to_string())?;
    let src = PathBuf::from(file);
    if !src.is_file() {
        return Err(format!("Import file '{}' does not exist", src.display()));
    }
    backend.import_db(database_name, &src).map_err(|e| e.to_string())
}

fn run_db_backup(
    backend: &dyn SystemBackend,
    data_dir: &std::path::Path,
    database_name: &str,
) -> Result<String, String> {
    nuvra_core::validation::validate_db_name(database_name).map_err(|e| e.to_string())?;
    let backup_dir = data_dir.join("db-backups");
    std::fs::create_dir_all(&backup_dir)
        .map_err(|e| format!("Failed to create backup directory '{}': {}", backup_dir.display(), e))?;
    let stamp = Utc::now().format("%Y%m%d_%H%M%S");
    let dest = backup_dir.join(format!("{}-{}.sql", database_name, stamp));
    backend.export_db(database_name, &dest).map_err(|e| e.to_string())?;
    let meta = std::fs::metadata(&dest)
        .map_err(|e| format!("Backup file '{}' could not be verified: {}", dest.display(), e))?;
    if !meta.is_file() || meta.len() == 0 {
        return Err(format!("Backup file '{}' is empty", dest.display()));
    }
    Ok(format!(
        "Backed up database '{}' to '{}' ({} bytes)",
        database_name,
        dest.display(),
        meta.len()
    ))
}

fn run_cli(cli: Cli) -> Result<(), String> {
    let data_dir = std::env::var("NUVRA_DATA_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("./data"));
    let db = Db::open(&data_dir.join("nuvra.db")).map_err(|e| format!("Failed to open NUVRA database: {}", e))?;
    let backend = create_backend(data_dir.clone());

    match cli.command {
        Commands::UserList => {
            let users = db.list_users().map_err(|e| e.to_string()).unwrap_or_default();
            for u in users {
                println!("{}\t{}\t{:?}\tactive={}\t2fa={}", u.username, u.email, u.role, u.active, u.totp_enabled);
            }
            Ok(())
        }
        Commands::UserAdd { username, email, first_name, last_name, password, role, timezone } => {
            let r = UserRole::from_str(&role).unwrap_or(UserRole::User);
            db.create_user(&username, &email, &first_name, &last_name, &password, &r, &[], &timezone, true)
                .map(|u| println!("Created user '{}' ({:?})", u.username, u.role))
                .map_err(|e| e.to_string())
        }
        Commands::UserDelete { username } => {
            db.delete_user_by_username(&username)
                .map(|_| println!("Deleted user '{}'", username))
                .map_err(|e| e.to_string())
        }
        Commands::UserResetPassword { username, password } => {
            db.set_user_password(&username, &password)
                .map(|_| println!("Password updated for '{}'", username))
                .map_err(|e| e.to_string())
        }
        Commands::UserResetMfa { username } => {
            match db.get_user_auth(&username) {
                Ok((u, _, _)) => db.set_user_totp(&u.id, false, None)
                    .map(|_| println!("MFA disabled for '{}'", username))
                    .map_err(|e| e.to_string()),
                Err(e) => Err(e.to_string()),
            }
        }
        Commands::SiteAddWordpress { domain, title, site_user, site_user_password } => {
            create_site_cli(&db, &backend, domain, SiteType::WordPress, VhostTemplate::WordPress, site_user, site_user_password, Some(PhpSettings::default()), None, None, None, Some(title))
        }
        Commands::SiteAddPhp { domain, php_version, vhost_template, site_user, site_user_password } => {
            let mut php = PhpSettings::default();
            php.version = php_version;
            let tpl = VhostTemplate::from_str(&vhost_template).unwrap_or(VhostTemplate::GenericPhp);
            create_site_cli(&db, &backend, domain, SiteType::Php, tpl, site_user, site_user_password, Some(php), None, None, None, None)
        }
        Commands::SiteAddNodejs { domain, nodejs_version, app_port, site_user, site_user_password } => {
            create_site_cli(&db, &backend, domain, SiteType::NodeJs, VhostTemplate::NodeJs, site_user, site_user_password, None, Some(nodejs_version), Some(app_port), None, None)
        }
        Commands::SiteAddPython { domain, python_version, app_port, site_user, site_user_password } => {
            create_site_cli(&db, &backend, domain, SiteType::Python, VhostTemplate::Python, site_user, site_user_password, None, Some(python_version), Some(app_port), None, None)
        }
        Commands::SiteAddStatic { domain, site_user, site_user_password } => {
            create_site_cli(&db, &backend, domain, SiteType::StaticHtml, VhostTemplate::StaticHtml, site_user, site_user_password, None, None, None, None, None)
        }
        Commands::SiteAddReverseProxy { domain, reverse_proxy_url, site_user, site_user_password } => {
            create_site_cli(&db, &backend, domain, SiteType::ReverseProxy, VhostTemplate::ReverseProxy, site_user, site_user_password, None, None, None, Some(reverse_proxy_url), None)
        }
        Commands::SiteDelete { domain } => {
            match db.get_site(&domain) {
                Ok(s) => {
                    let _ = backend.delete_site_filesystem(&s);
                    db.delete_site(&s.id).map(|_| println!("Site '{}' deleted", domain)).map_err(|e| e.to_string())
                }
                Err(e) => Err(e.to_string()),
            }
        }
        Commands::SiteInstallCert { domain } => {
            match db.get_site(&domain) {
                Ok(s) => {
                    let cert = backend.issue_letsencrypt_ssl(&s).map_err(|e| e.to_string());
                    match cert {
                        Ok(c) => db.insert_ssl(&c).map(|_| println!("SSL certificate installed for '{}'", domain)).map_err(|e| e.to_string()),
                        Err(e) => Err(e),
                    }
                }
                Err(e) => Err(e.to_string()),
            }
        }
        Commands::DbAdd { domain, database_name, db_user, db_password } => {
            nuvra_core::validation::validate_db_name(&database_name).map_err(|e| e.to_string())?;
            nuvra_core::validation::validate_db_name(&db_user).map_err(|e| e.to_string())?;
            match db.get_site(&domain) {
                Ok(s) => {
                    backend
                        .create_db_and_user(&database_name, Some(&db_user), Some(&db_password))
                        .map_err(|e| e.to_string())?;
                    db.create_database(&s.id, None, &database_name, "utf8mb4", Some(&db_user), Some(&db_password))
                        .map(|d| println!("Database '{}' added to '{}'", d.name, domain))
                        .map_err(|e| e.to_string())
                }
                Err(e) => Err(e.to_string()),
            }
        }
        Commands::DbDelete { database_name } => {
            nuvra_core::validation::validate_db_name(&database_name).map_err(|e| e.to_string())?;
            let db_rec = db
                .list_sites()
                .unwrap_or_default()
                .into_iter()
                .flat_map(|s| db.list_site_databases(&s.id).unwrap_or_default())
                .find(|d| d.id == database_name || d.name == database_name);
            let actual_name = db_rec.as_ref().map(|d| d.name.as_str()).unwrap_or(&database_name);
            backend.drop_db(actual_name).map_err(|e| e.to_string())?;
            let id_or_name = db_rec.as_ref().map(|d| d.id.as_str()).unwrap_or(&database_name);
            db.delete_database(id_or_name)
                .map(|_| println!("Database '{}' deleted", actual_name))
                .map_err(|e| e.to_string())
        }
        Commands::DbExport { database_name, file } => {
            run_db_export(backend.as_ref(), &database_name, &file).map(|msg| println!("{}", msg))
        }
        Commands::DbImport { database_name, file } => {
            run_db_import(backend.as_ref(), &database_name, &file).map(|msg| println!("{}", msg))
        }
        Commands::DbBackup { database_name } => {
            run_db_backup(backend.as_ref(), &data_dir, &database_name).map(|msg| println!("{}", msg))
        }
        Commands::DbShowMasterCredentials { reveal } => {
            match db.get_master_credentials() {
                Ok((host, port, user, pass)) => {
                    let display_pass = if reveal {
                        pass
                    } else {
                        "******** (pass --reveal to display)".to_string()
                    };
                    println!("Host: {}\nPort: {}\nUser: {}\nPassword: {}", host, port, user, display_pass);
                    Ok(())
                }
                Err(e) => Err(e.to_string()),
            }
        }
        Commands::SystemPermissionsReset { directories, files, path } => {
            backend.reset_permissions(&PathBuf::from(path), directories, files)
                .map(|m| println!("{}", m))
                .map_err(|e| e.to_string())
        }
        Commands::CloudflareUpdateIps => {
            match backend.sync_cloudflare_ips() {
                Ok(ips) => {
                    let mut cfg = db.get_kv::<CloudConfig>("cloud_config").unwrap_or_default();
                    cfg.cloudflare_enabled = true;
                    cfg.cloudflare_ips = ips;
                    cfg.cloudflare_last_sync = Some(Utc::now().to_rfc3339());
                    db.set_kv("cloud_config", &cfg).map(|_| println!("Cloudflare IPs updated ({} ranges)", cfg.cloudflare_ips.len())).map_err(|e| e.to_string())
                }
                Err(e) => Err(e.to_string()),
            }
        }
        Commands::PanelEnableBasicAuth { username, password: _ } => {
            let mut s = db.get_kv::<ServerSettings>("server_settings").unwrap_or_default();
            s.panel_basic_auth_enabled = true;
            s.panel_basic_auth_user = Some(username.clone());
            db.set_kv("server_settings", &s).map(|_| println!("Panel Basic Auth enabled for '{}'", username)).map_err(|e| e.to_string())
        }
        Commands::PanelDisableBasicAuth => {
            let mut s = db.get_kv::<ServerSettings>("server_settings").unwrap_or_default();
            s.panel_basic_auth_enabled = false;
            db.set_kv("server_settings", &s).map(|_| println!("Panel Basic Auth disabled")).map_err(|e| e.to_string())
        }
        Commands::VarnishCachePurge { domain, purge } => {
            backend.purge_varnish(&domain, &purge).map(|m| println!("{}", m)).map_err(|e| e.to_string())
        }
    }
}

fn main() {
    if let Err(e) = run_cli(Cli::parse()) {
        eprintln!("Error: {}", e);
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nuvra_core::backend::LocalSandboxBackend;

    #[test]
    fn db_export_import_backup_fail_on_invalid_paths_and_succeed_when_valid() {
        let tmp = std::env::temp_dir().join(format!("nuvractl-test-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&tmp).unwrap();
        let backend = LocalSandboxBackend::new(tmp.clone());

        // Export to non-existent directory must fail
        let bad_export = tmp.join("missing_dir").join("dump.sql");
        assert!(run_db_export(&backend, "app_db", &bad_export.to_string_lossy()).is_err());

        // Export to valid path must create non-empty file
        let good_export = tmp.join("dump.sql");
        let msg = run_db_export(&backend, "app_db", &good_export.to_string_lossy()).unwrap();
        assert!(msg.contains("app_db"));
        assert!(good_export.is_file());
        assert!(std::fs::metadata(&good_export).unwrap().len() > 0);

        // Import missing file must fail
        let missing_import = tmp.join("does_not_exist.sql");
        assert!(run_db_import(&backend, "app_db", &missing_import.to_string_lossy()).is_err());

        // Import existing file must succeed
        assert!(run_db_import(&backend, "app_db", &good_export.to_string_lossy()).is_ok());

        // Backup must write real file under data_dir/db-backups
        let backup_msg = run_db_backup(&backend, &tmp, "app_db").unwrap();
        assert!(backup_msg.contains("db-backups"));
        let backups: Vec<_> = std::fs::read_dir(tmp.join("db-backups"))
            .unwrap()
            .filter_map(|e| e.ok())
            .collect();
        assert_eq!(backups.len(), 1);

        let _ = std::fs::remove_dir_all(&tmp);
    }
}
