#!/bin/sh
# Generate the Caddyfile for the selected certificate mode and run Caddy.
#
# Certificate mode order:
#   1. Explicit certificate: TLS_CERT_FILE + TLS_KEY_FILE (both required).
#   2. Public ACME: ACME_DOMAIN (+ optional ACME_EMAIL).
#   3. Local self-signed CA fallback: TLS_DOMAIN (default localhost).
set -eu

CERT_FILE="${TLS_CERT_FILE:-}"
KEY_FILE="${TLS_KEY_FILE:-}"
ACME_DOMAIN="${ACME_DOMAIN:-}"
ACME_EMAIL="${ACME_EMAIL:-}"
TLS_DOMAIN="${TLS_DOMAIN:-localhost}"
WEB_PORT="${WEB_PORT:-5001}"
CONFIG_PATH="/config/Caddyfile"

if [ -n "$CERT_FILE" ] || [ -n "$KEY_FILE" ]; then
    if [ -z "$CERT_FILE" ] || [ -z "$KEY_FILE" ]; then
        echo "caddy: TLS_CERT_FILE and TLS_KEY_FILE must both be set for an explicit certificate" >&2
        exit 1
    fi
    if [ ! -r "$CERT_FILE" ] || [ ! -r "$KEY_FILE" ]; then
        echo "caddy: explicit certificate files are not readable: $CERT_FILE / $KEY_FILE" >&2
        exit 1
    fi
fi

# If the public HTTPS port is not 443, an HTTP redirect has to name it.
HTTPS_PORT_SUFFIX=""
if [ "$WEB_PORT" != "443" ]; then
    HTTPS_PORT_SUFFIX=":$WEB_PORT"
fi

if [ -n "$CERT_FILE" ]; then
    cat > "$CONFIG_PATH" <<EOF
{
	admin off
}

:443 {
	tls $CERT_FILE $KEY_FILE
	header Strict-Transport-Security "max-age=31536000; includeSubDomains"
	reverse_proxy web:8000
}

:80 {
	redir https://{host}$HTTPS_PORT_SUFFIX{uri} 308
}
EOF
    echo "caddy: using explicit certificate $CERT_FILE" >&2
elif [ -n "$ACME_DOMAIN" ]; then
    {
        echo "{"
        echo "	admin off"
        if [ -n "$ACME_EMAIL" ]; then
            echo "	email $ACME_EMAIL"
        fi
        echo "}"
        echo
        echo "https://$ACME_DOMAIN:443 {"
        echo "	header Strict-Transport-Security \"max-age=31536000; includeSubDomains\""
        echo "	reverse_proxy web:8000"
        echo "}"
        echo
        echo "http://$ACME_DOMAIN:80 {"
        echo "	redir https://$ACME_DOMAIN$HTTPS_PORT_SUFFIX{uri} 308"
        echo "}"
    } > "$CONFIG_PATH"
    echo "caddy: using ACME certificate for $ACME_DOMAIN" >&2
else
    cat > "$CONFIG_PATH" <<EOF
{
	admin off
}

https://$TLS_DOMAIN:443 {
	tls internal
	header Strict-Transport-Security "max-age=31536000; includeSubDomains"
	reverse_proxy web:8000
}

:80 {
	redir https://{host}$HTTPS_PORT_SUFFIX{uri} 308
}
EOF
    echo "caddy: using local self-signed CA certificate for $TLS_DOMAIN" >&2
fi

exec caddy run --config "$CONFIG_PATH" --adapter caddyfile
