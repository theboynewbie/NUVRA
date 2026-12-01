use nuvra_core::SystemBackend;
use nuvra_db::Db;
use std::sync::Arc;
use tokio::sync::broadcast;
use nuvra_core::models::MetricPoint;

#[derive(Clone)]
pub struct AppState {
    pub db: Db,
    pub backend: Arc<dyn SystemBackend>,
    pub metrics_tx: broadcast::Sender<MetricPoint>,
    pub data_dir: std::path::PathBuf,
}
