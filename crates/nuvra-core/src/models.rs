use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SiteType {
    #[serde(rename = "wordpress")]
    WordPress,
    Php,
    #[serde(rename = "nodejs")]
    NodeJs,
    StaticHtml,
    Python,
    ReverseProxy,
}

impl SiteType {
    pub fn as_str(&self) -> &'static str {
        match self {
            SiteType::WordPress => "wordpress",
            SiteType::Php => "php",
            SiteType::NodeJs => "nodejs",
            SiteType::StaticHtml => "static_html",
            SiteType::Python => "python",
            SiteType::ReverseProxy => "reverse_proxy",
        }
    }

    pub fn from_str(s: &str) -> Option<Self> {
        match s {
            "wordpress" => Some(SiteType::WordPress),
            "php" => Some(SiteType::Php),
            "nodejs" => Some(SiteType::NodeJs),
            "static_html" => Some(SiteType::StaticHtml),
            "python" => Some(SiteType::Python),
            "reverse_proxy" => Some(SiteType::ReverseProxy),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum VhostTemplate {
    #[serde(rename = "wordpress")]
    WordPress,
    Laravel,
    Symfony,
    Magento,
    Drupal,
    Joomla,
    #[serde(rename = "codeigniter")]
    CodeIgniter,
    #[serde(rename = "prestashop")]
    PrestaShop,
    Shopware,
    Yii,
    #[serde(rename = "cakephp")]
    CakePhp,
    Contao,
    Laminas,
    Matomo,
    Mautic,
    Moodle,
    Neos,
    Nextcloud,
    #[serde(rename = "owncloud")]
    OwnCloud,
    Slim,
    #[serde(rename = "typo3")]
    Typo3,
    #[serde(rename = "whmcs")]
    Whmcs,
    #[serde(rename = "woocommerce")]
    WooCommerce,
    GenericPhp,
    #[serde(rename = "nodejs")]
    NodeJs,
    Python,
    StaticHtml,
    ReverseProxy,
}

impl VhostTemplate {
    pub fn as_str(&self) -> &'static str {
        match self {
            VhostTemplate::WordPress => "wordpress",
            VhostTemplate::Laravel => "laravel",
            VhostTemplate::Symfony => "symfony",
            VhostTemplate::Magento => "magento",
            VhostTemplate::Drupal => "drupal",
            VhostTemplate::Joomla => "joomla",
            VhostTemplate::CodeIgniter => "codeigniter",
            VhostTemplate::PrestaShop => "prestashop",
            VhostTemplate::Shopware => "shopware",
            VhostTemplate::Yii => "yii",
            VhostTemplate::CakePhp => "cakephp",
            VhostTemplate::Contao => "contao",
            VhostTemplate::Laminas => "laminas",
            VhostTemplate::Matomo => "matomo",
            VhostTemplate::Mautic => "mautic",
            VhostTemplate::Moodle => "moodle",
            VhostTemplate::Neos => "neos",
            VhostTemplate::Nextcloud => "nextcloud",
            VhostTemplate::OwnCloud => "owncloud",
            VhostTemplate::Slim => "slim",
            VhostTemplate::Typo3 => "typo3",
            VhostTemplate::Whmcs => "whmcs",
            VhostTemplate::WooCommerce => "woocommerce",
            VhostTemplate::GenericPhp => "generic_php",
            VhostTemplate::NodeJs => "nodejs",
            VhostTemplate::Python => "python",
            VhostTemplate::StaticHtml => "static_html",
            VhostTemplate::ReverseProxy => "reverse_proxy",
        }
    }

    pub fn public_subdir(&self) -> Option<&'static str> {
        match self {
            VhostTemplate::Laravel
            | VhostTemplate::Symfony
            | VhostTemplate::CodeIgniter
            | VhostTemplate::CakePhp
            | VhostTemplate::Yii
            | VhostTemplate::Contao
            | VhostTemplate::Laminas
            | VhostTemplate::Slim
            | VhostTemplate::Typo3 => Some("public"),
            VhostTemplate::Magento | VhostTemplate::Shopware => Some("pub"),
            VhostTemplate::Neos => Some("Web"),
            _ => None,
        }
    }

    pub fn from_str(s: &str) -> Option<Self> {
        match s.to_lowercase().as_str() {
            "wordpress" => Some(VhostTemplate::WordPress),
            "laravel" => Some(VhostTemplate::Laravel),
            "symfony" => Some(VhostTemplate::Symfony),
            "magento" => Some(VhostTemplate::Magento),
            "drupal" => Some(VhostTemplate::Drupal),
            "joomla" => Some(VhostTemplate::Joomla),
            "codeigniter" => Some(VhostTemplate::CodeIgniter),
            "prestashop" => Some(VhostTemplate::PrestaShop),
            "shopware" => Some(VhostTemplate::Shopware),
            "yii" => Some(VhostTemplate::Yii),
            "cakephp" => Some(VhostTemplate::CakePhp),
            "contao" => Some(VhostTemplate::Contao),
            "laminas" => Some(VhostTemplate::Laminas),
            "matomo" => Some(VhostTemplate::Matomo),
            "mautic" => Some(VhostTemplate::Mautic),
            "moodle" => Some(VhostTemplate::Moodle),
            "neos" => Some(VhostTemplate::Neos),
            "nextcloud" => Some(VhostTemplate::Nextcloud),
            "owncloud" => Some(VhostTemplate::OwnCloud),
            "slim" => Some(VhostTemplate::Slim),
            "typo3" => Some(VhostTemplate::Typo3),
            "whmcs" => Some(VhostTemplate::Whmcs),
            "woocommerce" => Some(VhostTemplate::WooCommerce),
            "generic_php" | "generic" => Some(VhostTemplate::GenericPhp),
            "nodejs" => Some(VhostTemplate::NodeJs),
            "python" => Some(VhostTemplate::Python),
            "static_html" | "static" => Some(VhostTemplate::StaticHtml),
            "reverse_proxy" => Some(VhostTemplate::ReverseProxy),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PhpSettings {
    pub version: String,
    pub memory_limit: String,
    pub max_execution_time: u32,
    pub max_input_time: u32,
    pub max_input_vars: u32,
    pub post_max_size: String,
    pub upload_max_filesize: String,
    pub additional_ini: String,
    pub fpm_settings: String,
}

impl Default for PhpSettings {
    fn default() -> Self {
        Self {
            version: "8.4".to_string(),
            memory_limit: "256M".to_string(),
            max_execution_time: 60,
            max_input_time: 60,
            max_input_vars: 1000,
            post_max_size: "64M".to_string(),
            upload_max_filesize: "64M".to_string(),
            additional_ini: String::new(),
            fpm_settings: "pm = dynamic\npm.max_children = 10\npm.start_servers = 2\npm.min_spare_servers = 1\npm.max_spare_servers = 3".to_string(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct SiteSecurity {
    pub basic_auth_enabled: bool,
    pub basic_auth_user: Option<String>,
    pub basic_auth_password_hash: Option<String>,
    pub ip_blocklist: Vec<String>,
    pub bot_blocklist: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VarnishConfig {
    pub enabled: bool,
    pub cache_lifetime: u32,
    pub excluded_params: Vec<String>,
    pub excludes: Vec<String>,
}

impl Default for VarnishConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            cache_lifetime: 3600,
            excluded_params: vec!["utm_source".into(), "utm_medium".into(), "fbclid".into()],
            excludes: vec!["/wp-admin".into(), "/cart/".into(), "/checkout/".into()],
        }
    }
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Site {
    pub id: String,
    pub domain: String,
    pub aliases: Vec<String>,
    pub site_type: SiteType,
    pub vhost_template: VhostTemplate,
    pub site_user: String,
    pub root_dir: String,
    pub app_port: Option<u16>,
    pub proxy_url: Option<String>,
    pub runtime_version: Option<String>,
    #[serde(default = "default_true")]
    pub enabled: bool,
    pub pagespeed_enabled: bool,
    pub http3_enabled: bool,
    pub php_settings: Option<PhpSettings>,
    pub security: SiteSecurity,
    pub varnish: VarnishConfig,
    pub vhost_content: String,
    pub wp_title: Option<String>,
    pub wp_admin_user: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateSiteRequest {
    pub domain: String,
    #[serde(default)]
    pub aliases: Vec<String>,
    pub site_type: SiteType,
    pub vhost_template: Option<VhostTemplate>,
    pub site_user: String,
    pub site_user_password: Option<String>,
    pub php_version: Option<String>,
    pub runtime_version: Option<String>,
    pub app_port: Option<u16>,
    pub proxy_url: Option<String>,
    pub wp_title: Option<String>,
    pub wp_admin_user: Option<String>,
    pub wp_admin_password: Option<String>,
    pub wp_admin_email: Option<String>,
    #[serde(default)]
    pub wp_multisite: Option<String>,
    #[serde(default)]
    pub job_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum DbPrivilege {
    ReadWrite,
    ReadOnly,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Database {
    pub id: String,
    pub site_id: String,
    pub db_server_id: String,
    pub name: String,
    pub charset: String,
    pub created_at: String,
    pub users: Vec<DbUser>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DbUser {
    pub id: String,
    pub database_id: String,
    pub username: String,
    pub privilege: DbPrivilege,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DbServer {
    pub id: String,
    pub name: String,
    pub engine: String,
    pub host: String,
    pub port: u16,
    pub master_user: String,
    pub is_local: bool,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SslCertificate {
    pub id: String,
    pub site_id: String,
    pub issuer: String,
    pub valid_from: String,
    pub valid_until: String,
    pub sans: Vec<String>,
    pub is_letsencrypt: bool,
    pub cert_pem: String,
    pub key_pem: String,
    pub chain_pem: Option<String>,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SshUser {
    pub id: String,
    pub site_id: String,
    pub username: String,
    pub home_dir: String,
    pub public_keys: Vec<String>,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FtpUser {
    pub id: String,
    pub site_id: String,
    pub username: String,
    pub directory: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CronJob {
    pub id: String,
    pub site_id: String,
    pub schedule: String,
    pub command: String,
    pub enabled: bool,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum UserRole {
    Admin,
    SiteManager,
    User,
}

impl UserRole {
    pub fn as_str(&self) -> &'static str {
        match self {
            UserRole::Admin => "admin",
            UserRole::SiteManager => "site_manager",
            UserRole::User => "user",
        }
    }

    pub fn from_str(s: &str) -> Option<Self> {
        match s {
            "admin" => Some(UserRole::Admin),
            "site_manager" => Some(UserRole::SiteManager),
            "user" => Some(UserRole::User),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PanelUser {
    pub id: String,
    pub username: String,
    pub email: String,
    pub first_name: String,
    pub last_name: String,
    pub role: UserRole,
    pub assigned_sites: Vec<String>,
    pub timezone: String,
    pub active: bool,
    pub totp_enabled: bool,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuditEvent {
    pub id: String,
    pub user_id: Option<String>,
    pub username: String,
    pub action: String,
    pub target: String,
    pub details: String,
    pub ip_address: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum FirewallSourceType {
    Anyone,
    CustomIp,
    Cloudflare,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FirewallRule {
    pub id: String,
    pub port_range: String,
    pub protocol: String,
    pub source_type: FirewallSourceType,
    pub source_value: String,
    pub description: String,
    pub enabled: bool,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum BackupProvider {
    AmazonS3,
    Wasabi,
    DigitalOceanSpaces,
    CloudflareR2,
    S3Compatible,
    Dropbox,
    GoogleDrive,
    Sftp,
}

fn default_backup_base_path() -> String {
    "NUVRA".to_string()
}
fn default_sched_freq() -> String {
    "weekly".to_string()
}
fn default_sched_time() -> String {
    "02:00".to_string()
}
fn default_sched_dow() -> u8 {
    1
}
fn default_sched_dom() -> u8 {
    1
}
fn default_retention() -> u32 {
    7
}
fn default_retention_count() -> u32 {
    4
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackupRemote {
    pub id: String,
    pub name: String,
    /// "gdrive" | "ftp"
    pub kind: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default = "default_backup_base_path")]
    pub base_path: String,
    // FTP / FTPS / SFTP
    #[serde(default)]
    pub ftp_protocol: String,
    #[serde(default)]
    pub ftp_host: String,
    #[serde(default)]
    pub ftp_port: u16,
    #[serde(default)]
    pub ftp_user: String,
    #[serde(default)]
    pub ftp_password: String,
    // Google Drive
    #[serde(default)]
    pub gdrive_auth_mode: String,
    #[serde(default)]
    pub gdrive_client_id: String,
    #[serde(default)]
    pub gdrive_client_secret: String,
    #[serde(default)]
    pub gdrive_token_json: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SiteBackupSchedule {
    pub site_id: String,
    pub domain: String,
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub remote_ids: Vec<String>,
    /// "daily" | "weekly" | "monthly"
    #[serde(default = "default_sched_freq")]
    pub frequency: String,
    /// 24-hour "HH:MM"
    #[serde(default = "default_sched_time")]
    pub time: String,
    /// 1 = Monday .. 6 = Saturday, 0 or 7 = Sunday
    #[serde(default = "default_sched_dow")]
    pub day_of_week: u8,
    /// 1..=28 (or 31)
    #[serde(default = "default_sched_dom")]
    pub day_of_month: u8,
    #[serde(default = "default_retention")]
    pub retention_days: u32,
    /// Number of latest backup archives to keep per site (FIFO: oldest deleted automatically). Default: 4.
    #[serde(default = "default_retention_count")]
    pub retention_count: u32,
    #[serde(default = "default_true")]
    pub include_databases: bool,
    /// Optional custom subfolder name; empty -> "BACKUP WEB/<domain>"
    #[serde(default)]
    pub folder_name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackupRemoteStatus {
    pub remote_id: String,
    pub name: String,
    pub kind: String,
    pub enabled: bool,
    pub connected: bool,
    pub base_path: String,
    pub total_bytes: Option<u64>,
    pub used_bytes: Option<u64>,
    pub free_bytes: Option<u64>,
    pub snapshot_count: usize,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct BackupConfig {
    pub enabled: bool,
    pub provider: BackupProvider,
    pub schedule: String,
    pub retention_days: u32,
    pub excludes: Vec<String>,
    pub remote_config: HashMap<String, String>,
    pub updated_at: String,
    // Multi-destination FTP/FTPS/SFTP
    pub ftp_enabled: bool,
    pub ftp_protocol: String,
    pub ftp_host: String,
    pub ftp_port: u16,
    pub ftp_user: String,
    pub ftp_password: String,
    pub ftp_path: String,
    // Google Drive (rclone token OR OAuth Client ID/Secret)
    pub gdrive_enabled: bool,
    pub gdrive_auth_mode: String,
    pub gdrive_client_id: String,
    pub gdrive_client_secret: String,
    pub gdrive_token_json: String,
    pub gdrive_path: String,
    // Snapshot options
    pub include_databases: bool,
    pub include_configs: bool,
    // Human-friendly schedule fields (synced with cron `schedule`)
    pub schedule_frequency: String,
    pub schedule_time: String,
    pub schedule_day_of_week: u8,
    pub schedule_day_of_month: u8,
    // Empty = all websites; non-empty = backup only these domains
    #[serde(default)]
    pub selected_domains: Vec<String>,
    // Multi-remote storage accounts (multi Google Drive + FTP/FTPS/SFTP)
    #[serde(default)]
    pub remotes: Vec<BackupRemote>,
    // Per-site backup schedules
    #[serde(default)]
    pub site_schedules: Vec<SiteBackupSchedule>,
}

impl Default for BackupConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            provider: BackupProvider::GoogleDrive,
            schedule: "0 2 * * *".to_string(),
            retention_days: 7,
            excludes: vec!["*/cache/*".into(), "*/node_modules/*".into()],
            remote_config: HashMap::new(),
            updated_at: chrono::Utc::now().to_rfc3339(),
            ftp_enabled: false,
            ftp_protocol: "ftp".to_string(),
            ftp_host: String::new(),
            ftp_port: 21,
            ftp_user: String::new(),
            ftp_password: String::new(),
            ftp_path: "/nuvra-backups".to_string(),
            gdrive_enabled: false,
            gdrive_auth_mode: "rclone_token".to_string(),
            gdrive_client_id: String::new(),
            gdrive_client_secret: String::new(),
            gdrive_token_json: String::new(),
            gdrive_path: "nuvra-backups".to_string(),
            include_databases: true,
            include_configs: true,
            schedule_frequency: "daily".to_string(),
            schedule_time: "02:00".to_string(),
            schedule_day_of_week: 0,
            schedule_day_of_month: 1,
            selected_domains: Vec::new(),
            remotes: Vec::new(),
            site_schedules: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackupSnapshotInfo {
    pub name: String,
    pub source: String,
    #[serde(default)]
    pub remote_name: String,
    #[serde(default)]
    pub remote_kind: String,
    #[serde(default)]
    pub site_domain: String,
    #[serde(default)]
    pub rel_path: String,
    pub size_bytes: u64,
    pub modified_at: String,
}

fn default_manifest_version() -> u32 {
    1
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackupDatabaseDumpEntry {
    pub name: String,
    #[serde(default)]
    pub users: Vec<String>,
    pub dump_path: String,
    #[serde(default)]
    pub size_bytes: u64,
    #[serde(default)]
    pub sha256: String,
    #[serde(default)]
    pub status: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackupSiteManifestEntry {
    pub site: Site,
    pub db_name: Option<String>,
    pub db_user: Option<String>,
    pub db_pass: Option<String>,
    pub has_db_dump: bool,
    pub has_files: bool,
    #[serde(default)]
    pub databases: Vec<BackupDatabaseDumpEntry>,
    #[serde(default)]
    pub files_status: String,
    #[serde(default)]
    pub files_count: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackupManifest {
    #[serde(default = "default_manifest_version")]
    pub manifest_version: u32,
    pub created_at: String,
    pub nuvra_version: String,
    pub sites: Vec<BackupSiteManifestEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackupRun {
    pub id: String,
    pub provider: String,
    pub status: String,
    pub size_bytes: u64,
    pub message: String,
    pub started_at: String,
    pub finished_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PendingBackupJob {
    pub job_id: String,
    pub site_id: String,
    pub domain: String,
    pub remote_ids: Vec<String>,
    pub include_databases: bool,
    pub retention_count: u32,
    pub folder: Option<String>,
    pub queued_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServerSettings {
    pub custom_domain: Option<String>,
    pub custom_domain_ssl: bool,
    pub language: String,
    pub timezone: String,
    pub panel_basic_auth_enabled: bool,
    pub panel_basic_auth_user: Option<String>,
    #[serde(default)]
    pub panel_basic_auth_password_hash: Option<String>,
}

impl Default for ServerSettings {
    fn default() -> Self {
        Self {
            custom_domain: None,
            custom_domain_ssl: false,
            language: "en".to_string(),
            timezone: "UTC".to_string(),
            panel_basic_auth_enabled: false,
            panel_basic_auth_user: None,
            panel_basic_auth_password_hash: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum CloudProvider {
    None,
    Aws,
    DigitalOcean,
    Hetzner,
    Vultr,
    Gcp,
    Azure,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CloudConfig {
    pub cloudflare_enabled: bool,
    pub cloudflare_ips: Vec<String>,
    pub cloudflare_last_sync: Option<String>,
    pub provider: CloudProvider,
    pub metadata_json: String,
    pub snapshots_enabled: bool,
}

impl Default for CloudConfig {
    fn default() -> Self {
        Self {
            cloudflare_enabled: false,
            cloudflare_ips: vec![
                "173.245.48.0/20".into(),
                "103.21.244.0/22".into(),
                "104.16.0.0/13".into(),
            ],
            cloudflare_last_sync: None,
            provider: CloudProvider::None,
            metadata_json: "{}".to_string(),
            snapshots_enabled: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct NicTraffic {
    pub name: String,
    pub rx_kbps: f64,
    pub tx_kbps: f64,
    pub total_rx_mb: f64,
    pub total_tx_mb: f64,
    #[serde(default)]
    pub link_speed_mbps: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MetricPoint {
    pub timestamp: i64,
    pub cpu_percent: f32,
    pub ram_percent: f32,
    pub ram_used_mb: u64,
    pub ram_total_mb: u64,
    pub disk_percent: f32,
    pub disk_used_gb: f64,
    pub disk_total_gb: f64,
    pub load_1m: f64,
    pub load_5m: f64,
    pub load_15m: f64,
    #[serde(default)]
    pub net_rx_kbps: f64,
    #[serde(default)]
    pub net_tx_kbps: f64,
    #[serde(default)]
    pub net_total_rx_mb: f64,
    #[serde(default)]
    pub net_total_tx_mb: f64,
    #[serde(default)]
    pub net_interfaces: Vec<NicTraffic>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServerInfo {
    pub hostname: String,
    pub os_name: String,
    pub kernel_version: String,
    pub arch: String,
    pub ip_address: String,
    pub nuvra_version: String,
    pub uptime_seconds: u64,
    pub cpu_cores: usize,
    pub total_ram_mb: u64,
    pub sites_count: usize,
    pub execution_mode: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServiceStatus {
    pub name: String,
    pub display_name: String,
    pub status: String,
    pub version: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileEntry {
    pub name: String,
    pub path: String,
    pub is_dir: bool,
    pub size: u64,
    pub modified: String,
    pub permissions: String,
    pub owner: String,
}
