#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
SCRIPT_NAME=$(basename -- "$0")

SOURCE_CONFIG="$SCRIPT_DIR/biblizap.fail2ban.conf"
TARGET_CONFIG="/etc/fail2ban/jail.d/biblizap.conf"
FILTER_DIR="/etc/fail2ban/filter.d"
NGINX_ACCESS_LOG="/var/log/nginx/biblizap_access.log"
NGINX_ERROR_LOG="/var/log/nginx/biblizap_error.log"

usage() {
	cat <<EOF
Usage: $SCRIPT_NAME

Install or update the BibliZap fail2ban jails ($TARGET_CONFIG).
EOF
}

while [ "$#" -gt 0 ]; do
	case "$1" in
		-h|--help)
			usage
			exit 0
			;;
		*)
			echo "Unknown argument: $1" >&2
			usage >&2
			exit 1
			;;
	esac
done

if [ "$(id -u)" -ne 0 ]; then
	echo "This installer must be run as root (or via sudo)." >&2
	exit 1
fi

if ! command -v fail2ban-client >/dev/null 2>&1; then
	echo "fail2ban-client is required but not installed (e.g. sudo apt install fail2ban python3-systemd)." >&2
	exit 1
fi

if ! command -v systemctl >/dev/null 2>&1; then
	echo "systemd is required to reload fail2ban." >&2
	exit 1
fi

if [ ! -f "$SOURCE_CONFIG" ]; then
	echo "Fail2ban jail config not found at '$SOURCE_CONFIG'." >&2
	exit 1
fi

for filter_name in nginx-limit-req nginx-botsearch; do
	if [ ! -f "$FILTER_DIR/$filter_name.conf" ]; then
		echo "Required fail2ban filter not found: $FILTER_DIR/$filter_name.conf" >&2
		exit 1
	fi
done

for log_file in "$NGINX_ERROR_LOG" "$NGINX_ACCESS_LOG"; do
	if [ ! -f "$log_file" ]; then
		echo "Expected Nginx log file not found: $log_file" >&2
		echo "Install and reload the BibliZap Nginx configuration first (sudo $SCRIPT_DIR/install-nginx.sh)." >&2
		exit 1
	fi
done

backup_config=$(mktemp)
had_config=false

cleanup() {
	rm -f "$backup_config"
}
trap cleanup EXIT

if [ -e "$TARGET_CONFIG" ]; then
	had_config=true
	cp -a "$TARGET_CONFIG" "$backup_config"
fi

rollback() {
	if [ "$had_config" = true ]; then
		cp -a "$backup_config" "$TARGET_CONFIG"
	else
		rm -f "$TARGET_CONFIG"
	fi
}

install -d -m 0755 /etc/fail2ban/jail.d
install -m 0644 "$SOURCE_CONFIG" "$TARGET_CONFIG"

if ! fail2ban-client -t; then
	echo "fail2ban configuration test failed; restoring previous configuration." >&2
	rollback
	exit 1
fi

if systemctl is-active --quiet fail2ban; then
	systemctl reload fail2ban
else
	systemctl enable --now fail2ban
fi

sleep 1
if systemctl is-active --quiet fail2ban; then
	echo "Fail2ban jails installed and active at $TARGET_CONFIG."
	fail2ban-client status biblizap-limit-req
	fail2ban-client status biblizap-botsearch
else
	echo "fail2ban did not remain active." >&2
	systemctl status --no-pager fail2ban >&2 || true
	exit 1
fi
