#!/usr/bin/env bash
# Disposable Ubuntu guest only. Requires nuvractl and linux_roundtrip in PATH.
set -euo pipefail
[[ "$(hostname -s)" == nuvratest && "${NUVRA_TEST_VM:-}" == nuvratest && $EUID == 0 ]] || exit 64
export NUVRA_MODE=linux NUVRA_DATA_DIR=/var/lib/nuvra-test
trap 'echo "Failed at line $LINENO"' ERR
systemctl start mariadb nginx varnish
mkdir -p /var/lib/nuvra-test /var/lib/nuvra-ftp
python3 -m pyftpdlib -i 127.0.0.1 -p 2121 -w -d /var/lib/nuvra-ftp -u fixture -P fixture >/tmp/fixture.log 2>&1 &
ftp_pid=$!
trap 'kill "$ftp_pid" 2>/dev/null || true' EXIT
for i in {1..20}; do
  if ! kill -0 "$ftp_pid"; then tail /tmp/fixture.log; exit 1; fi
  if curl -fsS --user fixture:fixture ftp://127.0.0.1:2121/ >/dev/null 2>&1; then break; fi
  sleep 1
done
curl -fsS --user fixture:fixture ftp://127.0.0.1:2121/ >/dev/null
if [[ ! -d /home/nvrtest/htdocs ]]; then
  nuvractl site:add:static --domainName roundtrip.test --siteUser nvrtest --siteUserPassword "$(openssl rand -hex 20)"
fi
nginx -t
curl -fsS --retry 3 -H 'Host: roundtrip.test' http://127.0.0.1/ >/dev/null
echo HTTP_OK
n=0
for db in nvrone nvrtwo; do
  n=$((n+1))
  if ! mysql "$db" -e 'SELECT 1' >/dev/null 2>&1; then
    nuvractl db:add --domainName roundtrip.test --databaseName "$db" --databaseUserName "${db}app" --databaseUserPassword "$(openssl rand -hex 20)"
  fi
  mysql "$db" -e "CREATE TABLE IF NOT EXISTS samples(id INT); DELETE FROM samples; INSERT INTO samples VALUES ($n)"
done
tmp=$(mktemp -d)
nuvractl db:export --databaseName nvrone --file "$tmp/export.sql"
test -s "$tmp/export.sql"
before=$(sha256sum "$tmp/export.sql")
if nuvractl db:export --databaseName nvrone --file "$tmp/export.sql"; then exit 1; fi
test "$(sha256sum "$tmp/export.sql")" = "$before"
mysql nvrone -e "DELETE FROM samples"
nuvractl db:import --databaseName nvrone --file "$tmp/export.sql"
test "$(mysql -NB nvrone -e 'SELECT id FROM samples')" = 1
nuvractl db:backup --databaseName nvrone
echo CLI_OK
linux_roundtrip --ignored --nocapture
echo ROUNDTRIP_OK
for app in php python nodejs; do
  args=()
  case "$app" in
    php) args=(--phpVersion 8.3);;
    python) args=(--pythonVersion 3.12 --appPort 18002);;
    nodejs) args=(--nodejsVersion 18 --appPort 18003);;
  esac
  if [[ ! -d "/home/nvr$app/htdocs" ]]; then
    nuvractl "site:add:$app" --domainName "$app.test" --siteUser "nvr$app" --siteUserPassword "$(openssl rand -hex 20)" "${args[@]}"
  fi
  curl -fsS --retry 4 -H "Host: $app.test" http://127.0.0.1/ | grep -F "$app.test"
  echo "RUNTIME_OK=$app"
done

