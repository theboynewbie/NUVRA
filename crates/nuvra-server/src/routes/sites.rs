use axum::{
    extract::{Multipart, Path, Query, State},
    http::{header, StatusCode},
    response::IntoResponse,
    Json,
};
use chrono::Utc;
use nuvra_core::models::*;
use nuvra_core::templates::render_vhost;
use nuvra_core::validation::{validate_cron, validate_db_name, validate_domain, validate_ip_or_cidr, validate_username};
use serde::Deserialize;
use serde_json::{json, Value};
use uuid::Uuid;

use crate::auth::{can_access_site, AuthUser};
use crate::routes::{err, ApiError, ApiResult};
use crate::state::AppState;

fn load_site_checked(state: &AppState, auth: &AuthUser, id: &str) -> Result<Site, ApiError> {
    let site = state
        .db
        .get_site(id)
        .map_err(|e| err(StatusCode::NOT_FOUND, e.to_string()))?;
    if !can_access_site(auth, &site.id) {
        return Err(err(StatusCode::FORBIDDEN, "Access denied to this site"));
    }
    Ok(site)
}

#[derive(Deserialize)]
pub struct SiteListQuery {
    pub q: Option<String>,
    pub site_type: Option<String>,
    pub user: Option<String>,
}

pub async fn list_sites(
    State(state): State<AppState>,
    auth: AuthUser,
    Query(query): Query<SiteListQuery>,
) -> ApiResult<Vec<Site>> {
    let all = state
        .db
        .list_sites()
        .map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    let filtered: Vec<Site> = all
        .into_iter()
        .filter(|s| can_access_site(&auth, &s.id))
        .filter(|s| {
            if let Some(q) = &query.q {
                let ql = q.to_lowercase();
                if !s.domain.to_lowercase().contains(&ql)
                    && !s.site_user.to_lowercase().contains(&ql)
                {
                    return false;
                }
            }
            if let Some(st) = &query.site_type {
                if !st.is_empty() && s.site_type.as_str() != st {
                    return false;
                }
            }
            if let Some(u) = &query.user {
                if !u.is_empty() && !s.site_user.contains(u) {
                    return false;
                }
            }
            true
        })
        .collect();
    Ok(Json(filtered))
}

static SITE_CREATE_PROGRESS: std::sync::OnceLock<std::sync::Mutex<std::collections::HashMap<String, (u8, String)>>> =
    std::sync::OnceLock::new();

fn set_job_progress(job_id: Option<&str>, percent: u8, message: &str) {
    if let Some(id) = job_id {
        if !id.is_empty() {
            let map = SITE_CREATE_PROGRESS.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()));
            if let Ok(mut guard) = map.lock() {
                if guard.len() > 200 {
                    guard.clear();
                }
                guard.insert(id.to_string(), (percent, message.to_string()));
            }
        }
    }
}

pub async fn get_site_progress(
    _auth: AuthUser,
    Path(job_id): Path<String>,
) -> ApiResult<Value> {
    let map = SITE_CREATE_PROGRESS.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()));
    let (percent, message) = map
        .lock()
        .ok()
        .and_then(|g| g.get(&job_id).cloned())
        .unwrap_or((0, "Starting...".to_string()));
    Ok(Json(json!({ "percent": percent, "message": message })))
}

pub async fn create_site(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(req): Json<CreateSiteRequest>,
) -> ApiResult<Site> {
    if auth.user.role == UserRole::User {
        return Err(err(StatusCode::FORBIDDEN, "Insufficient permissions to create sites"));
    }
    let job_id = req.job_id.clone();
    set_job_progress(job_id.as_deref(), 5, "Validating domain & user configuration...");
    validate_domain(&req.domain).map_err(|e| err(StatusCode::BAD_REQUEST, e.to_string()))?;
    validate_username(&req.site_user).map_err(|e| err(StatusCode::BAD_REQUEST, e.to_string()))?;
    if let Some(ref p_url) = req.proxy_url {
        if !p_url.trim().is_empty() {
            nuvra_core::validation::validate_proxy_url(p_url)
                .map_err(|e| err(StatusCode::BAD_REQUEST, e.to_string()))?;
        }
    }
    if state
        .db
        .list_sites()
        .map(|list| list.into_iter().any(|s| s.domain.eq_ignore_ascii_case(&req.domain)))
        .unwrap_or(false)
    {
        return Err(err(StatusCode::CONFLICT, format!("Site '{}' already exists", req.domain)));
    }

    let vhost_template = req.vhost_template.clone().unwrap_or_else(|| match req.site_type {
        SiteType::WordPress => VhostTemplate::WordPress,
        SiteType::Php => VhostTemplate::GenericPhp,
        SiteType::NodeJs => VhostTemplate::NodeJs,
        SiteType::StaticHtml => VhostTemplate::StaticHtml,
        SiteType::Python => VhostTemplate::Python,
        SiteType::ReverseProxy => VhostTemplate::ReverseProxy,
    });

    set_job_progress(job_id.as_deref(), 15, "Checking PHP runtime...");
    let php_settings = match req.site_type {
        SiteType::WordPress | SiteType::Php => {
            let mut p = PhpSettings::default();
            if let Some(v) = &req.php_version {
                p.version = v.clone();
            }
            let php_backend = state.backend.clone();
            let req_ver = p.version.clone();
            p.version = tokio::task::spawn_blocking(move || php_backend.resolve_php_version(&req_ver))
                .await
                .map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
            Some(p)
        }
        _ => None,
    };

    let varnish = VarnishConfig {
        enabled: false,
        ..Default::default()
    };

    let root_dir = state
        .backend
        .site_root(&req.site_user, &req.domain)
        .to_string_lossy()
        .to_string();

    let now = Utc::now().to_rfc3339();
    let mut site = Site {
        id: Uuid::new_v4().to_string(),
        domain: req.domain.clone(),
        aliases: req.aliases.clone(),
        site_type: req.site_type.clone(),
        vhost_template,
        site_user: req.site_user.clone(),
        root_dir,
        app_port: req.app_port,
        proxy_url: req.proxy_url.clone(),
        runtime_version: req.runtime_version.clone(),
        enabled: true,
        pagespeed_enabled: false,
        http3_enabled: false,
        php_settings,
        security: SiteSecurity::default(),
        varnish,
        vhost_content: String::new(),
        wp_title: req.wp_title.clone(),
        wp_admin_user: req.wp_admin_user.clone(),
        created_at: now.clone(),
        updated_at: now,
    };
    site.vhost_content = nuvra_core::templates::render_vhost_with_wp_multisite(
        &site,
        None,
        req.wp_multisite.as_deref(),
    );

    set_job_progress(job_id.as_deref(), 25, "Creating Linux user, PHP-FPM pool & NGINX vhost...");
    let fs_backend = state.backend.clone();
    let fs_site = site.clone();
    tokio::task::spawn_blocking(move || fs_backend.init_site_filesystem(&fs_site))
        .await
        .map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

    let ssh_pw = req
        .site_user_password
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
        .unwrap_or_else(|| format!("Nvr!{}", Uuid::new_v4().simple()));

    if site.site_type == SiteType::WordPress {
        set_job_progress(job_id.as_deref(), 45, "Provisioning MariaDB database & user...");
        let db_name = format!("wp_{}", site.site_user.replace('-', "_"));
        let db_user = site.site_user.replace('-', "_");
        let wp_title = req.wp_title.clone().unwrap_or_else(|| "WordPress Site".to_string());
        let wp_admin_user = req.wp_admin_user.clone().unwrap_or_else(|| "admin".to_string());
        let wp_admin_pass = req.wp_admin_password.clone().unwrap_or_else(|| ssh_pw.clone());
        let wp_admin_email = req.wp_admin_email.clone().unwrap_or_else(|| format!("admin@{}", site.domain));

        if let Err(e) = state.backend.create_db_and_user(&db_name, Some(&db_user), Some(&ssh_pw)) {
            let _ = state.backend.delete_site_filesystem(&site);
            return Err(err(StatusCode::INTERNAL_SERVER_ERROR, format!("Database setup failed: {}", e)));
        }

        set_job_progress(job_id.as_deref(), 70, "Deploying WordPress files & running wp core install...");
        let bg_backend = state.backend.clone();
        let bg_site = site.clone();
        let bg_db_name = db_name.clone();
        let bg_db_user = db_user.clone();
        let bg_db_pass = ssh_pw.clone();
        let bg_multisite = req.wp_multisite.clone();
        let wp_res = tokio::task::spawn_blocking(move || {
            bg_backend.install_wordpress_with_mode(
                &bg_site,
                &bg_db_name,
                &bg_db_user,
                &bg_db_pass,
                &wp_title,
                &wp_admin_user,
                &wp_admin_pass,
                &wp_admin_email,
                bg_multisite.as_deref(),
            )
        })
        .await
        .map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

        if let Err(e) = wp_res {
            let _ = state.backend.drop_db(&db_name);
            let _ = state.backend.delete_site_filesystem(&site);
            return Err(err(StatusCode::BAD_GATEWAY, format!("WordPress installation failed: {}", e)));
        }

        if let Err(e) = state.db.insert_site(&site) {
            let _ = state.backend.drop_db(&db_name);
            let _ = state.backend.delete_site_filesystem(&site);
            return Err(err(StatusCode::CONFLICT, e.to_string()));
        }
        let _ = state.db.create_database(
            &site.id,
            None,
            &db_name,
            "utf8mb4",
            Some(&db_user),
            Some(&ssh_pw),
        );
    } else {
        set_job_progress(job_id.as_deref(), 80, "Saving site configuration...");
        if let Err(e) = state.db.insert_site(&site) {
            let _ = state.backend.delete_site_filesystem(&site);
            return Err(err(StatusCode::CONFLICT, e.to_string()));
        }
    }

    let _ = state.db.create_ssh_user(&site.id, &site.site_user, &ssh_pw, &site.root_dir);

    let _ = state.db.log_event(
        Some(&auth.user.id),
        &auth.user.username,
        "site.create",
        &site.domain,
        &format!("Created {:?} site", site.site_type),
        &auth.ip,
    );
    set_job_progress(job_id.as_deref(), 100, "Website deployed successfully!");

    Ok(Json(site))
}

pub async fn get_site(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
) -> ApiResult<Site> {
    Ok(Json(load_site_checked(&state, &auth, &id)?))
}

pub async fn delete_site(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
) -> ApiResult<Value> {
    if auth.user.role == UserRole::User {
        return Err(err(StatusCode::FORBIDDEN, "Insufficient permissions"));
    }
    let site = load_site_checked(&state, &auth, &id)?;
    let dbs = state
        .db
        .list_site_databases(&site.id)
        .map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    let backend = state.backend.clone();
    let site_bg = site.clone();
    tokio::task::spawn_blocking(move || -> Result<(), String> {
        for db in dbs {
            backend.drop_db(&db.name).map_err(|e| format!("Failed to drop DB '{}': {}", db.name, e))?;
        }
        backend
            .delete_site_filesystem(&site_bg)
            .map_err(|e| format!("Failed to remove site files/config: {}", e))?;
        Ok(())
    })
    .await
    .map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
    .map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    state
        .db
        .delete_site(&site.id)
        .map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    let _ = state.db.log_event(
        Some(&auth.user.id),
        &auth.user.username,
        "site.delete",
        &site.domain,
        "Deleted site",
        &auth.ip,
    );
    Ok(Json(json!({ "deleted": true })))
}

#[derive(Deserialize)]
pub struct ToggleSiteStatusReq {
    pub enabled: bool,
}

pub async fn toggle_site_status(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
    Json(req): Json<ToggleSiteStatusReq>,
) -> ApiResult<Site> {
    if auth.user.role == UserRole::User {
        return Err(err(StatusCode::FORBIDDEN, "Insufficient permissions"));
    }
    let mut site = load_site_checked(&state, &auth, &id)?;
    site.enabled = req.enabled;
    let cert_p = format!("/etc/nginx/ssl/{}/fullchain.pem", site.domain);
    let key_p = format!("/etc/nginx/ssl/{}/privkey.pem", site.domain);
    let ssl_ref = if std::path::Path::new(&cert_p).exists() && std::path::Path::new(&key_p).exists() {
        Some((cert_p.as_str(), key_p.as_str()))
    } else {
        None
    };
    site.vhost_content = render_vhost(&site, ssl_ref);
    site.updated_at = Utc::now().to_rfc3339();
    let backend = state.backend.clone();
    let site_for_bg = site.clone();
    tokio::task::spawn_blocking(move || -> Result<(), String> {
        backend
            .write_vhost_and_reload(&site_for_bg.domain, &site_for_bg.vhost_content)
            .map_err(|e| e.to_string())?;
        let _ = backend.set_site_app_running(&site_for_bg, site_for_bg.enabled);
        Ok(())
    })
    .await
    .map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
    .map_err(|e| err(StatusCode::BAD_REQUEST, e))?;
    state
        .db
        .update_site(&site)
        .map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    let action = if site.enabled { "site.enable" } else { "site.disable" };
    let detail = if site.enabled { "Enabled website" } else { "Disabled website (503)" };
    let _ = state.db.log_event(Some(&auth.user.id), &auth.user.username, action, &site.domain, detail, &auth.ip);
    Ok(Json(site))
}

// 1. Vhost
#[derive(Deserialize)]
pub struct UpdateVhostReq {
    pub vhost_content: String,
    pub http3_enabled: Option<bool>,
}

pub async fn get_vhost(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
) -> ApiResult<Value> {
    let site = load_site_checked(&state, &auth, &id)?;
    Ok(Json(json!({ "vhost_content": site.vhost_content, "http3_enabled": site.http3_enabled })))
}

pub async fn update_vhost(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
    Json(req): Json<UpdateVhostReq>,
) -> ApiResult<Value> {
    crate::auth::require_admin(&auth)?;
    let mut site = load_site_checked(&state, &auth, &id)?;
    let backend = state.backend.clone();
    let domain = site.domain.clone();
    let vhost_content = req.vhost_content.clone();
    let msg = tokio::task::spawn_blocking(move || backend.write_vhost_and_reload(&domain, &vhost_content))
        .await
        .map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .map_err(|e| err(StatusCode::BAD_REQUEST, e.to_string()))?;
    site.vhost_content = req.vhost_content;
    if let Some(h3) = req.http3_enabled {
        site.http3_enabled = h3;
    }
    state
        .db
        .update_site(&site)
        .map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    let _ = state.db.log_event(Some(&auth.user.id), &auth.user.username, "site.vhost.update", &site.domain, &msg, &auth.ip);
    Ok(Json(json!({ "message": msg, "site": site })))
}

// 2. Settings
#[derive(Deserialize)]
pub struct UpdateSettingsReq {
    pub aliases: Option<Vec<String>>,
    pub app_port: Option<u16>,
    pub proxy_url: Option<String>,
    pub runtime_version: Option<String>,
    pub pagespeed_enabled: Option<bool>,
    pub http3_enabled: Option<bool>,
    pub php_settings: Option<PhpSettings>,
}

pub async fn update_settings(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
    Json(req): Json<UpdateSettingsReq>,
) -> ApiResult<Site> {
    let mut site = load_site_checked(&state, &auth, &id)?;
    if let Some(a) = req.aliases {
        for alias in &a {
            validate_domain(alias.trim()).map_err(|e| err(StatusCode::BAD_REQUEST, e.to_string()))?;
        }
        site.aliases = a.into_iter().map(|s| s.trim().to_string()).collect();
    }
    if req.app_port.is_some() {
        site.app_port = req.app_port;
    }
    if let Some(p_url) = req.proxy_url {
        if !p_url.trim().is_empty() {
            nuvra_core::validation::validate_proxy_url(&p_url)
                .map_err(|e| err(StatusCode::BAD_REQUEST, e.to_string()))?;
        }
        site.proxy_url = Some(p_url);
    }
    if req.runtime_version.is_some() {
        site.runtime_version = req.runtime_version;
    }
    if let Some(ps) = req.pagespeed_enabled {
        site.pagespeed_enabled = ps;
    }
    if let Some(h3) = req.http3_enabled {
        site.http3_enabled = h3;
    }
    let req_php = req.php_settings;
    let site_bg_clone = site.clone();
    let backend = state.backend.clone();
    let mut site_bg = site_bg_clone;
    site = tokio::task::spawn_blocking(move || -> Result<Site, String> {
        if let Some(mut php) = req_php {
            php.version = backend.resolve_php_version(&php.version);
            site_bg.php_settings = Some(php);
            backend.write_php_pool(&site_bg).map_err(|e| e.to_string())?;
        }
        if matches!(site_bg.site_type, SiteType::NodeJs | SiteType::Python) {
            backend.write_app_service(&site_bg).map_err(|e| e.to_string())?;
        }
        let cert_p = format!("/etc/nginx/ssl/{}/fullchain.pem", site_bg.domain);
        let key_p = format!("/etc/nginx/ssl/{}/privkey.pem", site_bg.domain);
        let ssl_ref = if std::path::Path::new(&cert_p).exists() && std::path::Path::new(&key_p).exists() {
            Some((cert_p.as_str(), key_p.as_str()))
        } else {
            None
        };
        site_bg.vhost_content = render_vhost(&site_bg, ssl_ref);
        backend
            .write_vhost_and_reload(&site_bg.domain, &site_bg.vhost_content)
            .map_err(|e| e.to_string())?;
        Ok(site_bg)
    })
    .await
    .map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
    .map_err(|e| err(StatusCode::BAD_REQUEST, e))?;
    state
        .db
        .update_site(&site)
        .map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    let _ = state.db.log_event(Some(&auth.user.id), &auth.user.username, "site.settings.update", &site.domain, "Updated site settings", &auth.ip);
    Ok(Json(site))
}

// 3. Databases
pub async fn list_databases(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
) -> ApiResult<Vec<Database>> {
    let site = load_site_checked(&state, &auth, &id)?;
    let dbs = state
        .db
        .list_site_databases(&site.id)
        .map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(Json(dbs))
}

#[derive(Deserialize)]
pub struct CreateDbReq {
    pub name: String,
    pub charset: Option<String>,
    pub db_server_id: Option<String>,
    pub username: Option<String>,
    pub password: Option<String>,
}

pub async fn create_database(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
    Json(req): Json<CreateDbReq>,
) -> ApiResult<Database> {
    let site = load_site_checked(&state, &auth, &id)?;
    validate_db_name(&req.name).map_err(|e| err(StatusCode::BAD_REQUEST, e.to_string()))?;
    let was_empty = state.db.list_site_databases(&site.id).map(|d| d.is_empty()).unwrap_or(false);
    let charset = req.charset.as_deref().unwrap_or("utf8mb4").to_string();
    let ext_conn = if let Some(ref sid) = req.db_server_id {
        if !sid.trim().is_empty() {
            let (_srv_name, host, port, mu, mp, is_local) = state
                .db
                .get_db_server_credentials(sid)
                .map_err(|e| err(StatusCode::BAD_REQUEST, e.to_string()))?;
            if is_local {
                None
            } else {
                Some((host, port, mu, mp))
            }
        } else {
            None
        }
    } else {
        None
    };
    let backend = state.backend.clone();
    let db_name_bg = req.name.clone();
    let charset_bg = charset.clone();
    let db_user_bg = req.username.clone();
    let db_pass_bg = req.password.clone();
    tokio::task::spawn_blocking(move || {
        let conn_ref = ext_conn
            .as_ref()
            .map(|(h, p, u, pw)| (h.as_str(), *p, u.as_str(), pw.as_str()));
        backend.create_db_with_options(
            &db_name_bg,
            &charset_bg,
            conn_ref,
            db_user_bg.as_deref(),
            db_pass_bg.as_deref(),
        )
    })
    .await
    .map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
    .map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    let db = state
        .db
        .create_database(
            &site.id,
            req.db_server_id.as_deref(),
            &req.name,
            req.charset.as_deref().unwrap_or("utf8mb4"),
            req.username.as_deref(),
            req.password.as_deref(),
        )
        .map_err(|e| err(StatusCode::CONFLICT, e.to_string()))?;
    if site.site_type == SiteType::WordPress && was_empty {
        if let (Some(u), Some(p)) = (req.username.clone(), req.password.clone()) {
            if !u.is_empty() {
                let bg_backend = state.backend.clone();
                let bg_site = site.clone();
                let bg_db = req.name.clone();
                let _ = tokio::task::spawn_blocking(move || {
                    let _ = bg_backend.reinit_wordpress_db(&bg_site, &bg_db, &u, &p);
                })
                .await;
            }
        }
    }
    let _ = state.db.log_event(Some(&auth.user.id), &auth.user.username, "db.create", &db.name, &site.domain, &auth.ip);
    Ok(Json(db))
}

pub async fn delete_database(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((id, db_id)): Path<(String, String)>,
) -> ApiResult<Value> {
    let site = load_site_checked(&state, &auth, &id)?;
    let target = state
        .db
        .list_site_databases(&site.id)
        .map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .into_iter()
        .find(|d| d.id == db_id || d.name == db_id)
        .ok_or_else(|| err(StatusCode::NOT_FOUND, "Database not found in this site"))?;
    let backend = state.backend.clone();
    let target_name = target.name.clone();
    tokio::task::spawn_blocking(move || backend.drop_db(&target_name))
        .await
        .map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    state.db.delete_database(&target.id).map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    let _ = state.db.log_event(Some(&auth.user.id), &auth.user.username, "db.delete", &target.name, &site.domain, &auth.ip);
    Ok(Json(json!({ "deleted": true })))
}

#[derive(Deserialize)]
pub struct AddDbUserReq {
    pub username: String,
    pub password: String,
    pub privilege: DbPrivilege,
}

pub async fn add_db_user(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((id, db_id)): Path<(String, String)>,
    Json(req): Json<AddDbUserReq>,
) -> ApiResult<DbUser> {
    let site = load_site_checked(&state, &auth, &id)?;
    validate_db_name(&req.username).map_err(|e| err(StatusCode::BAD_REQUEST, e.to_string()))?;
    let target = state
        .db
        .list_site_databases(&site.id)
        .map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .into_iter()
        .find(|d| d.id == db_id || d.name == db_id)
        .ok_or_else(|| err(StatusCode::NOT_FOUND, "Database not found in this site"))?;
    let ro = req.privilege == DbPrivilege::ReadOnly;
    let backend = state.backend.clone();
    let target_name = target.name.clone();
    let req_user = req.username.clone();
    let req_pass = req.password.clone();
    tokio::task::spawn_blocking(move || {
        backend.create_db_user(&target_name, &req_user, &req_pass, ro)
    })
    .await
    .map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
    .map_err(|e| err(StatusCode::BAD_REQUEST, e.to_string()))?;
    let u = state
        .db
        .add_db_user(&target.id, &req.username, &req.password, &req.privilege)
        .map_err(|e| err(StatusCode::BAD_REQUEST, e.to_string()))?;
    let _ = state.db.log_event(Some(&auth.user.id), &auth.user.username, "db.user.create", &u.username, &format!("Site: {}", site.domain), &auth.ip);
    Ok(Json(u))
}

pub async fn delete_db_user(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((id, db_id, user_id)): Path<(String, String, String)>,
) -> ApiResult<Value> {
    let site = load_site_checked(&state, &auth, &id)?;
    let dbs = state
        .db
        .list_site_databases(&site.id)
        .map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    let target_user = dbs
        .into_iter()
        .filter(|d| d.id == db_id || d.name == db_id)
        .flat_map(|d| d.users.into_iter())
        .find(|u| u.id == user_id)
        .ok_or_else(|| err(StatusCode::NOT_FOUND, "Database user not found in this site"))?;
    let backend = state.backend.clone();
    let target_uname = target_user.username.clone();
    tokio::task::spawn_blocking(move || backend.drop_db_user(&target_uname))
        .await
        .map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    state.db.delete_db_user(&target_user.id).map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    let _ = state.db.log_event(Some(&auth.user.id), &auth.user.username, "db.user.delete", &target_user.username, &format!("Site: {}", site.domain), &auth.ip);
    Ok(Json(json!({ "deleted": true })))
}

pub async fn export_database(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((id, db_id)): Path<(String, String)>,
) -> ApiResult<Value> {
    let site = load_site_checked(&state, &auth, &id)?;
    let db_name = state
        .db
        .list_site_databases(&site.id)
        .ok()
        .and_then(|dbs| dbs.into_iter().find(|d| d.id == db_id || d.name == db_id))
        .map(|d| d.name)
        .unwrap_or(db_id);
    let filename = format!("backup-{}-{}.sql", db_name, Utc::now().format("%Y%m%d%H%M%S"));
    let dest = std::path::PathBuf::from(&site.root_dir).join(&filename);
    let backend = state.backend.clone();
    let db_name_bg = db_name.clone();
    let site_bg = site.clone();
    let filename_bg = filename.clone();
    let sql_dump = tokio::task::spawn_blocking(move || {
        let dump = backend.export_db(&db_name_bg, &dest)?;
        let _ = backend.fix_file_ownership(&site_bg, &filename_bg);
        Ok::<String, nuvra_core::backend::BackendError>(dump)
    })
    .await
    .map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
    .map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    let _ = state.db.log_event(Some(&auth.user.id), &auth.user.username, "db.export", &db_name, &format!("Exported {} on {}", filename, site.domain), &auth.ip);
    Ok(Json(json!({ "file": filename, "sql": sql_dump })))
}

#[derive(Deserialize, Default)]
pub struct ImportDbReq {
    pub file: Option<String>,
    #[serde(default)]
    pub delete_after: bool,
    #[serde(default)]
    pub async_job: bool,
}

#[derive(Clone)]
struct DbImportJobState {
    site_id: String,
    status: String,
    percent: u8,
    message: String,
}

static DB_IMPORT_PROGRESS: std::sync::OnceLock<std::sync::Mutex<std::collections::HashMap<String, DbImportJobState>>> =
    std::sync::OnceLock::new();

fn set_db_import_progress(job_id: &str, site_id: &str, status: &str, percent: u8, message: &str) {
    let map = DB_IMPORT_PROGRESS.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()));
    if let Ok(mut guard) = map.lock() {
        if guard.len() > 200 {
            guard.clear();
        }
        guard.insert(
            job_id.to_string(),
            DbImportJobState {
                site_id: site_id.to_string(),
                status: status.to_string(),
                percent,
                message: message.to_string(),
            },
        );
    }
}

pub async fn get_db_import_progress(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((id, job_id)): Path<(String, String)>,
) -> ApiResult<Value> {
    let site = load_site_checked(&state, &auth, &id)?;
    let map = DB_IMPORT_PROGRESS.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()));
    let entry = map
        .lock()
        .ok()
        .and_then(|g| g.get(&job_id).cloned())
        .filter(|e| e.site_id == site.id)
        .unwrap_or(DbImportJobState {
            site_id: site.id,
            status: "running".to_string(),
            percent: 0,
            message: "Starting import...".to_string(),
        });
    Ok(Json(json!({
        "status": entry.status,
        "percent": entry.percent,
        "message": entry.message,
    })))
}

pub async fn import_database(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((id, db_id)): Path<(String, String)>,
    body: Option<Json<ImportDbReq>>,
) -> ApiResult<Value> {
    let site = load_site_checked(&state, &auth, &id)?;
    let db_name = state
        .db
        .list_site_databases(&site.id)
        .map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .into_iter()
        .find(|d| d.id == db_id || d.name == db_id)
        .map(|d| d.name)
        .ok_or_else(|| err(StatusCode::NOT_FOUND, "Database not found in this site"))?;

    if let Some(Json(req)) = body {
        if let Some(rel) = req.file {
            if !rel.trim().is_empty() {
                let src = nuvra_core::validation::safe_join_path(
                    std::path::Path::new(&site.root_dir),
                    &rel,
                )
                .map_err(|e| err(StatusCode::BAD_REQUEST, e.to_string()))?;

                if req.async_job {
                    let job_id = Uuid::new_v4().to_string();
                    set_db_import_progress(&job_id, &site.id, "running", 1, "Starting SQL import...");
                    let state_bg = state.clone();
                    let site_id_bg = site.id.clone();
                    let site_domain_bg = site.domain.clone();
                    let db_name_bg = db_name.clone();
                    let rel_bg = rel.clone();
                    let job_id_bg = job_id.clone();
                    let delete_after = req.delete_after;
                    let user_id_bg = auth.user.id.clone();
                    let username_bg = auth.user.username.clone();
                    let ip_bg = auth.ip.clone();

                    tokio::spawn(async move {
                        let backend = state_bg.backend.clone();
                        let db_name_inner = db_name_bg.clone();
                        let site_id_inner = site_id_bg.clone();
                        let job_id_inner = job_id_bg.clone();
                        let src_inner = src.clone();

                        let res = tokio::task::spawn_blocking(move || {
                            let cb = |pct: u8, msg: &str| {
                                set_db_import_progress(&job_id_inner, &site_id_inner, "running", pct, msg);
                            };
                            backend.import_db_with_progress(&db_name_inner, &src_inner, Some(&cb))
                        })
                        .await;

                        if delete_after {
                            let _ = tokio::fs::remove_file(&src).await;
                        }

                        match res {
                            Ok(Ok(msg)) => {
                                set_db_import_progress(&job_id_bg, &site_id_bg, "done", 100, &msg);
                                let _ = state_bg.db.log_event(
                                    Some(&user_id_bg),
                                    &username_bg,
                                    "db.import",
                                    &db_name_bg,
                                    &format!("Imported {} on {}", rel_bg, site_domain_bg),
                                    &ip_bg,
                                );
                            }
                            Ok(Err(e)) => {
                                set_db_import_progress(&job_id_bg, &site_id_bg, "error", 0, &e.to_string());
                            }
                            Err(e) => {
                                set_db_import_progress(&job_id_bg, &site_id_bg, "error", 0, &e.to_string());
                            }
                        }
                    });

                    return Ok(Json(json!({
                        "job_id": job_id,
                        "status": "running",
                        "message": "Import started"
                    })));
                }

                let backend = state.backend.clone();
                let db_name_bg = db_name.clone();
                let src_bg = src.clone();
                let res = tokio::task::spawn_blocking(move || backend.import_db(&db_name_bg, &src_bg))
                    .await
                    .map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
                if req.delete_after {
                    let _ = tokio::fs::remove_file(&src).await;
                }
                let msg = res.map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
                let _ = state.db.log_event(Some(&auth.user.id), &auth.user.username, "db.import", &db_name, &format!("Imported {} on {}", rel, site.domain), &auth.ip);
                return Ok(Json(json!({ "message": msg })));
            }
        }
    }
    Ok(Json(json!({ "message": format!("Database '{}' ready for import", db_name) })))
}

#[derive(Deserialize, Default)]
pub struct PmaOpenReq {
    #[serde(default)]
    pub read_only: bool,
}

pub async fn open_phpmyadmin(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((id, db_id)): Path<(String, String)>,
    body: Option<Json<PmaOpenReq>>,
) -> ApiResult<Value> {
    let site = load_site_checked(&state, &auth, &id)?;
    let db_name = state
        .db
        .list_site_databases(&site.id)
        .ok()
        .and_then(|dbs| dbs.into_iter().find(|d| d.id == db_id).map(|d| d.name))
        .ok_or_else(|| err(StatusCode::NOT_FOUND, "Database not found"))?;

    let read_only = body.map(|b| b.read_only).unwrap_or(false);
    let backend = state.backend.clone();
    let db_name_bg = db_name.clone();
    let sso_res = tokio::task::spawn_blocking(move || backend.create_pma_sso_session(&db_name_bg, read_only))
        .await
        .map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    let url = match sso_res {
        Ok(Some((sso_user, sso_pass))) => {
            let token = crate::routes::phpmyadmin::store_sso_token(
                db_name.clone(),
                sso_user,
                sso_pass,
            );
            format!("/phpmyadmin/nuvra-sso.php?token={}&db={}", token, db_name)
        }
        Ok(None) => format!("/phpmyadmin/?db={}", db_name),
        Err(e) => return Err(err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string())),
    };

    let _ = state.db.log_event(Some(&auth.user.id), &auth.user.username, "db.phpmyadmin", &db_name, &format!("Opened phpMyAdmin on {}", site.domain), &auth.ip);
    Ok(Json(json!({ "url": url })))
}

// 4. SSL/TLS
pub async fn list_ssl(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
) -> ApiResult<Vec<SslCertificate>> {
    let site = load_site_checked(&state, &auth, &id)?;
    let certs = state.db.list_site_ssl(&site.id).map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(Json(certs))
}

pub async fn issue_letsencrypt(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
) -> ApiResult<SslCertificate> {
    let mut site = load_site_checked(&state, &auth, &id)?;
    let backend = state.backend.clone();
    let site_bg = site.clone();
    let (cert, updated_vhost) = tokio::task::spawn_blocking(move || -> Result<(SslCertificate, Option<String>), String> {
        let cert = backend
            .issue_letsencrypt_ssl(&site_bg)
            .map_err(|e| e.to_string())?;
        let (cert_path, key_path) = backend
            .write_ssl_files(
                &site_bg.domain,
                &cert.cert_pem,
                &cert.key_pem,
                cert.chain_pem.as_deref(),
            )
            .map_err(|e| e.to_string())?;
        let vhost = render_vhost(&site_bg, Some((&cert_path, &key_path)));
        backend
            .write_vhost_and_reload(&site_bg.domain, &vhost)
            .map_err(|e| e.to_string())?;
        Ok((cert, Some(vhost)))
    })
    .await
    .map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
    .map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    if let Some(vhost) = updated_vhost {
        site.vhost_content = vhost;
        let _ = state.db.update_site(&site);
    }
    state.db.insert_ssl(&cert).map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    let _ = state.db.log_event(Some(&auth.user.id), &auth.user.username, "ssl.letsencrypt", &site.domain, "Issued Let's Encrypt certificate", &auth.ip);
    Ok(Json(cert))
}

#[derive(Deserialize)]
pub struct ImportSslReq {
    pub cert_pem: String,
    pub key_pem: String,
    pub chain_pem: Option<String>,
}

pub async fn import_ssl(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
    Json(req): Json<ImportSslReq>,
) -> ApiResult<SslCertificate> {
    let mut site = load_site_checked(&state, &auth, &id)?;
    let now = Utc::now();
    let cert = SslCertificate {
        id: Uuid::new_v4().to_string(),
        site_id: site.id.clone(),
        issuer: "Custom Imported Certificate".to_string(),
        valid_from: now.to_rfc3339(),
        valid_until: (now + chrono::Duration::days(365)).to_rfc3339(),
        sans: vec![site.domain.clone()],
        is_letsencrypt: false,
        cert_pem: req.cert_pem,
        key_pem: req.key_pem,
        chain_pem: req.chain_pem,
        created_at: now.to_rfc3339(),
    };
    let backend = state.backend.clone();
    let site_bg = site.clone();
    let cert_pem = cert.cert_pem.clone();
    let key_pem = cert.key_pem.clone();
    let chain_pem = cert.chain_pem.clone();
    let updated_vhost = tokio::task::spawn_blocking(move || {
        if let Ok((cert_path, key_path)) = backend.write_ssl_files(
            &site_bg.domain,
            &cert_pem,
            &key_pem,
            chain_pem.as_deref(),
        ) {
            let vhost = render_vhost(&site_bg, Some((&cert_path, &key_path)));
            let _ = backend.write_vhost_and_reload(&site_bg.domain, &vhost);
            Some(vhost)
        } else {
            None
        }
    })
    .await
    .map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    if let Some(vhost) = updated_vhost {
        site.vhost_content = vhost;
        let _ = state.db.update_site(&site);
    }
    state.db.insert_ssl(&cert).map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    let _ = state.db.log_event(Some(&auth.user.id), &auth.user.username, "ssl.import", &site.domain, "Imported custom SSL certificate", &auth.ip);
    Ok(Json(cert))
}

// 5. Site Security
pub async fn get_site_security(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
) -> ApiResult<SiteSecurity> {
    let site = load_site_checked(&state, &auth, &id)?;
    Ok(Json(site.security))
}

#[derive(Deserialize)]
pub struct UpdateSiteSecurityReq {
    pub basic_auth_enabled: bool,
    pub basic_auth_user: Option<String>,
    pub basic_auth_password: Option<String>,
    pub ip_blocklist: Vec<String>,
    pub bot_blocklist: Vec<String>,
}

pub async fn update_site_security(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
    Json(req): Json<UpdateSiteSecurityReq>,
) -> ApiResult<SiteSecurity> {
    for ip in &req.ip_blocklist {
        if !ip.trim().is_empty() {
            validate_ip_or_cidr(ip).map_err(|e| err(StatusCode::BAD_REQUEST, e.to_string()))?;
        }
    }
    let mut site = load_site_checked(&state, &auth, &id)?;
    site.security.basic_auth_enabled = req.basic_auth_enabled;
    if let Some(u) = req.basic_auth_user {
        site.security.basic_auth_user = Some(u);
    }
    if let Some(pw) = req.basic_auth_password {
        if !pw.is_empty() {
            let hash = state.backend.hash_htpasswd(&pw).ok();
            site.security.basic_auth_password_hash = hash.clone();
            if let (Some(u), Some(h)) = (&site.security.basic_auth_user, &hash) {
                let _ = state.backend.write_htpasswd(&site, u, h);
            }
        }
    }
    site.security.ip_blocklist = req.ip_blocklist;
    for bot in &req.bot_blocklist {
        let b = bot.trim();
        if b.is_empty() || !b.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | '+')) {
            return Err(err(StatusCode::BAD_REQUEST, format!("Invalid bot pattern: '{}'", bot)));
        }
    }
    site.security.bot_blocklist = req.bot_blocklist.into_iter().map(|s| s.trim().to_string()).collect();
    let ssl_cert = format!("/etc/nginx/ssl/{}/fullchain.pem", site.domain);
    let ssl_key = format!("/etc/nginx/ssl/{}/privkey.pem", site.domain);
    let ssl_pair = if std::path::Path::new(&ssl_cert).exists() && std::path::Path::new(&ssl_key).exists() {
        Some((ssl_cert.as_str(), ssl_key.as_str()))
    } else {
        None
    };
    site.vhost_content = render_vhost(&site, ssl_pair);
    let _ = state.backend.write_vhost_and_reload(&site.domain, &site.vhost_content);
    state.db.update_site(&site).map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    let _ = state.db.log_event(Some(&auth.user.id), &auth.user.username, "site.security.update", &site.domain, "Updated Basic Auth / IP / Bot security", &auth.ip);
    Ok(Json(site.security))
}

// 6. SSH / FTP
pub async fn list_ssh(State(state): State<AppState>, auth: AuthUser, Path(id): Path<String>) -> ApiResult<Vec<SshUser>> {
    let site = load_site_checked(&state, &auth, &id)?;
    Ok(Json(state.db.list_ssh_users(&site.id).map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?))
}

#[derive(Deserialize)]
pub struct CreateSshReq {
    pub username: String,
    pub password: String,
}

pub async fn create_ssh(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
    Json(req): Json<CreateSshReq>,
) -> ApiResult<SshUser> {
    let site = load_site_checked(&state, &auth, &id)?;
    validate_username(&req.username).map_err(|e| err(StatusCode::BAD_REQUEST, e.to_string()))?;
    state.backend.create_os_ssh_user(&site.site_user, &req.username, &req.password, &site.root_dir)
        .map_err(|e| err(StatusCode::BAD_REQUEST, e.to_string()))?;
    let u = state.db.create_ssh_user(&site.id, &req.username, &req.password, &site.root_dir)
        .map_err(|e| err(StatusCode::BAD_REQUEST, e.to_string()))?;
    let _ = state.db.log_event(Some(&auth.user.id), &auth.user.username, "ssh.create", &u.username, &site.domain, &auth.ip);
    Ok(Json(u))
}

#[derive(Deserialize)]
pub struct AddSshKeyReq {
    pub public_key: String,
}

pub async fn add_ssh_key(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((id, ssh_id)): Path<(String, String)>,
    Json(req): Json<AddSshKeyReq>,
) -> ApiResult<SshUser> {
    let site = load_site_checked(&state, &auth, &id)?;
    let exists = state
        .db
        .list_ssh_users(&site.id)
        .map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .into_iter()
        .any(|u| u.id == ssh_id);
    if !exists {
        return Err(err(StatusCode::NOT_FOUND, "SSH user not found in this site"));
    }
    let u = state.db.add_ssh_public_key(&ssh_id, &req.public_key)
        .map_err(|e| err(StatusCode::BAD_REQUEST, e.to_string()))?;
    let _ = state.backend.sync_ssh_keys(&site, &u.public_keys);
    let _ = state.db.log_event(Some(&auth.user.id), &auth.user.username, "ssh.key.add", &u.username, &site.domain, &auth.ip);
    Ok(Json(u))
}

pub async fn delete_ssh(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((id, ssh_id)): Path<(String, String)>,
) -> ApiResult<Value> {
    let site = load_site_checked(&state, &auth, &id)?;
    let target = state
        .db
        .list_ssh_users(&site.id)
        .map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .into_iter()
        .find(|u| u.id == ssh_id)
        .ok_or_else(|| err(StatusCode::NOT_FOUND, "SSH user not found in this site"))?;
    if target.username != site.site_user {
        let _ = state.backend.delete_os_user(&target.username);
    }
    state.db.delete_ssh_user(&target.id).map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    let _ = state.db.log_event(Some(&auth.user.id), &auth.user.username, "ssh.delete", &target.username, &site.domain, &auth.ip);
    Ok(Json(json!({ "deleted": true })))
}

pub async fn list_ftp(State(state): State<AppState>, auth: AuthUser, Path(id): Path<String>) -> ApiResult<Vec<FtpUser>> {
    let site = load_site_checked(&state, &auth, &id)?;
    Ok(Json(state.db.list_ftp_users(&site.id).map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?))
}

#[derive(Deserialize)]
pub struct CreateFtpReq {
    pub username: String,
    pub password: String,
    pub directory: Option<String>,
}

pub async fn create_ftp(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
    Json(req): Json<CreateFtpReq>,
) -> ApiResult<FtpUser> {
    let site = load_site_checked(&state, &auth, &id)?;
    validate_username(&req.username).map_err(|e| err(StatusCode::BAD_REQUEST, e.to_string()))?;
    let dir = req.directory.unwrap_or_else(|| "/".to_string());
    let clean_sub = dir.trim_matches('/');
    let os_dir = if clean_sub.is_empty() {
        site.root_dir.clone()
    } else {
        nuvra_core::validation::safe_join_path(std::path::Path::new(&site.root_dir), clean_sub)
            .map_err(|e| err(StatusCode::BAD_REQUEST, e.to_string()))?
            .to_string_lossy()
            .to_string()
    };
    state.backend.create_os_ftp_user(&site.site_user, &req.username, &req.password, &os_dir)
        .map_err(|e| err(StatusCode::BAD_REQUEST, e.to_string()))?;
    let u = state.db.create_ftp_user(&site.id, &req.username, &req.password, &dir)
        .map_err(|e| err(StatusCode::BAD_REQUEST, e.to_string()))?;
    let _ = state.db.log_event(Some(&auth.user.id), &auth.user.username, "ftp.create", &u.username, &site.domain, &auth.ip);
    Ok(Json(u))
}

pub async fn delete_ftp(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((id, ftp_id)): Path<(String, String)>,
) -> ApiResult<Value> {
    let site = load_site_checked(&state, &auth, &id)?;
    let target = state
        .db
        .list_ftp_users(&site.id)
        .map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .into_iter()
        .find(|u| u.id == ftp_id)
        .ok_or_else(|| err(StatusCode::NOT_FOUND, "FTP user not found in this site"))?;
    if target.username != site.site_user {
        let _ = state.backend.delete_os_user(&target.username);
    }
    state.db.delete_ftp_user(&target.id).map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    let _ = state.db.log_event(Some(&auth.user.id), &auth.user.username, "ftp.delete", &target.username, &site.domain, &auth.ip);
    Ok(Json(json!({ "deleted": true })))
}

// 7. File Manager
#[derive(Deserialize)]
pub struct FilePathQuery {
    pub path: Option<String>,
}

pub async fn list_files(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
    Query(q): Query<FilePathQuery>,
) -> ApiResult<Vec<FileEntry>> {
    let site = load_site_checked(&state, &auth, &id)?;
    let rel = q.path.unwrap_or_default();
    let backend = state.backend.clone();
    let entries = tokio::task::spawn_blocking(move || backend.list_files(&site, &rel))
        .await
        .map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .map_err(|e| err(StatusCode::BAD_REQUEST, e.to_string()))?;
    Ok(Json(entries))
}

pub async fn read_file_content(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
    Query(q): Query<FilePathQuery>,
) -> ApiResult<Value> {
    let site = load_site_checked(&state, &auth, &id)?;
    let rel = q.path.unwrap_or_default();
    let rel_bg = rel.clone();
    let backend = state.backend.clone();
    let content = tokio::task::spawn_blocking(move || backend.read_file(&site, &rel_bg))
        .await
        .map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .map_err(|e| err(StatusCode::BAD_REQUEST, e.to_string()))?;
    Ok(Json(json!({ "path": rel, "content": content })))
}

#[derive(Deserialize)]
pub struct WriteFileReq {
    pub path: String,
    pub content: String,
}

pub async fn write_file_content(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
    Json(req): Json<WriteFileReq>,
) -> ApiResult<Value> {
    let site = load_site_checked(&state, &auth, &id)?;
    let backend = state.backend.clone();
    let site_bg = site.clone();
    let path_bg = req.path.clone();
    let content_bg = req.content;
    tokio::task::spawn_blocking(move || backend.write_file(&site_bg, &path_bg, content_bg.as_bytes()))
        .await
        .map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .map_err(|e| err(StatusCode::BAD_REQUEST, e.to_string()))?;
    let _ = state.db.log_event(Some(&auth.user.id), &auth.user.username, "file.write", &req.path, &site.domain, &auth.ip);
    Ok(Json(json!({ "saved": true })))
}

#[derive(Deserialize)]
pub struct MkdirReq {
    pub path: String,
}

pub async fn mkdir_file(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
    Json(req): Json<MkdirReq>,
) -> ApiResult<Value> {
    let site = load_site_checked(&state, &auth, &id)?;
    let backend = state.backend.clone();
    let site_bg = site.clone();
    let path_bg = req.path.clone();
    tokio::task::spawn_blocking(move || backend.mkdir(&site_bg, &path_bg))
        .await
        .map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .map_err(|e| err(StatusCode::BAD_REQUEST, e.to_string()))?;
    let _ = state.db.log_event(Some(&auth.user.id), &auth.user.username, "file.mkdir", &req.path, &site.domain, &auth.ip);
    Ok(Json(json!({ "created": true })))
}

fn max_upload_bytes() -> Option<u64> {
    let mb = std::env::var("NUVRA_MAX_UPLOAD_MB")
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(16384);
    if mb == 0 {
        None
    } else {
        Some(mb.saturating_mul(1024 * 1024))
    }
}

fn validate_upload_id(upload_id: &str) -> Result<(), ApiError> {
    if upload_id.len() < 8
        || upload_id.len() > 64
        || !upload_id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Err(err(StatusCode::BAD_REQUEST, "Invalid upload_id"));
    }
    Ok(())
}

fn validate_single_filename(filename: &str) -> Result<(), ApiError> {
    let trimmed = filename.trim();
    if trimmed.is_empty()
        || trimmed == "."
        || trimmed == ".."
        || trimmed.contains('/')
        || trimmed.contains('\\')
        || trimmed.contains('\0')
    {
        return Err(err(StatusCode::BAD_REQUEST, "Invalid filename"));
    }
    Ok(())
}

pub async fn upload_file(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
    Query(q): Query<FilePathQuery>,
    mut multipart: Multipart,
) -> ApiResult<Value> {
    use tokio::io::AsyncWriteExt;

    let site = load_site_checked(&state, &auth, &id)?;
    let dir = q.path.unwrap_or_default();
    let max_bytes = max_upload_bytes();

    let root = std::path::PathBuf::from(&site.root_dir);
    let mut uploaded = Vec::new();
    while let Some(mut field) = multipart.next_field().await.map_err(|e| err(StatusCode::BAD_REQUEST, e.to_string()))? {
        if let Some(filename) = field.file_name().map(|s| s.to_string()) {
            let rel = if dir.trim_matches('/').is_empty() {
                filename.clone()
            } else {
                format!("{}/{}", dir.trim_matches('/'), filename)
            };
            let dest = nuvra_core::validation::safe_join_path(&root, &rel)
                .map_err(|e| err(StatusCode::BAD_REQUEST, e.to_string()))?;
            if let Some(parent) = dest.parent() {
                tokio::fs::create_dir_all(parent)
                    .await
                    .map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
            }
            let mut out_file = tokio::fs::File::create(&dest)
                .await
                .map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
            let mut written: u64 = 0;
            while let Some(chunk) = field.chunk().await.map_err(|e| err(StatusCode::BAD_REQUEST, e.to_string()))? {
                written += chunk.len() as u64;
                if let Some(limit) = max_bytes {
                    if written > limit {
                        drop(out_file);
                        let _ = tokio::fs::remove_file(&dest).await;
                        return Err(err(
                            StatusCode::PAYLOAD_TOO_LARGE,
                            format!(
                                "Upload exceeds maximum allowed size ({} MB). Set NUVRA_MAX_UPLOAD_MB=0 for unlimited.",
                                limit / (1024 * 1024)
                            ),
                        ));
                    }
                }
                out_file
                    .write_all(&chunk)
                    .await
                    .map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, format!("Disk write failed: {}", e)))?;
            }
            out_file
                .flush()
                .await
                .map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
            drop(out_file);
            let backend = state.backend.clone();
            let site_bg = site.clone();
            let rel_bg = rel.clone();
            let _ = tokio::task::spawn_blocking(move || backend.fix_file_ownership(&site_bg, &rel_bg)).await;
            uploaded.push(rel);
        }
    }
    if !uploaded.is_empty() {
        let _ = state.db.log_event(Some(&auth.user.id), &auth.user.username, "file.upload", &uploaded.join(", "), &site.domain, &auth.ip);
    }
    Ok(Json(json!({ "uploaded": uploaded })))
}

#[derive(Deserialize)]
pub struct UploadChunkQuery {
    pub path: Option<String>,
    pub filename: String,
    pub upload_id: String,
    pub offset: u64,
    pub total_size: u64,
    #[serde(default)]
    pub is_last: bool,
}

#[derive(Deserialize)]
pub struct AbortChunkQuery {
    pub path: Option<String>,
    pub upload_id: String,
}

pub async fn upload_file_chunk(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
    Query(q): Query<UploadChunkQuery>,
    body: axum::body::Body,
) -> ApiResult<Value> {
    use futures_util::StreamExt;
    use tokio::io::{AsyncSeekExt, AsyncWriteExt};

    const MAX_CHUNK_BYTES: u64 = 64 * 1024 * 1024;

    let site = load_site_checked(&state, &auth, &id)?;
    validate_upload_id(&q.upload_id)?;
    validate_single_filename(&q.filename)?;

    let max_bytes = max_upload_bytes();
    if let Some(limit) = max_bytes {
        if q.total_size > limit || q.offset > limit {
            return Err(err(
                StatusCode::PAYLOAD_TOO_LARGE,
                format!(
                    "Upload exceeds maximum allowed size ({} MB). Set NUVRA_MAX_UPLOAD_MB=0 for unlimited.",
                    limit / (1024 * 1024)
                ),
            ));
        }
    }

    let root = std::path::PathBuf::from(&site.root_dir);
    let clean_dir = q.path.as_deref().unwrap_or("").trim_matches('/');
    let rel = if clean_dir.is_empty() {
        q.filename.clone()
    } else {
        format!("{}/{}", clean_dir, q.filename)
    };
    let dest = nuvra_core::validation::safe_join_path(&root, &rel)
        .map_err(|e| err(StatusCode::BAD_REQUEST, e.to_string()))?;

    let part_name = format!(".nuvra-upload-{}.part", q.upload_id);
    let part_rel = if clean_dir.is_empty() {
        part_name
    } else {
        format!("{}/{}", clean_dir, part_name)
    };
    let part_path = nuvra_core::validation::safe_join_path(&root, &part_rel)
        .map_err(|e| err(StatusCode::BAD_REQUEST, e.to_string()))?;

    if let Some(parent) = part_path.parent() {
        tokio::fs::create_dir_all(parent)
            .await
            .map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    }

    let mut out_file = if q.offset == 0 {
        tokio::fs::OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .open(&part_path)
            .await
            .map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, format!("Cannot create temp file: {}", e)))?
    } else {
        let meta = tokio::fs::metadata(&part_path).await.map_err(|_| {
            err(
                StatusCode::CONFLICT,
                "Upload session expired or missing; please retry upload",
            )
        })?;
        if meta.len() < q.offset {
            return Err(err(
                StatusCode::CONFLICT,
                format!(
                    "Upload offset mismatch (server has {} bytes, expected >= {})",
                    meta.len(),
                    q.offset
                ),
            ));
        }
        let mut f = tokio::fs::OpenOptions::new()
            .write(true)
            .open(&part_path)
            .await
            .map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, format!("Cannot open temp file: {}", e)))?;
        f.seek(std::io::SeekFrom::Start(q.offset))
            .await
            .map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, format!("Seek failed: {}", e)))?;
        f
    };

    let mut stream = body.into_data_stream();
    let mut chunk_written: u64 = 0;
    while let Some(next) = stream.next().await {
        let bytes = next.map_err(|e| err(StatusCode::BAD_REQUEST, format!("Chunk stream error: {}", e)))?;
        chunk_written = chunk_written.saturating_add(bytes.len() as u64);
        if chunk_written > MAX_CHUNK_BYTES {
            return Err(err(
                StatusCode::PAYLOAD_TOO_LARGE,
                "Single upload chunk exceeds 64 MB limit",
            ));
        }
        let end_pos = q.offset.saturating_add(chunk_written);
        if let Some(limit) = max_bytes {
            if end_pos > limit {
                drop(out_file);
                let _ = tokio::fs::remove_file(&part_path).await;
                return Err(err(
                    StatusCode::PAYLOAD_TOO_LARGE,
                    format!(
                        "Upload exceeds maximum allowed size ({} MB). Set NUVRA_MAX_UPLOAD_MB=0 for unlimited.",
                        limit / (1024 * 1024)
                    ),
                ));
            }
        }
        out_file
            .write_all(&bytes)
            .await
            .map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, format!("Disk write failed: {}", e)))?;
    }

    let end_pos = q.offset.saturating_add(chunk_written);
    if q.is_last {
        if end_pos != q.total_size {
            return Err(err(
                StatusCode::BAD_REQUEST,
                format!(
                    "Incomplete final chunk (received {} bytes, expected {} bytes)",
                    end_pos, q.total_size
                ),
            ));
        }
        out_file
            .set_len(end_pos)
            .await
            .map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, format!("Finalize truncate failed: {}", e)))?;
        out_file
            .flush()
            .await
            .map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, format!("Flush failed: {}", e)))?;
        drop(out_file);

        tokio::fs::rename(&part_path, &dest)
            .await
            .map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, format!("Failed to finalize upload: {}", e)))?;

        let backend = state.backend.clone();
        let site_bg = site.clone();
        let rel_bg = rel.clone();
        let _ = tokio::task::spawn_blocking(move || backend.fix_file_ownership(&site_bg, &rel_bg)).await;

        let _ = state.db.log_event(
            Some(&auth.user.id),
            &auth.user.username,
            "file.upload",
            &rel,
            &site.domain,
            &auth.ip,
        );
        Ok(Json(json!({ "completed": true, "path": rel, "received": end_pos })))
    } else {
        out_file
            .flush()
            .await
            .map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, format!("Flush failed: {}", e)))?;
        Ok(Json(json!({ "completed": false, "received": end_pos })))
    }
}

pub async fn abort_upload_chunk(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
    Query(q): Query<AbortChunkQuery>,
) -> ApiResult<Value> {
    let site = load_site_checked(&state, &auth, &id)?;
    validate_upload_id(&q.upload_id)?;
    let root = std::path::PathBuf::from(&site.root_dir);
    let clean_dir = q.path.as_deref().unwrap_or("").trim_matches('/');
    let part_name = format!(".nuvra-upload-{}.part", q.upload_id);
    let part_rel = if clean_dir.is_empty() {
        part_name
    } else {
        format!("{}/{}", clean_dir, part_name)
    };
    let part_path = nuvra_core::validation::safe_join_path(&root, &part_rel)
        .map_err(|e| err(StatusCode::BAD_REQUEST, e.to_string()))?;
    let _ = tokio::fs::remove_file(&part_path).await;
    Ok(Json(json!({ "aborted": true })))
}

#[derive(Deserialize)]
pub struct DownloadTicketReq {
    pub path: String,
}

pub async fn create_download_ticket(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
    Json(req): Json<DownloadTicketReq>,
) -> ApiResult<Value> {
    let site = load_site_checked(&state, &auth, &id)?;
    let ticket = state.download_tickets.issue(&site.id, &req.path);
    Ok(Json(json!({ "ticket": ticket })))
}

#[derive(Deserialize)]
pub struct DownloadFileQuery {
    pub path: Option<String>,
    pub ticket: Option<String>,
}

pub async fn download_file(
    State(state): State<AppState>,
    headers: axum::http::HeaderMap,
    Path(id): Path<String>,
    Query(q): Query<DownloadFileQuery>,
) -> Result<impl IntoResponse, ApiError> {
    let rel = q.path.unwrap_or_default();
    let site = state
        .db
        .get_site(&id)
        .map_err(|_| err(StatusCode::NOT_FOUND, "Site not found"))?;

    let bearer_or_cookie = headers
        .get(axum::http::header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.strip_prefix("Bearer "))
        .map(|s| s.to_string())
        .or_else(|| crate::auth::extract_cookie_token(&headers));

    let authorized = if let Some(ref token) = bearer_or_cookie {
        match state.db.get_session_user(token).ok().flatten() {
            Some(u) if u.active => match u.role {
                UserRole::Admin | UserRole::SiteManager => true,
                UserRole::User => u.assigned_sites.iter().any(|s| s == &site.id),
            },
            _ => false,
        }
    } else if let Some(ref ticket) = q.ticket {
        state.download_tickets.consume(ticket, &site.id, &rel)
    } else {
        false
    };

    if !authorized {
        return Err(err(StatusCode::UNAUTHORIZED, "Invalid or expired download authorization"));
    }

    let target_path = nuvra_core::validation::safe_join_path(std::path::Path::new(&site.root_dir), &rel)
        .map_err(|e| err(StatusCode::BAD_REQUEST, e.to_string()))?;
    let file = tokio::fs::File::open(&target_path)
        .await
        .map_err(|e| err(StatusCode::NOT_FOUND, e.to_string()))?;
    let raw_name = rel.split('/').last().unwrap_or("download.bin");
    let filename: String = raw_name
        .chars()
        .filter(|&c| !c.is_control() && c != '"' && c != '\\' && c != '/')
        .collect();
    let filename = if filename.is_empty() { "download.bin".to_string() } else { filename };
    let stream = futures_util::stream::try_unfold(file, |mut f| async move {
        use tokio::io::AsyncReadExt;
        let mut buf = vec![0u8; 64 * 1024];
        match f.read(&mut buf).await {
            Ok(0) => Ok(None),
            Ok(n) => {
                buf.truncate(n);
                Ok(Some((buf, f)))
            }
            Err(e) => Err(e),
        }
    });
    let body = axum::body::Body::from_stream(stream);
    Ok((
        [
            (header::CONTENT_TYPE, "application/octet-stream".to_string()),
            (header::CONTENT_DISPOSITION, format!("attachment; filename=\"{}\"", filename)),
        ],
        body,
    ))
}

#[derive(Deserialize)]
pub struct TransferFileReq {
    pub from: String,
    pub to: String,
}

pub async fn rename_file(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
    Json(req): Json<TransferFileReq>,
) -> ApiResult<Value> {
    let site = load_site_checked(&state, &auth, &id)?;
    let backend = state.backend.clone();
    let site_bg = site.clone();
    let from_bg = req.from.clone();
    let to_bg = req.to.clone();
    tokio::task::spawn_blocking(move || backend.rename_path(&site_bg, &from_bg, &to_bg))
        .await
        .map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .map_err(|e| err(StatusCode::BAD_REQUEST, e.to_string()))?;
    let _ = state.db.log_event(Some(&auth.user.id), &auth.user.username, "file.rename", &format!("{} -> {}", req.from, req.to), &site.domain, &auth.ip);
    Ok(Json(json!({ "renamed": true })))
}

pub async fn copy_file(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
    Json(req): Json<TransferFileReq>,
) -> ApiResult<Value> {
    let site = load_site_checked(&state, &auth, &id)?;
    let backend = state.backend.clone();
    let site_bg = site.clone();
    let from_bg = req.from.clone();
    let to_bg = req.to.clone();
    tokio::task::spawn_blocking(move || backend.copy_path(&site_bg, &from_bg, &to_bg))
        .await
        .map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .map_err(|e| err(StatusCode::BAD_REQUEST, e.to_string()))?;
    let _ = state.db.log_event(Some(&auth.user.id), &auth.user.username, "file.copy", &format!("{} -> {}", req.from, req.to), &site.domain, &auth.ip);
    Ok(Json(json!({ "copied": true })))
}

#[derive(Deserialize)]
pub struct ChmodFileReq {
    pub path: String,
    pub mode: String,
    #[serde(default)]
    pub recursive: bool,
}

pub async fn chmod_file(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
    Json(req): Json<ChmodFileReq>,
) -> ApiResult<Value> {
    let site = load_site_checked(&state, &auth, &id)?;
    let cleaned = req.mode.trim().trim_start_matches('0');
    let parsed = if cleaned.is_empty() {
        0u32
    } else {
        u32::from_str_radix(cleaned, 8).map_err(|_| err(StatusCode::BAD_REQUEST, "Invalid octal permission mode (e.g. 0755)"))?
    };
    if parsed > 0o7777 {
        return Err(err(StatusCode::BAD_REQUEST, "Permission mode out of range (0000 - 7777)"));
    }
    let backend = state.backend.clone();
    let site_bg = site.clone();
    let path_bg = req.path.clone();
    let recursive = req.recursive;
    tokio::task::spawn_blocking(move || backend.chmod_path(&site_bg, &path_bg, parsed, recursive))
        .await
        .map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .map_err(|e| err(StatusCode::BAD_REQUEST, e.to_string()))?;
    let _ = state.db.log_event(
        Some(&auth.user.id),
        &auth.user.username,
        "file.chmod",
        &format!("{} ({:04o}{})", req.path, parsed, if req.recursive { " -R" } else { "" }),
        &site.domain,
        &auth.ip,
    );
    Ok(Json(json!({ "updated": true, "mode": format!("{:04o}", parsed) })))
}

pub async fn delete_file(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
    Query(q): Query<FilePathQuery>,
) -> ApiResult<Value> {
    let site = load_site_checked(&state, &auth, &id)?;
    let target = q.path.unwrap_or_default();
    let backend = state.backend.clone();
    let site_bg = site.clone();
    let target_bg = target.clone();
    tokio::task::spawn_blocking(move || backend.delete_path(&site_bg, &target_bg))
        .await
        .map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .map_err(|e| err(StatusCode::BAD_REQUEST, e.to_string()))?;
    let _ = state.db.log_event(Some(&auth.user.id), &auth.user.username, "file.delete", &target, &site.domain, &auth.ip);
    Ok(Json(json!({ "deleted": true })))
}

#[derive(Deserialize)]
pub struct CompressReq {
    pub paths: Vec<String>,
    pub dest: String,
    pub format: Option<String>,
}

pub async fn compress_files(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
    Json(req): Json<CompressReq>,
) -> ApiResult<Value> {
    let site = load_site_checked(&state, &auth, &id)?;
    let backend = state.backend.clone();
    let site_bg = site.clone();
    let paths = req.paths.clone();
    let dest = req.dest.clone();
    let fmt = req.format.unwrap_or_else(|| "zip".to_string());
    tokio::task::spawn_blocking(move || backend.compress_paths(&site_bg, &paths, &dest, &fmt))
        .await
        .map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .map_err(|e| err(StatusCode::BAD_REQUEST, e.to_string()))?;
    let _ = state.db.log_event(Some(&auth.user.id), &auth.user.username, "file.compress", &req.dest, &site.domain, &auth.ip);
    Ok(Json(json!({ "compressed": true })))
}

#[derive(Deserialize)]
pub struct ExtractReq {
    pub archive: String,
    pub dest: String,
}

pub async fn extract_file(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
    Json(req): Json<ExtractReq>,
) -> ApiResult<Value> {
    let site = load_site_checked(&state, &auth, &id)?;
    let backend = state.backend.clone();
    let site_bg = site.clone();
    let archive = req.archive.clone();
    let dest = req.dest.clone();
    tokio::task::spawn_blocking(move || backend.extract_archive(&site_bg, &archive, &dest))
        .await
        .map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .map_err(|e| err(StatusCode::BAD_REQUEST, e.to_string()))?;
    let _ = state.db.log_event(Some(&auth.user.id), &auth.user.username, "file.extract", &req.archive, &site.domain, &auth.ip);
    Ok(Json(json!({ "extracted": true })))
}

// 8. Cron Jobs
pub async fn list_crons(State(state): State<AppState>, auth: AuthUser, Path(id): Path<String>) -> ApiResult<Vec<CronJob>> {
    let site = load_site_checked(&state, &auth, &id)?;
    Ok(Json(state.db.list_crons(&site.id).map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?))
}

#[derive(Deserialize)]
pub struct CronReq {
    pub schedule: String,
    pub command: String,
    pub enabled: Option<bool>,
}

pub async fn create_cron(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
    Json(req): Json<CronReq>,
) -> ApiResult<CronJob> {
    let site = load_site_checked(&state, &auth, &id)?;
    validate_cron(&req.schedule).map_err(|e| err(StatusCode::BAD_REQUEST, e.to_string()))?;
    if req.command.trim().is_empty() || req.command.contains('\n') || req.command.contains('\r') || req.command.contains('\0') {
        return Err(err(StatusCode::BAD_REQUEST, "Cron command must be a non-empty single line"));
    }
    let c = state.db.create_cron(&site.id, &req.schedule, req.command.trim(), req.enabled.unwrap_or(true))
        .map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    let all = state.db.list_crons(&site.id).map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    let backend = state.backend.clone();
    let site_bg = site.clone();
    if let Err(sync_err) = tokio::task::spawn_blocking(move || backend.sync_crons(&site_bg, &all))
        .await
        .map_err(|e| e.to_string())
        .and_then(|r| r.map_err(|e| e.to_string()))
    {
        let _ = state.db.delete_cron(&c.id);
        return Err(err(StatusCode::INTERNAL_SERVER_ERROR, sync_err));
    }
    let _ = state.db.log_event(Some(&auth.user.id), &auth.user.username, "cron.create", &site.domain, &format!("{} {}", c.schedule, c.command), &auth.ip);
    Ok(Json(c))
}

pub async fn update_cron(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((id, cron_id)): Path<(String, String)>,
    Json(req): Json<CronReq>,
) -> ApiResult<Value> {
    let site = load_site_checked(&state, &auth, &id)?;
    validate_cron(&req.schedule).map_err(|e| err(StatusCode::BAD_REQUEST, e.to_string()))?;
    if req.command.trim().is_empty() || req.command.contains('\n') || req.command.contains('\r') || req.command.contains('\0') {
        return Err(err(StatusCode::BAD_REQUEST, "Cron command must be a non-empty single line"));
    }
    let prev = state
        .db
        .list_crons(&site.id)
        .map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .into_iter()
        .find(|c| c.id == cron_id)
        .ok_or_else(|| err(StatusCode::NOT_FOUND, "Cron job not found in this site"))?;
    state.db.update_cron(&cron_id, &req.schedule, req.command.trim(), req.enabled.unwrap_or(true))
        .map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    let all = state.db.list_crons(&site.id).map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    let backend = state.backend.clone();
    let site_bg = site.clone();
    if let Err(sync_err) = tokio::task::spawn_blocking(move || backend.sync_crons(&site_bg, &all))
        .await
        .map_err(|e| e.to_string())
        .and_then(|r| r.map_err(|e| e.to_string()))
    {
        let _ = state.db.update_cron(&cron_id, &prev.schedule, &prev.command, prev.enabled);
        return Err(err(StatusCode::INTERNAL_SERVER_ERROR, sync_err));
    }
    let _ = state.db.log_event(Some(&auth.user.id), &auth.user.username, "cron.update", &site.domain, &cron_id, &auth.ip);
    Ok(Json(json!({ "updated": true })))
}

pub async fn delete_cron(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((id, cron_id)): Path<(String, String)>,
) -> ApiResult<Value> {
    let site = load_site_checked(&state, &auth, &id)?;
    let all = state
        .db
        .list_crons(&site.id)
        .map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    if !all.iter().any(|c| c.id == cron_id) {
        return Err(err(StatusCode::NOT_FOUND, "Cron job not found in this site"));
    }
    let remaining: Vec<CronJob> = all.into_iter().filter(|c| c.id != cron_id).collect();
    let backend = state.backend.clone();
    let site_bg = site.clone();
    tokio::task::spawn_blocking(move || backend.sync_crons(&site_bg, &remaining))
        .await
        .map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    state.db.delete_cron(&cron_id).map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    let _ = state.db.log_event(Some(&auth.user.id), &auth.user.username, "cron.delete", &site.domain, &cron_id, &auth.ip);
    Ok(Json(json!({ "deleted": true })))
}

// 9. Varnish Cache
pub async fn get_varnish(State(state): State<AppState>, auth: AuthUser, Path(id): Path<String>) -> ApiResult<VarnishConfig> {
    let site = load_site_checked(&state, &auth, &id)?;
    Ok(Json(site.varnish))
}

pub async fn update_varnish(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
    Json(cfg): Json<VarnishConfig>,
) -> ApiResult<VarnishConfig> {
    let mut site = load_site_checked(&state, &auth, &id)?;
    site.varnish = cfg.clone();
    let ssl_cert = format!("/etc/nginx/ssl/{}/fullchain.pem", site.domain);
    let ssl_key = format!("/etc/nginx/ssl/{}/privkey.pem", site.domain);
    let ssl_pair = if std::path::Path::new(&ssl_cert).exists() && std::path::Path::new(&ssl_key).exists() {
        Some((ssl_cert.as_str(), ssl_key.as_str()))
    } else {
        None
    };
    site.vhost_content = render_vhost(&site, ssl_pair);
    let backend = state.backend.clone();
    let site_bg = site.clone();
    let site = tokio::task::spawn_blocking(move || -> Result<Site, String> {
        backend
            .write_varnish_config(&site_bg)
            .map_err(|e| e.to_string())?;
        backend
            .write_vhost_and_reload(&site_bg.domain, &site_bg.vhost_content)
            .map_err(|e| e.to_string())?;
        Ok(site_bg)
    })
    .await
    .map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
    .map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    state.db.update_site(&site).map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    let _ = state.db.log_event(Some(&auth.user.id), &auth.user.username, "varnish.update", &site.domain, &format!("enabled={}", site.varnish.enabled), &auth.ip);
    Ok(Json(site.varnish))
}

#[derive(Deserialize)]
pub struct PurgeVarnishReq {
    pub target: Option<String>,
}

pub async fn purge_varnish(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
    Json(req): Json<PurgeVarnishReq>,
) -> ApiResult<Value> {
    let site = load_site_checked(&state, &auth, &id)?;
    let msg = state.backend.purge_varnish(&site.domain, req.target.as_deref().unwrap_or("all"))
        .map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    let _ = state.db.log_event(Some(&auth.user.id), &auth.user.username, "varnish.purge", &site.domain, &msg, &auth.ip);
    Ok(Json(json!({ "message": msg })))
}

// 10. Logs
#[derive(Deserialize)]
pub struct LogsQuery {
    #[serde(rename = "type")]
    pub log_type: Option<String>,
    pub q: Option<String>,
}

pub async fn get_logs(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
    Query(q): Query<LogsQuery>,
) -> ApiResult<Value> {
    let site = load_site_checked(&state, &auth, &id)?;
    let log_type = q.log_type.unwrap_or_else(|| "nginx_access".to_string());
    let log_type_bg = log_type.clone();
    let filter_bg = q.q.clone();
    let backend = state.backend.clone();
    let content = tokio::task::spawn_blocking(move || {
        backend.read_site_log(&site, &log_type_bg, filter_bg.as_deref())
    })
    .await
    .map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
    .map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(Json(json!({ "log_type": log_type, "content": content })))
}
