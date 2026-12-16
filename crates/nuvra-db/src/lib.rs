pub mod crypto;
pub mod repo;

use argon2::{
    password_hash::{rand_core::OsRng, PasswordHasher, SaltString},
    Argon2,
};
use chrono::Utc;
use crypto::SecretBox;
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
    pub crypto: Arc<SecretBox>,
}

impl Db {
    pub fn open(path: &Path) -> DbResult<Self> {
        let key_dir = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        let _ = std::fs::create_dir_all(key_dir);
        let crypto = Arc::new(SecretBox::load_or_create(key_dir)?);
        let conn = Connection::open(path)?;
        conn.execute_batch(
            "PRAGMA journal_mode=WAL;
             PRAGMA synchronous=NORMAL;
             PRAGMA foreign_keys=ON;
             PRAGMA busy_timeout=5000;",
        )?;
        let db = Self {
            conn: Arc::new(Mutex::new(conn)),
            crypto,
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
                enabled INTEGER NOT NULL DEFAULT 1,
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

            CREATE TABLE IF NOT EXISTS scheduled_backups (
                job_key TEXT PRIMARY KEY,
                payload TEXT NOT NULL,
                queued_at INTEGER NOT NULL,
                finished_at INTEGER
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

            CREATE INDEX IF NOT EXISTS idx_sessions_user_id ON sessions(user_id);
            CREATE INDEX IF NOT EXISTS idx_sessions_expires_at ON sessions(expires_at);
            CREATE INDEX IF NOT EXISTS idx_audit_events_created_at ON audit_events(created_at);
            CREATE INDEX IF NOT EXISTS idx_sites_site_user ON sites(site_user);
            "#,
        )?;
        Ok(())
    }

    fn seed(&self) -> DbResult<()> {
        let conn = self.conn.lock().unwrap();

        let db_srv_count: i64 =
            conn.query_row("SELECT COUNT(*) FROM db_servers WHERE is_local=1", [], |r| r.get(0))?;
        if db_srv_count == 0 {
            let random_master_pw = format!("Nvr!{}", Uuid::new_v4().simple());
            let enc_pw = self.crypto.encrypt(&random_master_pw)?;
            conn.execute(
                "INSERT INTO db_servers (id, name, engine, host, port, master_user, master_password, is_local, created_at)
                 VALUES (?1, 'Local MariaDB', 'MariaDB 11.4', '127.0.0.1', 3306, 'root', ?2, 1, ?3)",
                params![Uuid::new_v4().to_string(), enc_pw, Utc::now().to_rfc3339()],
            )?;
        }

        // Older builds always executed SQL locally even when the UI recorded a remote ID.
        // Preserve the original label for reconciliation; never redirect historical writes.
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS legacy_database_targets (
                database_id TEXT PRIMARY KEY, recorded_server_id TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS nuvra_migrations (name TEXT PRIMARY KEY);"
        )?;
        let tx = conn.unchecked_transaction()?;
        if tx.execute("INSERT OR IGNORE INTO nuvra_migrations(name) VALUES ('sql-routing-v1')", [])? == 1 {
            tx.execute("INSERT INTO legacy_database_targets(database_id,recorded_server_id)
                SELECT id, db_server_id FROM databases WHERE db_server_id NOT IN
                (SELECT id FROM db_servers WHERE is_local=1)", [])?;
            tx.execute("UPDATE databases SET db_server_id=(SELECT id FROM db_servers WHERE is_local=1 LIMIT 1)
                WHERE id IN (SELECT database_id FROM legacy_database_targets)", [])?;
        }
        tx.commit()?;
        let _ = conn.execute("ALTER TABLE sites ADD COLUMN enabled INTEGER NOT NULL DEFAULT 1", []);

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
