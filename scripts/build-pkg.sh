#!/bin/sh
# Build a native FreeBSD/OPNsense .pkg archive (os-whatsapp-bridge-<version>.pkg).
# Run on FreeBSD/OPNsense (uses `pkg create`), or stage the package tree on macOS/Linux.
#
# The daemon binary is taken from (first match wins):
#   1. dist/whatsappbridge-daemon-freebsd-amd64 (prebuilt, e.g. from CI)
#   2. daemon/target/x86_64-unknown-freebsd/release/whatsappbridge-daemon (local cross build)
set -eu

SCRIPT_DIR="$(cd "$(dirname "$0")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"
DEFAULT_ABI="$(pkg config ABI 2>/dev/null || echo FreeBSD:15:amd64)"
ABI="${WAB_ABI:-${DEFAULT_ABI}}"
DEFAULT_VERSION="$(awk -F= '/^PLUGIN_VERSION/ {gsub(/[ \t]/, "", $2); print $2; exit}' "$REPO_ROOT/Makefile" 2>/dev/null || echo 1.0.0)"
VERSION="${WAB_PLUGIN_VERSION:-${DEFAULT_VERSION:-1.0.0}}"
STAGE="$REPO_ROOT/dist/pkg-stage"
OUT_DIR="$REPO_ROOT/dist"

DAEMON_BIN="${WAB_DAEMON_BIN:-}"
if [ -z "$DAEMON_BIN" ]; then
    for candidate in \
        "$REPO_ROOT/dist/whatsappbridge-daemon-freebsd-amd64" \
        "$REPO_ROOT/daemon/target/x86_64-unknown-freebsd/release/whatsappbridge-daemon"; do
        if [ -f "$candidate" ]; then
            DAEMON_BIN="$candidate"
            break
        fi
    done
fi

rm -rf "$STAGE"
mkdir -p "$STAGE/usr/local/bin" "$STAGE/usr/local" "$OUT_DIR"

cp -R "$REPO_ROOT/src/etc" "$REPO_ROOT/src/opnsense" "$STAGE/usr/local/"

if [ -n "$DAEMON_BIN" ] && [ -f "$DAEMON_BIN" ]; then
    install -m 0755 "$DAEMON_BIN" "$STAGE/usr/local/bin/whatsappbridge-daemon"
else
    echo "WARNING: daemon binary not found; package will be built without it." >&2
    echo "         Build it first: sh scripts/build-freebsd.sh  (or run on FreeBSD: cd daemon && cargo build --release)" >&2
    mkdir -p "$STAGE/usr/local/bin"
fi

chmod 0755 "$STAGE/usr/local/etc/rc.d/whatsappbridge" \
           "$STAGE/usr/local/etc/rc.syshook.d/start/91-whatsappbridge" \
           "$STAGE/usr/local/opnsense/scripts/OPNsense/WhatsappBridge/"* 2>/dev/null || true
[ -f "$STAGE/usr/local/bin/whatsappbridge-daemon" ] && chmod 0755 "$STAGE/usr/local/bin/whatsappbridge-daemon"

(cd "$STAGE" && find usr -type f | sed 's|^|/|' | sort) > "$STAGE/plist"

cat > "$STAGE/+MANIFEST" <<EOF
name: "os-whatsapp-bridge"
version: "${VERSION}"
origin: "net/os-whatsapp-bridge"
categories: ["net"]
licenses: ["BSD2CLAUSE"]
comment: "Always-on WhatsApp bridge daemon with a REST/SSE API"
www: "https://github.com/hongkongkiwi-selfhosted/opnsense-os-whatsapp-bridge"
maintainer: "andy@starship.nexus"
prefix: "/"
abi: "${ABI}"
desc: "OPNsense plugin hosting an always-on WhatsApp bridge (whatsapp-rust based daemon) with a token-authenticated REST and SSE API, QR/pairing-code linking, webhooks, message history and a dashboard UI."
scripts: {
  post-install: "if [ -f /usr/local/etc/rc.d/configd ]; then /usr/local/etc/rc.d/configd restart; fi\nif [ -f /usr/local/opnsense/mvc/script/run_migrations.php ]; then /usr/local/opnsense/mvc/script/run_migrations.php OPNsense/WhatsappBridge; fi\nif [ -x /usr/local/sbin/configctl ]; then /usr/local/sbin/configctl template reload OPNsense/WhatsappBridge >/dev/null 2>&1 || true; /usr/local/sbin/configctl template reload OPNsense/Syslog >/dev/null 2>&1 || true; /usr/local/sbin/configctl syslog reload >/dev/null 2>&1 || true; fi\nrm -f /var/lib/php/cache/_usr_local_opnsense_mvc_app_views_opnsense_whatsappbridge*.php >/dev/null 2>&1 || true\nif [ -f /usr/local/etc/rc.configure_plugins ]; then /usr/local/etc/rc.configure_plugins POST_INSTALL; fi\n/usr/local/etc/rc.syshook.d/start/91-whatsappbridge >/dev/null 2>&1 || true"
  pre-deinstall: "[ -x /usr/local/etc/rc.d/whatsappbridge ] && /usr/local/etc/rc.d/whatsappbridge stop >/dev/null 2>&1 || true"
  post-deinstall: "if [ -f /usr/local/etc/rc.configure_plugins ]; then /usr/local/etc/rc.configure_plugins POST_DEINSTALL; fi\necho 'WhatsApp Bridge session data kept in /var/db/whatsapp-bridge; remove it manually if desired.'"
}
EOF

if command -v pkg >/dev/null 2>&1 && [ "$(uname -s)" = "FreeBSD" ]; then
    pkg create -M "$STAGE/+MANIFEST" -r "$STAGE" -p "$STAGE/plist" -o "$OUT_DIR"
    ls -lh "$OUT_DIR"/os-whatsapp-bridge-"${VERSION}".pkg
else
    echo "==> Staged FreeBSD package manifest & plist in $STAGE (run on FreeBSD with 'pkg create' to emit .pkg)"
fi
