use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    response::Html,
    Json,
};
use chrono::Utc;
use nuvra_core::models::*;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use uuid::Uuid;

use crate::auth::{require_admin, AuthUser};
use crate::routes::{err, ApiResult};
use crate::state::AppState;

// --- Users RBAC ---
pub async fn list_users(State(state): State<AppState>, auth: AuthUser) -> ApiResult<Vec<PanelUser>> {
    require_admin(&auth)?;
    let users = state.db.list_users().map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(Json(users))
}

#[derive(Deserialize)]
pub struct CreateUserReq {
    pub username: String,
    pub email: String,
    pub first_name: String,
    pub last_name: String,
    pub password: String,
    pub role: UserRole,
    #[serde(default)]
    pub assigned_sites: Vec<String>,
    pub timezone: Option<String>,
    pub active: Option<bool>,
}

pub async fn create_user(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(req): Json<CreateUserReq>,
) -> ApiResult<PanelUser> {
    require_admin(&auth)?;
    let u = state
        .db
        .create_user(
            &req.username,
            &req.email,
            &req.first_name,
            &req.last_name,
            &req.password,
            &req.role,
            &req.assigned_sites,
            req.timezone.as_deref().unwrap_or("UTC"),
            req.active.unwrap_or(true),
        )
        .map_err(|e| err(StatusCode::BAD_REQUEST, e.to_string()))?;
    let _ = state.db.log_event(Some(&auth.user.id), &auth.user.username, "admin.user.create", &u.username, "Created panel user", &auth.ip);
    Ok(Json(u))
}

#[derive(Deserialize)]
pub struct UpdateUserReq {
    pub username: Option<String>,
    pub email: String,
    pub first_name: String,
    pub last_name: String,
    pub role: UserRole,
    #[serde(default)]
    pub assigned_sites: Vec<String>,
    pub timezone: String,
    pub active: bool,
    pub password: Option<String>,
}

pub async fn update_user(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
    Json(req): Json<UpdateUserReq>,
) -> ApiResult<PanelUser> {
    require_admin(&auth)?;
    let username = req.username.as_deref().map(str::trim).filter(|s| !s.is_empty());
    if let Some(u) = username {
        nuvra_core::validation::validate_username(u)
            .map_err(|e| err(StatusCode::BAD_REQUEST, e.to_string()))?;
    }
    let u = state
        .db
        .update_user(
            &id,
            username,
            req.email.trim(),
            req.first_name.trim(),
            req.last_name.trim(),
            &req.role,
            &req.assigned_sites,
            req.timezone.trim(),
            req.active,
            req.password.as_deref().map(str::trim).filter(|s| !s.is_empty()),
        )
        .map_err(|e| err(StatusCode::BAD_REQUEST, e.to_string()))?;
    let pw_changed = req.password.as_deref().map(str::trim).filter(|s| !s.is_empty()).is_some();
    if pw_changed || !req.active {
        let _ = state.db.delete_user_sessions(&id);
    }
    let _ = state.db.log_event(
        Some(&auth.user.id),
        &auth.user.username,
        "admin.user.update",
        &u.username,
        "Updated panel user",
        &auth.ip,
    );
    Ok(Json(u))
}

pub async fn delete_user(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
) -> ApiResult<Value> {
    require_admin(&auth)?;
    if id == auth.user.id {
        return Err(err(StatusCode::BAD_REQUEST, "Cannot delete your own account"));
    }
    state.db.delete_user_by_id(&id).map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    let _ = state.db.log_event(Some(&auth.user.id), &auth.user.username, "admin.user.delete", &id, "Deleted panel user", &auth.ip);
    Ok(Json(json!({ "deleted": true })))
}

// --- Events Audit Log ---
pub async fn list_events(State(state): State<AppState>, auth: AuthUser) -> ApiResult<Vec<AuditEvent>> {
    require_admin(&auth)?;
    let events = state.db.list_events(200).map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(Json(events))
}

#[derive(Deserialize)]
pub struct ExportEventsQuery {
    pub format: Option<String>,
    pub limit: Option<i64>,
}

fn csv_escape(val: &str) -> String {
    let safe = if matches!(val.chars().next(), Some('=' | '+' | '-' | '@')) {
        format!("'{}", val)
    } else {
        val.to_string()
    };
    format!("\"{}\"", safe.replace('"', "\"\""))
}

pub async fn export_events(
    State(state): State<AppState>,
    auth: AuthUser,
    Query(q): Query<ExportEventsQuery>,
) -> Result<impl axum::response::IntoResponse, crate::routes::ApiError> {
    require_admin(&auth)?;
    let limit = q.limit.unwrap_or(1000).clamp(1, 10_000);
    let events = state
        .db
        .list_events(limit)
        .map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

    let fmt = q.format.as_deref().unwrap_or("json").to_ascii_lowercase();
    if fmt == "csv" {
        let mut csv = String::from("id,created_at,username,action,target,ip_address,details\n");
        for e in &events {
            csv.push_str(&format!(
                "{},{},{},{},{},{},{}\n",
                csv_escape(&e.id),
                csv_escape(&e.created_at),
                csv_escape(&e.username),
                csv_escape(&e.action),
                csv_escape(&e.target),
                csv_escape(&e.ip_address),
                csv_escape(&e.details),
            ));
        }
        Ok((
            [
                (axum::http::header::CONTENT_TYPE, "text/csv; charset=utf-8".to_string()),
                (
                    axum::http::header::CONTENT_DISPOSITION,
                    "attachment; filename=\"nuvra-audit-events.csv\"".to_string(),
                ),
            ],
            csv,
        ))
    } else {
        let body = serde_json::to_string_pretty(&events)
            .map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
        Ok((
            [
                (axum::http::header::CONTENT_TYPE, "application/json; charset=utf-8".to_string()),
                (
                    axum::http::header::CONTENT_DISPOSITION,
                    "attachment; filename=\"nuvra-audit-events.json\"".to_string(),
                ),
            ],
            body,
        ))
    }
}

// --- Instance & Services ---
pub async fn get_instance(State(state): State<AppState>, auth: AuthUser) -> ApiResult<Value> {
    require_admin(&auth)?;
    let services = state.backend.get_services_status();
    Ok(Json(json!({ "services": services })))
}

pub async fn restart_service(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(name): Path<String>,
) -> ApiResult<Value> {
    require_admin(&auth)?;
    let msg = state.backend.restart_service(&name).map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    let _ = state.db.log_event(Some(&auth.user.id), &auth.user.username, "admin.service.restart", &name, &msg, &auth.ip);
    Ok(Json(json!({ "message": msg })))
}

pub async fn reboot_instance(State(state): State<AppState>, auth: AuthUser) -> ApiResult<Value> {
    require_admin(&auth)?;
    let msg = state.backend.reboot_server().map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    let _ = state.db.log_event(Some(&auth.user.id), &auth.user.username, "admin.instance.reboot", "server", &msg, &auth.ip);
    Ok(Json(json!({ "message": msg })))
}

// --- Backups (rclone FTP / SFTP / Google Drive + Restore) ---
static BACKUP_PROGRESS: OnceLock<Mutex<(bool, u8, String, Option<String>)>> = OnceLock::new();
static GDRIVE_OAUTH_STATES: OnceLock<Mutex<HashMap<String, (String, Option<String>)>>> = OnceLock::new();

fn set_backup_progress(running: bool, percent: u8, msg: &str, error: Option<String>) {
    let lock = BACKUP_PROGRESS.get_or_init(|| Mutex::new((false, 0, String::new(), None)));
    if let Ok(mut guard) = lock.lock() {
        *guard = (running, percent, msg.to_string(), error);
    }
}

pub static BACKUP_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

#[derive(Serialize)]
pub struct BackupProgressResp {
    pub running: bool,
    pub percent: u8,
    pub message: String,
    pub error: Option<String>,
    pub server_time_local: String,
    pub server_timezone: String,
    pub ntp_synced: bool,
}

fn read_server_ntp_clock() -> (String, String, bool) {
    let now = chrono::Local::now();
    let time_str = now.format("%d %b %Y %H:%M:%S (UTC%:z)").to_string();
    let tz = std::fs::read_to_string("/etc/timezone")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| now.format("%Z").to_string());
    let ntp_synced = std::path::Path::new("/run/systemd/timesync/synchronized").exists()
        || std::process::Command::new("timedatectl")
            .args(["show", "-p", "NTPSynchronized", "--value"])
            .output()
            .ok()
            .map(|o| String::from_utf8_lossy(&o.stdout).trim() == "yes")
            .unwrap_or(false);
    (time_str, tz, ntp_synced)
}

pub async fn get_backup_progress(auth: AuthUser) -> ApiResult<BackupProgressResp> {
    require_admin(&auth)?;
    let lock = BACKUP_PROGRESS.get_or_init(|| Mutex::new((false, 0, String::new(), None)));
    let (running, percent, message, error) = lock
        .lock()
        .map(|g| g.clone())
        .unwrap_or((false, 0, String::new(), None));
    let (server_time_local, server_timezone, ntp_synced) = read_server_ntp_clock();
    Ok(Json(BackupProgressResp {
        running: running || BACKUP_LOCK.try_lock().is_err(),
        percent,
        message,
        error,
        server_time_local,
        server_timezone,
        ntp_synced,
    }))
}

const REDACTED_SECRET: &str = "********";

fn redact_backup_config(mut cfg: BackupConfig) -> BackupConfig {
    if !cfg.ftp_password.is_empty() {
        cfg.ftp_password = REDACTED_SECRET.to_string();
    }
    if !cfg.gdrive_client_secret.is_empty() {
        cfg.gdrive_client_secret = REDACTED_SECRET.to_string();
    }
    if !cfg.gdrive_token_json.is_empty() {
        cfg.gdrive_token_json = REDACTED_SECRET.to_string();
    }
    for r in &mut cfg.remotes {
        if !r.ftp_password.is_empty() {
            r.ftp_password = REDACTED_SECRET.to_string();
        }
        if !r.gdrive_client_secret.is_empty() {
            r.gdrive_client_secret = REDACTED_SECRET.to_string();
        }
        if !r.gdrive_token_json.is_empty() {
            r.gdrive_token_json = REDACTED_SECRET.to_string();
        }
    }
    cfg
}

fn merge_redacted_backup_secrets(incoming: &mut BackupConfig, existing: &BackupConfig) {
    if incoming.ftp_password == REDACTED_SECRET {
        incoming.ftp_password = existing.ftp_password.clone();
    }
    if incoming.gdrive_client_secret == REDACTED_SECRET {
        incoming.gdrive_client_secret = existing.gdrive_client_secret.clone();
    }
    if incoming.gdrive_token_json == REDACTED_SECRET
        || (incoming.gdrive_enabled
            && incoming.gdrive_auth_mode == "oauth"
            && incoming.gdrive_token_json.trim().is_empty())
    {
        incoming.gdrive_token_json = existing.gdrive_token_json.clone();
    }
    // Deduplicate incoming remotes by id (keeping the latest entry)
    let mut deduped: Vec<BackupRemote> = Vec::with_capacity(incoming.remotes.len());
    for r in incoming.remotes.drain(..) {
        if let Some(pos) = deduped.iter().position(|x| x.id == r.id) {
            deduped[pos] = r;
        } else {
            deduped.push(r);
        }
    }
    incoming.remotes = deduped;
    for r in &mut incoming.remotes {
        if let Some(prev) = existing.remotes.iter().find(|e| e.id == r.id) {
            if r.ftp_password == REDACTED_SECRET {
                r.ftp_password = prev.ftp_password.clone();
            }
            if r.gdrive_client_secret == REDACTED_SECRET {
                r.gdrive_client_secret = prev.gdrive_client_secret.clone();
            }
            if r.gdrive_token_json == REDACTED_SECRET
                || (r.gdrive_auth_mode == "oauth" && r.gdrive_token_json.trim().is_empty())
            {
                r.gdrive_token_json = prev.gdrive_token_json.clone();
            }
        }
    }
}

pub async fn get_backup_config(State(state): State<AppState>, auth: AuthUser) -> ApiResult<BackupConfig> {
    require_admin(&auth)?;
    let cfg = state.db.get_backup_config().map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(Json(redact_backup_config(cfg)))
}

pub async fn update_backup_config(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(mut cfg): Json<BackupConfig>,
) -> ApiResult<BackupConfig> {
    require_admin(&auth)?;
    let existing = state.db.get_backup_config().unwrap_or_default();
    merge_redacted_backup_secrets(&mut cfg, &existing);
    // If legacy-gdrive or legacy-ftp was deleted (or all remotes of that kind were removed),
    // clear top-level legacy fields so get_backup_config() does not resurrect them on next read.
    let had_legacy_gdrive = existing.remotes.iter().any(|r| r.id == "legacy-gdrive");
    let has_legacy_gdrive = cfg.remotes.iter().any(|r| r.id == "legacy-gdrive");
    if (had_legacy_gdrive && !has_legacy_gdrive)
        || (!cfg.gdrive_enabled && !has_legacy_gdrive && cfg.remotes.is_empty())
    {
        cfg.gdrive_enabled = false;
        cfg.gdrive_client_id.clear();
        cfg.gdrive_client_secret.clear();
        cfg.gdrive_token_json.clear();
    }
    let had_legacy_ftp = existing.remotes.iter().any(|r| r.id == "legacy-ftp");
    let has_legacy_ftp = cfg.remotes.iter().any(|r| r.id == "legacy-ftp");
    if (had_legacy_ftp && !has_legacy_ftp)
        || (!cfg.ftp_enabled && !has_legacy_ftp && cfg.remotes.is_empty())
    {
        cfg.ftp_enabled = false;
        cfg.ftp_host.clear();
        cfg.ftp_user.clear();
        cfg.ftp_password.clear();
    }
    cfg.updated_at = Utc::now().to_rfc3339();
    state.db.set_backup_config(&cfg).map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    let _ = state.db.log_event(Some(&auth.user.id), &auth.user.username, "admin.backup.config", "backup_config", "Updated backup configuration", &auth.ip);
    Ok(Json(redact_backup_config(cfg)))
}

#[derive(Deserialize)]
pub struct TestBackupReq {
    pub target: String,
    pub config: Option<BackupConfig>,
}

pub async fn test_backup_destination(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(req): Json<TestBackupReq>,
) -> ApiResult<Value> {
    require_admin(&auth)?;
    let existing = state.db.get_backup_config().unwrap_or_default();
    let cfg = match req.config {
        Some(mut c) => {
            merge_redacted_backup_secrets(&mut c, &existing);
            c
        }
        None => existing,
    };
    let backend = state.backend.clone();
    let target = req.target.clone();
    let msg = tokio::task::spawn_blocking(move || backend.test_backup_destination(&cfg, &target))
        .await
        .map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .map_err(|e| err(StatusCode::BAD_GATEWAY, e.to_string()))?;
    Ok(Json(json!({ "message": msg })))
}

pub async fn list_backup_runs(State(state): State<AppState>, auth: AuthUser) -> ApiResult<Vec<BackupRun>> {
    require_admin(&auth)?;
    Ok(Json(state.db.list_backup_runs().map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?))
}

pub async fn execute_full_backup_job(state: &AppState) -> Result<BackupRun, String> {
    let cfg = state.db.get_backup_config().map_err(|e| e.to_string())?;
    let mut sites = state.db.list_sites().map_err(|e| e.to_string())?;
    if !cfg.selected_domains.is_empty() {
        sites.retain(|s| {
            cfg.selected_domains
                .iter()
                .any(|d| d.eq_ignore_ascii_case(&s.domain))
        });
    }
    if sites.is_empty() {
        return Err("No matching websites found to backup".to_string());
    }
    let mut db_records = Vec::new();
    for s in &sites {
        db_records.extend(state.db.list_site_databases(&s.id).map_err(|e| e.to_string())?);
    }

    let mut dests = Vec::new();
    if cfg.ftp_enabled {
        dests.push(cfg.ftp_protocol.to_uppercase());
    }
    if cfg.gdrive_enabled {
        dests.push("Google Drive".to_string());
    }
    let provider_label = if dests.is_empty() {
        format!("{:?}", cfg.provider)
    } else {
        dests.join(" + ")
    };

    let started = Utc::now().to_rfc3339();
    set_backup_progress(
        true,
        10,
        &format!("Starting backup for {} site(s)...", sites.len()),
        None,
    );
    let backend = state.backend.clone();
    let cfg_clone = cfg.clone();
    let res = tokio::task::spawn_blocking(move || {
        let cb = |pct: u8, msg: &str| {
            set_backup_progress(true, pct, msg, None);
        };
        backend.run_full_backup_with_progress(&cfg_clone, &sites, &db_records, Some(&cb))
    })
    .await
    .map_err(|e| e.to_string())?;

    match res {
        Ok((size_bytes, message)) => {
            set_backup_progress(false, 100, &message, None);
            let run = BackupRun {
                id: Uuid::new_v4().to_string(),
                provider: provider_label,
                status: "success".to_string(),
                size_bytes,
                message,
                started_at: started,
                finished_at: Utc::now().to_rfc3339(),
            };
            let _ = state.db.insert_backup_run(&run);
            Ok(run)
        }
        Err(e) => {
            let err_msg = e.to_string();
            set_backup_progress(false, 0, "Backup failed", Some(err_msg.clone()));
            let run = BackupRun {
                id: Uuid::new_v4().to_string(),
                provider: provider_label,
                status: "failed".to_string(),
                size_bytes: 0,
                message: err_msg.clone(),
                started_at: started,
                finished_at: Utc::now().to_rfc3339(),
            };
            let _ = state.db.insert_backup_run(&run);
            Err(err_msg)
        }
    }
}

pub async fn get_backup_remotes_status(
    State(state): State<AppState>,
    auth: AuthUser,
) -> ApiResult<Vec<BackupRemoteStatus>> {
    require_admin(&auth)?;
    let cfg = state.db.get_backup_config().map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    let backend = state.backend.clone();
    let statuses = tokio::task::spawn_blocking(move || backend.probe_backup_remotes(&cfg))
        .await
        .map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .map_err(|e| err(StatusCode::BAD_GATEWAY, e.to_string()))?;
    Ok(Json(statuses))
}

pub async fn execute_site_backup_job(
    state: &AppState,
    site_id: &str,
    remote_ids_override: Option<Vec<String>>,
    include_databases: bool,
    retention_days: u32,
    custom_folder: Option<String>,
    trigger: &str,
) -> Result<BackupRun, String> {
    let cfg = state.db.get_backup_config().map_err(|e| e.to_string())?;
    let site = state.db.get_site(site_id).map_err(|e| e.to_string())?;
    let db_records = state.db.list_site_databases(&site.id).map_err(|e| e.to_string())?;

    let sched_opt = cfg
        .site_schedules
        .iter()
        .find(|s| s.site_id == site.id || s.domain.eq_ignore_ascii_case(&site.domain));
    let remote_ids: Vec<String> = remote_ids_override
        .filter(|v| !v.is_empty())
        .or_else(|| sched_opt.map(|s| s.remote_ids.clone()).filter(|v| !v.is_empty()))
        .unwrap_or_default();

    let all_remotes = nuvra_core::backup::effective_remotes(&cfg);
    let target_names: Vec<String> = if remote_ids.is_empty() {
        all_remotes
            .iter()
            .filter(|r| r.enabled)
            .map(|r| r.name.clone())
            .collect()
    } else {
        all_remotes
            .iter()
            .filter(|r| r.enabled && remote_ids.iter().any(|id| id == &r.id))
            .map(|r| r.name.clone())
            .collect()
    };
    let provider_label = if target_names.is_empty() {
        format!("{} ({})", site.domain, trigger)
    } else {
        format!("{} → {} [{}]", site.domain, target_names.join(" + "), trigger)
    };

    let started = Utc::now().to_rfc3339();
    set_backup_progress(
        true,
        5,
        &format!("[{}] Starting per-site backup...", site.domain),
        None,
    );
    let backend = state.backend.clone();
    let cfg_clone = cfg.clone();
    let site_clone = site.clone();
    let remote_ids_bg = remote_ids.clone();
    let folder_bg = custom_folder.clone();
    let res = tokio::task::spawn_blocking(move || {
        let cb = |pct: u8, msg: &str| {
            set_backup_progress(true, pct, msg, None);
        };
        backend.run_site_backup_with_progress(
            &cfg_clone,
            &site_clone,
            &db_records,
            &remote_ids_bg,
            include_databases,
            retention_days,
            folder_bg.as_deref(),
            Some(&cb),
        )
    })
    .await
    .map_err(|e| e.to_string())?;

    match res {
        Ok((size_bytes, _archive_name, message)) => {
            set_backup_progress(false, 100, &message, None);
            let run = BackupRun {
                id: Uuid::new_v4().to_string(),
                provider: provider_label,
                status: "success".to_string(),
                size_bytes,
                message,
                started_at: started,
                finished_at: Utc::now().to_rfc3339(),
            };
            let _ = state.db.insert_backup_run(&run);
            Ok(run)
        }
        Err(e) => {
            let err_msg = e.to_string();
            set_backup_progress(false, 0, &format!("[{}] Backup failed", site.domain), Some(err_msg.clone()));
            let run = BackupRun {
                id: Uuid::new_v4().to_string(),
                provider: provider_label,
                status: "failed".to_string(),
                size_bytes: 0,
                message: err_msg.clone(),
                started_at: started,
                finished_at: Utc::now().to_rfc3339(),
            };
            let _ = state.db.insert_backup_run(&run);
            Err(err_msg)
        }
    }
}

#[derive(Deserialize, Default)]
pub struct RunBackupNowReq {
    pub site_id: Option<String>,
    pub remote_ids: Option<Vec<String>>,
}

pub async fn run_backup_now(
    State(state): State<AppState>,
    auth: AuthUser,
    body: Option<Json<RunBackupNowReq>>,
) -> ApiResult<Value> {
    require_admin(&auth)?;
    let permit = BACKUP_LOCK.try_lock()
        .map_err(|_| err(StatusCode::CONFLICT, "A backup or restore job is already running"))?;
    let req = body.map(|b| b.0).unwrap_or_default();
    set_backup_progress(true, 5, "Starting background backup...", None);
    let bg_state = state.clone();
    let uid = auth.user.id.clone();
    let uname = auth.user.username.clone();
    let uip = auth.ip.clone();

    tokio::spawn(async move {
        let _permit = permit;
        let cfg = match bg_state.db.get_backup_config() {
            Ok(cfg) => cfg,
            Err(e) => {
                set_backup_progress(false, 0, "Backup settings unavailable", Some(e.to_string()));
                return;
            }
        };
        if let Some(site_id) = req.site_id {
            let sched = cfg.site_schedules.iter().find(|s| s.site_id == site_id);
            let inc_db = sched.map(|s| s.include_databases).unwrap_or(cfg.include_databases);
            let ret = sched.map(|s| s.retention_count).unwrap_or(4);
            let folder = sched.map(|s| s.folder_name.clone()).filter(|s| !s.trim().is_empty());
            match execute_site_backup_job(&bg_state, &site_id, req.remote_ids, inc_db, ret, folder, "manual").await {
                Ok(run) => {
                    let _ = bg_state.db.log_event(Some(&uid), &uname, "admin.backup.run", &run.provider, &run.message, &uip);
                }
                Err(e) => {
                    set_backup_progress(false, 0, "Backup failed", Some(e.clone()));
                    let _ = bg_state.db.log_event(Some(&uid), &uname, "admin.backup.run", &site_id, &format!("Failed: {}", e), &uip);
                }
            }
            return;
        }

        let all_sites = bg_state.db.list_sites().unwrap_or_default();
        let targets: Vec<(String, Vec<String>, bool, u32, Option<String>)> = if !cfg.site_schedules.is_empty() {
            cfg.site_schedules
                .iter()
                .filter(|s| s.enabled)
                .map(|s| {
                    (
                        s.site_id.clone(),
                        s.remote_ids.clone(),
                        s.include_databases,
                        s.retention_count,
                        if s.folder_name.trim().is_empty() { None } else { Some(s.folder_name.clone()) },
                    )
                })
                .collect()
        } else {
            all_sites
                .iter()
                .map(|s| (s.id.clone(), Vec::new(), cfg.include_databases, 4, None))
                .collect()
        };

        if targets.is_empty() {
            set_backup_progress(false, 0, "No enabled sites to backup", Some("Enable at least one site schedule".into()));
            return;
        }

        let total = targets.len();
        let mut ok_count = 0usize;
        let mut err_count = 0usize;
        for (site_id, rids, inc_db, ret, folder) in targets {
            match execute_site_backup_job(&bg_state, &site_id, Some(rids), inc_db, ret, folder, "manual").await {
                Ok(run) => {
                    ok_count += 1;
                    let _ = bg_state.db.log_event(Some(&uid), &uname, "admin.backup.run", &run.provider, &run.message, &uip);
                }
                Err(e) => {
                    err_count += 1;
                    let _ = bg_state.db.log_event(Some(&uid), &uname, "admin.backup.run", &site_id, &format!("Failed: {}", e), &uip);
                }
            }
        }
        let summary = format!("Completed per-site backup: {}/{} succeeded, {} failed", ok_count, total, err_count);
        set_backup_progress(
            false,
            if err_count == 0 { 100 } else { 0 },
            &summary,
            if err_count > 0 { Some(summary.clone()) } else { None },
        );
    });
    Ok(Json(json!({ "started": true, "message": "Per-site backup started in background" })))
}

#[derive(Deserialize)]
pub struct SnapshotQuery {
    #[serde(default)]
    detailed: bool,
}

fn scan_snapshots(
    cfg: &BackupConfig,
    db: &nuvra_db::Db,
    mut scan: impl FnMut(&BackupConfig) -> Result<Vec<BackupSnapshotInfo>, String>,
) -> Value {
    let mut snapshots = Vec::new();
    let mut sources = Vec::new();
    for remote in nuvra_core::backup::effective_remotes(cfg).into_iter().filter(|r| r.enabled) {
        let key = format!("snapshot_last_success:{}", remote.id);
        let single = BackupConfig { remotes: vec![remote.clone()], ..Default::default() };
        let mut last = db.get_kv::<String>(&key).unwrap_or_default();
        let error = match scan(&single) {
            Ok(mut items) => {
                snapshots.append(&mut items);
                last = Utc::now().to_rfc3339();
                if let Err(e) = db.set_kv(&key, &last) {
                    tracing::warn!("Failed to save snapshot scan time: {e}");
                }
                None
            }
            Err(message) => Some(message),
        };
        sources.push(json!({"id":remote.id, "name":remote.name, "last_success":last, "error":error}));
    }
    snapshots.sort_by(|a, b| b.modified_at.cmp(&a.modified_at));
    json!({"snapshots":snapshots, "sources":sources})
}

pub async fn list_backup_snapshots(
    State(state): State<AppState>, auth: AuthUser, Query(query): Query<SnapshotQuery>,
) -> ApiResult<Value> {
    require_admin(&auth)?;
    let cfg = state.db.get_backup_config().map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    let backend = state.backend.clone();
    let db = state.db.clone();
    let list = tokio::task::spawn_blocking(move || {
        let scan = |config: &BackupConfig| backend.list_backup_snapshots(config).map_err(|e| e.to_string());
        if query.detailed {
            Ok(scan_snapshots(&cfg, &db, scan))
        } else {
            scan(&cfg).map(|items| json!(items))
        }
    }).await
        .map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .map_err(|e| err(StatusCode::BAD_GATEWAY, e))?;
    Ok(Json(list))
}

#[test]
fn partial_snapshot_listing_keeps_successful_sources_and_previous_scan_times() {
    let dir = std::env::temp_dir().join(Uuid::new_v4().to_string());
    let db = nuvra_db::Db::open(&dir.join("panel.db")).unwrap();
    let cfg: BackupConfig = serde_json::from_value(json!({"remotes":[
        {"id":"a","name":"A","kind":"ftp","enabled":true},
        {"id":"b","name":"B","kind":"ftp","enabled":true},
        {"id":"c","name":"C","kind":"ftp","enabled":false}
    ]})).unwrap();
    let first = scan_snapshots(&cfg, &db, |_| Ok(vec![]));
    let second = scan_snapshots(&cfg, &db, |single| {
        assert_eq!(single.remotes.len(), 1);
        if single.remotes[0].id == "a" { return Err("offline".into()); }
        Ok(vec![serde_json::from_value(json!({
            "source":"b", "name":"example.tar.gz", "size_bytes":24, "modified_at":"2026-12-16"
        })).unwrap()])
    });
    assert_eq!(second["sources"].as_array().unwrap().len(), 2);
    assert_eq!(second["snapshots"][0]["source"], "b");
    assert_eq!(second["sources"][0]["error"], "offline");
    assert!(second["sources"][1]["error"].is_null());
    assert!(!first["sources"][0]["last_success"].as_str().unwrap().is_empty());
    assert_eq!(second["sources"][0]["last_success"], first["sources"][0]["last_success"]);
    drop(db);
    std::fs::remove_dir_all(dir).unwrap();
}

#[derive(Deserialize)]
pub struct InspectBackupReq {
    pub source: String,
    pub snapshot_name: String,
}

pub async fn inspect_backup_snapshot(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(req): Json<InspectBackupReq>,
) -> ApiResult<BackupManifest> {
    require_admin(&auth)?;
    let cfg = state.db.get_backup_config().map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    let backend = state.backend.clone();
    let source = req.source.clone();
    let snapshot_name = req.snapshot_name.clone();
    let manifest = tokio::task::spawn_blocking(move || {
        backend.inspect_backup_snapshot(&cfg, &source, &snapshot_name)
    })
    .await
    .map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
    .map_err(|e| err(StatusCode::BAD_GATEWAY, e.to_string()))?;
    Ok(Json(manifest))
}

#[derive(Deserialize)]
pub struct RestoreBackupReq {
    pub source: String,
    pub snapshot_name: String,
    pub target_domain: Option<String>,
    pub target_domains: Option<Vec<String>>,
}

pub async fn restore_backup_snapshot(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(req): Json<RestoreBackupReq>,
) -> ApiResult<Value> {
    require_admin(&auth)?;
    let permit = BACKUP_LOCK.try_lock()
        .map_err(|_| err(StatusCode::CONFLICT, "A backup or restore job is already running"))?;
    let cfg = state.db.get_backup_config().map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    set_backup_progress(true, 2, &format!("Starting restore for {}...", req.snapshot_name), None);

    let bg_state = state.clone();
    let source = req.source.clone();
    let snapshot_name = req.snapshot_name.clone();
    let domains_filter: Option<Vec<String>> = match req.target_domains {
        Some(list) if !list.is_empty() => Some(list),
        _ => req.target_domain.map(|d| vec![d]),
    };
    let uid = auth.user.id.clone();
    let uname = auth.user.username.clone();
    let uip = auth.ip.clone();
    let started_at = Utc::now().to_rfc3339();

    tokio::spawn(async move {
        let _permit = permit;
        let backend = bg_state.backend.clone();
        let snap_clone = snapshot_name.clone();
        let db = bg_state.db.clone();
        let res = tokio::task::spawn_blocking(move || -> Result<_, String> {
            let existing = db.list_sites().map_err(|e| e.to_string())?;
            let mut records = Vec::new();
            for site in &existing {
                records.extend(db.list_site_databases(&site.id).map_err(|e| e.to_string())?);
            }
            let restored = backend.restore_backup_snapshot_with_progress(
                &cfg,
                &source,
                &snap_clone,
                domains_filter.as_deref(),
                &existing,
                &records,
                Some(&|pct, msg| set_backup_progress(true, pct, msg, None)),
            )
                .map_err(|e| e.to_string())?;
            let restored_domains: Vec<String> = restored.iter().map(|entry| entry.site.domain.clone()).collect();
            let new_dbs: Vec<_> = restored.iter().flat_map(|entry| entry.dumps.iter())
                .filter(|dump| !records.iter().any(|d| d.name == dump.name))
                .map(|dump| dump.name.clone()).collect();
            Ok((restored.len(), restored_domains, new_dbs))
        }).await;

        match res {
            Ok(Ok((count, restored_domains, new_dbs))) => {
                let mut msg = format!(
                    "Restore berhasil untuk {} site ({}) dari {}",
                    count,
                    restored_domains.join(", "),
                    snapshot_name
                );
                if !new_dbs.is_empty() {
                    msg.push_str(&format!(". Check application connections for: {}", new_dbs.join(", ")));
                }
                set_backup_progress(false, 100, &msg, None);
                let _ = bg_state.db.insert_backup_run(&BackupRun {
                    id: Uuid::new_v4().to_string(),
                    provider: format!("Restore: {}", restored_domains.join(", ")),
                    status: "success".into(),
                    size_bytes: 0,
                    message: msg.clone(),
                    started_at: started_at.clone(),
                    finished_at: Utc::now().to_rfc3339(),
                });
                let _ = bg_state.db.log_event(
                    Some(&uid),
                    &uname,
                    "admin.backup.restore",
                    &snapshot_name,
                    &msg,
                    &uip,
                );
            }
            Ok(Err(e)) => {
                let err_msg = e.to_string();
                set_backup_progress(false, 0, "Restore failed", Some(err_msg.clone()));
                let _ = bg_state.db.insert_backup_run(&BackupRun {
                    id: Uuid::new_v4().to_string(),
                    provider: format!("Restore: {}", snapshot_name),
                    status: "failed".into(),
                    size_bytes: 0,
                    message: err_msg,
                    started_at: started_at.clone(),
                    finished_at: Utc::now().to_rfc3339(),
                });
            }
            Err(e) => {
                let err_msg = e.to_string();
                set_backup_progress(false, 0, "Restore failed", Some(err_msg.clone()));
                let _ = bg_state.db.insert_backup_run(&BackupRun {
                    id: Uuid::new_v4().to_string(),
                    provider: format!("Restore: {}", snapshot_name),
                    status: "failed".into(),
                    size_bytes: 0,
                    message: err_msg,
                    started_at: started_at.clone(),
                    finished_at: Utc::now().to_rfc3339(),
                });
            }
        }
    });

    Ok(Json(json!({
        "started": true,
        "message": format!("Restore from {} started in background", req.snapshot_name)
    })))
}

#[derive(Deserialize)]
pub struct GdriveAuthStartReq {
    pub client_id: String,
    pub client_secret: String,
    pub redirect_uri: String,
    pub remote_id: Option<String>,
}

pub async fn gdrive_oauth_start(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(req): Json<GdriveAuthStartReq>,
) -> ApiResult<Value> {
    require_admin(&auth)?;
    if req.client_id.trim().is_empty() || req.client_secret.trim().is_empty() {
        return Err(err(StatusCode::BAD_REQUEST, "Google OAuth Client ID and Client Secret are required"));
    }
    let mut cfg = state.db.get_backup_config().unwrap_or_default();
    let cid = req.client_id.trim().to_string();
    let incoming_secret = req.client_secret.trim();

    if let Some(ref rid) = req.remote_id {
        if let Some(remote) = cfg.remotes.iter_mut().find(|r| &r.id == rid) {
            remote.gdrive_auth_mode = "oauth".to_string();
            remote.gdrive_client_id = cid.clone();
            if incoming_secret != REDACTED_SECRET {
                remote.gdrive_client_secret = incoming_secret.to_string();
            }
            if remote.gdrive_client_secret.is_empty() {
                return Err(err(StatusCode::BAD_REQUEST, "Google OAuth Client Secret is required"));
            }
        } else {
            return Err(err(StatusCode::NOT_FOUND, "Target Google Drive remote not found; save remote first"));
        }
    } else {
        cfg.gdrive_auth_mode = "oauth".to_string();
        cfg.gdrive_client_id = cid.clone();
        if incoming_secret != REDACTED_SECRET {
            cfg.gdrive_client_secret = incoming_secret.to_string();
        }
        if cfg.gdrive_client_secret.is_empty() {
            return Err(err(StatusCode::BAD_REQUEST, "Google OAuth Client Secret is required"));
        }
    }

    cfg.updated_at = Utc::now().to_rfc3339();
    state
        .db
        .set_backup_config(&cfg)
        .map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

    let state_token = Uuid::new_v4().simple().to_string();
    let map = GDRIVE_OAUTH_STATES.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(mut guard) = map.lock() {
        guard.insert(
            state_token.clone(),
            (req.redirect_uri.trim().to_string(), req.remote_id.clone()),
        );
    }

    let auth_url = nuvra_core::backup::gdrive_oauth_authorize_url(
        &cid,
        req.redirect_uri.trim(),
        &state_token,
    );
    Ok(Json(json!({ "auth_url": auth_url })))
}

#[derive(Deserialize)]
pub struct GdriveCallbackQuery {
    pub code: Option<String>,
    pub state: Option<String>,
    pub error: Option<String>,
}

fn html_escape(input: &str) -> String {
    input
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#x27;")
}

pub async fn gdrive_oauth_callback(
    State(state): State<AppState>,
    Query(q): Query<GdriveCallbackQuery>,
) -> Html<String> {
    if let Some(err_str) = q.error {
        return Html(format!(
            "<html><body style='font-family:sans-serif;padding:24px'><h2>Google Drive Authorization Failed</h2><p>{}</p></body></html>",
            html_escape(&err_str)
        ));
    }
    let Some(code) = q.code else {
        return Html("<html><body><h2>Missing authorization code</h2></body></html>".into());
    };
    let Some(st) = q.state else {
        return Html("<html><body><h2>Missing OAuth state</h2></body></html>".into());
    };
    let state_entry = {
        let map = GDRIVE_OAUTH_STATES.get_or_init(|| Mutex::new(HashMap::new()));
        map.lock().ok().and_then(|mut g| g.remove(&st))
    };
    let Some((redirect_uri, remote_id_opt)) = state_entry else {
        return Html("<html><body><h2>Invalid or expired OAuth state</h2></body></html>".into());
    };

    let mut cfg = state.db.get_backup_config().unwrap_or_default();
    let (cid, csec) = if let Some(ref rid) = remote_id_opt {
        if let Some(r) = cfg.remotes.iter().find(|r| &r.id == rid) {
            (r.gdrive_client_id.clone(), r.gdrive_client_secret.clone())
        } else {
            (cfg.gdrive_client_id.clone(), cfg.gdrive_client_secret.clone())
        }
    } else {
        (cfg.gdrive_client_id.clone(), cfg.gdrive_client_secret.clone())
    };
    let res = tokio::task::spawn_blocking(move || {
        nuvra_core::backup::gdrive_oauth_exchange_code(&cid, &csec, &redirect_uri, &code)
    })
    .await;

    match res {
        Ok(Ok(token_json)) => {
            if let Some(ref rid) = remote_id_opt {
                if let Some(r) = cfg.remotes.iter_mut().find(|r| &r.id == rid) {
                    r.gdrive_token_json = token_json;
                    r.enabled = true;
                    r.gdrive_auth_mode = "oauth".to_string();
                }
            } else {
                cfg.gdrive_token_json = token_json;
                cfg.gdrive_enabled = true;
                cfg.gdrive_auth_mode = "oauth".to_string();
            }
            cfg.updated_at = Utc::now().to_rfc3339();
            let _ = state.db.set_backup_config(&cfg);
            Html(
                "<html><body style='font-family:sans-serif;padding:24px;text-align:center'>\
                 <h2>Google Drive Connected!</h2>\
                 <p>You can close this window and return to NUVRA.</p>\
                 <script>\
                 try{if(window.opener){window.opener.postMessage({type:'nuvra-gdrive-connected'},window.location.origin);}}catch(e){}\
                 try{new BroadcastChannel('nuvra-gdrive-oauth').postMessage({type:'nuvra-gdrive-connected'});}catch(e){}\
                 try{localStorage.setItem('nuvra-gdrive-connected',String(Date.now()));}catch(e){}\
                 setTimeout(()=>window.close(),1000);\
                 </script>\
                 </body></html>".into(),
            )
        }
        Ok(Err(e)) => Html(format!(
            "<html><body style='font-family:sans-serif;padding:24px'><h2>Token Exchange Failed</h2><p>{}</p></body></html>",
            html_escape(&e.to_string())
        )),
        Err(e) => Html(format!(
            "<html><body style='font-family:sans-serif;padding:24px'><h2>Internal Error</h2><p>{}</p></body></html>",
            html_escape(&e.to_string())
        )),
    }
}

// --- Firewall & Security ---
pub async fn list_firewall(State(state): State<AppState>, auth: AuthUser) -> ApiResult<Vec<FirewallRule>> {
    require_admin(&auth)?;
    Ok(Json(state.db.list_firewall_rules().map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?))
}

#[derive(Deserialize)]
pub struct CreateFirewallReq {
    pub port_range: String,
    pub protocol: String,
    pub source_type: FirewallSourceType,
    pub source_value: String,
    pub description: String,
}

pub async fn create_firewall_rule(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(req): Json<CreateFirewallReq>,
) -> ApiResult<FirewallRule> {
    require_admin(&auth)?;
    let port = req.port_range.trim();
    if port.is_empty() {
        return Err(err(StatusCode::BAD_REQUEST, "Port / Range is required"));
    }
    let src_val = match req.source_type {
        FirewallSourceType::Anyone => "0.0.0.0/0".to_string(),
        FirewallSourceType::Cloudflare => "Cloudflare IPs".to_string(),
        FirewallSourceType::CustomIp => {
            let v = req.source_value.trim();
            if v.is_empty() {
                return Err(err(StatusCode::BAD_REQUEST, "Custom IP / CIDR is required"));
            }
            v.to_string()
        }
    };
    let rule = state
        .db
        .add_firewall_rule(
            port,
            &req.protocol.trim().to_lowercase(),
            &req.source_type,
            &src_val,
            req.description.trim(),
            true,
        )
        .map_err(|e| err(StatusCode::BAD_REQUEST, e.to_string()))?;
    if let Ok(all) = state.db.list_firewall_rules() {
        let _ = state.backend.sync_firewall(&all);
    }
    let _ = state.db.log_event(Some(&auth.user.id), &auth.user.username, "admin.firewall.create", &rule.port_range, &format!("Added {} rule ({})", rule.protocol, rule.description), &auth.ip);
    Ok(Json(rule))
}

pub async fn delete_firewall_rule(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
) -> ApiResult<Value> {
    require_admin(&auth)?;
    state.db.delete_firewall_rule(&id).map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    if let Ok(all) = state.db.list_firewall_rules() {
        let _ = state.backend.sync_firewall(&all);
    }
    let _ = state.db.log_event(Some(&auth.user.id), &auth.user.username, "admin.firewall.delete", &id, "Deleted firewall rule", &auth.ip);
    Ok(Json(json!({ "deleted": true })))
}

// --- Settings & DB Servers ---
pub async fn get_settings(State(state): State<AppState>, auth: AuthUser) -> ApiResult<ServerSettings> {
    require_admin(&auth)?;
    Ok(Json(state.db.get_kv::<ServerSettings>("server_settings").map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?))
}

#[derive(Deserialize)]
pub struct UpdateSettingsReq {
    pub custom_domain: Option<String>,
    pub custom_domain_ssl: bool,
    pub language: String,
    pub timezone: String,
    pub panel_basic_auth_enabled: bool,
    pub panel_basic_auth_user: Option<String>,
    pub panel_basic_auth_password: Option<String>,
}

pub async fn update_settings(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(req): Json<UpdateSettingsReq>,
) -> ApiResult<ServerSettings> {
    require_admin(&auth)?;
    let existing = state.db.get_kv::<ServerSettings>("server_settings").unwrap_or_default();
    let new_pw_hash = match req.panel_basic_auth_password.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(pw) => Some(nuvra_db::hash_password(pw).map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?),
        None => existing.panel_basic_auth_password_hash,
    };
    let basic_user = req
        .panel_basic_auth_user
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string());
    if req.panel_basic_auth_enabled && (basic_user.is_none() || new_pw_hash.is_none()) {
        return Err(err(
            StatusCode::BAD_REQUEST,
            "Username and password are required to enable Panel Basic Auth",
        ));
    }
    if let Some(ref dom) = req.custom_domain {
        let trimmed = dom.trim();
        if !trimmed.is_empty() {
            nuvra_core::validation::validate_domain(trimmed)
                .map_err(|e| err(StatusCode::BAD_REQUEST, e.to_string()))?;
        }
    }
    let settings = ServerSettings {
        custom_domain: req.custom_domain.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()),
        custom_domain_ssl: req.custom_domain_ssl,
        language: req.language,
        timezone: req.timezone,
        panel_basic_auth_enabled: req.panel_basic_auth_enabled,
        panel_basic_auth_user: basic_user,
        panel_basic_auth_password_hash: new_pw_hash,
    };
    state.db.set_kv("server_settings", &settings).map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    *state.server_settings.write().await = settings.clone();
    let backend = state.backend.clone();
    let settings_clone = settings.clone();
    tokio::task::spawn_blocking(move || backend.apply_panel_settings(&settings_clone))
        .await
        .map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .map_err(|e| err(StatusCode::BAD_REQUEST, e.to_string()))?;
    let _ = state.db.log_event(Some(&auth.user.id), &auth.user.username, "admin.settings.update", "server_settings", &format!("Updated settings (domain={:?}, tz={}, panel_basic_auth={})", settings.custom_domain, settings.timezone, settings.panel_basic_auth_enabled), &auth.ip);
    Ok(Json(settings))
}

pub async fn list_db_servers(State(state): State<AppState>, auth: AuthUser) -> ApiResult<Vec<DbServer>> {
    require_admin(&auth)?;
    Ok(Json(state.db.list_db_servers().map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?))
}

#[derive(Deserialize)]
pub struct CreateDbServerReq {
    pub name: String,
    pub engine: String,
    pub host: String,
    pub port: u16,
    pub master_user: String,
    pub master_password: String,
}

pub async fn create_db_server(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(req): Json<CreateDbServerReq>,
) -> ApiResult<DbServer> {
    require_admin(&auth)?;
    let s = state
        .db
        .add_db_server(&req.name, &req.engine, &req.host, req.port, &req.master_user, &req.master_password)
        .map_err(|e| err(StatusCode::BAD_REQUEST, e.to_string()))?;
    let _ = state.db.log_event(Some(&auth.user.id), &auth.user.username, "admin.db_server.create", &s.name, &format!("{}:{}", s.host, s.port), &auth.ip);
    Ok(Json(s))
}

pub async fn delete_db_server(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
) -> ApiResult<Value> {
    require_admin(&auth)?;
    state.db.delete_db_server(&id).map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    let _ = state.db.log_event(Some(&auth.user.id), &auth.user.username, "admin.db_server.delete", &id, "Deleted external DB server", &auth.ip);
    Ok(Json(json!({ "deleted": true })))
}

pub async fn test_db_server(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
) -> ApiResult<Value> {
    require_admin(&auth)?;
    let (name, host, port, master_user, master_password, is_local) = state
        .db
        .get_db_server_credentials(&id)
        .map_err(|e| err(StatusCode::NOT_FOUND, e.to_string()))?;
    let pw = if is_local { "" } else { master_password.as_str() };
    let msg = state
        .backend
        .test_db_server(&host, port, &master_user, pw)
        .map_err(|e| err(StatusCode::BAD_REQUEST, e.to_string()))?;
    let _ = state.db.log_event(Some(&auth.user.id), &auth.user.username, "admin.db_server.test", &name, &msg, &auth.ip);
    Ok(Json(json!({ "message": msg })))
}

// --- Cloud Integration ---
pub async fn get_cloud(State(state): State<AppState>, auth: AuthUser) -> ApiResult<CloudConfig> {
    require_admin(&auth)?;
    Ok(Json(state.db.get_kv::<CloudConfig>("cloud_config").map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?))
}

pub async fn update_cloud(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(cfg): Json<CloudConfig>,
) -> ApiResult<CloudConfig> {
    require_admin(&auth)?;
    state.db.set_kv("cloud_config", &cfg).map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    let _ = state.db.log_event(Some(&auth.user.id), &auth.user.username, "admin.cloud.update", "cloud_config", &format!("Updated cloud provider ({:?})", cfg.provider), &auth.ip);
    Ok(Json(cfg))
}

pub async fn sync_cloudflare(State(state): State<AppState>, auth: AuthUser) -> ApiResult<CloudConfig> {
    require_admin(&auth)?;
    let ips = state.backend.sync_cloudflare_ips().map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    let mut cfg = state.db.get_kv::<CloudConfig>("cloud_config").unwrap_or_default();
    cfg.cloudflare_enabled = true;
    cfg.cloudflare_ips = ips;
    cfg.cloudflare_last_sync = Some(Utc::now().to_rfc3339());
    state.db.set_kv("cloud_config", &cfg).map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    let _ = state.db.log_event(Some(&auth.user.id), &auth.user.username, "admin.cloudflare.sync", "cloudflare", &format!("Synced {} IP ranges", cfg.cloudflare_ips.len()), &auth.ip);
    Ok(Json(cfg))
}

pub async fn trigger_cloud_snapshot(State(state): State<AppState>, auth: AuthUser) -> ApiResult<Value> {
    require_admin(&auth)?;
    let cfg = state.db.get_kv::<CloudConfig>("cloud_config").unwrap_or_default();
    let msg = format!("Snapshot initiated on {:?}", cfg.provider);
    let _ = state.db.log_event(Some(&auth.user.id), &auth.user.username, "admin.cloud.snapshot", "cloud", &msg, &auth.ip);
    Ok(Json(json!({ "message": msg })))
}
