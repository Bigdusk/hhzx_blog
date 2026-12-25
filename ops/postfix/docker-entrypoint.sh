#!/bin/sh
# Built-in inbound Postfix gateway for Hhzx Blog.
#
# All mail-facing settings are owned by the Rust backend (admin UI -> k_v -> shared runtime JSON).
# This container waits for that file, renders Postfix configuration from it, validates domains and
# recipients against the live MySQL mailbox directory, and hot-reloads when the admin saves changes.
# External mail arrives with opportunistic/mandatory STARTTLS on port 25 and is relayed only to the
# private Hhzx inbound SMTP service (api:2525); Postfix never relays to arbitrary external domains.
set -eu

fail() {
  echo "postfix-entrypoint: $*" >&2
  exit 1
}

: "${MYSQL_HOST:?MYSQL_HOST is required}"
: "${MYSQL_USER:?MYSQL_USER is required}"
: "${MYSQL_PASSWORD:?MYSQL_PASSWORD is required}"
MYSQL_PORT="${MYSQL_PORT:-3306}"
MYSQL_DB="${MYSQL_DB:-hhzx_blog}"
RELAY_HOST="${RELAY_HOST:-api}"
RUNTIME_FILE="${MTA_RUNTIME_FILE:-/mta-runtime/runtime.json}"
TLS_DIR="/etc/postfix/tls"
SQL_DIR="/etc/postfix/sql"

case "$MYSQL_PORT" in ''|*[!0-9]*) fail "MYSQL_PORT must be numeric" ;; esac
case "$RELAY_HOST" in ''|*[!A-Za-z0-9.-]*) fail "RELAY_HOST must be a hostname" ;; esac

mkdir -p "$TLS_DIR" "$SQL_DIR"
postconf -F '*/*/chroot = n' >/dev/null

write_mysql_map() {
  map_name="$1"
  map_query="$2"
  map_path="${SQL_DIR}/${map_name}.cf"
  {
    printf 'user = %s\n' "$MYSQL_USER"
    printf 'password = %s\n' "$MYSQL_PASSWORD"
    printf 'hosts = %s:%s\n' "$MYSQL_HOST" "$MYSQL_PORT"
    printf 'dbname = %s\n' "$MYSQL_DB"
    printf 'query = %s\n' "$map_query"
  } > "$map_path"
  chgrp postfix "$map_path" 2>/dev/null || true
  chmod 640 "$map_path"
}

# Domain and exact-recipient validation are dynamic MySQL lookups, so changes made in the admin UI
# (new mailboxes, disabled mailboxes, extra domains) take effect immediately without an MTA reload.
write_mysql_map relay_domains \
  "SELECT domain FROM mailboxes WHERE domain = '%s' AND status = 'active' LIMIT 1"
write_mysql_map relay_recipients \
  "SELECT address FROM mailboxes WHERE address = '%s' AND status = 'active' LIMIT 1"
chmod 750 "$SQL_DIR"

# Static Postfix defaults. Values controlled from the admin console are applied by apply_runtime().
cat > /etc/postfix/main.cf <<'EOF'
compatibility_level = 3.7
mydomain = $myhostname
myorigin = $myhostname
mydestination = localhost
inet_interfaces = all
inet_protocols = ipv4
mynetworks = 127.0.0.0/8
append_dot_mydomain = no
biff = no
mailbox_size_limit = 0
header_size_limit = 262144

# Logs go to the container stdout (`docker compose logs postfix`).
maillog_file = /dev/stdout
maillog_file_permissions = 0644

# STARTTLS certificate paths; the certificate/key pair itself is managed by the admin console
# (or generated as a self-signed fallback for the configured hostname).
smtpd_tls_cert_file = /etc/postfix/tls/cert.pem
smtpd_tls_key_file = /etc/postfix/tls/key.pem
smtpd_tls_protocols = >=TLSv1.2
smtpd_tls_mandatory_protocols = >=TLSv1.2
smtpd_tls_exclude_ciphers = aNULL, eNULL, MD5, RC4, 3DES, EXPORT, DES, IDEA, SEED
smtpd_tls_loglevel = 1

smtpd_helo_required = yes
disable_vrfy_command = yes
strict_rfc821_envelopes = no
smtpd_client_connection_count_limit = 20
smtpd_client_message_rate_limit = 120
smtpd_client_recipient_rate_limit = 300
anvil_rate_time_unit = 60s

# Never relay to arbitrary destinations. Domains and recipients are checked against mailboxes.
smtpd_reject_unlisted_recipient = yes
relay_domains = mysql:/etc/postfix/sql/relay_domains.cf
relay_recipient_maps = mysql:/etc/postfix/sql/relay_recipients.cf
transport_maps = mysql:/etc/postfix/sql/transport.cf
relayhost =
EOF

apply_runtime() {
  runtime_json="$1"
  if ! jq -e '
      .version == 1
      and (.enabled | type == "boolean")
      and (.hostname | type == "string")
      and (.max_message_mb | type == "number")
      and (.max_recipients | type == "number")
      and (.timeout_secs | type == "number")
      and (.tls_mode | type == "string")
      and (.relay_port | type == "number")
    ' "$runtime_json" >/dev/null 2>&1; then
    echo "postfix-entrypoint: invalid runtime settings JSON from backend" >&2
    return 1
  fi

  enabled="$(jq -r '.enabled' "$runtime_json")"
  hostname="$(jq -r '.hostname' "$runtime_json")"
  max_message_mb="$(jq -r '.max_message_mb' "$runtime_json")"
  max_recipients="$(jq -r '.max_recipients' "$runtime_json")"
  timeout_secs="$(jq -r '.timeout_secs' "$runtime_json")"
  tls_mode="$(jq -r '.tls_mode' "$runtime_json")"
  relay_port="$(jq -r '.relay_port' "$runtime_json")"

  case "$hostname" in
    ""|*[!A-Za-z0-9.-]*|.*|*.) echo "postfix-entrypoint: invalid runtime hostname" >&2; return 1 ;;
  esac
  case "${max_message_mb}${max_recipients}${timeout_secs}${relay_port}" in
    ""|*[!0-9]*) echo "postfix-entrypoint: invalid numeric runtime setting" >&2; return 1 ;;
  esac
  if [ "$max_message_mb" -lt 1 ] || [ "$max_message_mb" -gt 50 ] \
    || [ "$max_recipients" -lt 1 ] || [ "$max_recipients" -gt 100 ] \
    || [ "$timeout_secs" -lt 10 ] || [ "$timeout_secs" -gt 300 ] \
    || [ "$relay_port" -lt 1 ] || [ "$relay_port" -gt 65535 ]; then
    echo "postfix-entrypoint: runtime setting outside supported range" >&2
    return 1
  fi
  case "$tls_mode" in
    opportunistic|mandatory|disabled) ;;
    *) echo "postfix-entrypoint: invalid TLS mode" >&2; return 1 ;;
  esac

  # Certificate and private key are supplied by the backend when configured there. With no
  # uploaded pair, generate a self-signed certificate for the admin-configured hostname.
  cert_tmp="/tmp/hhzx-mta-cert.pem"
  key_tmp="/tmp/hhzx-mta-key.pem"
  if [ "$tls_mode" = "disabled" ]; then
    rm -f "$TLS_DIR/cert.pem" "$TLS_DIR/key.pem" "$TLS_DIR/auto-hostname"
    tls_level="none"
  else
    jq -r '.tls_cert_pem // empty' "$runtime_json" > "$cert_tmp"
    jq -r '.tls_key_pem // empty' "$runtime_json" > "$key_tmp"
    if [ -s "$cert_tmp" ] && [ -s "$key_tmp" ]; then
      if ! cmp -s "$cert_tmp" "$TLS_DIR/cert.pem" || ! cmp -s "$key_tmp" "$TLS_DIR/key.pem"; then
        install -m 644 "$cert_tmp" "$TLS_DIR/cert.pem"
        install -m 640 "$key_tmp" "$TLS_DIR/key.pem"
        rm -f "$TLS_DIR/auto-hostname"
      fi
      echo "postfix-entrypoint: using TLS certificate configured in the admin console" >&2
    elif [ ! -s "$TLS_DIR/cert.pem" ] || [ ! -s "$TLS_DIR/key.pem" ] \
      || [ "$(cat "$TLS_DIR/auto-hostname" 2>/dev/null || true)" != "$hostname" ]; then
      echo "postfix-entrypoint: no uploaded TLS pair; generating self-signed certificate for ${hostname}" >&2
      umask 077
      openssl req -x509 -nodes -newkey rsa:2048 -sha256 -days 3650 \
        -subj "/CN=${hostname}" \
        -addext "subjectAltName=DNS:${hostname}" \
        -keyout "$TLS_DIR/key.pem" -out "$TLS_DIR/cert.pem" >/dev/null 2>&1
      umask 022
      printf '%s\n' "$hostname" > "$TLS_DIR/auto-hostname"
    fi
    rm -f "$cert_tmp" "$key_tmp"
    chgrp postfix "$TLS_DIR/key.pem" "$TLS_DIR/cert.pem" 2>/dev/null || true
    chmod 640 "$TLS_DIR/key.pem"
    chmod 644 "$TLS_DIR/cert.pem"
    case "$tls_mode" in
      opportunistic) tls_level="may" ;;
      mandatory) tls_level="encrypt" ;;
    esac
  fi

  write_mysql_map transport \
    "SELECT 'smtp:[${RELAY_HOST}]:${relay_port}' FROM mailboxes WHERE domain = '%s' AND status = 'active' LIMIT 1"

  size_limit=$((max_message_mb * 1048576 - 8192))
  if [ "$size_limit" -lt 65536 ]; then
    size_limit=65536
  fi
  if [ "$enabled" = "true" ]; then
    restrictions="permit_mynetworks, reject_unauth_destination"
  else
    restrictions="permit_mynetworks, reject"
  fi

  postconf -e "myhostname = ${hostname}"
  postconf -e "message_size_limit = ${size_limit}"
  postconf -e "smtpd_timeout = ${timeout_secs}s"
  postconf -e "recipient_limit = ${max_recipients}"
  postconf -e "smtpd_recipient_limit = ${max_recipients}"
  postconf -e "smtpd_tls_security_level = ${tls_level}"
  postconf -e "smtpd_relay_restrictions = ${restrictions}"
  postconf -e "smtpd_recipient_restrictions = ${restrictions}"
  postconf -e "relayhost ="

  if ! postfix check >/dev/null 2>&1; then
    echo "postfix-entrypoint: postfix check rejected the generated configuration" >&2
    postfix check >&2 || true
    return 1
  fi
  return 0
}

echo "postfix-entrypoint: waiting for backend MTA settings at ${RUNTIME_FILE}" >&2
until [ -s "$RUNTIME_FILE" ] && apply_runtime "$RUNTIME_FILE"; do
  sleep 2
done
echo "postfix-entrypoint: applied backend MTA settings; starting Postfix" >&2

(
  last_hash="$(sha256sum "$RUNTIME_FILE" | cut -d' ' -f1)"
  while :; do
    sleep 2
    [ -s "$RUNTIME_FILE" ] || continue
    new_hash="$(sha256sum "$RUNTIME_FILE" | cut -d' ' -f1)" || continue
    [ "$new_hash" = "$last_hash" ] && continue
    if apply_runtime "$RUNTIME_FILE"; then
      last_hash="$new_hash"
      echo "postfix-entrypoint: backend settings changed; reloading Postfix" >&2
      postfix reload >/dev/null 2>&1 || true
    else
      echo "postfix-entrypoint: could not apply new backend settings; will retry" >&2
    fi
  done
) &

exec postfix start-fg
