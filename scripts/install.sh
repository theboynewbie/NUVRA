#!/usr/bin/env bash
set -euo pipefail

echo "=== NUVRA Server Control Panel Installer (Ubuntu/Debian) ==="

if [[ $EUID -ne 0 ]]; then
  echo "Please run as root (sudo bash install.sh)"
  exit 1
fi

REPO_URL="https://github.com/theboynewbie/NUVRA"
NUVRA_VERSION="${NUVRA_VERSION:-latest}"
NUVRA_FROM_SOURCE="${NUVRA_FROM_SOURCE:-0}"
ARCH="$(uname -m)"

export DEBIAN_FRONTEND=noninteractive
mkdir -p /var/lib/nuvra/cache /run/nuvra /etc/nginx/sites-enabled /etc/varnish/sites

# Ensure curl, tar, xz-utils, ca-certificates exist before launching parallel downloads
prereq_missing=()
for p in ca-certificates curl tar xz-utils gnupg2 lsb-release software-properties-common; do
  dpkg -s "$p" >/dev/null 2>&1 || prereq_missing+=("$p")
done
if (( ${#prereq_missing[@]} > 0 )); then
  apt-get update -y
  apt-get install -y -o Dpkg::Use-Pty=0 --no-install-recommends "${prereq_missing[@]}"
fi

# Start ALL independent downloads in parallel with apt-get:
# WP-CLI, phpMyAdmin, Node.js (20, 22, 24), WordPress cache, and prebuilt NUVRA binaries
dl_pids=()
PMA_DIR="/usr/share/nuvra-phpmyadmin"
NUVRA_BIN_TMP=""

if ! command -v wp &>/dev/null; then
  (
    wpcli_tmp="$(mktemp -d)"
    if curl -fsSL -o "${wpcli_tmp}/wp-cli.phar" https://raw.githubusercontent.com/wp-cli/builds/gh-pages/phar/wp-cli.phar && \
       curl -fsSL -o "${wpcli_tmp}/wp-cli.phar.sha512" https://raw.githubusercontent.com/wp-cli/builds/gh-pages/phar/wp-cli.phar.sha512; then
      if (cd "$wpcli_tmp" && echo "$(cat wp-cli.phar.sha512)  wp-cli.phar" | sha512sum -c - >/dev/null 2>&1); then
        install -m 0755 "${wpcli_tmp}/wp-cli.phar" /usr/local/bin/wp
      else
        echo "WARNING: WP-CLI checksum verification failed; skipping install."
      fi
    fi
    rm -rf "$wpcli_tmp"
  ) &
  dl_pids+=($!)
fi

if [[ ! -f "${PMA_DIR}/index.php" ]]; then
  (
    echo "Downloading phpMyAdmin in background..."
    pma_tmp="$(mktemp -d)"
    if curl -fsSL -o "${pma_tmp}/pma.tar.gz" "https://www.phpmyadmin.net/downloads/phpMyAdmin-latest-english.tar.gz" && \
       curl -fsSL -o "${pma_tmp}/pma.tar.gz.sha256" "https://www.phpmyadmin.net/downloads/phpMyAdmin-latest-english.tar.gz.sha256"; then
      expected_sha="$(awk '{print $1}' "${pma_tmp}/pma.tar.gz.sha256")"
      if [[ -n "$expected_sha" ]] && echo "${expected_sha}  ${pma_tmp}/pma.tar.gz" | sha256sum -c - >/dev/null 2>&1; then
        rm -rf "$PMA_DIR"
        mkdir -p "$PMA_DIR"
        tar -xzf "${pma_tmp}/pma.tar.gz" -C "$PMA_DIR" --strip-components=1
      else
        echo "WARNING: phpMyAdmin checksum verification failed; skipping install."
      fi
    fi
    rm -rf "$pma_tmp"
  ) &
  dl_pids+=($!)
fi

if [[ ! -f "/var/lib/nuvra/cache/wordpress-unpacked/wp-settings.php" ]]; then
  (
    wp_tmp="$(mktemp -d)"
    if curl -fsSL -o "${wp_tmp}/wordpress-latest.tar.gz" "https://wordpress.org/latest.tar.gz"; then
      mkdir -p "${wp_tmp}/unpacked"
      if tar -xzf "${wp_tmp}/wordpress-latest.tar.gz" --strip-components=1 -C "${wp_tmp}/unpacked"; then
        mv "${wp_tmp}/wordpress-latest.tar.gz" /var/lib/nuvra/cache/wordpress-latest.tar.gz
        rm -rf /var/lib/nuvra/cache/wordpress-unpacked
        mv "${wp_tmp}/unpacked" /var/lib/nuvra/cache/wordpress-unpacked
      fi
    fi
    rm -rf "$wp_tmp"
  ) &
  dl_pids+=($!)
fi

NODE_ARCH=""
case "$ARCH" in
  x86_64|amd64) NODE_ARCH="linux-x64" ;;
  aarch64|arm64) NODE_ARCH="linux-arm64" ;;
esac

if [[ -n "$NODE_ARCH" ]]; then
  mkdir -p /usr/local/nuvra-node
  for node_major in 20 22 24; do
    if [[ ! -x "/usr/local/nuvra-node/${node_major}/bin/node" ]]; then
      (
        echo "Downloading Node.js v${node_major} (${NODE_ARCH}) in background..."
        node_tar="$(curl -fsSL "https://nodejs.org/dist/latest-v${node_major}.x/SHASUMS256.txt" 2>/dev/null | awk "/${NODE_ARCH}\\.tar\\.xz\$/ {print \$2; exit}")" || true
        if [[ -n "$node_tar" ]]; then
          node_tmp="$(mktemp -d)"
          if curl -fsSL -o "${node_tmp}/${node_tar}" "https://nodejs.org/dist/latest-v${node_major}.x/${node_tar}"; then
            rm -rf "/usr/local/nuvra-node/${node_major}"
            mkdir -p "/usr/local/nuvra-node/${node_major}"
            tar -xJf "${node_tmp}/${node_tar}" -C "/usr/local/nuvra-node/${node_major}" --strip-components=1
          fi
          rm -rf "$node_tmp"
        fi
        if [[ -x "/usr/local/nuvra-node/${node_major}/bin/node" ]]; then
          ln -sf "/usr/local/nuvra-node/${node_major}/bin/node" "/usr/local/bin/node-${node_major}"
          ln -sf "/usr/local/nuvra-node/${node_major}/bin/npm" "/usr/local/bin/npm-${node_major}"
        fi
      ) &
      dl_pids+=($!)
    else
      ln -sf "/usr/local/nuvra-node/${node_major}/bin/node" "/usr/local/bin/node-${node_major}"
      ln -sf "/usr/local/nuvra-node/${node_major}/bin/npm" "/usr/local/bin/npm-${node_major}"
    fi
  done
fi

if [[ "$NUVRA_FROM_SOURCE" != "1" ]] && [[ "$ARCH" == "x86_64" || "$ARCH" == "amd64" ]]; then
  NUVRA_BIN_TMP="$(mktemp -d)"
  if [[ "$NUVRA_VERSION" == "latest" ]]; then
    archive_url="${REPO_URL}/releases/latest/download/nuvra-linux-x86_64.tar.gz"
    sha_url="${REPO_URL}/releases/latest/download/nuvra-linux-x86_64.tar.gz.sha256"
  else
    archive_url="${REPO_URL}/releases/download/${NUVRA_VERSION}/nuvra-linux-x86_64.tar.gz"
    sha_url="${REPO_URL}/releases/download/${NUVRA_VERSION}/nuvra-linux-x86_64.tar.gz.sha256"
  fi
  (
    curl -fsSL -o "${NUVRA_BIN_TMP}/nuvra-linux-x86_64.tar.gz" "$archive_url" && \
    (curl -fsSL -o "${NUVRA_BIN_TMP}/nuvra-linux-x86_64.tar.gz.sha256" "$sha_url" || true)
  ) &
  dl_pids+=($!)
fi

BASE_PKGS=(
  ca-certificates curl git tar unzip xz-utils gnupg2 lsb-release software-properties-common
  nginx mariadb-server redis-server varnish vsftpd
  nodejs npm python3 python3-venv python3-pip
  ufw rclone certbot python3-certbot-nginx
)

# Add Multi-Python & Multi-PHP repositories without redundant apt-get updates
if [[ -f /etc/os-release ]]; then
  . /etc/os-release
  if [[ "${ID:-}" == "ubuntu" ]]; then
    if ! ls /etc/apt/sources.list.d/*deadsnakes* >/dev/null 2>&1; then
      add-apt-repository -n -y ppa:deadsnakes/ppa || true
    fi
    if ! ls /etc/apt/sources.list.d/*ondrej*php* >/dev/null 2>&1; then
      add-apt-repository -n -y ppa:ondrej/php || true
    fi
  elif [[ "${ID:-}" == "debian" ]]; then
    if [[ ! -f /etc/apt/sources.list.d/sury-php.list ]]; then
      mkdir -p /etc/apt/keyrings
      curl -fsSL https://packages.sury.org/php/apt.gpg -o /etc/apt/keyrings/sury-php.gpg || true
      echo "deb [signed-by=/etc/apt/keyrings/sury-php.gpg] https://packages.sury.org/php/ $(lsb_release -sc) main" > /etc/apt/sources.list.d/sury-php.list
    fi
  fi
fi

# Check if any base, Python (3.12-3.14), or PHP (8.2-8.6) packages are missing
need_install=0
for pkg in "${BASE_PKGS[@]}"; do
  if ! dpkg -s "$pkg" >/dev/null 2>&1; then
    need_install=1
    break
  fi
done
if (( need_install == 0 )); then
  for py_ver in 3.12 3.13 3.14; do
    dpkg -s "python${py_ver}" >/dev/null 2>&1 || { need_install=1; break; }
  done
fi
if (( need_install == 0 )); then
  for php_ver in 8.2 8.3 8.4 8.5 8.6; do
    dpkg -s "php${php_ver}-fpm" >/dev/null 2>&1 || { need_install=1; break; }
  done
fi

# Run ONE single apt-get update and ONE single apt-get install for all packages
if (( need_install == 1 )); then
  apt-get update -y || true
  all_pkgs=()
  for pkg in "${BASE_PKGS[@]}"; do
    dpkg -s "$pkg" >/dev/null 2>&1 || all_pkgs+=("$pkg")
  done
  for py_ver in 3.12 3.13 3.14; do
    if ! dpkg -s "python${py_ver}" >/dev/null 2>&1 && apt-cache show "python${py_ver}" >/dev/null 2>&1; then
      all_pkgs+=("python${py_ver}" "python${py_ver}-venv")
    fi
  done
  for php_ver in 8.2 8.3 8.4 8.5 8.6; do
    if ! dpkg -s "php${php_ver}-fpm" >/dev/null 2>&1 && apt-cache show "php${php_ver}-fpm" >/dev/null 2>&1; then
      for ext in fpm mysql curl gd mbstring xml zip intl bcmath redis; do
        pkg="php${php_ver}-${ext}"
        if apt-cache show "$pkg" >/dev/null 2>&1; then
          all_pkgs+=("$pkg")
        fi
      done
    fi
  done
  if (( ${#all_pkgs[@]} > 0 )); then
    echo "Installing all server & runtime packages in a single pass (${#all_pkgs[@]} packages)..."
    apt-get install -y -o Dpkg::Use-Pty=0 --no-install-recommends "${all_pkgs[@]}"
  fi
fi

# Wait for parallel background downloads to complete
for pid in "${dl_pids[@]}"; do
  wait "$pid" || true
done

install_from_release() {
  if [[ "$NUVRA_FROM_SOURCE" == "1" ]] || [[ -z "$NUVRA_BIN_TMP" ]]; then
    return 1
  fi
  if [[ ! -s "${NUVRA_BIN_TMP}/nuvra-linux-x86_64.tar.gz" ]]; then
    echo "Prebuilt release download unavailable; falling back to source build."
    rm -rf "$NUVRA_BIN_TMP"
    return 1
  fi

  if [[ -s "${NUVRA_BIN_TMP}/nuvra-linux-x86_64.tar.gz.sha256" ]]; then
    (cd "$NUVRA_BIN_TMP" && sha256sum -c nuvra-linux-x86_64.tar.gz.sha256)
  fi

  systemctl stop nuvra-server nuvra-agent 2>/dev/null || true
  tar -xzf "${NUVRA_BIN_TMP}/nuvra-linux-x86_64.tar.gz" -C /usr/local/bin nuvra-server nuvra-agent nuvractl
  chmod 0755 /usr/local/bin/nuvra-server /usr/local/bin/nuvra-agent /usr/local/bin/nuvractl
  rm -rf "$NUVRA_BIN_TMP"
  echo "Installed prebuilt NUVRA binaries."
  return 0
}

install_from_source() {
  local src_dir="."

  if [[ ! -f "./Cargo.toml" ]]; then
    src_dir="/opt/nuvra-src"
    if [[ -d "${src_dir}/.git" ]]; then
      echo "Updating cached NUVRA source in ${src_dir}..."
      git -C "$src_dir" fetch --depth 1 origin main
      git -C "$src_dir" reset --hard origin/main
    else
      echo "Cloning NUVRA source into ${src_dir}..."
      git clone --depth 1 "${REPO_URL}.git" "$src_dir"
    fi
  fi

  if ! command -v cargo &>/dev/null; then
    curl https://sh.rustup.rs -sSf | sh -s -- -y
    export PATH="/root/.cargo/bin:${PATH}"
  fi

  (
    cd "$src_dir"
    if [[ -x "/usr/local/nuvra-node/22/bin/npm" ]]; then
      export PATH="/usr/local/nuvra-node/22/bin:${PATH}"
    fi
    if [[ -d "./frontend" ]]; then
      (cd frontend && npm install --no-audit --no-fund && npm run build)
    fi
    cargo build --release --workspace

    systemctl stop nuvra-server nuvra-agent 2>/dev/null || true
    install -m 0755 ./target/release/nuvra-server /usr/local/bin/nuvra-server
    install -m 0755 ./target/release/nuvra-agent /usr/local/bin/nuvra-agent
    install -m 0755 ./target/release/nuvractl /usr/local/bin/nuvractl
  )
}

if ! install_from_release; then
  install_from_source
fi

# Enable core LEMP + FTP services
if [[ ! -f /etc/nginx/conf.d/nuvra-limits.conf ]]; then
  echo "client_max_body_size 128M;" > /etc/nginx/conf.d/nuvra-limits.conf
fi
if [[ -f /etc/vsftpd.conf ]]; then
  sed -i 's/^#\?local_enable=.*/local_enable=YES/' /etc/vsftpd.conf
  sed -i 's/^#\?write_enable=.*/write_enable=YES/' /etc/vsftpd.conf
  sed -i 's/^#\?chroot_local_user=.*/chroot_local_user=YES/' /etc/vsftpd.conf
  grep -q '^allow_writeable_chroot=' /etc/vsftpd.conf || echo 'allow_writeable_chroot=YES' >> /etc/vsftpd.conf
fi
systemctl enable --now mariadb nginx redis-server varnish vsftpd || true

# Safe MariaDB InnoDB performance tuning scaled to server RAM (applied once)
if [[ -d /etc/mysql/mariadb.conf.d ]] && [[ ! -f /etc/mysql/mariadb.conf.d/99-nuvra-perf.cnf ]]; then
  total_mb="$(awk '/MemTotal/ {printf "%d", $2/1024}' /proc/meminfo 2>/dev/null || echo 1024)"
  pool_mb=$(( total_mb / 4 ))
  (( pool_mb < 128 )) && pool_mb=128
  (( pool_mb > 2048 )) && pool_mb=2048
  cat <<EOF > /etc/mysql/mariadb.conf.d/99-nuvra-perf.cnf
[mysqld]
innodb_buffer_pool_size = ${pool_mb}M
innodb_flush_log_at_trx_commit = 2
innodb_flush_method = O_DIRECT
tmp_table_size = 64M
max_heap_table_size = 64M
EOF
  systemctl restart mariadb || true
fi
for fpm in /lib/systemd/system/php*-fpm.service /usr/lib/systemd/system/php*-fpm.service; do
  [[ -e "$fpm" ]] && systemctl enable --now "$(basename "$fpm")" || true
done

# Install & configure phpMyAdmin on internal 127.0.0.1:8449 (proxied by nuvra-server at /phpmyadmin/)
PMA_DIR="/usr/share/nuvra-phpmyadmin"
if [[ ! -f "${PMA_DIR}/index.php" ]]; then
  echo "Installing phpMyAdmin..."
  pma_tmp="$(mktemp -d)"
  if curl -fsSL -o "${pma_tmp}/pma.tar.gz" "https://www.phpmyadmin.net/downloads/phpMyAdmin-latest-english.tar.gz"; then
    rm -rf "$PMA_DIR"
    mkdir -p "$PMA_DIR"
    tar -xzf "${pma_tmp}/pma.tar.gz" -C "$PMA_DIR" --strip-components=1
  fi
  rm -rf "$pma_tmp"
fi

if [[ -f "${PMA_DIR}/index.php" ]]; then
  mkdir -p "${PMA_DIR}/tmp"
  chown -R www-data:www-data "${PMA_DIR}/tmp"
  chmod 0770 "${PMA_DIR}/tmp"
  pma_secret="$(tr -dc 'a-zA-Z0-9' </dev/urandom | head -c 32 || echo 'nuvraphpmyadminsecretkey1234567890')"
  cat <<EOF > "${PMA_DIR}/config.inc.php"
<?php
\$cfg['blowfish_secret'] = '${pma_secret}';
\$i = 0;
\$i++;
\$cfg['Servers'][\$i]['auth_type'] = 'signon';
\$cfg['Servers'][\$i]['SignonSession'] = 'NuvraSignonSession';
\$cfg['Servers'][\$i]['SignonURL'] = '/phpmyadmin/';
\$cfg['Servers'][\$i]['host'] = '127.0.0.1';
\$cfg['Servers'][\$i]['compress'] = false;
\$cfg['Servers'][\$i]['AllowNoPassword'] = false;
\$cfg['PmaAbsoluteUri'] = '/phpmyadmin/';
\$cfg['AllowUserDropDatabase'] = true;
\$cfg['TempDir'] = '${PMA_DIR}/tmp';
EOF

  cat <<'EOF' > "${PMA_DIR}/nuvra-sso.php"
<?php
$user = $_SERVER['HTTP_X_NUVRA_SSO_USER'] ?? '';
$pass = $_SERVER['HTTP_X_NUVRA_SSO_PASS'] ?? '';
$db   = $_SERVER['HTTP_X_NUVRA_SSO_DB'] ?? '';
if ($user === '' || $pass === '') {
    http_response_code(401);
    echo 'Unauthorized';
    exit;
}
ini_set('session.use_cookies', '1');
session_name('NuvraSignonSession');
session_set_cookie_params([
    'path' => '/phpmyadmin',
    'httponly' => true,
    'samesite' => 'Lax',
]);
session_start();
$_SESSION['PMA_single_signon_user'] = $user;
$_SESSION['PMA_single_signon_password'] = $pass;
$_SESSION['PMA_single_signon_host'] = '127.0.0.1';
session_write_close();
$target = '/phpmyadmin/index.php';
if ($db !== '') {
    $target .= '?route=/database/structure&db=' . rawurlencode($db);
}
header('Location: ' . $target, true, 302);
exit;
EOF

  pma_sock=""
  for _attempt in 1 2 3 4 5; do
    for v in 8.6 8.5 8.4 8.3 8.2; do
      if [[ -S "/run/php/php${v}-fpm.sock" ]]; then
        pma_sock="/run/php/php${v}-fpm.sock"
        break 2
      fi
    done
    sleep 0.5
  done
  if [[ -n "$pma_sock" ]]; then
    cat <<EOF > /etc/nginx/conf.d/nuvra-phpmyadmin.conf
server {
  listen 127.0.0.1:8449;
  server_name localhost;
  root ${PMA_DIR};
  index index.php;
  client_max_body_size 128M;

  location / {
    try_files \$uri \$uri/ /index.php?\$args;
  }

  location ~ \.php\$ {
    include fastcgi_params;
    fastcgi_param SCRIPT_FILENAME \$document_root\$fastcgi_script_name;
    fastcgi_param PHP_VALUE "upload_max_filesize=128M \n post_max_size=128M \n memory_limit=512M \n max_execution_time=600 \n max_input_time=600";
    fastcgi_buffers 16 16k;
    fastcgi_buffer_size 32k;
    fastcgi_read_timeout 600;
    fastcgi_pass unix:${pma_sock};
  }
}
EOF
    nginx -t && systemctl reload nginx || true
  fi
fi

cat <<'EOF' > /etc/systemd/system/nuvra-agent.service
[Unit]
Description=NUVRA Privileged System Agent
After=network.target

[Service]
Type=simple
Environment=NUVRA_MODE=linux
Environment=NUVRA_DATA_DIR=/var/lib/nuvra
ExecStart=/usr/local/bin/nuvra-agent
Restart=always

[Install]
WantedBy=multi-user.target
EOF

cat <<'EOF' > /etc/systemd/system/nuvra-server.service
[Unit]
Description=NUVRA Control Panel Web Server
After=network.target mariadb.service nginx.service nuvra-agent.service

[Service]
Type=simple
Environment=NUVRA_MODE=linux
Environment=NUVRA_PORT=8443
Environment=NUVRA_DATA_DIR=/var/lib/nuvra
ExecStart=/usr/local/bin/nuvra-server
Restart=always

[Install]
WantedBy=multi-user.target
EOF

systemctl daemon-reload
systemctl enable --now nuvra-agent nuvra-server

# Allow panel & web ports if UFW is already active
if command -v ufw &>/dev/null && ufw status | grep -q "Status: active"; then
  ufw allow 22/tcp >/dev/null 2>&1 || true
  ufw allow 80/tcp >/dev/null 2>&1 || true
  ufw allow 443/tcp >/dev/null 2>&1 || true
  ufw allow 8443/tcp >/dev/null 2>&1 || true
fi

# Verify NUVRA server responds healthy right after installation
panel_ok=0
for _i in $(seq 1 20); do
  if curl -fsS http://127.0.0.1:8443/api/health >/dev/null 2>&1; then
    panel_ok=1
    break
  fi
  sleep 0.5
done

if (( panel_ok != 1 )); then
  echo "ERROR: nuvra-server failed health check on port 8443!"
  journalctl -u nuvra-server -n 30 --no-pager || true
  exit 1
fi

echo "=== NUVRA Installed & Verified Successfully! ==="
echo "Panel URL: http://$(hostname -I | awk '{print $1}'):8443"
echo "Open the Panel URL in your browser to create your Administrator account."
