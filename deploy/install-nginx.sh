#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
SCRIPT_NAME=$(basename -- "$0")

SOURCE_CONFIG="$SCRIPT_DIR/biblizap.nginx.conf"
BIBLIZAP_CONFIG="/etc/biblizap/biblizap.toml"
SITES_AVAILABLE_DIR="/etc/nginx/sites-available"
SITES_ENABLED_DIR="/etc/nginx/sites-enabled"
DEFAULT_DOMAIN="biblizap.org"
DEFAULT_BIND="127.0.0.1"
DEFAULT_PORT="35642"

DOMAIN="$DEFAULT_DOMAIN"
UPSTREAM=""

usage() {
	cat <<EOF
Usage: $SCRIPT_NAME [--domain DOMAIN] [--upstream HOST:PORT]

Install or update the BibliZap Nginx site configuration.

Options:
	--domain DOMAIN       Public domain name for server_name and Let's Encrypt paths
	                      (default: $DEFAULT_DOMAIN)
	--upstream HOST:PORT  Backend address passed to proxy_pass
	                      (default: read from $BIBLIZAP_CONFIG, else $DEFAULT_BIND:$DEFAULT_PORT)
	-h, --help            Show this help
EOF
}

while [ "$#" -gt 0 ]; do
	case "$1" in
		--domain)
			if [ "$#" -lt 2 ]; then
				echo "--domain requires a hostname" >&2
				exit 1
			fi
			DOMAIN="$2"
			shift 2
			;;
		--upstream)
			if [ "$#" -lt 2 ]; then
				echo "--upstream requires HOST:PORT" >&2
				exit 1
			fi
			UPSTREAM="$2"
			shift 2
			;;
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

if [[ ! "$DOMAIN" =~ ^[A-Za-z0-9.-]+$ ]] || [[ "$DOMAIN" == .* ]] || [[ "$DOMAIN" == *. ]] || [[ "$DOMAIN" == *..* ]]; then
	echo "Invalid domain name: '$DOMAIN'" >&2
	exit 1
fi

if [ "$(id -u)" -ne 0 ]; then
	echo "This installer must be run as root (or via sudo)." >&2
	exit 1
fi

if ! command -v nginx >/dev/null 2>&1; then
	echo "nginx is required but not installed." >&2
	exit 1
fi

if ! command -v systemctl >/dev/null 2>&1; then
	echo "systemd is required to reload nginx." >&2
	exit 1
fi

if [ ! -d "$SITES_AVAILABLE_DIR" ] || [ ! -d "$SITES_ENABLED_DIR" ]; then
	echo "Expected Debian/Ubuntu Nginx layout ($SITES_AVAILABLE_DIR and $SITES_ENABLED_DIR)." >&2
	echo "Copy $SOURCE_CONFIG manually into your Nginx configuration directory." >&2
	exit 1
fi

if [ ! -f "$SOURCE_CONFIG" ]; then
	echo "Nginx template not found at '$SOURCE_CONFIG'." >&2
	exit 1
fi

read_toml_value() {
	local key=$1
	local file=$2
	awk -v target_key="$key" '
		/^[[:space:]]*(#|$)/ { next }
		{
			line = $0
			sub(/[[:space:]]*#.*$/, "", line)
			if (match(line, "^[[:space:]]*" target_key "[[:space:]]*=[[:space:]]*")) {
				val = substr(line, RLENGTH + 1)
				gsub(/^[[:space:]]+|[[:space:]]+$/, "", val)
				gsub(/^["'\'']|["'\'']$/, "", val)
				print val
				exit
			}
		}
	' "$file"
}

resolve_upstream() {
	local bind="$DEFAULT_BIND"
	local port="$DEFAULT_PORT"

	if [ -r "$BIBLIZAP_CONFIG" ]; then
		local cfg_bind
		local cfg_port
		cfg_bind=$(read_toml_value "bind_address" "$BIBLIZAP_CONFIG" || true)
		cfg_port=$(read_toml_value "port" "$BIBLIZAP_CONFIG" || true)
		if [ -n "$cfg_bind" ]; then
			bind="$cfg_bind"
		fi
		if [ -n "$cfg_port" ]; then
			port="$cfg_port"
		fi
	fi

	case "$bind" in
		0.0.0.0)
			bind="127.0.0.1"
			;;
		"::"|"[::]")
			bind="[::1]"
			;;
		*:*)
			if [[ "$bind" != \[*\] ]]; then
				bind="[$bind]"
			fi
			;;
	esac

	printf '%s:%s' "$bind" "$port"
}

if [ -z "$UPSTREAM" ]; then
	UPSTREAM=$(resolve_upstream)
fi

if [[ ! "$UPSTREAM" =~ ^([A-Za-z0-9.-]+|\[[0-9A-Fa-f:]+\]):[0-9]+$ ]]; then
	echo "Invalid upstream address: '$UPSTREAM'" >&2
	exit 1
fi

check_cert_files() {
	local cert_domain=$1
	local cert_dir="/etc/letsencrypt/live/$cert_domain"
	local file
	for file in fullchain.pem chain.pem privkey.pem; do
		if [ ! -f "$cert_dir/$file" ]; then
			return 1
		fi
	done
	return 0
}

if ! check_cert_files "$DOMAIN"; then
	echo "Missing Let's Encrypt certificate files under /etc/letsencrypt/live/$DOMAIN/." >&2
	echo "Provision certificates for '$DOMAIN' first (for example via certbot), or install $SOURCE_CONFIG manually with custom TLS paths." >&2
	exit 1
fi

include_app_redirect=false
if [ "$DOMAIN" = "biblizap.org" ]; then
	if check_cert_files "app.biblizap.org"; then
		include_app_redirect=true
	else
		echo "Warning: /etc/letsencrypt/live/app.biblizap.org/ certificates not found; omitting legacy app.biblizap.org redirect blocks." >&2
	fi
fi

SITE_AVAILABLE="$SITES_AVAILABLE_DIR/$DOMAIN"
SITE_ENABLED="$SITES_ENABLED_DIR/$DOMAIN"

rendered_config=$(mktemp)
backup_config=$(mktemp)
had_site=false
had_link=false
was_symlink=false
prev_link_target=""

cleanup() {
	rm -f "$rendered_config" "$backup_config"
}
trap cleanup EXIT

awk -v domain="$DOMAIN" -v upstream="$UPSTREAM" -v include_app="$include_app_redirect" '
	include_app != "true" && /^# Redirect legacy subdomain app\.biblizap\.org/ {
		exit
	}
	{
		line = $0
		if (domain != "biblizap.org") {
			gsub(/biblizap\.org/, domain, line)
		}
		if (upstream != "127.0.0.1:35642") {
			gsub(/127\.0\.0\.1:35642/, upstream, line)
		}
		lines[++count] = line
	}
	END {
		while (count > 0 && lines[count] == "") {
			count--
		}
		for (i = 1; i <= count; i++) {
			print lines[i]
		}
	}
' "$SOURCE_CONFIG" > "$rendered_config"

if [ -e "$SITE_ENABLED" ] && [ ! -L "$SITE_ENABLED" ]; then
	echo "$SITE_ENABLED exists and is not a symlink; move or remove it before running $SCRIPT_NAME." >&2
	exit 1
fi

if [ -e "$SITE_AVAILABLE" ]; then
	had_site=true
	cp -a "$SITE_AVAILABLE" "$backup_config"
fi

if [ -L "$SITE_ENABLED" ]; then
	had_link=true
	was_symlink=true
	prev_link_target=$(readlink "$SITE_ENABLED")
fi

rollback() {
	if [ "$had_site" = true ]; then
		cp -a "$backup_config" "$SITE_AVAILABLE"
	else
		rm -f "$SITE_AVAILABLE"
	fi

	if [ "$had_link" = false ]; then
		rm -f "$SITE_ENABLED"
	elif [ "$was_symlink" = true ]; then
		ln -sfn "$prev_link_target" "$SITE_ENABLED"
	fi
}

install -m 0644 "$rendered_config" "$SITE_AVAILABLE"
ln -sfn "$SITE_AVAILABLE" "$SITE_ENABLED"

if [ "$include_app_redirect" = true ] && { [ -e "$SITES_ENABLED_DIR/app.biblizap.org" ] || [ -L "$SITES_ENABLED_DIR/app.biblizap.org" ]; }; then
	echo "Warning: $SITES_ENABLED_DIR/app.biblizap.org still exists and may conflict with the app.biblizap.org redirect in $SITE_AVAILABLE." >&2
fi

if ! nginx -t; then
	echo "Nginx configuration test failed; restoring previous configuration." >&2
	rollback
	exit 1
fi

if systemctl is-active --quiet nginx; then
	systemctl reload nginx
else
	systemctl enable --now nginx
fi

if systemctl is-active --quiet nginx; then
	echo "Nginx site installed and active at $SITE_AVAILABLE (upstream: $UPSTREAM)."
else
	echo "Nginx did not remain active." >&2
	systemctl status --no-pager nginx >&2 || true
	exit 1
fi
