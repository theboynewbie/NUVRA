# NUVRA

**NUVRA** is a lightweight, high-performance server control panel built with **Rust** (`Axum` + `Tokio` + `SQLite/rusqlite` + `sysinfo`), **Svelte 5** (embedded directly into the Rust binary via `rust-embed`), and **NGINX**.

## Key Features

- **Real-Time Server Dashboard**: Live CPU, RAM, Disk, and Load Average streaming via Server-Sent Events (SSE) with `30m`, `3h`, `24h`, `7d`, and `30d` history.
- **Multi-Type Sites & Add Site Wizard**: WordPress (1-click), PHP (Laravel, Symfony, Magento, Drupal, Joomla, CodeIgniter, PrestaShop, Shopware, Yii, CakePHP, Generic PHP + Multi-PHP 7.4–8.5), Node.js, Static HTML, Python, and Reverse Proxy.
- **10 Per-Site Management Tabs**:
  1. **Vhost**: NGINX Virtual Host editor with syntax validation, HTTP/2 & HTTP/3 QUIC, and atomic reload/rollback.
  2. **Settings**: Domain aliases, PHP version & `php.ini` / PHP-FPM tuning, PageSpeed, App Port / Proxy URL.
  3. **Databases**: MySQL/MariaDB database & user management (`Read/Write`, `Read-Only`), SQL export/import, 1-click phpMyAdmin SSO.
  4. **SSL/TLS**: Let's Encrypt 1-click certificates and Custom PEM import.
  5. **Security**: Basic Authentication, IP Blocker, Bot Blocker.
  6. **SSH / FTP**: Isolated Linux site users, SSH public keys, FTP users.
  7. **File Manager**: Browse, upload/download, inline code editor, mkdir, rename, copy, delete, ZIP/TAR.GZ compress & extract.
  8. **Cron Jobs**: Preset & custom cron schedule manager.
  9. **Varnish Cache**: Toggle, TTL, excluded GET params, excluded paths, and Purge Cache.
  10. **Logs**: NGINX Access, NGINX Error, and PHP-FPM Error log viewer with live filtering.
- **Admin Area**: RBAC Users (`Admin`, `Site Manager`, `User`) with TOTP 2FA, Audit Events, Instance & Service Control, Automated `rclone` Backups (S3, Wasabi, DO Spaces, R2, Dropbox, Google Drive, SFTP), UFW Firewall, Custom Domain & External DB Servers, and Cloudflare / Cloud Provider integrations.
- **CLI (`nuvractl`)**: Full command-line management for users, sites, databases, permissions, Cloudflare IPs, Basic Auth, and Varnish purge.

## Local Development (Windows / macOS / Linux)

```bash
# 1. Build the Svelte 5 frontend first (embedded by nuvra-server)
cd frontend
npm.cmd install   # or `npm install` on Linux/macOS
npm.cmd run build # or `npm run build`
cd ..

# 2. Run tests and start NUVRA server
cargo test --workspace
cargo run -p nuvra-server
```

Open `http://localhost:8443` in your browser and complete the **Initial Administrator Setup** form to create your admin account.

## Production Installation (Ubuntu 22.04/24.04/26.04 & Debian 12/13)

Fast one-liner (downloads prebuilt Linux binaries from GitHub Releases, or builds from source if unavailable):

```bash
curl -sSL https://raw.githubusercontent.com/theboynewbie/NUVRA/main/scripts/install.sh | sudo bash
```

Or from a cloned repository:

```bash
sudo bash scripts/install.sh
```
