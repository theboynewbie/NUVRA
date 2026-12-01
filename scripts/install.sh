#!/usr/bin/env bash
set -euo pipefail

echo "=== NUVRA Server Control Panel Installer ==="

if [[ $EUID -ne 0 ]]; then
  echo "Please run as root (sudo bash install.sh)"
  exit 1
fi

apt-get update -y
apt-get install -y nginx ufw rclone certbot python3-certbot-nginx curl unzip

id -u nuvra &>/dev/null || useradd -r -s /usr/sbin/nologin -d /var/lib/nuvra nuvra
mkdir -p /var/lib/nuvra /run/nuvra /etc/nginx/sites-enabled /etc/varnish/sites
chown -R nuvra:nuvra /var/lib/nuvra

if [[ -f "./target/release/nuvra-server" ]]; then
  install -m 0755 ./target/release/nuvra-server /usr/local/bin/nuvra-server
  install -m 0755 ./target/release/nuvra-agent /usr/local/bin/nuvra-agent
  install -m 0755 ./target/release/nuvractl /usr/local/bin/nuvractl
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
After=network.target nuvra-agent.service

[Service]
Type=simple
User=nuvra
Group=nuvra
Environment=NUVRA_PORT=8443
Environment=NUVRA_DATA_DIR=/var/lib/nuvra
ExecStart=/usr/local/bin/nuvra-server
Restart=always

[Install]
WantedBy=multi-user.target
EOF

systemctl daemon-reload
systemctl enable --now nuvra-agent nuvra-server

echo "NUVRA installed! Access http://<SERVER_IP>:8443 (default: admin / nuvra1234)"
