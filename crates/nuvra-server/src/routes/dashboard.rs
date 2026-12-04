use axum::{
    extract::{Query, State},
    http::StatusCode,
    response::sse::{Event, KeepAlive, Sse},
    Json,
};
use chrono::Utc;
use futures_util::stream::Stream;
use nuvra_core::models::{MetricPoint, NicTraffic, ServerInfo};
use serde::Deserialize;
use serde_json::{json, Value};
use std::convert::Infallible;
use sysinfo::{Disks, Networks, System};
use tokio_stream::{wrappers::BroadcastStream, StreamExt};

use crate::auth::AuthUser;
use crate::routes::{err, ApiResult};
use crate::state::AppState;

pub async fn health() -> Json<Value> {
    Json(json!({ "status": "ok", "service": "nuvra-server", "version": env!("CARGO_PKG_VERSION") }))
}

fn detect_nic_speed_mbps(iface: &str) -> Option<u64> {
    #[cfg(unix)]
    {
        let sys_path = format!("/sys/class/net/{}/speed", iface);
        if let Ok(raw) = std::fs::read_to_string(&sys_path) {
            if let Ok(val) = raw.trim().parse::<i64>() {
                if val > 0 {
                    return Some(val as u64);
                }
            }
        }
    }
    #[cfg(not(unix))]
    {
        let _ = iface;
    }
    None
}

pub fn collect_metric_point(
    sys: &mut System,
    disks: &mut Disks,
    networks: &mut Networks,
    interval_secs: f64,
) -> MetricPoint {
    sys.refresh_cpu_usage();
    sys.refresh_memory();
    disks.refresh(true);
    networks.refresh(true);

    let cpu_percent = sys.global_cpu_usage();
    let total_ram = sys.total_memory() / (1024 * 1024);
    let used_ram = sys.used_memory() / (1024 * 1024);
    let ram_percent = if total_ram > 0 {
        (used_ram as f32 / total_ram as f32) * 100.0
    } else {
        0.0
    };

    let mut disk_total: u64 = 0;
    let mut disk_avail: u64 = 0;
    for d in disks.list() {
        disk_total += d.total_space();
        disk_avail += d.available_space();
    }
    let disk_used = disk_total.saturating_sub(disk_avail);
    let disk_total_gb = disk_total as f64 / 1_073_741_824.0;
    let disk_used_gb = disk_used as f64 / 1_073_741_824.0;
    let disk_percent = if disk_total > 0 {
        (disk_used as f32 / disk_total as f32) * 100.0
    } else {
        0.0
    };

    let secs = interval_secs.max(1.0);
    let mut net_rx_kbps = 0.0;
    let mut net_tx_kbps = 0.0;
    let mut net_total_rx_mb = 0.0;
    let mut net_total_tx_mb = 0.0;
    let mut net_interfaces = Vec::new();
    for (name, data) in networks.iter() {
        let lower = name.to_lowercase();
        if lower == "lo"
            || lower.contains("loopback")
            || lower == "bonding_masters"
            || lower == "sit0"
            || lower == "tunl0"
            || lower == "ip6tnl0"
            || lower.starts_with("veth")
            || lower.starts_with("docker")
            || lower.starts_with("br-")
        {
            continue;
        }
        let rx_kbps = (data.received() as f64 / 1024.0) / secs;
        let tx_kbps = (data.transmitted() as f64 / 1024.0) / secs;
        let total_rx_mb = data.total_received() as f64 / (1024.0 * 1024.0);
        let total_tx_mb = data.total_transmitted() as f64 / (1024.0 * 1024.0);
        net_rx_kbps += rx_kbps;
        net_tx_kbps += tx_kbps;
        net_total_rx_mb += total_rx_mb;
        net_total_tx_mb += total_tx_mb;
        let link_speed_mbps = detect_nic_speed_mbps(name);
        net_interfaces.push(NicTraffic {
            name: name.clone(),
            rx_kbps,
            tx_kbps,
            total_rx_mb,
            total_tx_mb,
            link_speed_mbps,
        });
    }
    net_interfaces.sort_by(|a, b| {
        b.link_speed_mbps
            .is_some()
            .cmp(&a.link_speed_mbps.is_some())
            .then_with(|| (b.total_rx_mb + b.total_tx_mb).total_cmp(&(a.total_rx_mb + a.total_tx_mb)))
            .then_with(|| a.name.cmp(&b.name))
    });

    let load = System::load_average();
    MetricPoint {
        timestamp: Utc::now().timestamp(),
        cpu_percent,
        ram_percent,
        ram_used_mb: used_ram,
        ram_total_mb: total_ram,
        disk_percent,
        disk_used_gb,
        disk_total_gb,
        load_1m: load.one,
        load_5m: load.five,
        load_15m: load.fifteen,
        net_rx_kbps,
        net_tx_kbps,
        net_total_rx_mb,
        net_total_tx_mb,
        net_interfaces,
    }
}

pub async fn server_info(State(state): State<AppState>, _auth: AuthUser) -> ApiResult<ServerInfo> {
    static INFO_CACHE: std::sync::OnceLock<std::sync::Mutex<Option<(std::time::Instant, ServerInfo)>>> =
        std::sync::OnceLock::new();
    let sites_count = state.db.list_sites().map(|s| s.len()).unwrap_or(0);
    let cache = INFO_CACHE.get_or_init(|| std::sync::Mutex::new(None));
    if let Ok(guard) = cache.lock() {
        if let Some((ts, ref cached)) = *guard {
            if ts.elapsed().as_secs() < 30 {
                let mut info = cached.clone();
                info.uptime_seconds = System::uptime();
                info.sites_count = sites_count;
                return Ok(Json(info));
            }
        }
    }

    let mode = state.backend.mode_name().to_string();
    let info = tokio::task::spawn_blocking(move || {
        let mut sys = System::new();
        sys.refresh_cpu_usage();
        sys.refresh_memory();
        let ip_address = std::net::UdpSocket::bind("0.0.0.0:0")
            .and_then(|s| {
                s.connect("8.8.8.8:80")?;
                s.local_addr()
            })
            .map(|a| a.ip().to_string())
            .unwrap_or_else(|_| "127.0.0.1".to_string());

        ServerInfo {
            hostname: System::host_name().unwrap_or_else(|| "nuvra-host".into()),
            os_name: System::long_os_version().unwrap_or_else(|| std::env::consts::OS.into()),
            kernel_version: System::kernel_version().unwrap_or_else(|| "unknown".into()),
            arch: std::env::consts::ARCH.to_string(),
            ip_address,
            nuvra_version: env!("CARGO_PKG_VERSION").to_string(),
            uptime_seconds: System::uptime(),
            cpu_cores: sys.cpus().len(),
            total_ram_mb: sys.total_memory() / (1024 * 1024),
            sites_count,
            execution_mode: mode,
        }
    })
    .await
    .map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

    if let Ok(mut guard) = cache.lock() {
        *guard = Some((std::time::Instant::now(), info.clone()));
    }
    Ok(Json(info))
}

#[derive(Deserialize)]
pub struct MetricsQuery {
    pub range: Option<String>,
}

pub async fn metrics_history(
    State(state): State<AppState>,
    _auth: AuthUser,
    Query(q): Query<MetricsQuery>,
) -> ApiResult<Vec<MetricPoint>> {
    let seconds = match q.range.as_deref() {
        Some("30m") => 30 * 60,
        Some("3h") => 3 * 3600,
        Some("24h") => 24 * 3600,
        Some("7d") => 7 * 86400,
        Some("30d") => 30 * 86400,
        _ => 30 * 60,
    };
    let since = Utc::now().timestamp() - seconds;
    let points = state
        .db
        .get_metrics(since)
        .map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(Json(points))
}

pub async fn metrics_stream(
    State(state): State<AppState>,
    _auth: AuthUser,
) -> Sse<impl Stream<Item = Result<Event, Infallible>>> {
    let rx = state.metrics_tx.subscribe();
    let stream = BroadcastStream::new(rx).filter_map(|res| match res {
        Ok(pt) => {
            let data = serde_json::to_string(&pt).unwrap_or_default();
            Some(Ok(Event::default().event("metric").data(data)))
        }
        Err(_) => None,
    });
    Sse::new(stream).keep_alive(KeepAlive::default())
}
