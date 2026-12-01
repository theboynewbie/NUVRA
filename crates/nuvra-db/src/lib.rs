pub mod repo;

use argon2::{
    password_hash::{rand_core::OsRng, PasswordHasher, SaltString},
    Argon2,
};
use chrono::Utc;
use rusqlite::{params, Connection};
use std::path::Path;
use std::sync::{Arc, Mutex};
use thiserror::Error;
use uuid::Uuid;

#[derive(Debug, Error)]
pub enum DbError {
    #[error("SQLite error: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("Serialization error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("Not found: {0}")]
    NotFound(String),
    #[error("Already exists: {0}")]
    AlreadyExists(String),
    #[error("Internal error: {0}")]
    Internal(String),
}

pub type DbResult<T> = Result<T, DbError>;

#[derive(Clone)]
pub struct Db {
    pub conn: Arc<Mutex<Connection>>,
}

impl Db {
    pub fn open(path: &Path) -> DbResult<Self> {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let conn = Connection::open(path)?;
        conn.execute_batch(
            "PRAGMA journal_mode=WAL;
             PRAGMA synchronous=NORMAL;
             PRAGMA foreign_keys=ON;",
        )?;
        let db = Self {
            conn: Arc::new(Mutex::new(conn)),
        };
        db.migrate()?;
        db.seed()?;
        Ok(db)
    }

    fn migrate(&self) -> DbResult<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute_batch(
            r#"
            CREATE TABLE IF NOT EXISTS users (
                id TEXT PRIMARY KEY,
                username TEXT UNIQUE NOT NULL,
                email TEXT NOT NULL,
                first_name TEXT NOT NULL,
                last_name TEXT NOT NULL,
                password_hash TEXT NOT NULL,
                role TEXT NOT NULL,
                assigned_sites_json TEXT NOT NULL DEFAULT '[]',
                timezone TEXT NOT NULL DEFAULT 'UTC',
                active INTEGER NOT NULL DEFAULT 1,
                totp_enabled INTEGER NOT NULL DEFAULT 0,
                totp_secret TEXT,
                created_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS sessions (
                token TEXT PRIMARY KEY,
                user_id TEXT NOT NULL,
                expires_at TEXT NOT NULL,
                FOREIGN KEY(user_id) REFERENCES users(id) ON DELETE CASCADE
            );

            CREATE TABLE IF NOT EXISTS sites (
                id TEXT PRIMARY KEY,
                domain TEXT UNIQUE NOT NULL,
                aliases_json TEXT NOT NULL DEFAULT '[]',
                site_type TEXT NOT NULL,
                vhost_template TEXT NOT NULL,
                site_user TEXT NOT NULL,
                root_dir TEXT NOT NULL,
                app_port INTEGER,
                proxy_url TEXT,
                runtime_version TEXT,
                pagespeed_enabled INTEGER NOT NULL DEFAULT 0,
                http3_enabled INTEGER NOT NULL DEFAULT 0,
                php_settings_json TEXT,
                security_json TEXT NOT NULL,
                varnish_json TEXT NOT NULL,
                vhost_content TEXT NOT NULL,
                wp_title TEXT,
                wp_admin_user TEXT,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS db_servers (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL,
                engine TEXT NOT NULL,
                host TEXT NOT NULL,
                port INTEGER NOT NULL,
                master_user TEXT NOT NULL,
                master_password TEXT NOT NULL,
                is_local INTEGER NOT NULL DEFAULT 1,
                created_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS databases (
                id TEXT PRIMARY KEY,
                site_id TEXT NOT NULL,
                db_server_id TEXT NOT NULL,
                name TEXT UNIQUE NOT NULL,
                charset TEXT NOT NULL DEFAULT 'utf8mb4',
                created_at TEXT NOT NULL,
                FOREIGN KEY(site_id) REFERENCES sites(id) ON DELETE CASCADE
            );

            CREATE TABLE IF NOT EXISTS db_users (
                id TEXT PRIMARY KEY,
                database_id TEXT NOT NULL,
                username TEXT NOT NULL,
                password_hash TEXT NOT NULL,
                privilege TEXT NOT NULL,
                created_at TEXT NOT NULL,
                FOREIGN KEY(database_id) REFERENCES databases(id) ON DELETE CASCADE
            );

            CREATE TABLE IF NOT EXISTS ssl_certificates (
                id TEXT PRIMARY KEY,
                site_id TEXT NOT NULL,
                issuer TEXT NOT NULL,
                valid_from TEXT NOT NULL,
                valid_until TEXT NOT NULL,
                sans_json TEXT NOT NULL DEFAULT '[]',
                is_letsencrypt INTEGER NOT NULL DEFAULT 1,
                cert_pem TEXT NOT NULL,
                key_pem TEXT NOT NULL,
                chain_pem TEXT,
                created_at TEXT NOT NULL,
                FOREIGN KEY(site_id) REFERENCES sites(id) ON DELETE CASCADE
            );

            CREATE TABLE IF NOT EXISTS ssh_users (
                id TEXT PRIMARY KEY,
                site_id TEXT NOT NULL,
                username TEXT NOT NULL,
                password_hash TEXT NOT NULL,
                home_dir TEXT NOT NULL,
                public_keys_json TEXT NOT NULL DEFAULT '[]',
                created_at TEXT NOT NULL,
                FOREIGN KEY(site_id) REFERENCES sites(id) ON DELETE CASCADE
            );

            CREATE TABLE IF NOT EXISTS ftp_users (
                id TEXT PRIMARY KEY,
                site_id TEXT NOT NULL,
                username TEXT NOT NULL,
                password_hash TEXT NOT NULL,
                directory TEXT NOT NULL,
                created_at TEXT NOT NULL,
                FOREIGN KEY(site_id) REFERENCES sites(id) ON DELETE CASCADE
            );

            CREATE TABLE IF NOT EXISTS cron_jobs (
                id TEXT PRIMARY KEY,
                site_id TEXT NOT NULL,
                schedule TEXT NOT NULL,
                command TEXT NOT NULL,
                enabled INTEGER NOT NULL DEFAULT 1,
                created_at TEXT NOT NULL,
                FOREIGN KEY(site_id) REFERENCES sites(id) ON DELETE CASCADE
            );

            CREATE TABLE IF NOT EXISTS audit_events (
                id TEXT PRIMARY KEY,
                user_id TEXT,
                username TEXT NOT NULL,
                action TEXT NOT NULL,
                target TEXT NOT NULL,
                details TEXT NOT NULL,
                ip_address TEXT NOT NULL,
                created_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS firewall_rules (
                id TEXT PRIMARY KEY,
                port_range TEXT NOT NULL,
                protocol TEXT NOT NULL,
                source_type TEXT NOT NULL,
                source_value TEXT NOT NULL,
                description TEXT NOT NULL,
                enabled INTEGER NOT NULL DEFAULT 1,
                created_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS kv_store (
                key TEXT PRIMARY KEY,
                value_json TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS backup_runs (
                id TEXT PRIMARY KEY,
                provider TEXT NOT NULL,
                status TEXT NOT NULL,
                size_bytes INTEGER NOT NULL,
                message TEXT NOT NULL,
                started_at TEXT NOT NULL,
                finished_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS metrics_history (
                timestamp INTEGER PRIMARY KEY,
                cpu_percent REAL NOT NULL,
                ram_percent REAL NOT NULL,
                ram_used_mb INTEGER NOT NULL,
                ram_total_mb INTEGER NOT NULL,
                disk_percent REAL NOT NULL,
                disk_used_gb REAL NOT NULL,
                disk_total_gb REAL NOT NULL,
                load_1m REAL NOT NULL,
                load_5m REAL NOT NULL,
                load_15m REAL NOT NULL
            );
            "#,
        )?;
        Ok(())
    }

    fn seed(&self) -> DbResult<()> {
        let conn = self.conn.lock().unwrap();
        let user_count: i64 = conn.query_row("SELECT COUNT(*) FROM users", [], |r| r.get(0))?;
        if user_count == 0 {
            let salt = SaltString::generate(&mut OsRng);
            let hash = Argon2::default()
                .hash_password(b"nuvra1234", &salt)
                .map_err(|e| DbError::Internal(e.to_string()))?
                .to_string();
            conn.execute(
                "INSERT INTO users (id, username, email, first_name, last_name, password_hash, role, assigned_sites_json, timezone, active, totp_enabled, created_at)
                 VALUES (?1, 'admin', 'admin@nuvra.local', 'NUVRA', 'Admin', ?2, 'admin', '[]', 'UTC', 1, 0, ?3)",
                params![Uuid::new_v4().to_string(), hash, Utc::now().to_rfc3339()],
            )?;
        }

        let db_srv_count: i64 =
            conn.query_row("SELECT COUNT(*) FROM db_servers", [], |r| r.get(0))?;
        if db_srv_count == 0 {
            conn.execute(
                "INSERT INTO db_servers (id, name, engine, host, port, master_user, master_password, is_local, created_at)
                 VALUES (?1, 'Local MariaDB', 'MariaDB 11.4', '127.0.0.1', 3306, 'root', 'nuvra_master_secret', 1, ?2)",
                params![Uuid::new_v4().to_string(), Utc::now().to_rfc3339()],
            )?;
        }

        let fw_count: i64 =
            conn.query_row("SELECT COUNT(*) FROM firewall_rules", [], |r| r.get(0))?;
        if fw_count == 0 {
            let now = Utc::now().to_rfc3339();
            let defaults = [
                ("22", "tcp", "anyone", "0.0.0.0/0", "SSH Access"),
                ("80", "tcp", "anyone", "0.0.0.0/0", "HTTP Traffic"),
                ("443", "tcp", "anyone", "0.0.0.0/0", "HTTPS Traffic"),
                ("8443", "tcp", "anyone", "0.0.0.0/0", "NUVRA Control Panel"),
            ];
            for (port, proto, stype, sval, desc) in defaults {
                conn.execute(
                    "INSERT INTO firewall_rules (id, port_range, protocol, source_type, source_value, description, enabled, created_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, 1, ?7)",
                    params![Uuid::new_v4().to_string(), port, proto, stype, sval, desc, now],
                )?;
            }
        }
        Ok(())
    }
}

pub fn hash_password(password: &str) -> DbResult<String> {
    let salt = SaltString::generate(&mut OsRng);
    Argon2::default()
        .hash_password(password.as_bytes(), &salt)
        .map(|h| h.to_string())
        .map_err(|e| DbError::Internal(e.to_string()))
}
