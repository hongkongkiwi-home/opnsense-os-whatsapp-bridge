#!/bin/sh
# Uninstall os-whatsapp-bridge from an OPNsense host (run as root).
set -eu

echo "==> Stopping WhatsApp Bridge service..."
if [ -x /usr/local/etc/rc.d/whatsappbridge ]; then
    /usr/local/etc/rc.d/whatsappbridge stop >/dev/null 2>&1 || true
fi

echo "==> Removing plugin files..."
rm -f /usr/local/etc/rc.d/whatsappbridge
rm -f /usr/local/etc/rc.syshook.d/start/91-whatsappbridge
rm -f /usr/local/bin/whatsappbridge-daemon
rm -f /var/run/whatsappbridge.pid
# Rendered by the Volt template; a leftover copy keeps the daemon enabled.
rm -f /usr/local/etc/rc.conf.d/whatsappbridge
rm -rf /usr/local/etc/inc/plugins.inc.d/whatsappbridge.inc
rm -rf /usr/local/opnsense/scripts/OPNsense/WhatsappBridge
rm -rf /usr/local/opnsense/service/templates/OPNsense/WhatsappBridge
rm -rf /usr/local/opnsense/service/conf/actions.d/actions_whatsappbridge.conf
rm -rf /usr/local/opnsense/mvc/app/controllers/OPNsense/WhatsappBridge
rm -rf /usr/local/opnsense/mvc/app/models/OPNsense/WhatsappBridge
rm -rf /usr/local/opnsense/mvc/app/views/OPNsense/WhatsappBridge
rm -f /usr/local/opnsense/www/js/widgets/WhatsappBridge.js
rm -f /usr/local/opnsense/www/js/widgets/Metadata/WhatsappBridge.xml
rm -f /usr/local/opnsense/service/templates/OPNsense/Syslog/local/whatsappbridge.conf
rm -f /usr/local/opnsense/version/whatsapp-bridge

echo "==> Reloading OPNsense framework..."
if [ -f /usr/local/etc/rc.d/configd ]; then
    /usr/local/etc/rc.d/configd restart
fi
if [ -x /usr/local/sbin/configctl ]; then
    # Drop the removed syslog filter from the running syslog-ng.
    /usr/local/sbin/configctl syslog reload >/dev/null 2>&1 || true
fi
if [ -f /usr/local/etc/rc.configure_plugins ]; then
    /usr/local/etc/rc.configure_plugins POST_DEINSTALL
fi

echo "==> os-whatsapp-bridge uninstalled."
echo "    Linked-device session data remains in /var/db/whatsapp-bridge."
echo "    Remove that directory too if you want to fully de-link the device."
