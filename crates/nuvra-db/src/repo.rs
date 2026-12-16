use crate::{hash_password, Db, DbError, DbResult};
use chrono::Utc;
use data_encoding::HEXLOWER_PERMISSIVE;
use nuvra_core::models::*;
use rand::rngs::OsRng;
use rand::RngCore;
use rusqlite::{params, OptionalExtension, Row};
use serde::{de::DeserializeOwned, Serialize};
use sha2::{Digest, Sha256};
use uuid::Uuid;

fn hash_session_token(token: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(token.as_bytes());
    format!("sha256:{}", HEXLOWER_PERMISSIVE.encode(&hasher.finalize()))
}

impl nuvra_core::backend::SqlDirectory for Db {
    fn commit_restore(&self, entries: &[BackupSiteManifestEntry], users: &[nuvra_core::backend::RestoredUser])
        -> nuvra_core::backend::BackendResult<()> {
        self.register_restore(entries, users)
            .map_err(|e| nuvra_core::backend::BackendError::CommandFailed(format!("Restore registration failed: {e}")))
    }

    fn resolve(&self, name: &str, server: Option<&str>)
        -> nuvra_core::backend::BackendResult<Option<nuvra_core::backend::SqlEndpoint>>
    {
        use nuvra_core::backend::{BackendError, SqlEndpoint};
        let fail = |e: DbError| BackendError::CommandFailed(e.to_string());
        let id = match server {
            Some(id) => id.to_string(),
            None => {
                let conn = self.conn.lock().unwrap();
                let found = conn.query_row("SELECT db_server_id FROM databases WHERE name=?1", [name],
                    |row| row.get::<_, String>(0)).optional().map_err(|e| fail(e.into()))?;
                match found { Some(id) => id, None => return Ok(None) }
            }
        };
        let (_, host, port, username, password, local) = self.get_db_server_credentials(&id).map_err(fail)?;
        if local { return Ok(None); }
        Ok(Some(SqlEndpoint { host, port, username, password }))
    }
}

impl Db {
    pub fn ensure_new_database(&self, name: &str) -> DbResult<()> {
        let exists: bool = self.conn.lock().unwrap().query_row(
            "SELECT EXISTS(SELECT 1 FROM databases WHERE name=?1)", [name], |row| row.get(0))?;
        if exists { return Err(DbError::AlreadyExists(name.into())); }
        Ok(())
    }

    // --- KV Store for Config Objects ---
    pub fn get_kv<T: DeserializeOwned + Default>(&self, key: &str) -> DbResult<T> {
        let conn = self.conn.lock().unwrap();
        let val: Option<String> = conn
            .query_row("SELECT value_json FROM kv_store WHERE key = ?1", [key], |r| r.get(0))
            .optional()?;
        match val {
            Some(json) => Ok(serde_json::from_str(&json)?),
            None => Ok(T::default()),
        }
    }

    pub fn set_kv<T: Serialize>(&self, key: &str, value: &T) -> DbResult<()> {
        let conn = self.conn.lock().unwrap();
        let json = serde_json::to_string(value)?;
        conn.execute(
            "INSERT INTO kv_store (key, value_json) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value_json = excluded.value_json",
            params![key, json],
        )?;
        Ok(())
    }

    // --- Metrics ---
    pub fn enqueue_backup(&self, key: &str, payload: &str) -> DbResult<()> {
        self.conn.lock().unwrap().execute(
            "INSERT INTO scheduled_backups(job_key,payload,queued_at) VALUES (?1,?2,?3)
             ON CONFLICT(job_key) DO NOTHING", params![key, payload, Utc::now().timestamp()])?;
        Ok(())
    }

    pub fn next_backup(&self) -> DbResult<Option<(String, String)>> {
        Ok(self.conn.lock().unwrap().query_row(
            "SELECT job_key,payload FROM scheduled_backups WHERE finished_at IS NULL ORDER BY rowid LIMIT 1",
            [], |row| Ok((row.get(0)?, row.get(1)?))).optional()?)
    }

    pub fn finish_backup(&self, key: &str) -> DbResult<()> {
        self.conn.lock().unwrap().execute(
            "UPDATE scheduled_backups SET finished_at=?1 WHERE job_key=?2", params![Utc::now().timestamp(), key])?;
        Ok(())
    }

    pub fn insert_metric(&self, m: &MetricPoint) -> DbResult<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT OR REPLACE INTO metrics_history
             (timestamp, cpu_percent, ram_percent, ram_used_mb, ram_total_mb, disk_percent, disk_used_gb, disk_total_gb, load_1m, load_5m, load_15m)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            params![
                m.timestamp,
                m.cpu_percent,
                m.ram_percent,
                m.ram_used_mb as i64,
                m.ram_total_mb as i64,
                m.disk_percent,
                m.disk_used_gb,
                m.disk_total_gb,
                m.load_1m,
                m.load_5m,
                m.load_15m
            ],
        )?;
        Ok(())
    }

    pub fn get_metrics(&self, since_ts: i64) -> DbResult<Vec<MetricPoint>> {
        let conn = self.conn.lock().unwrap();
        let span = (Utc::now().timestamp() - since_ts).max(1);
        let bucket_secs = (span / 400).max(10);

        let map_row = |r: &Row<'_>| -> rusqlite::Result<MetricPoint> {
            Ok(MetricPoint {
                timestamp: r.get(0)?,
                cpu_percent: r.get(1)?,
                ram_percent: r.get(2)?,
                ram_used_mb: r.get::<_, i64>(3)? as u64,
                ram_total_mb: r.get::<_, i64>(4)? as u64,
                disk_percent: r.get(5)?,
                disk_used_gb: r.get(6)?,
                disk_total_gb: r.get(7)?,
                load_1m: r.get(8)?,
                load_5m: r.get(9)?,
                load_15m: r.get(10)?,
                net_rx_kbps: 0.0,
                net_tx_kbps: 0.0,
                net_total_rx_mb: 0.0,
                net_total_tx_mb: 0.0,
                net_interfaces: Vec::new(),
            })
        };

        if bucket_secs <= 10 {
            let mut stmt = conn.prepare(
                "SELECT timestamp, cpu_percent, ram_percent, ram_used_mb, ram_total_mb, disk_percent, disk_used_gb, disk_total_gb, load_1m, load_5m, load_15m
                 FROM metrics_history WHERE timestamp >= ?1 ORDER BY timestamp ASC",
            )?;
            let rows = stmt.query_map([since_ts], map_row)?;
            Ok(rows.collect::<Result<Vec<_>, _>>()?)
        } else {
            let mut stmt = conn.prepare(
                "SELECT MAX(timestamp), AVG(cpu_percent), AVG(ram_percent), CAST(AVG(ram_used_mb) AS INTEGER), MAX(ram_total_mb), AVG(disk_percent), AVG(disk_used_gb), MAX(disk_total_gb), AVG(load_1m), AVG(load_5m), AVG(load_15m)
                 FROM metrics_history WHERE timestamp >= ?1 GROUP BY (timestamp / ?2) ORDER BY MIN(timestamp) ASC",
            )?;
            let rows = stmt.query_map(params![since_ts, bucket_secs], map_row)?;
            Ok(rows.collect::<Result<Vec<_>, _>>()?)
        }
    }

    // --- Users & Sessions ---
    fn map_user(r: &Row<'_>) -> rusqlite::Result<(PanelUser, String, Option<String>)> {
        let role_str: String = r.get(6)?;
        let assigned_json: String = r.get(7)?;
        let assigned_sites: Vec<String> = serde_json::from_str(&assigned_json).unwrap_or_default();
        let user = PanelUser {
            id: r.get(0)?,
            username: r.get(1)?,
            email: r.get(2)?,
            first_name: r.get(3)?,
            last_name: r.get(4)?,
            role: UserRole::from_str(&role_str).unwrap_or(UserRole::User),
            assigned_sites,
            timezone: r.get(8)?,
            active: r.get::<_, i64>(9)? != 0,
            totp_enabled: r.get::<_, i64>(10)? != 0,
            created_at: r.get(12)?,
        };
        let password_hash: String = r.get(5)?;
        let totp_secret: Option<String> = r.get(11)?;
        Ok((user, password_hash, totp_secret))
    }

    pub fn get_user_auth(&self, username: &str) -> DbResult<(PanelUser, String, Option<String>)> {
        let conn = self.conn.lock().unwrap();
        let row = conn
            .query_row(
                "SELECT id, username, email, first_name, last_name, password_hash, role, assigned_sites_json, timezone, active, totp_enabled, totp_secret, created_at
                 FROM users WHERE username = ?1",
                [username],
                Self::map_user,
            )
            .optional()?
            .ok_or_else(|| DbError::NotFound(format!("User '{}' not found", username)))?;
        drop(conn);
        let dec_totp = match row.2 {
            Some(s) => Some(self.crypto.decrypt(&s)?),
            None => None,
        };
        Ok((row.0, row.1, dec_totp))
    }

    pub fn get_user_by_id(&self, id: &str) -> DbResult<(PanelUser, String, Option<String>)> {
        let conn = self.conn.lock().unwrap();
        let row = conn
            .query_row(
                "SELECT id, username, email, first_name, last_name, password_hash, role, assigned_sites_json, timezone, active, totp_enabled, totp_secret, created_at
                 FROM users WHERE id = ?1",
                [id],
                Self::map_user,
            )
            .optional()?
            .ok_or_else(|| DbError::NotFound(format!("User '{}' not found", id)))?;
        drop(conn);
        let dec_totp = match row.2 {
            Some(s) => Some(self.crypto.decrypt(&s)?),
            None => None,
        };
        Ok((row.0, row.1, dec_totp))
    }

    pub fn count_users(&self) -> DbResult<i64> {
        let conn = self.conn.lock().unwrap();
        let count: i64 = conn.query_row("SELECT COUNT(*) FROM users", [], |r| r.get(0))?;
        Ok(count)
    }

    pub fn list_users(&self) -> DbResult<Vec<PanelUser>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT id, username, email, first_name, last_name, password_hash, role, assigned_sites_json, timezone, active, totp_enabled, totp_secret, created_at
             FROM users ORDER BY created_at ASC",
        )?;
        let rows = stmt.query_map([], |r| Ok(Self::map_user(r)?.0))?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    pub fn create_user(
        &self,
        username: &str,
        email: &str,
        first_name: &str,
        last_name: &str,
        password: &str,
        role: &UserRole,
        assigned_sites: &[String],
        timezone: &str,
        active: bool,
    ) -> DbResult<PanelUser> {
        let hash = hash_password(password)?;
        let id = Uuid::new_v4().to_string();
        let now = Utc::now().to_rfc3339();
        let assigned_json = serde_json::to_string(assigned_sites)?;
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO users (id, username, email, first_name, last_name, password_hash, role, assigned_sites_json, timezone, active, totp_enabled, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, 0, ?11)",
            params![
                id,
                username,
                email,
                first_name,
                last_name,
                hash,
                role.as_str(),
                assigned_json,
                timezone,
                if active { 1 } else { 0 },
                now
            ],
        )?;
        drop(conn);
        Ok(self.get_user_by_id(&id)?.0)
    }

    pub fn update_user(
        &self,
        id: &str,
        username: Option<&str>,
        email: &str,
        first_name: &str,
        last_name: &str,
        role: &UserRole,
        assigned_sites: &[String],
        timezone: &str,
        active: bool,
        new_password: Option<&str>,
    ) -> DbResult<PanelUser> {
        let assigned_json = serde_json::to_string(assigned_sites)?;
        let conn = self.conn.lock().unwrap();
        if let Some(u) = username {
            conn.execute("UPDATE users SET username=?1 WHERE id=?2", params![u, id])?;
        }
        conn.execute(
            "UPDATE users SET email=?1, first_name=?2, last_name=?3, role=?4, assigned_sites_json=?5, timezone=?6, active=?7 WHERE id=?8",
            params![
                email,
                first_name,
                last_name,
                role.as_str(),
                assigned_json,
                timezone,
                if active { 1 } else { 0 },
                id
            ],
        )?;
        if let Some(pw) = new_password {
            if !pw.is_empty() {
                let hash = hash_password(pw)?;
                conn.execute("UPDATE users SET password_hash=?1 WHERE id=?2", params![hash, id])?;
            }
        }
        drop(conn);
        Ok(self.get_user_by_id(id)?.0)
    }

    pub fn update_profile(
        &self,
        id: &str,
        username: &str,
        email: &str,
        first_name: &str,
        last_name: &str,
        timezone: &str,
        new_password: Option<&str>,
    ) -> DbResult<PanelUser> {
        let conn = self.conn.lock().unwrap();
        let n = conn.execute(
            "UPDATE users SET username=?1, email=?2, first_name=?3, last_name=?4, timezone=?5 WHERE id=?6",
            params![username, email, first_name, last_name, timezone, id],
        )?;
        if n == 0 {
            return Err(DbError::NotFound(format!("User '{}' not found", id)));
        }
        if let Some(pw) = new_password {
            if !pw.is_empty() {
                let hash = hash_password(pw)?;
                conn.execute("UPDATE users SET password_hash=?1 WHERE id=?2", params![hash, id])?;
            }
        }
        drop(conn);
        Ok(self.get_user_by_id(id)?.0)
    }

    pub fn set_user_password(&self, username: &str, new_password: &str) -> DbResult<()> {
        let hash = hash_password(new_password)?;
        let conn = self.conn.lock().unwrap();
        let n = conn.execute("UPDATE users SET password_hash=?1 WHERE username=?2", params![hash, username])?;
        if n == 0 {
            return Err(DbError::NotFound(format!("User '{}' not found", username)));
        }
        Ok(())
    }

    pub fn set_user_totp(&self, user_id: &str, enabled: bool, secret: Option<&str>) -> DbResult<()> {
        let enc_secret = match secret {
            Some(s) if !s.is_empty() => Some(self.crypto.encrypt(s)?),
            _ => None,
        };
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "UPDATE users SET totp_enabled=?1, totp_secret=?2 WHERE id=?3",
            params![if enabled { 1 } else { 0 }, enc_secret, user_id],
        )?;
        Ok(())
    }

    pub fn delete_user_by_id(&self, id: &str) -> DbResult<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute("DELETE FROM users WHERE id=?1", [id])?;
        Ok(())
    }

    pub fn delete_user_by_username(&self, username: &str) -> DbResult<()> {
        let conn = self.conn.lock().unwrap();
        let n = conn.execute("DELETE FROM users WHERE username=?1", [username])?;
        if n == 0 {
            return Err(DbError::NotFound(format!("User '{}' not found", username)));
        }
        Ok(())
    }

    pub fn create_session(&self, user_id: &str) -> DbResult<String> {
        let mut raw = [0u8; 32];
        OsRng.fill_bytes(&mut raw);
        let token = format!("nvr_{}", HEXLOWER_PERMISSIVE.encode(&raw));
        let stored_hash = hash_session_token(&token);
        let expires = (Utc::now() + chrono::Duration::hours(24)).to_rfc3339();
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO sessions (token, user_id, expires_at) VALUES (?1, ?2, ?3)",
            params![stored_hash, user_id, expires],
        )?;
        Ok(token)
    }

    pub fn get_session_user(&self, token: &str) -> DbResult<Option<PanelUser>> {
        let hashed = hash_session_token(token);
        let conn = self.conn.lock().unwrap();
        let row: Option<(String, String)> = conn
            .query_row(
                "SELECT user_id, expires_at FROM sessions WHERE token = ?1 OR token = ?2",
                params![hashed, token],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        drop(conn);
        if let Some((user_id, expires)) = row {
            if expires > Utc::now().to_rfc3339() {
                return Ok(self.get_user_by_id(&user_id).ok().map(|u| u.0));
            }
        }
        Ok(None)
    }

    pub fn delete_session(&self, token: &str) -> DbResult<()> {
        let hashed = hash_session_token(token);
        let conn = self.conn.lock().unwrap();
        conn.execute("DELETE FROM sessions WHERE token=?1 OR token=?2", params![hashed, token])?;
        Ok(())
    }

    pub fn delete_user_sessions(&self, user_id: &str) -> DbResult<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute("DELETE FROM sessions WHERE user_id=?1", [user_id])?;
        Ok(())
    }

    pub fn delete_other_user_sessions(&self, user_id: &str, keep_token: &str) -> DbResult<()> {
        let hashed = hash_session_token(keep_token);
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "DELETE FROM sessions WHERE user_id=?1 AND token != ?2 AND token != ?3",
            params![user_id, hashed, keep_token],
        )?;
        Ok(())
    }

    pub fn cleanup_old_data(&self, metrics_days: i64, audit_days: i64) -> DbResult<()> {
        let conn = self.conn.lock().unwrap();
        let now_rfc = Utc::now().to_rfc3339();
        let metrics_cutoff = Utc::now().timestamp() - (metrics_days * 86_400);
        let audit_cutoff = (Utc::now() - chrono::Duration::days(audit_days)).to_rfc3339();
        conn.execute("DELETE FROM sessions WHERE expires_at <= ?1", [&now_rfc])?;
        conn.execute("DELETE FROM scheduled_backups WHERE finished_at < ?1", [metrics_cutoff])?;
        conn.execute("DELETE FROM metrics_history WHERE timestamp < ?1", [metrics_cutoff])?;
        conn.execute("DELETE FROM audit_events WHERE created_at < ?1", [&audit_cutoff])?;
        Ok(())
    }

    // --- Sites ---
    fn map_site(r: &Row<'_>) -> rusqlite::Result<Site> {
        let aliases: Vec<String> =
            serde_json::from_str(&r.get::<_, String>(2)?).unwrap_or_default();
        let st_str: String = r.get(3)?;
        let vt_str: String = r.get(4)?;
        let php_json: Option<String> = r.get(12)?;
        let sec_json: String = r.get(13)?;
        let var_json: String = r.get(14)?;

        Ok(Site {
            id: r.get(0)?,
            domain: r.get(1)?,
            aliases,
            site_type: SiteType::from_str(&st_str).unwrap_or(SiteType::StaticHtml),
            vhost_template: VhostTemplate::from_str(&vt_str).unwrap_or(VhostTemplate::StaticHtml),
            site_user: r.get(5)?,
            root_dir: r.get(6)?,
            app_port: r.get::<_, Option<i64>>(7)?.map(|p| p as u16),
            proxy_url: r.get(8)?,
            runtime_version: r.get(9)?,
            pagespeed_enabled: r.get::<_, i64>(10)? != 0,
            http3_enabled: r.get::<_, i64>(11)? != 0,
            php_settings: php_json.and_then(|j| serde_json::from_str(&j).ok()),
            security: serde_json::from_str(&sec_json).unwrap_or_default(),
            varnish: serde_json::from_str(&var_json).unwrap_or_default(),
            vhost_content: r.get(15)?,
            wp_title: r.get(16)?,
            wp_admin_user: r.get(17)?,
            created_at: r.get(18)?,
            updated_at: r.get(19)?,
            enabled: r.get::<_, i64>(20).unwrap_or(1) != 0,
        })
    }

    fn register_restore(&self, entries: &[BackupSiteManifestEntry], users: &[nuvra_core::backend::RestoredUser]) -> DbResult<()> {
        let hashes = users.iter().map(|user| hash_password(&user.password)).collect::<DbResult<Vec<_>>>()?;
        let mut conn = self.conn.lock().unwrap();
        let tx = conn.transaction()?;
        let now = Utc::now().to_rfc3339();
        let local: String = tx.query_row("SELECT id FROM db_servers WHERE is_local=1 LIMIT 1", [], |r| r.get(0))?;
        for entry in entries {
            let found: Option<String> = tx.query_row("SELECT domain FROM sites WHERE id=?1",
                [&entry.site.id], |r| r.get(0)).optional()?;
            match found {
                None => Self::insert_site_row(&tx, &entry.site)?,
                Some(domain) if domain != entry.site.domain => return Err(DbError::AlreadyExists(domain)),
                _ => {}
            }
            for dump in &entry.dumps {
                let server = dump.remote_server.as_ref().unwrap_or(&local);
                let current: Option<(String, String)> = tx.query_row(
                    "SELECT site_id,db_server_id FROM databases WHERE name=?1", [&dump.name],
                    |r| Ok((r.get(0)?,r.get(1)?))).optional()?;
                if let Some((owner, destination)) = current {
                    if owner != entry.site.id || &destination != server {
                        return Err(DbError::AlreadyExists(dump.name.clone()));
                    }
                    continue;
                }
                let id = Uuid::new_v4().to_string();
                tx.execute("INSERT INTO databases(id,site_id,db_server_id,name,charset,created_at)
                    VALUES (?1,?2,?3,?4,'utf8mb4',?5)", params![id, entry.site.id, server, dump.name, now])?;
                for (user, hash) in users.iter().zip(&hashes).filter(|(u, _)| u.database == dump.name) {
                    let privilege = if user.account.privilege == DbPrivilege::ReadOnly { "read_only" } else { "read_write" };
                    tx.execute("INSERT INTO db_users(id,database_id,username,password_hash,privilege,created_at)
                        VALUES (?1,?2,?3,?4,?5,?6)", params![Uuid::new_v4().to_string(), id, user.account.username, hash, privilege, now])?;
                }
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn insert_site(&self, site: &Site) -> DbResult<()> {
        Self::insert_site_row(&self.conn.lock().unwrap(), site)
    }

    fn insert_site_row(conn: &rusqlite::Connection, site: &Site) -> DbResult<()> {
        conn.execute(
            "INSERT INTO sites (id, domain, aliases_json, site_type, vhost_template, site_user, root_dir, app_port, proxy_url, runtime_version, pagespeed_enabled, http3_enabled, php_settings_json, security_json, varnish_json, vhost_content, wp_title, wp_admin_user, created_at, updated_at, enabled)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21)",
            params![
                site.id,
                site.domain,
                serde_json::to_string(&site.aliases)?,
                site.site_type.as_str(),
                site.vhost_template.as_str(),
                site.site_user,
                site.root_dir,
                site.app_port.map(|p| p as i64),
                site.proxy_url,
                site.runtime_version,
                if site.pagespeed_enabled { 1 } else { 0 },
                if site.http3_enabled { 1 } else { 0 },
                site.php_settings.as_ref().map(serde_json::to_string).transpose()?,
                serde_json::to_string(&site.security)?,
                serde_json::to_string(&site.varnish)?,
                site.vhost_content,
                site.wp_title,
                site.wp_admin_user,
                site.created_at,
                site.updated_at,
                if site.enabled { 1 } else { 0 },
            ],
        )?;
        Ok(())
    }

    pub fn update_site(&self, site: &Site) -> DbResult<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "UPDATE sites SET aliases_json=?1, app_port=?2, proxy_url=?3, runtime_version=?4, pagespeed_enabled=?5, http3_enabled=?6, php_settings_json=?7, security_json=?8, varnish_json=?9, vhost_content=?10, updated_at=?11, enabled=?12 WHERE id=?13",
            params![
                serde_json::to_string(&site.aliases)?,
                site.app_port.map(|p| p as i64),
                site.proxy_url,
                site.runtime_version,
                if site.pagespeed_enabled { 1 } else { 0 },
                if site.http3_enabled { 1 } else { 0 },
                site.php_settings.as_ref().map(serde_json::to_string).transpose()?,
                serde_json::to_string(&site.security)?,
                serde_json::to_string(&site.varnish)?,
                site.vhost_content,
                Utc::now().to_rfc3339(),
                if site.enabled { 1 } else { 0 },
                site.id,
            ],
        )?;
        Ok(())
    }

    pub fn list_sites(&self) -> DbResult<Vec<Site>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT id, domain, aliases_json, site_type, vhost_template, site_user, root_dir, app_port, proxy_url, runtime_version, pagespeed_enabled, http3_enabled, php_settings_json, security_json, varnish_json, vhost_content, wp_title, wp_admin_user, created_at, updated_at, enabled
             FROM sites ORDER BY created_at DESC",
        )?;
        let rows = stmt.query_map([], Self::map_site)?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    pub fn get_site(&self, id: &str) -> DbResult<Site> {
        let conn = self.conn.lock().unwrap();
        conn.query_row(
            "SELECT id, domain, aliases_json, site_type, vhost_template, site_user, root_dir, app_port, proxy_url, runtime_version, pagespeed_enabled, http3_enabled, php_settings_json, security_json, varnish_json, vhost_content, wp_title, wp_admin_user, created_at, updated_at, enabled
             FROM sites WHERE id=?1 OR domain=?1",
            [id],
            Self::map_site,
        )
        .optional()?
        .ok_or_else(|| DbError::NotFound(format!("Site '{}' not found", id)))
    }

    pub fn delete_site(&self, id: &str) -> DbResult<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute("DELETE FROM sites WHERE id=?1", [id])?;
        Ok(())
    }

    // --- Databases & DbUsers & DbServers ---
    pub fn list_db_servers(&self) -> DbResult<Vec<DbServer>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT id, name, engine, host, port, master_user, is_local, created_at FROM db_servers ORDER BY is_local DESC, created_at ASC",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(DbServer {
                id: r.get(0)?,
                name: r.get(1)?,
                engine: r.get(2)?,
                host: r.get(3)?,
                port: r.get::<_, i64>(4)? as u16,
                master_user: r.get(5)?,
                is_local: r.get::<_, i64>(6)? != 0,
                created_at: r.get(7)?,
            })
        })?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    pub fn get_master_credentials(&self) -> DbResult<(String, u16, String, String)> {
        let conn = self.conn.lock().unwrap();
        let row = conn
            .query_row(
                "SELECT host, port, master_user, master_password FROM db_servers WHERE is_local=1 LIMIT 1",
                [],
                |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)? as u16, r.get::<_, String>(2)?, r.get::<_, String>(3)?)),
            )
            .optional()?
            .ok_or_else(|| DbError::NotFound("No local DB server configured".into()))?;
        drop(conn);
        let plain_pw = self.crypto.decrypt(&row.3)?;
        Ok((row.0, row.1, row.2, plain_pw))
    }

    pub fn add_db_server(
        &self,
        name: &str,
        engine: &str,
        host: &str,
        port: u16,
        master_user: &str,
        master_password: &str,
    ) -> DbResult<DbServer> {
        let id = Uuid::new_v4().to_string();
        let now = Utc::now().to_rfc3339();
        let enc_pw = self.crypto.encrypt(master_password)?;
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO db_servers (id, name, engine, host, port, master_user, master_password, is_local, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 0, ?8)",
            params![id, name, engine, host, port as i64, master_user, enc_pw, now],
        )?;
        Ok(DbServer {
            id,
            name: name.to_string(),
            engine: engine.to_string(),
            host: host.to_string(),
            port,
            master_user: master_user.to_string(),
            is_local: false,
            created_at: now,
        })
    }

    pub fn delete_db_server(&self, id: &str) -> DbResult<()> {
        let conn = self.conn.lock().unwrap();
        if conn.execute("DELETE FROM db_servers WHERE id=?1 AND is_local=0
            AND NOT EXISTS (SELECT 1 FROM databases WHERE db_server_id=?1)", [id])? == 0 {
            return Err(DbError::Internal("Database server is in use, local, or missing".into()));
        }
        Ok(())
    }

    pub fn get_db_server_credentials(&self, id: &str) -> DbResult<(String, String, u16, String, String, bool)> {
        let conn = self.conn.lock().unwrap();
        let row = conn
            .query_row(
                "SELECT name, host, port, master_user, master_password, is_local FROM db_servers WHERE id=?1",
                [id],
                |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, i64>(2)? as u16,
                        r.get::<_, String>(3)?,
                        r.get::<_, String>(4)?,
                        r.get::<_, i64>(5)? != 0,
                    ))
                },
            )
            .optional()?
            .ok_or_else(|| DbError::NotFound("Database server not found".into()))?;
        drop(conn);
        let plain_pw = self.crypto.decrypt(&row.4)?;
        Ok((row.0, row.1, row.2, row.3, plain_pw, row.5))
    }

    pub fn list_site_databases(&self, site_id: &str) -> DbResult<Vec<Database>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT id, site_id, db_server_id, name, charset, created_at FROM databases WHERE site_id=?1 ORDER BY created_at DESC",
        )?;
        let dbs = stmt
            .query_map([site_id], |r| {
                Ok(Database {
                    id: r.get(0)?,
                    site_id: r.get(1)?,
                    db_server_id: r.get(2)?,
                    name: r.get(3)?,
                    charset: r.get(4)?,
                    created_at: r.get(5)?,
                    users: Vec::new(),
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        drop(stmt);

        let mut out = Vec::with_capacity(dbs.len());
        for mut db in dbs {
            let mut ustmt = conn.prepare(
                "SELECT id, database_id, username, privilege, created_at FROM db_users WHERE database_id=?1",
            )?;
            db.users = ustmt
                .query_map([&db.id], |r| {
                    let priv_s: String = r.get(3)?;
                    Ok(DbUser {
                        id: r.get(0)?,
                        database_id: r.get(1)?,
                        username: r.get(2)?,
                        privilege: if priv_s == "read_only" {
                            DbPrivilege::ReadOnly
                        } else {
                            DbPrivilege::ReadWrite
                        },
                        created_at: r.get(4)?,
                    })
                })?
                .collect::<Result<Vec<_>, _>>()?;
            out.push(db);
        }
        Ok(out)
    }

    pub fn create_database(
        &self,
        site_id: &str,
        db_server_id: Option<&str>,
        name: &str,
        charset: &str,
        username: Option<&str>,
        password: Option<&str>,
    ) -> DbResult<Database> {
        let id = Uuid::new_v4().to_string();
        let now = Utc::now().to_rfc3339();
        let srv_id = match db_server_id {
            Some(s) if !s.is_empty() => s.to_string(),
            _ => {
                let conn = self.conn.lock().unwrap();
                conn.query_row("SELECT id FROM db_servers WHERE is_local=1 LIMIT 1", [], |r| r.get::<_, String>(0))
                    .unwrap_or_else(|_| "local".to_string())
            }
        };
        let credentials = match (username, password) {
            (Some(u), Some(p)) if !u.is_empty() => Some((u, hash_password(p)?)),
            _ => None,
        };
        let mut guard = self.conn.lock().unwrap();
        let conn = guard.transaction()?;
        conn.execute(
            "INSERT INTO databases (id, site_id, db_server_id, name, charset, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![id, site_id, srv_id, name, charset, now],
        )?;
        let mut users = Vec::new();
        if let Some((u, hash)) = credentials {
            let uid = Uuid::new_v4().to_string();
            conn.execute(
                "INSERT INTO db_users (id, database_id, username, password_hash, privilege, created_at) VALUES (?1, ?2, ?3, ?4, 'read_write', ?5)",
                params![uid, id, u, hash, now],
            )?;
            users.push(DbUser {
                id: uid,
                database_id: id.clone(),
                username: u.to_string(),
                privilege: DbPrivilege::ReadWrite,
                created_at: now.clone(),
            });
        }
        conn.commit()?;
        Ok(Database {
            id,
            site_id: site_id.to_string(),
            db_server_id: srv_id,
            name: name.to_string(),
            charset: charset.to_string(),
            created_at: now,
            users,
        })
    }

    pub fn delete_database(&self, db_id: &str) -> DbResult<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute("DELETE FROM databases WHERE id=?1 OR name=?1", [db_id])?;
        Ok(())
    }

    pub fn add_db_user(
        &self,
        database_id: &str,
        username: &str,
        password: &str,
        privilege: &DbPrivilege,
    ) -> DbResult<DbUser> {
        let id = Uuid::new_v4().to_string();
        let now = Utc::now().to_rfc3339();
        let hash = hash_password(password)?;
        let priv_str = match privilege {
            DbPrivilege::ReadOnly => "read_only",
            DbPrivilege::ReadWrite => "read_write",
        };
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO db_users (id, database_id, username, password_hash, privilege, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![id, database_id, username, hash, priv_str, now],
        )?;
        Ok(DbUser {
            id,
            database_id: database_id.to_string(),
            username: username.to_string(),
            privilege: privilege.clone(),
            created_at: now,
        })
    }

    pub fn delete_db_user(&self, user_id: &str) -> DbResult<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute("DELETE FROM db_users WHERE id=?1", [user_id])?;
        Ok(())
    }

    // --- SSL ---
    pub fn list_site_ssl(&self, site_id: &str) -> DbResult<Vec<SslCertificate>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT id, site_id, issuer, valid_from, valid_until, sans_json, is_letsencrypt, cert_pem, key_pem, chain_pem, created_at
             FROM ssl_certificates WHERE site_id=?1 ORDER BY created_at DESC",
        )?;
        let rows = stmt.query_map([site_id], |r| {
            let sans: Vec<String> = serde_json::from_str(&r.get::<_, String>(5)?).unwrap_or_default();
            Ok(SslCertificate {
                id: r.get(0)?,
                site_id: r.get(1)?,
                issuer: r.get(2)?,
                valid_from: r.get(3)?,
                valid_until: r.get(4)?,
                sans,
                is_letsencrypt: r.get::<_, i64>(6)? != 0,
                cert_pem: r.get(7)?,
                key_pem: r.get(8)?,
                chain_pem: r.get(9)?,
                created_at: r.get(10)?,
            })
        })?;
        let mut certs = rows.collect::<Result<Vec<_>, _>>()?;
        drop(stmt);
        drop(conn);
        for c in &mut certs {
            c.key_pem = self.crypto.decrypt(&c.key_pem)?;
        }
        Ok(certs)
    }

    pub fn insert_ssl(&self, cert: &SslCertificate) -> DbResult<()> {
        let enc_key = self.crypto.encrypt(&cert.key_pem)?;
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO ssl_certificates (id, site_id, issuer, valid_from, valid_until, sans_json, is_letsencrypt, cert_pem, key_pem, chain_pem, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            params![
                cert.id,
                cert.site_id,
                cert.issuer,
                cert.valid_from,
                cert.valid_until,
                serde_json::to_string(&cert.sans)?,
                if cert.is_letsencrypt { 1 } else { 0 },
                cert.cert_pem,
                enc_key,
                cert.chain_pem,
                cert.created_at
            ],
        )?;
        Ok(())
    }

    // --- SSH & FTP ---
    pub fn list_ssh_users(&self, site_id: &str) -> DbResult<Vec<SshUser>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT id, site_id, username, home_dir, public_keys_json, created_at FROM ssh_users WHERE site_id=?1 ORDER BY created_at ASC",
        )?;
        let rows = stmt.query_map([site_id], |r| {
            let keys: Vec<String> = serde_json::from_str(&r.get::<_, String>(4)?).unwrap_or_default();
            Ok(SshUser {
                id: r.get(0)?,
                site_id: r.get(1)?,
                username: r.get(2)?,
                home_dir: r.get(3)?,
                public_keys: keys,
                created_at: r.get(5)?,
            })
        })?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    pub fn create_ssh_user(&self, site_id: &str, username: &str, password: &str, home_dir: &str) -> DbResult<SshUser> {
        let id = Uuid::new_v4().to_string();
        let now = Utc::now().to_rfc3339();
        let hash = hash_password(password)?;
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO ssh_users (id, site_id, username, password_hash, home_dir, public_keys_json, created_at) VALUES (?1, ?2, ?3, ?4, ?5, '[]', ?6)",
            params![id, site_id, username, hash, home_dir, now],
        )?;
        Ok(SshUser {
            id,
            site_id: site_id.to_string(),
            username: username.to_string(),
            home_dir: home_dir.to_string(),
            public_keys: Vec::new(),
            created_at: now,
        })
    }

    pub fn add_ssh_public_key(&self, ssh_id: &str, public_key: &str) -> DbResult<SshUser> {
        let conn = self.conn.lock().unwrap();
        let mut keys_json: String = conn
            .query_row("SELECT public_keys_json FROM ssh_users WHERE id=?1", [ssh_id], |r| r.get(0))?;
        let mut keys: Vec<String> = serde_json::from_str(&keys_json).unwrap_or_default();
        keys.push(public_key.trim().to_string());
        keys_json = serde_json::to_string(&keys)?;
        conn.execute("UPDATE ssh_users SET public_keys_json=?1 WHERE id=?2", params![keys_json, ssh_id])?;
        let user = conn.query_row(
            "SELECT id, site_id, username, home_dir, public_keys_json, created_at FROM ssh_users WHERE id=?1",
            [ssh_id],
            |r| {
                let ks: Vec<String> = serde_json::from_str(&r.get::<_, String>(4)?).unwrap_or_default();
                Ok(SshUser {
                    id: r.get(0)?,
                    site_id: r.get(1)?,
                    username: r.get(2)?,
                    home_dir: r.get(3)?,
                    public_keys: ks,
                    created_at: r.get(5)?,
                })
            },
        )?;
        Ok(user)
    }

    pub fn delete_ssh_user(&self, ssh_id: &str) -> DbResult<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute("DELETE FROM ssh_users WHERE id=?1", [ssh_id])?;
        Ok(())
    }

    pub fn list_ftp_users(&self, site_id: &str) -> DbResult<Vec<FtpUser>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT id, site_id, username, directory, created_at FROM ftp_users WHERE site_id=?1 ORDER BY created_at DESC",
        )?;
        let rows = stmt.query_map([site_id], |r| {
            Ok(FtpUser {
                id: r.get(0)?,
                site_id: r.get(1)?,
                username: r.get(2)?,
                directory: r.get(3)?,
                created_at: r.get(4)?,
            })
        })?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    pub fn create_ftp_user(&self, site_id: &str, username: &str, password: &str, directory: &str) -> DbResult<FtpUser> {
        let id = Uuid::new_v4().to_string();
        let now = Utc::now().to_rfc3339();
        let hash = hash_password(password)?;
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO ftp_users (id, site_id, username, password_hash, directory, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![id, site_id, username, hash, directory, now],
        )?;
        Ok(FtpUser {
            id,
            site_id: site_id.to_string(),
            username: username.to_string(),
            directory: directory.to_string(),
            created_at: now,
        })
    }

    pub fn delete_ftp_user(&self, ftp_id: &str) -> DbResult<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute("DELETE FROM ftp_users WHERE id=?1", [ftp_id])?;
        Ok(())
    }

    // --- Cron Jobs ---
    pub fn list_crons(&self, site_id: &str) -> DbResult<Vec<CronJob>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT id, site_id, schedule, command, enabled, created_at FROM cron_jobs WHERE site_id=?1 ORDER BY created_at DESC",
        )?;
        let rows = stmt.query_map([site_id], |r| {
            Ok(CronJob {
                id: r.get(0)?,
                site_id: r.get(1)?,
                schedule: r.get(2)?,
                command: r.get(3)?,
                enabled: r.get::<_, i64>(4)? != 0,
                created_at: r.get(5)?,
            })
        })?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    pub fn create_cron(&self, site_id: &str, schedule: &str, command: &str, enabled: bool) -> DbResult<CronJob> {
        let id = Uuid::new_v4().to_string();
        let now = Utc::now().to_rfc3339();
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO cron_jobs (id, site_id, schedule, command, enabled, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![id, site_id, schedule, command, if enabled { 1 } else { 0 }, now],
        )?;
        Ok(CronJob {
            id,
            site_id: site_id.to_string(),
            schedule: schedule.to_string(),
            command: command.to_string(),
            enabled,
            created_at: now,
        })
    }

    pub fn update_cron(&self, cron_id: &str, schedule: &str, command: &str, enabled: bool) -> DbResult<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "UPDATE cron_jobs SET schedule=?1, command=?2, enabled=?3 WHERE id=?4",
            params![schedule, command, if enabled { 1 } else { 0 }, cron_id],
        )?;
        Ok(())
    }

    pub fn delete_cron(&self, cron_id: &str) -> DbResult<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute("DELETE FROM cron_jobs WHERE id=?1", [cron_id])?;
        Ok(())
    }

    // --- Audit Events ---
    pub fn log_event(&self, user_id: Option<&str>, username: &str, action: &str, target: &str, details: &str, ip: &str) -> DbResult<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO audit_events (id, user_id, username, action, target, details, ip_address, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![Uuid::new_v4().to_string(), user_id, username, action, target, details, ip, Utc::now().to_rfc3339()],
        )?;
        Ok(())
    }

    pub fn list_events(&self, limit: i64) -> DbResult<Vec<AuditEvent>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT id, user_id, username, action, target, details, ip_address, created_at FROM audit_events ORDER BY created_at DESC LIMIT ?1",
        )?;
        let rows = stmt.query_map([limit], |r| {
            Ok(AuditEvent {
                id: r.get(0)?,
                user_id: r.get(1)?,
                username: r.get(2)?,
                action: r.get(3)?,
                target: r.get(4)?,
                details: r.get(5)?,
                ip_address: r.get(6)?,
                created_at: r.get(7)?,
            })
        })?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    // --- Firewall ---
    pub fn list_firewall_rules(&self) -> DbResult<Vec<FirewallRule>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT id, port_range, protocol, source_type, source_value, description, enabled, created_at FROM firewall_rules ORDER BY created_at ASC",
        )?;
        let rows = stmt.query_map([], |r| {
            let st: String = r.get(3)?;
            let source_type = match st.as_str() {
                "custom_ip" => FirewallSourceType::CustomIp,
                "cloudflare" => FirewallSourceType::Cloudflare,
                _ => FirewallSourceType::Anyone,
            };
            Ok(FirewallRule {
                id: r.get(0)?,
                port_range: r.get(1)?,
                protocol: r.get(2)?,
                source_type,
                source_value: r.get(4)?,
                description: r.get(5)?,
                enabled: r.get::<_, i64>(6)? != 0,
                created_at: r.get(7)?,
            })
        })?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    pub fn add_firewall_rule(
        &self,
        port_range: &str,
        protocol: &str,
        source_type: &FirewallSourceType,
        source_value: &str,
        description: &str,
        enabled: bool,
    ) -> DbResult<FirewallRule> {
        let id = Uuid::new_v4().to_string();
        let now = Utc::now().to_rfc3339();
        let st_str = match source_type {
            FirewallSourceType::Anyone => "anyone",
            FirewallSourceType::CustomIp => "custom_ip",
            FirewallSourceType::Cloudflare => "cloudflare",
        };
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO firewall_rules (id, port_range, protocol, source_type, source_value, description, enabled, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![id, port_range, protocol, st_str, source_value, description, if enabled { 1 } else { 0 }, now],
        )?;
        Ok(FirewallRule {
            id,
            port_range: port_range.to_string(),
            protocol: protocol.to_string(),
            source_type: source_type.clone(),
            source_value: source_value.to_string(),
            description: description.to_string(),
            enabled,
            created_at: now,
        })
    }

    pub fn delete_firewall_rule(&self, id: &str) -> DbResult<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute("DELETE FROM firewall_rules WHERE id=?1", [id])?;
        Ok(())
    }

    pub fn get_backup_config(&self) -> DbResult<BackupConfig> {
        let mut cfg: BackupConfig = self.get_kv("backup_config")?;
        cfg.ftp_password = self.crypto.decrypt(&cfg.ftp_password)?;
        cfg.gdrive_client_secret = self.crypto.decrypt(&cfg.gdrive_client_secret)?;
        cfg.gdrive_token_json = self.crypto.decrypt(&cfg.gdrive_token_json)?;
        for r in &mut cfg.remotes {
            r.ftp_password = self.crypto.decrypt(&r.ftp_password)?;
            r.gdrive_client_secret = self.crypto.decrypt(&r.gdrive_client_secret)?;
            r.gdrive_token_json = self.crypto.decrypt(&r.gdrive_token_json)?;
        }
        // Auto-migrate legacy single FTP/Google Drive into multi-remote list if remotes is empty
        if cfg.remotes.is_empty() {
            if cfg.gdrive_enabled || !cfg.gdrive_token_json.trim().is_empty() || !cfg.gdrive_client_id.trim().is_empty() {
                cfg.remotes.push(BackupRemote {
                    id: "legacy-gdrive".to_string(),
                    name: "Google Drive Utama".to_string(),
                    kind: "gdrive".to_string(),
                    enabled: cfg.gdrive_enabled || !cfg.gdrive_token_json.trim().is_empty(),
                    base_path: if cfg.gdrive_path.trim().is_empty() || cfg.gdrive_path.trim() == "nuvra-backups" {
                        "NUVRA".to_string()
                    } else {
                        cfg.gdrive_path.clone()
                    },
                    ftp_protocol: String::new(),
                    ftp_host: String::new(),
                    ftp_port: 0,
                    ftp_user: String::new(),
                    ftp_password: String::new(),
                    gdrive_auth_mode: if cfg.gdrive_auth_mode.is_empty() {
                        "rclone_token".to_string()
                    } else {
                        cfg.gdrive_auth_mode.clone()
                    },
                    gdrive_client_id: cfg.gdrive_client_id.clone(),
                    gdrive_client_secret: cfg.gdrive_client_secret.clone(),
                    gdrive_token_json: cfg.gdrive_token_json.clone(),
                });
            }
            if cfg.ftp_enabled || !cfg.ftp_host.trim().is_empty() {
                cfg.remotes.push(BackupRemote {
                    id: "legacy-ftp".to_string(),
                    name: format!("{} ({})", cfg.ftp_protocol.to_uppercase(), cfg.ftp_host),
                    kind: "ftp".to_string(),
                    enabled: cfg.ftp_enabled,
                    base_path: if cfg.ftp_path.trim().is_empty() || cfg.ftp_path.trim() == "/nuvra-backups" {
                        "NUVRA".to_string()
                    } else {
                        cfg.ftp_path.clone()
                    },
                    ftp_protocol: if cfg.ftp_protocol.is_empty() { "ftp".to_string() } else { cfg.ftp_protocol.clone() },
                    ftp_host: cfg.ftp_host.clone(),
                    ftp_port: cfg.ftp_port,
                    ftp_user: cfg.ftp_user.clone(),
                    ftp_password: cfg.ftp_password.clone(),
                    gdrive_auth_mode: String::new(),
                    gdrive_client_id: String::new(),
                    gdrive_client_secret: String::new(),
                    gdrive_token_json: String::new(),
                });
            }
        }
        Ok(cfg)
    }

    pub fn set_backup_config(&self, cfg: &BackupConfig) -> DbResult<()> {
        let mut enc = cfg.clone();
        enc.ftp_password = self.crypto.encrypt(&cfg.ftp_password)?;
        enc.gdrive_client_secret = self.crypto.encrypt(&cfg.gdrive_client_secret)?;
        enc.gdrive_token_json = self.crypto.encrypt(&cfg.gdrive_token_json)?;
        for r in &mut enc.remotes {
            r.ftp_password = self.crypto.encrypt(&r.ftp_password)?;
            r.gdrive_client_secret = self.crypto.encrypt(&r.gdrive_client_secret)?;
            r.gdrive_token_json = self.crypto.encrypt(&r.gdrive_token_json)?;
        }
        self.set_kv("backup_config", &enc)
    }

    // --- Backup Runs ---
    pub fn insert_backup_run(&self, run: &BackupRun) -> DbResult<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO backup_runs (id, provider, status, size_bytes, message, started_at, finished_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                run.id,
                run.provider,
                run.status,
                run.size_bytes as i64,
                run.message,
                run.started_at,
                run.finished_at
            ],
        )?;
        Ok(())
    }

    pub fn list_backup_runs(&self) -> DbResult<Vec<BackupRun>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT id, provider, status, size_bytes, message, started_at, finished_at FROM backup_runs ORDER BY started_at DESC LIMIT 50",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(BackupRun {
                id: r.get(0)?,
                provider: r.get(1)?,
                status: r.get(2)?,
                size_bytes: r.get::<_, i64>(3)? as u64,
                message: r.get(4)?,
                started_at: r.get(5)?,
                finished_at: r.get(6)?,
            })
        })?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }
}

#[cfg(test)]
mod queue_tests {
    use super::*;

    #[test]
    fn sql_directory_resolves_only_registered_destinations() {
        use nuvra_core::backend::SqlDirectory;
        let dir = std::env::temp_dir().join(Uuid::new_v4().to_string());
        {
            let db = Db::open(&dir.join("panel.db")).unwrap();
            let remote = db.add_db_server("test", "MariaDB", "db.test", 3308, "fixture", "test").unwrap();
            assert!(db.resolve("local", None).unwrap().is_none());
            assert!(db.resolve("test", Some("missing")).is_err());
            let target = db.resolve("test", Some(&remote.id)).unwrap().unwrap();
            assert_eq!(target.host, "db.test");
            assert_eq!(target.port, 3308);
            assert_eq!(target.username, "fixture");
            assert!(db.delete_db_server("missing").is_err());
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn registration_rolls_back_the_entire_selection() {
        let dir = std::env::temp_dir().join(Uuid::new_v4().to_string());
        {
            let db = Db::open(&dir.join("test.db")).unwrap();
            let site = Site {
                id: "fixture".into(), domain: "example.test".into(), site_user: "fixture".into(),
                root_dir: "htdocs".into(), aliases: vec![], site_type: SiteType::StaticHtml,
                vhost_template: VhostTemplate::StaticHtml, enabled: true, app_port: None,
                runtime_version: None, proxy_url: None, php_settings: None, security: Default::default(),
                varnish: Default::default(), vhost_content: String::new(), pagespeed_enabled: false,
                http3_enabled: false, wp_title: None, wp_admin_user: None,
                created_at: String::new(), updated_at: String::new(),
            };
            let entry = BackupSiteManifestEntry {
                site, dumps: vec![BackupDump { name: "blog".into(), sha256: String::new(),
                    accounts: vec![], remote_server: None }],
                db_name: None, db_user: None, db_pass: None, has_db_dump: true, has_files: true,
            };
            let mut conflict = entry.clone();
            conflict.site.domain = "another.test".into();
            assert!(db.register_restore(&[entry.clone(), conflict], &[]).is_err());
            assert!(db.list_sites().unwrap().is_empty());
            assert!(db.ensure_new_database("blog").is_ok());
            db.register_restore(&[entry], &[]).unwrap();
            assert_eq!(db.list_site_databases("fixture").unwrap().len(), 1);
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn scheduled_jobs_survive_restart_and_deduplicate() {
        let dir = std::env::temp_dir().join(Uuid::new_v4().to_string());
        let path = dir.join("test.db");
        {
            let db = Db::open(&path).unwrap();
            db.enqueue_backup("first", "one").unwrap();
            db.enqueue_backup("second", "two").unwrap();
            db.enqueue_backup("first", "duplicate").unwrap();
            assert_eq!(db.next_backup().unwrap().unwrap().1, "one");
        }
        {
            let db = Db::open(&path).unwrap();
            assert_eq!(db.next_backup().unwrap().unwrap().0, "first");
            db.finish_backup("first").unwrap();
            db.enqueue_backup("first", "duplicate").unwrap();
            assert_eq!(db.next_backup().unwrap().unwrap().0, "second");
            db.finish_backup("second").unwrap();
            assert!(db.next_backup().unwrap().is_none());
        }
        std::fs::remove_dir_all(dir).unwrap();
    }
}
