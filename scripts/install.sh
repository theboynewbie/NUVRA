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
apt-get update -y
apt-get install -y --no-install-recommends \
  ca-certificates curl git tar unzip xz-utils gnupg2 lsb-release software-properties-common \
  nginx mariadb-server redis-server \
  nodejs npm python3 python3-venv python3-pip \
  ufw rclone certbot python3-certbot-nginx

# Install Multi-Python versions (3.12, 3.13, 3.14 where available)
if [[ -f /etc/os-release ]]; then
  . /etc/os-release
  if [[ "${ID:-}" == "ubuntu" ]]; then
    add-apt-repository -y ppa:deadsnakes/ppa || true
    apt-get update -y || true
  fi
fi

for py_ver in 3.12 3.13 3.14; do
  if apt-cache show "python${py_ver}" >/dev/null 2>&1; then
    echo "Installing Python ${py_ver}..."
    apt-get install -y --no-install-recommends "python${py_ver}" "python${py_ver}-venv" || true
  fi
done

# Configure Multi-PHP repository (Ubuntu: ppa:ondrej/php, Debian: packages.sury.org)
if [[ -f /etc/os-release ]]; then
  . /etc/os-release
  if [[ "${ID:-}" == "ubuntu" ]]; then
    add-apt-repository -y ppa:ondrej/php || true
    apt-get update -y || true
  elif [[ "${ID:-}" == "debian" ]]; then
    mkdir -p /etc/apt/keyrings
    curl -fsSL https://packages.sury.org/php/apt.gpg -o /etc/apt/keyrings/sury-php.gpg || true
    echo "deb [signed-by=/etc/apt/keyrings/sury-php.gpg] https://packages.sury.org/php/ $(lsb_release -sc) main" > /etc/apt/sources.list.d/sury-php.list
    apt-get update -y || true
  fi
fi

# Install Multi-PHP versions (8.2 through 8.6 where available)
for php_ver in 8.2 8.3 8.4 8.5 8.6; do
  if apt-cache show "php${php_ver}-fpm" >/dev/null 2>&1; then
    echo "Installing PHP ${php_ver} FPM & extensions..."
    apt-get install -y --no-install-recommends \
      "php${php_ver}-fpm" "php${php_ver}-mysql" "php${php_ver}-curl" \
      "php${php_ver}-gd" "php${php_ver}-mbstring" "php${php_ver}-xml" \
      "php${php_ver}-zip" "php${php_ver}-intl" "php${php_ver}-bcmath" || true
  fi
done

# Install WP-CLI for automated WordPress core install
if ! command -v wp &>/dev/null; then
  curl -sSL -o /usr/local/bin/wp https://raw.githubusercontent.com/wp-cli/builds/gh-pages/phar/wp-cli.phar
  chmod +x /usr/local/bin/wp
fi

# Install Multi-Node.js versions (20, 22, 24) into /usr/local/nuvra-node/<major>
NODE_ARCH=""
case "$ARCH" in
  x86_64|amd64) NODE_ARCH="linux-x64" ;;
  aarch64|arm64) NODE_ARCH="linux-arm64" ;;
esac

if [[ -n "$NODE_ARCH" ]]; then
  mkdir -p /usr/local/nuvra-node
  for node_major in 20 22 24; do
    if [[ ! -x "/usr/local/nuvra-node/${node_major}/bin/node" ]]; then
      echo "Installing Node.js v${node_major} (${NODE_ARCH})..."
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
    fi
    if [[ -x "/usr/local/nuvra-node/${node_major}/bin/node" ]]; then
      ln -sf "/usr/local/nuvra-node/${node_major}/bin/node" "/usr/local/bin/node-${node_major}"
      ln -sf "/usr/local/nuvra-node/${node_major}/bin/npm" "/usr/local/bin/npm-${node_major}"
    fi
  done
fi

mkdir -p /var/lib/nuvra /run/nuvra /etc/nginx/sites-enabled /etc/varnish/sites

install_from_release() {
  if [[ "$NUVRA_FROM_SOURCE" == "1" ]]; then
    return 1
  fi
  if [[ "$ARCH" != "x86_64" && "$ARCH" != "amd64" ]]; then
    echo "Prebuilt binary not available for architecture '${ARCH}'; falling back to source build."
    return 1
  fi

  local tmp_dir archive_url sha_url
  tmp_dir="$(mktemp -d)"
  trap 'rm -rf "$tmp_dir"' RETURN

  if [[ "$NUVRA_VERSION" == "latest" ]]; then
    archive_url="${REPO_URL}/releases/latest/download/nuvra-linux-x86_64.tar.gz"
    sha_url="${REPO_URL}/releases/latest/download/nuvra-linux-x86_64.tar.gz.sha256"
  else
    archive_url="${REPO_URL}/releases/download/${NUVRA_VERSION}/nuvra-linux-x86_64.tar.gz"
    sha_url="${REPO_URL}/releases/download/${NUVRA_VERSION}/nuvra-linux-x86_64.tar.gz.sha256"
  fi

  echo "Downloading prebuilt NUVRA binaries (${NUVRA_VERSION})..."
  if ! curl -fsSL -o "${tmp_dir}/nuvra-linux-x86_64.tar.gz" "$archive_url"; then
    echo "Prebuilt release download unavailable; falling back to source build."
    return 1
  fi

  if curl -fsSL -o "${tmp_dir}/nuvra-linux-x86_64.tar.gz.sha256" "$sha_url"; then
    (cd "$tmp_dir" && sha256sum -c nuvra-linux-x86_64.tar.gz.sha256)
  fi

  systemctl stop nuvra-server nuvra-agent 2>/dev/null || true
  tar -xzf "${tmp_dir}/nuvra-linux-x86_64.tar.gz" -C /usr/local/bin nuvra-server nuvra-agent nuvractl
  chmod 0755 /usr/local/bin/nuvra-server /usr/local/bin/nuvra-agent /usr/local/bin/nuvractl
  echo "Installed prebuilt NUVRA binaries."
  return 0
}

install_from_source() {
  local src_dir="."
  local cleanup_dir=""

  if [[ ! -f "./Cargo.toml" ]]; then
    cleanup_dir="$(mktemp -d)"
    src_dir="${cleanup_dir}/NUVRA"
    echo "Cloning NUVRA source into ${src_dir}..."
    git clone --depth 1 "${REPO_URL}.git" "$src_dir"
  fi

  if ! command -v cargo &>/dev/null; then
    curl https://sh.rustup.rs -sSf | sh -s -- -y
    export PATH="/root/.cargo/bin:${PATH}"
  fi

  (
    cd "$src_dir"
    if [[ -d "./frontend" ]]; then
      (cd frontend && npm install --no-audit --no-fund && npm run build)
    fi
    cargo build --release --workspace

    systemctl stop nuvra-server nuvra-agent 2>/dev/null || true
    install -m 0755 ./target/release/nuvra-server /usr/local/bin/nuvra-server
    install -m 0755 ./target/release/nuvra-agent /usr/local/bin/nuvra-agent
    install -m 0755 ./target/release/nuvractl /usr/local/bin/nuvractl
  )

  if [[ -n "$cleanup_dir" ]]; then
    rm -rf "$cleanup_dir"
  fi
}

if ! install_from_release; then
  install_from_source
fi

# Enable core LEMP services
systemctl enable --now mariadb nginx redis-server || true
for fpm in /lib/systemd/system/php*-fpm.service /usr/lib/systemd/system/php*-fpm.service; do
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
