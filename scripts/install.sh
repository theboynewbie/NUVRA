#!/usr/bin/env bash
set -euo pipefail

echo "=== NUVRA Server Control Panel Installer (Ubuntu/Debian) ==="

if [[ $EUID -ne 0 ]]; then
  echo "Please run as root (sudo bash install.sh)"
  exit 1
fi

export DEBIAN_FRONTEND=noninteractive
apt-get update -y
apt-get install -y \
  nginx mariadb-server redis-server \
  php-fpm php-mysql php-curl php-gd php-mbstring php-xml php-zip php-intl php-bcmath \
  nodejs npm python3 python3-venv python3-pip \
  ufw rclone certbot python3-certbot-nginx curl unzip

# Install WP-CLI for automated WordPress core install
if ! command -v wp &>/dev/null; then
  curl -sSL -o /usr/local/bin/wp https://raw.githubusercontent.com/wp-cli/builds/gh-pages/phar/wp-cli.phar
  chmod +x /usr/local/bin/wp
fi

mkdir -p /var/lib/nuvra /run/nuvra /etc/nginx/sites-enabled /etc/varnish/sites

# Build from source whenever Cargo.toml is present so upgrades always compile latest code
if [[ -f "./Cargo.toml" ]]; then
  if ! command -v cargo &>/dev/null; then
    curl https://sh.rustup.rs -sSf | sh -s -- -y
    export PATH="/root/.cargo/bin:${PATH}"
  fi
  if [[ -d "./frontend" ]]; then
    (cd frontend && npm install && npm run build)
  fi
  cargo build --release --workspace
fi

# Stop running services before replacing binaries
systemctl stop nuvra-server nuvra-agent 2>/dev/null || true

install -m 0755 ./target/release/nuvra-server /usr/local/bin/nuvra-server
install -m 0755 ./target/release/nuvra-agent /usr/local/bin/nuvra-agent
install -m 0755 ./target/release/nuvractl /usr/local/bin/nuvractl

# Enable core LEMP services
systemctl enable --now mariadb nginx redis-server || true
for fpm in /lib/systemd/system/php*-fpm.service; do
  [[ -e "$fpm" ]] && systemctl enable --now "$(basename "$fpm")" || true
done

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

echo "=== NUVRA Installed Successfully! ==="
echo "Panel URL: http://$(hostname -I | awk '{print $1}'):8443"
echo "Open the Panel URL in your browser to create your Administrator account."
