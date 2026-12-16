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
        #[arg(long = "databaseServerId")]
        server_id: Option<String>,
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
    if db.list_sites().map_err(|e| e.to_string())?.iter()
        .any(|s| s.site_user == site_user || s.domain.eq_ignore_ascii_case(&domain)) {
        return Err("Domain or site user already registered".into());
    }
    if site_type == SiteType::WordPress && site_user_password.trim().is_empty() {
        return Err("WordPress requires a site user password".into());
    }
    if site_type == SiteType::WordPress {
        db.ensure_new_database(&format!("wp_{}", site_user.replace('-', "_"))).map_err(|e| e.to_string())?;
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
        varnish: VarnishConfig::default(),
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
    if site.site_type == SiteType::WordPress {
        let db_user = site.site_user.replace('-', "_");
        let db_name = format!("wp_{db_user}");
        let db_pass = Uuid::new_v4().simple().to_string();
        site.wp_admin_user = Some("admin".into());
        backend.create_db_and_user(&db_name, Some(&db_user), Some(&db_pass)).map_err(|e| e.to_string())?;
        backend.install_wordpress(&site, &db_name, &db_user, &db_pass,
            site.wp_title.as_deref().unwrap_or("WordPress"), "admin", &site_user_password,
            &format!("admin@{domain}")).map_err(|e| e.to_string())?;
        db.insert_site(&site).map_err(|e| e.to_string())?;
        db.create_database(&site.id, None, &db_name, "utf8mb4", Some(&db_user), Some(&db_pass))
            .map_err(|e| e.to_string())?;
    } else {
        db.insert_site(&site).map_err(|e| e.to_string())?;
    }
    if !site_user_password.trim().is_empty() {
        let _ = db.create_ssh_user(&site.id, &site.site_user, &site_user_password, &site.root_dir);
    }
    println!("Site '{}' created successfully (ID: {})", domain, site.id);
    Ok(())
}

fn export_sql(backend: &dyn SystemBackend, name: &str, path: PathBuf) -> Result<(), String> {
    if backend.mode_name() != "linux-production" {
        return Err("SQL exports require the Linux production backend".into());
    }
    nuvra_core::validation::validate_db_name(name).map_err(|e| e.to_string())?;
    let staging = path.with_extension(format!("{}.part", Uuid::new_v4()));
    let result = (|| {
        backend.export_db(name, &staging).map_err(|e| e.to_string())?;
        if staging.metadata().map_err(|e| e.to_string())?.len() == 0 {
            return Err("Empty SQL export".into());
        }
        // Publish atomically without overwriting an earlier export.
        std::fs::hard_link(&staging, &path).map_err(|e| format!("{}: {e}", path.display()))?;
        println!("Exported {name} to {}", path.display());
        Ok(())
    })();
    let _ = std::fs::remove_file(staging);
    result
}

fn main() {
    let cli = Cli::parse();
    #[cfg(target_os = "linux")]
    let installed = std::env::current_exe().is_ok_and(|p| p == std::path::Path::new("/usr/local/bin/nuvractl"))
        && std::path::Path::new("/var/lib/nuvra/nuvra.db").is_file()
        && std::env::var_os("NUVRA_MODE").is_none() && std::env::var_os("NUVRA_DATA_DIR").is_none();
    #[cfg(not(target_os = "linux"))]
    let installed = false;
    let production = installed || std::env::var("NUVRA_MODE").as_deref() == Ok("linux");
    let data_dir = std::env::var("NUVRA_DATA_DIR").map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from(if production { "/var/lib/nuvra" } else { "./data" }));
    let db = Db::open(&data_dir.join("nuvra.db")).expect("Failed to open NUVRA database");
    #[cfg(target_os = "linux")]
    let backend: Arc<dyn SystemBackend> = if production {
        Arc::new(nuvra_core::linux_backend::LinuxSystemBackend::new(data_dir.clone()).with_directory(Arc::new(db.clone())))
    } else { create_backend(data_dir.clone()) };
    #[cfg(not(target_os = "linux"))]
    let backend = create_backend(data_dir.clone());

    let res: Result<(), String> = match cli.command {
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
        Commands::SiteDelete { domain } => db.get_site(&domain).map_err(|e| e.to_string()).and_then(|site| {
            let sites = db.list_sites().map_err(|e| e.to_string())?;
            if sites.iter().any(|other| other.id != site.id && other.site_user == site.site_user) {
                return Err("Cannot delete a shared site user".into());
            }
            for record in db.list_site_databases(&site.id).map_err(|e| e.to_string())? {
                backend.drop_db(&record.name).map_err(|e| e.to_string())?;
            }
            backend.delete_site_filesystem(&site).map_err(|e| e.to_string())?;
            db.delete_site(&site.id).map_err(|e| e.to_string())?;
            println!("Site '{domain}' deleted");
            Ok(())
        }),
        Commands::SiteInstallCert { domain } => db.get_site(&domain).map_err(|e| e.to_string()).and_then(|mut site| {
            let chain = format!("/etc/nginx/ssl/{}/fullchain.pem", site.domain);
            let key = format!("/etc/nginx/ssl/{}/privkey.pem", site.domain);
            if site.vhost_content != render_vhost(&site, None)
                && site.vhost_content != render_vhost(&site, Some((&chain, &key))) {
                return Err("Custom Vhost detected. Review the Vhost in the panel first.".into());
            }
            let mut cert = backend.issue_letsencrypt_ssl(&site).map_err(|e| e.to_string())?;
            site.vhost_content = backend.activate_certificate(&site, &mut cert).map_err(|e| e.to_string())?;
            db.update_site(&site).map_err(|e| e.to_string())?;
            db.insert_ssl(&cert).map_err(|e| e.to_string())?;
            println!("SSL certificate installed for '{domain}'");
            Ok(())
        }),
        Commands::DbAdd { domain, database_name, db_user, db_password, server_id } => {
            db.get_site(&domain).map_err(|e| e.to_string()).and_then(|s| {
                db.ensure_new_database(&database_name).map_err(|e| e.to_string())?;
                let sql = match server_id.as_deref() {
                    Some(id) => backend.on_database_server(id).map_err(|e| e.to_string())?,
                    None => backend.clone(),
                };
                sql.create_db_and_user(&database_name, Some(&db_user), Some(&db_password))
                    .map_err(|e| e.to_string())?;
                db.create_database(&s.id, server_id.as_deref(), &database_name, "utf8mb4", Some(&db_user), Some(&db_password))
                    .map_err(|e| format!("Database created, panel registration failed: {e}"))?;
                println!("Database '{database_name}' added to '{domain}'");
                Ok(())
            })
        }
        Commands::DbDelete { database_name } => db.list_sites().map_err(|e| e.to_string()).and_then(|sites| {
            for site in sites {
                let records = db.list_site_databases(&site.id).map_err(|e| e.to_string())?;
                if let Some(record) = records.iter().find(|d| d.name == database_name) {
                    backend.drop_db(&database_name).map_err(|e| e.to_string())?;
                    db.delete_database(&record.id).map_err(|e| e.to_string())?;
                    println!("Database '{database_name}' deleted");
                    return Ok(());
                }
            }
            Err("Database is not registered with Nuvra".into())
        }),
        Commands::DbExport { database_name, file } => export_sql(backend.as_ref(), &database_name, file.into()),
        Commands::DbImport { database_name, file } => {
            let path = PathBuf::from(file);
            if backend.mode_name() != "linux-production" {
                Err("SQL imports require the Linux production backend".into())
            } else if !path.metadata().is_ok_and(|m| m.is_file() && m.len() > 0) {
                Err("Missing or empty SQL input".into())
            } else {
                backend.import_db(&database_name, &path).map(|msg| println!("{msg}")).map_err(|e| e.to_string())
            }
        }
        Commands::DbBackup { database_name } => {
            let dir = data_dir.join("backups");
            std::fs::create_dir_all(&dir).map_err(|e| e.to_string()).and_then(|_| {
                let name = format!("{}-{}.sql", database_name, Utc::now().format("%Y%m%d-%H%M%S"));
                export_sql(backend.as_ref(), &database_name, dir.join(name))
            })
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
    };

    if let Err(e) = res {
        eprintln!("Error: {}", e);
        std::process::exit(1);
    }
}
