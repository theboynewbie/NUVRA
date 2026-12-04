use crate::auth::{DownloadTicketStore, LoginRateLimiter};
use nuvra_core::models::{MetricPoint, ServerSettings};
use nuvra_core::SystemBackend;
use nuvra_db::Db;
use std::sync::Arc;
use tokio::sync::{broadcast, RwLock};

#[derive(Clone)]
pub struct AppState {
    pub db: Db,
    pub backend: Arc<dyn SystemBackend>,
    pub metrics_tx: broadcast::Sender<MetricPoint>,
    pub data_dir: std::path::PathBuf,
    pub server_settings: Arc<RwLock<ServerSettings>>,
    pub login_limiter: Arc<LoginRateLimiter>,
    pub download_tickets: Arc<DownloadTicketStore>,
}
