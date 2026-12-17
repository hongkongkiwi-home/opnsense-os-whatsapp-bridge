#!/usr/bin/env sh
# Deploy os-whatsapp-bridge plugin files + daemon binary to an OPNsense host over SSH.
# Usage: ./scripts/deploy.sh [root@192.168.30.1]
set -eu

HOST="${1:-root@192.168.30.1}"
SCRIPT_DIR="$(cd "$(dirname "$0")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"

DAEMON_BIN="$REPO_ROOT/dist/whatsappbridge-daemon-freebsd-amd64"
if [ ! -f "$DAEMON_BIN" ]; then
    echo "==> Daemon binary missing, building it first..."
    sh "$SCRIPT_DIR/build-freebsd.sh"
fi

CTL_DIR="$(mktemp -d /tmp/wab-deploy.XXXXXX)"
CTL_SOCK="$CTL_DIR/ssh.sock"
SSH_OPTS="-o ControlMaster=auto -o ControlPath=$CTL_SOCK -o ControlPersist=60"
trap 'ssh -o ControlPath="$CTL_SOCK" -O exit "$HOST" >/dev/null 2>&1 || true; rm -rf "$CTL_DIR"' EXIT

echo "==> Syncing plugin files to $HOST:/usr/local/ ..."
COPYFILE_DISABLE=1 tar --no-xattrs --no-mac-metadata --uid 0 --gid 0 --uname root --gname wheel -C "$REPO_ROOT/src" -cf - etc opnsense | \
    ssh $SSH_OPTS "$HOST" "tar --no-same-owner --no-same-permissions -C /usr/local -xf -"

echo "==> Fixing script permissions before stop..."
ssh $SSH_OPTS "$HOST" "chmod 0755 /usr/local/etc/rc.d/whatsappbridge /usr/local/etc/rc.syshook.d/start/91-whatsappbridge /usr/local/opnsense/scripts/OPNsense/WhatsappBridge/* 2>/dev/null || true"

echo "==> Stopping service (binary may be in use)..."
ssh $SSH_OPTS "$HOST" "sh -c '/usr/local/etc/rc.d/whatsappbridge stop; pkill -f whatsappbridge-daemon; sleep 1'"

echo "==> Uploading daemon binary..."
# Upload beside the target and rename: an interrupted transfer must not
# leave a truncated binary that daemon(8) respawns in a loop.
LOCAL_SIZE=$(wc -c < "$DAEMON_BIN" | tr -d ' ')
cat "$DAEMON_BIN" | ssh $SSH_OPTS "$HOST" "cat > /usr/local/bin/whatsappbridge-daemon.new"
REMOTE_SIZE=$(ssh $SSH_OPTS "$HOST" "wc -c < /usr/local/bin/whatsappbridge-daemon.new" | tr -d ' ')
if [ "$LOCAL_SIZE" != "$REMOTE_SIZE" ]; then
    echo "ERROR: daemon upload is incomplete ($REMOTE_SIZE of $LOCAL_SIZE bytes)" >&2
    ssh $SSH_OPTS "$HOST" "rm -f /usr/local/bin/whatsappbridge-daemon.new" || true
    exit 1
fi
ssh $SSH_OPTS "$HOST" "chmod 0755 /usr/local/bin/whatsappbridge-daemon.new && mv -f /usr/local/bin/whatsappbridge-daemon.new /usr/local/bin/whatsappbridge-daemon"

echo "==> Setting permissions and registering plugin..."
ssh $SSH_OPTS "$HOST" /bin/sh <<'EOF'
chmod 0755 \
    /usr/local/etc/rc.d/whatsappbridge \
    /usr/local/etc/rc.syshook.d/start/91-whatsappbridge \
    /usr/local/bin/whatsappbridge-daemon \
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
# MVC changes need the compiled-volt cache dropped and the webgui/php workers
# restarted, or the UI page can render blank from stale state.
rm -f /var/lib/php/cache/_usr_local_opnsense_mvc_app_views_opnsense_whatsappbridge*.php >/dev/null 2>&1 || true
/usr/local/etc/rc.d/php_fpm restart >/dev/null 2>&1 || service php_fpm restart >/dev/null 2>&1 || true
/usr/local/etc/rc.d/lighttpd restart >/dev/null 2>&1 || true
if [ -f /usr/local/etc/rc.configure_plugins ]; then
    /usr/local/etc/rc.configure_plugins POST_INSTALL
fi
/usr/local/etc/rc.syshook.d/start/91-whatsappbridge >/dev/null 2>&1 || true
EOF

echo "==> Done! Open OPNsense GUI -> Services -> Messaging Bridges -> WhatsApp"
