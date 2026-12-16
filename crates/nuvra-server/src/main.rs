mod auth;
mod embed;
mod routes;
mod state;

use axum::{
    body::Body,
    extract::{DefaultBodyLimit, State},
    http::{header, HeaderValue, Method, Request, Response, StatusCode},
    middleware::{self, Next},
    routing::{any, delete, get, post, put},
    Router,
};
use nuvra_core::{create_backend, SystemBackend};
use nuvra_db::Db;
use std::path::PathBuf;
use std::sync::Arc;
use sysinfo::{Disks, Networks, System};
use tokio::sync::broadcast;
use tower_http::cors::{AllowOrigin, CorsLayer};
use tracing::info;

use crate::routes::{admin, auth as auth_routes, dashboard, phpmyadmin, sites};
use crate::state::AppState;

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt::init();

    let data_dir = std::env::var("NUVRA_DATA_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("./data"));

    let db = Db::open(&data_dir.join("nuvra.db")).expect("Failed to open NUVRA SQLite DB");

    #[cfg(unix)]
    let backend: Arc<dyn SystemBackend> = if std::env::var("NUVRA_MODE").as_deref() == Ok("linux") {
        Arc::new(nuvra_core::linux_backend::LinuxSystemBackend::new(data_dir.clone()).with_directory(Arc::new(db.clone())))
    } else {
        create_backend(data_dir.clone())
    };
    #[cfg(not(unix))]
    let backend: Arc<dyn SystemBackend> = create_backend(data_dir.clone());

    let (metrics_tx, _) = broadcast::channel(64);

    // Seed an initial metric point immediately
    {
        let mut sys = System::new_all();
        let mut disks = Disks::new_with_refreshed_list();
        let mut networks = Networks::new_with_refreshed_list();
        let initial = dashboard::collect_metric_point(&mut sys, &mut disks, &mut networks, 2.0);
        let _ = db.insert_metric(&initial);
    }

    // Background metrics collector (broadcast every 2s, persist every 10s)
    let bg_db = db.clone();
    let bg_tx = metrics_tx.clone();
    tokio::spawn(async move {
        let mut sys = System::new_all();
        let mut disks = Disks::new_with_refreshed_list();
        let mut networks = Networks::new_with_refreshed_list();
        let mut tick = 0u64;
        loop {
            tokio::time::sleep(std::time::Duration::from_secs(2)).await;
            let point = dashboard::collect_metric_point(&mut sys, &mut disks, &mut networks, 2.0);
            let _ = bg_tx.send(point.clone());
            tick += 1;
            if tick % 5 == 0 {
                let _ = bg_db.insert_metric(&point);
            }
        }
    });

    // Pre-warm WordPress cache on startup and refresh weekly in background
    let wp_cache_dir = data_dir.join("cache");
    tokio::spawn(async move {
        loop {
            let dir = wp_cache_dir.clone();
            let _ = tokio::task::spawn_blocking(move || {
                let _ = nuvra_core::wordpress::refresh_wordpress_cache_if_stale(&dir, 7);
            })
            .await;
            tokio::time::sleep(std::time::Duration::from_secs(86_400)).await;
        }
    });

    let cached_settings = db
        .get_kv::<nuvra_core::models::ServerSettings>("server_settings")
        .unwrap_or_default();

    let app_state = AppState {
        db: db.clone(),
        backend,
        metrics_tx,
        server_settings: Arc::new(tokio::sync::RwLock::new(cached_settings)),
        login_limiter: Arc::new(auth::LoginRateLimiter::new()),
        download_tickets: Arc::new(auth::DownloadTicketStore::new()),
    };

    // Periodic data retention cleanup (expired sessions, metrics > 30d, audit events > 180d)
    let retention_db = db;
    tokio::spawn(async move {
        loop {
            let db_clone = retention_db.clone();
            let _ = tokio::task::spawn_blocking(move || {
                let _ = db_clone.cleanup_old_data(30, 180);
            })
            .await;
            tokio::time::sleep(std::time::Duration::from_secs(21_600)).await;
        }
    });

    // Background scheduled backup queue + NTP-aligned tick runner (checks every 15s, never blocks on upload)
    #[derive(serde::Serialize, serde::Deserialize)]
    enum ScheduledJob {
        Site {
            site_id: String,
            domain: String,
            remote_ids: Vec<String>,
            include_databases: bool,
            retention_count: u32,
            folder: Option<String>,
        },
        LegacyFull,
    }
    let worker_state = app_state.clone();
    tokio::spawn(async move {
        loop {
            let (key, payload) = match worker_state.db.next_backup() {
                Ok(Some(job)) => job,
                other => {
                    if let Err(e) = other { tracing::error!("Backup queue: {e}"); }
                    tokio::time::sleep(std::time::Duration::from_secs(3)).await;
                    continue;
                }
            };
            let _permit = routes::admin::BACKUP_LOCK.lock().await;
            let job = match serde_json::from_str::<ScheduledJob>(&payload) {
                Ok(job) => job,
                Err(e) => {
                    tracing::error!("Invalid scheduled job {key}: {e}");
                    if let Err(e) = worker_state.db.finish_backup(&key) { tracing::error!("{e}"); }
                    continue;
                }
            };
            match job {
                ScheduledJob::Site {
                    site_id,
                    domain,
                    remote_ids,
                    include_databases,
                    retention_count,
                    folder,
                } => {
                    tracing::info!("Scheduled backup starting for {}", domain);
                    match routes::admin::execute_site_backup_job(
                        &worker_state,
                        &site_id,
                        Some(remote_ids),
                        include_databases,
                        retention_count,
                        folder,
                        "scheduled",
                    )
                    .await
                    {
                        Ok(run) => tracing::info!("Scheduled backup finished for {}: {}", domain, run.message),
                        Err(e) => tracing::error!("Scheduled backup failed for {}: {}", domain, e),
                    }
                }
                ScheduledJob::LegacyFull => {
                    tracing::info!("Scheduled legacy full backup starting");
                    if let Err(e) = routes::admin::execute_full_backup_job(&worker_state).await {
                        tracing::error!("Scheduled full backup failed: {e}");
                    }
                }
            }
            while let Err(e) = worker_state.db.finish_backup(&key) {
                tracing::error!("Cannot finish backup job {key}: {e}");
                tokio::time::sleep(std::time::Duration::from_secs(5)).await;
            }
        }
    });

    let sched_state = app_state.clone();
    tokio::spawn(async move {
        use chrono::{Datelike, Timelike};
        // Key: (year, ordinal_day, hour, minute) so a site never runs twice in the same scheduled minute
        let mut last_ran_per_site: std::collections::HashMap<String, (i32, u32, u32, u32)> =
            std::collections::HashMap::new();
        let mut last_ran_legacy: Option<(i32, u32, u32, u32)> = None;
        loop {
            tokio::time::sleep(std::time::Duration::from_secs(15)).await;
            let cfg = sched_state.db.get_backup_config().unwrap_or_default();
            let now = chrono::Local::now();
            let cur_key = (now.year(), now.ordinal(), now.hour(), now.minute());
            let dow = now.weekday().num_days_from_sunday(); // 0=Sun, 1=Mon..6=Sat

            if !cfg.site_schedules.is_empty() {
                for sched in &cfg.site_schedules {
                    if !sched.enabled {
                        continue;
                    }
                    if last_ran_per_site.get(&sched.site_id) == Some(&cur_key) {
                        continue;
                    }
                    let mut tp = sched.time.trim().split(':');
                    let sh = tp.next().and_then(|v| v.parse::<u32>().ok()).unwrap_or(2);
                    let sm = tp.next().and_then(|v| v.parse::<u32>().ok()).unwrap_or(0);
                    if now.hour() != sh || now.minute() != sm {
                        continue;
                    }
                    let day_matches = match sched.frequency.as_str() {
                        "daily" => true,
                        "weekly" => {
                            let target_dow = (sched.day_of_week % 7) as u32;
                            dow == target_dow
                        }
                        "monthly" => {
                            let target_dom = sched.day_of_month.clamp(1, 28) as u32;
                            now.day() == target_dom
                        }
                        _ => false,
                    };
                    if day_matches {
                        let folder = if sched.folder_name.trim().is_empty() {
                            None
                        } else {
                            Some(sched.folder_name.clone())
                        };
                        let job = ScheduledJob::Site {
                            site_id: sched.site_id.clone(),
                            domain: sched.domain.clone(),
                            remote_ids: sched.remote_ids.clone(),
                            include_databases: sched.include_databases,
                            retention_count: sched.retention_count,
                            folder,
                        };
                        let key = format!("{}:{cur_key:?}", sched.site_id);
                        match serde_json::to_string(&job).map_err(nuvra_db::DbError::from)
                            .and_then(|payload| sched_state.db.enqueue_backup(&key, &payload)) {
                            Ok(()) => { last_ran_per_site.insert(sched.site_id.clone(), cur_key); }
                            Err(e) => tracing::error!("Cannot enqueue {key}: {e}"),
                        }
                    }
                }
                continue;
            }

            if !cfg.enabled {
                continue;
            }
            if last_ran_legacy == Some(cur_key) {
                continue;
            }
            let parts: Vec<&str> = cfg.schedule.split_whitespace().collect();
            if parts.len() != 5 {
                continue;
            }
            let field_matches = |expr: &str, val: u32| -> bool {
                if expr == "*" {
                    return true;
                }
                if let Some(step_str) = expr.strip_prefix("*/") {
                    if let Ok(step) = step_str.parse::<u32>() {
                        return step > 0 && val % step == 0;
                    }
                }
                expr.split(',')
                    .any(|p| p.trim().parse::<u32>().map(|n| n == val).unwrap_or(false))
            };
            if field_matches(parts[0], now.minute())
                && field_matches(parts[1], now.hour())
                && field_matches(parts[2], now.day())
                && field_matches(parts[3], now.month())
                && (field_matches(parts[4], dow) || (dow == 0 && field_matches(parts[4], 7)))
            {
                let key = format!("full:{cur_key:?}");
                match serde_json::to_string(&ScheduledJob::LegacyFull).map_err(nuvra_db::DbError::from)
                    .and_then(|payload| sched_state.db.enqueue_backup(&key, &payload)) {
                    Ok(()) => last_ran_legacy = Some(cur_key),
                    Err(e) => tracing::error!("Cannot enqueue {key}: {e}"),
                }
            }
        }
    });

    let api = Router::new()
        .route("/health", get(dashboard::health))
        .route("/metrics", get(dashboard::prometheus_metrics))
        .route("/auth/setup-status", get(auth_routes::setup_status))
        .route("/auth/setup", post(auth_routes::initial_setup))
        .route("/auth/login", post(auth_routes::login))
        .route("/auth/logout", post(auth_routes::logout))
        .route("/auth/me", get(auth_routes::me))
        .route("/auth/profile", put(auth_routes::update_profile))
        .route("/auth/2fa/setup", post(auth_routes::setup_2fa))
        .route("/auth/2fa/enable", post(auth_routes::enable_2fa))
        .route("/auth/2fa/disable", post(auth_routes::disable_2fa))
        // Dashboard
        .route("/dashboard/info", get(dashboard::server_info))
        .route("/dashboard/metrics", get(dashboard::metrics_history))
        .route("/dashboard/stream", get(dashboard::metrics_stream))
        // Sites
        .route("/sites", get(sites::list_sites).post(sites::create_site))
        .route("/sites/progress/:job_id", get(sites::get_site_progress))
        .route("/sites/:id", get(sites::get_site).delete(sites::delete_site))
        .route("/sites/:id/status", put(sites::toggle_site_status))
        .route("/sites/:id/vhost", get(sites::get_vhost).put(sites::update_vhost))
        .route("/sites/:id/settings", put(sites::update_settings))
        .route("/sites/:id/databases", get(sites::list_databases).post(sites::create_database))
        .route("/sites/:id/databases/:db_id", delete(sites::delete_database))
        .route("/sites/:id/databases/:db_id/users", post(sites::add_db_user))
        .route("/sites/:id/databases/:db_id/users/:user_id", delete(sites::delete_db_user))
        .route("/sites/:id/databases/:db_id/export", post(sites::export_database))
        .route("/sites/:id/databases/:db_id/import", post(sites::import_database))
        .route("/sites/:id/databases/import-progress/:job_id", get(sites::get_db_import_progress))
        .route("/sites/:id/databases/:db_id/phpmyadmin", post(sites::open_phpmyadmin))
        .route("/sites/:id/ssl", get(sites::list_ssl))
        .route("/sites/:id/ssl/letsencrypt", post(sites::issue_letsencrypt))
        .route("/sites/:id/ssl/import", post(sites::import_ssl))
        .route("/sites/:id/security", get(sites::get_site_security).put(sites::update_site_security))
        .route("/sites/:id/ssh", get(sites::list_ssh).post(sites::create_ssh))
        .route("/sites/:id/ssh/:ssh_id", delete(sites::delete_ssh))
        .route("/sites/:id/ssh/:ssh_id/keys", post(sites::add_ssh_key))
        .route("/sites/:id/ftp", get(sites::list_ftp).post(sites::create_ftp))
        .route("/sites/:id/ftp/:ftp_id", delete(sites::delete_ftp))
        .route("/sites/:id/files", get(sites::list_files).delete(sites::delete_file))
        .route("/sites/:id/files/content", get(sites::read_file_content).put(sites::write_file_content))
        .route("/sites/:id/files/mkdir", post(sites::mkdir_file))
        .route("/sites/:id/files/upload", post(sites::upload_file).layer(DefaultBodyLimit::disable()))
        .route(
            "/sites/:id/files/upload/chunk",
            post(sites::upload_file_chunk)
                .delete(sites::abort_upload_chunk)
                .layer(DefaultBodyLimit::disable()),
        )
        .route("/sites/:id/files/download", get(sites::download_file))
        .route("/sites/:id/files/download-ticket", post(sites::create_download_ticket))
        .route("/sites/:id/files/rename", post(sites::rename_file))
        .route("/sites/:id/files/copy", post(sites::copy_file))
        .route("/sites/:id/files/chmod", post(sites::chmod_file))
        .route("/sites/:id/files/compress", post(sites::compress_files))
        .route("/sites/:id/files/extract", post(sites::extract_file))
        .route("/sites/:id/crons", get(sites::list_crons).post(sites::create_cron))
        .route("/sites/:id/crons/:cron_id", put(sites::update_cron).delete(sites::delete_cron))
        .route("/sites/:id/varnish", get(sites::get_varnish).put(sites::update_varnish))
        .route("/sites/:id/varnish/purge", post(sites::purge_varnish))
        .route("/sites/:id/logs", get(sites::get_logs))
        // Admin
        .route("/admin/users", get(admin::list_users).post(admin::create_user))
        .route("/admin/users/:id", put(admin::update_user).delete(admin::delete_user))
        .route("/admin/events", get(admin::list_events))
        .route("/admin/events/export", get(admin::export_events))
        .route("/admin/instance", get(admin::get_instance))
        .route("/admin/services/:name/restart", post(admin::restart_service))
        .route("/admin/instance/reboot", post(admin::reboot_instance))
        .route("/admin/backups/config", get(admin::get_backup_config).put(admin::update_backup_config))
        .route("/admin/backups/runs", get(admin::list_backup_runs))
        .route("/admin/backups/run", post(admin::run_backup_now))
        .route("/admin/backups/progress", get(admin::get_backup_progress))
        .route("/admin/backups/test", post(admin::test_backup_destination))
        .route("/admin/backups/remotes/status", get(admin::get_backup_remotes_status))
        .route("/admin/backups/snapshots", get(admin::list_backup_snapshots))
        .route("/admin/backups/inspect", post(admin::inspect_backup_snapshot))
        .route("/admin/backups/restore", post(admin::restore_backup_snapshot))
        .route("/admin/backups/gdrive/auth-url", post(admin::gdrive_oauth_start))
        .route("/admin/backups/gdrive/callback", get(admin::gdrive_oauth_callback))
        .route("/admin/firewall", get(admin::list_firewall).post(admin::create_firewall_rule))
        .route("/admin/firewall/:id", delete(admin::delete_firewall_rule))
        .route("/admin/settings", get(admin::get_settings).put(admin::update_settings))
        .route("/admin/db-servers", get(admin::list_db_servers).post(admin::create_db_server))
        .route("/admin/db-servers/:id", delete(admin::delete_db_server))
        .route("/admin/db-servers/:id/test", post(admin::test_db_server))
        .route("/admin/cloud", get(admin::get_cloud).put(admin::update_cloud))
        .route("/admin/cloud/cloudflare/sync", post(admin::sync_cloudflare))
        .route("/admin/cloud/snapshot", post(admin::trigger_cloud_snapshot));

    let allowed_origins_env: Vec<String> = std::env::var("NUVRA_ALLOWED_ORIGINS")
        .unwrap_or_default()
        .split(',')
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty())
        .collect();
    let cors = CorsLayer::new()
        .allow_methods([Method::GET, Method::POST, Method::PUT, Method::DELETE, Method::OPTIONS])
        .allow_headers([header::AUTHORIZATION, header::CONTENT_TYPE])
        .allow_origin(AllowOrigin::predicate(move |origin: &HeaderValue, req_parts| {
            let origin_str = match origin.to_str() {
                Ok(s) => s.to_ascii_lowercase(),
                Err(_) => return false,
            };
            if allowed_origins_env.iter().any(|o| o == &origin_str) {
                return true;
            }
            let origin_host = origin_str
                .strip_prefix("https://")
                .or_else(|| origin_str.strip_prefix("http://"))
                .and_then(|s| s.split('/').next())
                .unwrap_or("");
            let req_host = req_parts
                .headers
                .get(header::HOST)
                .and_then(|v| v.to_str().ok())
                .map(|s| s.to_ascii_lowercase())
                .unwrap_or_default();
            !origin_host.is_empty() && origin_host == req_host
        }));

    let app = Router::new()
        .nest("/api", api)
        .route("/phpmyadmin", any(phpmyadmin::proxy_phpmyadmin))
        .route("/phpmyadmin/", any(phpmyadmin::proxy_phpmyadmin))
        .route("/phpmyadmin/*path", any(phpmyadmin::proxy_phpmyadmin))
        .fallback(embed::static_handler)
        .layer(middleware::from_fn_with_state(app_state.clone(), panel_basic_auth_mw))
        .layer(middleware::from_fn(security_headers_mw))
        .layer(cors)
        .with_state(app_state);

    let port = std::env::var("NUVRA_PORT").unwrap_or_else(|_| "8443".to_string());
    let addr = format!("0.0.0.0:{}", port);
    let listener = tokio::net::TcpListener::bind(&addr).await.expect("bind server");
    info!("NUVRA Control Panel running at http://localhost:{}", port);
    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<std::net::SocketAddr>(),
    )
    .await
    .expect("serve");
}

async fn security_headers_mw(req: Request<Body>, next: Next) -> Response<Body> {
    let path = req.uri().path().to_string();
    let peer_ip = req
        .extensions()
        .get::<axum::extract::ConnectInfo<std::net::SocketAddr>>()
        .map(|c| c.0.ip())
        .unwrap_or_else(|| std::net::IpAddr::from([127, 0, 0, 1]));
    let is_https = auth::is_https_request(req.headers(), peer_ip);

    let mut res = next.run(req).await;
    let headers = res.headers_mut();
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(
        header::HeaderName::from_static("referrer-policy"),
        HeaderValue::from_static("strict-origin-when-cross-origin"),
    );
    if path.starts_with("/phpmyadmin") {
        headers.insert(
            header::X_FRAME_OPTIONS,
            HeaderValue::from_static("SAMEORIGIN"),
        );
    } else {
        headers.insert(
            header::X_FRAME_OPTIONS,
            HeaderValue::from_static("DENY"),
        );
        headers.insert(
            header::CONTENT_SECURITY_POLICY,
            HeaderValue::from_static(
                "default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; font-src 'self' data:; connect-src 'self' ws: wss:; frame-ancestors 'none'; base-uri 'self'; form-action 'self'",
            ),
        );
    }
    if is_https {
        headers.insert(
            header::STRICT_TRANSPORT_SECURITY,
            HeaderValue::from_static("max-age=31536000; includeSubDomains"),
        );
    }
    res
}

async fn panel_basic_auth_mw(
    State(state): State<AppState>,
    req: Request<Body>,
    next: Next,
) -> Response<Body> {
    if req.uri().path() == "/api/health" {
        return next.run(req).await;
    }

    let settings = state.server_settings.read().await.clone();
    if !settings.panel_basic_auth_enabled {
        return next.run(req).await;
    }

    let (Some(expected_user), Some(expected_hash)) = (
        settings.panel_basic_auth_user.as_deref(),
        settings.panel_basic_auth_password_hash.as_deref(),
    ) else {
        return next.run(req).await;
    };

    let creds_opt = req
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.strip_prefix("Basic "))
        .and_then(|b64| data_encoding::BASE64.decode(b64.trim().as_bytes()).ok())
        .and_then(|bytes| String::from_utf8(bytes).ok())
        .and_then(|creds| {
            creds
                .split_once(':')
                .map(|(u, p)| (u.to_string(), p.to_string()))
        });

    let authorized = if let Some((u, p)) = creds_opt {
        if u == expected_user {
            let expected_hash_owned = expected_hash.to_string();
            tokio::task::spawn_blocking(move || auth::verify_password(&p, &expected_hash_owned))
                .await
                .unwrap_or(false)
        } else {
            false
        }
    } else {
        false
    };

    if authorized {
        next.run(req).await
    } else {
        Response::builder()
            .status(StatusCode::UNAUTHORIZED)
            .header(header::WWW_AUTHENTICATE, "Basic realm=\"NUVRA Control Panel\"")
            .body(Body::from("Authentication required"))
            .unwrap()
    }
}
