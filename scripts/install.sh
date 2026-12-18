#!/bin/sh
# 1-line installer for os-whatsapp-bridge on OPNsense (run as root).
# Downloads the latest release package; falls back to source + release daemon binary.
set -eu

REPO_URL="${WAB_PLUGIN_REPO_URL:-https://github.com/hongkongkiwi-selfhosted/opnsense-os-whatsapp-bridge}"
TMPDIR="$(mktemp -d /tmp/wab-plugin-install.XXXXXX)"
trap 'rm -rf "$TMPDIR"' EXIT

LATEST=""
if command -v fetch >/dev/null 2>&1; then
    LATEST="$(fetch -qo - "https://api.github.com/repos/hongkongkiwi-selfhosted/opnsense-os-whatsapp-bridge/releases/latest" 2>/dev/null | python3 -c 'import json,sys; d=json.load(sys.stdin); print(d.get("tag_name",""))' 2>/dev/null || true)"
fi

# Verifies a downloaded file against a SHA256SUMS asset (sha256sum format).
# Missing checksum data only warns: the release may predate checksum publishing.
verify_sha256() {
    file="$1"
    sums="$2"
    name="$(basename "$file")"
    if [ ! -s "$sums" ]; then
        echo "WARNING: no checksums published; cannot verify $name" >&2
        return 0
    fi
    expected="$(awk -v f="$name" '$2 == f { print $1; exit }' "$sums")"
    if [ -z "$expected" ]; then
        echo "WARNING: no checksum entry for $name" >&2
        return 0
    fi
    if command -v sha256 >/dev/null 2>&1; then
        actual="$(sha256 -q "$file")"
    else
        actual="$(sha256sum "$file" | awk '{print $1}')"
    fi
    if [ "$expected" != "$actual" ]; then
        echo "ERROR: checksum mismatch for $name" >&2
        exit 1
    fi
    echo "==> Verified sha256 of $name"
}

echo "==> Downloading os-whatsapp-bridge (latest release: ${LATEST:-main})..."
if [ -n "$LATEST" ]; then
    fetch -o "$TMPDIR/pkg" "${REPO_URL}/releases/download/${LATEST}/os-whatsapp-bridge-${LATEST#v}.pkg" 2>/dev/null || true
    fetch -o "$TMPDIR/SHA256SUMS" "${REPO_URL}/releases/download/${LATEST}/SHA256SUMS" 2>/dev/null || true
    if [ -s "$TMPDIR/pkg" ]; then
        verify_sha256 "$TMPDIR/pkg" "$TMPDIR/SHA256SUMS"
        echo "==> Installing release package..."
        pkg add -f "$TMPDIR/pkg"
        echo "==> os-whatsapp-bridge installed! Open OPNsense GUI -> Services -> Messaging Bridges -> WhatsApp"
        exit 0
    fi
fi

# Fallback: install from source archive + daemon binary release asset.
fetch -o "$TMPDIR/src.tar.gz" "${REPO_URL}/archive/refs/heads/main.tar.gz"
tar -xzf "$TMPDIR/src.tar.gz" -C "$TMPDIR"
SRC_DIR="$(find "$TMPDIR" -maxdepth 1 -type d -name 'opnsense-os-whatsapp-bridge-*' | head -n 1)"
if [ -z "$SRC_DIR" ]; then
    echo "ERROR: failed to extract source archive" >&2
    exit 1
fi

ARCH="$(uname -m)"
if [ "$ARCH" != "amd64" ]; then
    echo "ERROR: prebuilt binaries are amd64-only; build from source for ${ARCH}." >&2
    exit 1
fi
fetch -o "$TMPDIR/whatsappbridge-daemon" "${REPO_URL}/releases/latest/download/whatsappbridge-daemon-freebsd-amd64"
fetch -o "$TMPDIR/SHA256SUMS" "${REPO_URL}/releases/latest/download/SHA256SUMS" 2>/dev/null || true
verify_sha256 "$TMPDIR/whatsappbridge-daemon" "$TMPDIR/SHA256SUMS"

echo "==> Copying plugin files to /usr/local/..."
cp -R "$SRC_DIR/src/etc" "$SRC_DIR/src/opnsense" /usr/local/
install -m 0755 "$TMPDIR/whatsappbridge-daemon" /usr/local/bin/whatsappbridge-daemon
chmod 0755 /usr/local/etc/rc.d/whatsappbridge \
           /usr/local/etc/rc.syshook.d/start/91-whatsappbridge \
           /usr/local/opnsense/scripts/OPNsense/WhatsappBridge/*

if [ -f /usr/local/etc/rc.d/configd ]; then
    /usr/local/etc/rc.d/configd restart
fi
if [ -f /usr/local/opnsense/mvc/script/run_migrations.php ]; then
    /usr/local/opnsense/mvc/script/run_migrations.php OPNsense/WhatsappBridge
fi
if [ -x /usr/local/sbin/configctl ]; then
    /usr/local/sbin/configctl template reload OPNsense/WhatsappBridge >/dev/null 2>&1 || true
    /usr/local/sbin/configctl template reload OPNsense/Syslog >/dev/null 2>&1 || true
    /usr/local/sbin/configctl syslog reload >/dev/null 2>&1 || true
fi
if [ -f /usr/local/etc/rc.configure_plugins ]; then
    /usr/local/etc/rc.configure_plugins POST_INSTALL
fi
/usr/local/etc/rc.syshook.d/start/91-whatsappbridge >/dev/null 2>&1 || true

echo "==> os-whatsapp-bridge installed! Open OPNsense GUI -> Services -> Messaging Bridges -> WhatsApp"
