use nuvra_core::models::{BackupConfig, FirewallRule, Site};
use nuvra_core::{create_backend, SystemBackend};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::Arc;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tracing::{error, info};

#[derive(Debug, Deserialize)]
#[serde(tag = "method", content = "params", rename_all = "snake_case")]
pub enum AgentRequest {
    Ping,
    WriteVhostAndReload { domain: String, content: String },
    InitSiteFilesystem { site: Site },
    DeleteSiteFilesystem { site: Site },
    SyncFirewall { rules: Vec<FirewallRule> },
    RestartService { service_name: String },
    RebootServer,
    RunBackup { config: BackupConfig },
    PurgeVarnish { domain: String, target: String },
    SyncCloudflareIps,
    ResetPermissions { path: String, dir_mode: u32, file_mode: u32 },
}

#[derive(Debug, Serialize)]
pub struct AgentResponse {
    pub ok: bool,
    pub message: String,
    pub data: Option<serde_json::Value>,
}

async fn handle_request(backend: &Arc<dyn SystemBackend>, req: AgentRequest) -> AgentResponse {
    match req {
        AgentRequest::Ping => AgentResponse {
            ok: true,
            message: format!("pong ({})", backend.mode_name()),
            data: None,
        },
        AgentRequest::WriteVhostAndReload { domain, content } => {
            match backend.write_vhost_and_reload(&domain, &content) {
                Ok(msg) => AgentResponse { ok: true, message: msg, data: None },
                Err(e) => AgentResponse { ok: false, message: e.to_string(), data: None },
            }
        }
        AgentRequest::InitSiteFilesystem { site } => match backend.init_site_filesystem(&site) {
            Ok(_) => AgentResponse { ok: true, message: "Initialized".into(), data: None },
            Err(e) => AgentResponse { ok: false, message: e.to_string(), data: None },
        },
        AgentRequest::DeleteSiteFilesystem { site } => match backend.delete_site_filesystem(&site) {
            Ok(_) => AgentResponse { ok: true, message: "Deleted".into(), data: None },
            Err(e) => AgentResponse { ok: false, message: e.to_string(), data: None },
        },
        AgentRequest::SyncFirewall { rules } => match backend.sync_firewall(&rules) {
            Ok(msg) => AgentResponse { ok: true, message: msg, data: None },
            Err(e) => AgentResponse { ok: false, message: e.to_string(), data: None },
        },
        AgentRequest::RestartService { service_name } => match backend.restart_service(&service_name) {
            Ok(msg) => AgentResponse { ok: true, message: msg, data: None },
            Err(e) => AgentResponse { ok: false, message: e.to_string(), data: None },
        },
        AgentRequest::RebootServer => match backend.reboot_server() {
            Ok(msg) => AgentResponse { ok: true, message: msg, data: None },
            Err(e) => AgentResponse { ok: false, message: e.to_string(), data: None },
        },
        AgentRequest::RunBackup { config } => match backend.run_backup(&config) {
            Ok((size, msg)) => AgentResponse {
                ok: true,
                message: msg,
                data: Some(serde_json::json!({ "size_bytes": size })),
            },
            Err(e) => AgentResponse { ok: false, message: e.to_string(), data: None },
        },
        AgentRequest::PurgeVarnish { domain, target } => match backend.purge_varnish(&domain, &target) {
            Ok(msg) => AgentResponse { ok: true, message: msg, data: None },
            Err(e) => AgentResponse { ok: false, message: e.to_string(), data: None },
        },
        AgentRequest::SyncCloudflareIps => match backend.sync_cloudflare_ips() {
            Ok(ips) => AgentResponse {
                ok: true,
                message: "Synced Cloudflare IPs".into(),
                data: Some(serde_json::to_value(ips).unwrap_or_default()),
            },
            Err(e) => AgentResponse { ok: false, message: e.to_string(), data: None },
        },
        AgentRequest::ResetPermissions { path, dir_mode, file_mode } => {
            match backend.reset_permissions(&PathBuf::from(path), dir_mode, file_mode) {
                Ok(msg) => AgentResponse { ok: true, message: msg, data: None },
                Err(e) => AgentResponse { ok: false, message: e.to_string(), data: None },
            }
        }
    }
}

async fn serve_stream<S>(stream: S, backend: Arc<dyn SystemBackend>)
where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin,
{
    let (reader, mut writer) = tokio::io::split(stream);
    let mut lines = BufReader::new(reader).lines();
    while let Ok(Some(line)) = lines.next_line().await {
        let resp = match serde_json::from_str::<AgentRequest>(&line) {
            Ok(req) => handle_request(&backend, req).await,
            Err(e) => AgentResponse {
                ok: false,
                message: format!("Invalid JSON-RPC request: {}", e),
                data: None,
            },
        };
        let out = format!("{}\n", serde_json::to_string(&resp).unwrap());
        if writer.write_all(out.as_bytes()).await.is_err() {
            break;
        }
    }
}

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt::init();
    let data_dir = std::env::var("NUVRA_DATA_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("./data"));

    #[cfg(unix)]
    let backend: Arc<dyn SystemBackend> = if std::env::var("NUVRA_MODE").as_deref() == Ok("linux") {
        Arc::new(nuvra_core::linux_backend::LinuxSystemBackend::new(data_dir.clone()))
    } else {
        create_backend(data_dir.clone())
    };
    #[cfg(not(unix))]
    let backend: Arc<dyn SystemBackend> = create_backend(data_dir.clone());

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;

        let sock_path = std::env::var("NUVRA_AGENT_SOCK")
            .unwrap_or_else(|_| "/run/nuvra/agent.sock".to_string());
        if let Some(parent) = std::path::Path::new(&sock_path).parent() {
            let _ = std::fs::create_dir_all(parent);
            let _ = std::fs::set_permissions(parent, std::fs::Permissions::from_mode(0o700));
        }
        let _ = std::fs::remove_file(&sock_path);
        match tokio::net::UnixListener::bind(&sock_path) {
            Ok(listener) => {
                let _ = std::fs::set_permissions(&sock_path, std::fs::Permissions::from_mode(0o600));
                let allowed_uid: u32 = std::env::var("NUVRA_AGENT_ALLOWED_UID")
                    .ok()
                    .and_then(|s| s.parse().ok())
                    .unwrap_or(0);
                info!("nuvra-agent listening on Unix socket {} (mode 0600, allowed_uid={})", sock_path, allowed_uid);
                loop {
                    match listener.accept().await {
                        Ok((stream, _)) => {
                            match stream.peer_cred() {
                                Ok(cred) if cred.uid() == 0 || cred.uid() == allowed_uid => {
                                    let b = backend.clone();
                                    tokio::spawn(serve_stream(stream, b));
                                }
                                Ok(cred) => {
                                    error!("Rejected unauthorized Unix socket peer uid={}", cred.uid());
                                }
                                Err(e) => {
                                    error!("Failed to read SO_PEERCRED: {}", e);
                                }
                            }
                        }
                        Err(e) => error!("Accept error: {}", e),
                    }
                }
            }
            Err(e) => error!("Failed to bind Unix socket {}: {}", sock_path, e),
        }
    }

    #[cfg(not(unix))]
    {
        let addr = std::env::var("NUVRA_AGENT_ADDR").unwrap_or_else(|_| "127.0.0.1:8444".to_string());
        let listener = tokio::net::TcpListener::bind(&addr).await.expect("bind tcp");
        info!("nuvra-agent listening on {} (mode: {})", addr, backend.mode_name());
        loop {
            match listener.accept().await {
                Ok((stream, _)) => {
                    let b = backend.clone();
                    tokio::spawn(serve_stream(stream, b));
                }
                Err(e) => error!("Accept error: {}", e),
            }
        }
    }
}
