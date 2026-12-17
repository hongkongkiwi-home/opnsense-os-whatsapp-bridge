#!/bin/sh
# Read WhatsApp Bridge daemon logs from OPNsense syslog (or fallbacks).
set -eu

LINES="${1:-100}"
case "$LINES" in
    ''|*[!0-9]*) LINES=100 ;;
esac
if [ "$LINES" -gt 500 ]; then
    LINES=500
fi

syslog_file="/var/log/whatsappbridge/latest.log"
if [ ! -s "$syslog_file" ]; then
    syslog_file="$(ls -1t /var/log/whatsappbridge/whatsappbridge_*.log 2>/dev/null | head -n 1 || true)"
fi

if [ -n "$syslog_file" ] && [ -s "$syslog_file" ]; then
    tail -n "$LINES" "$syslog_file"
elif [ -f /var/log/system/latest.log ]; then
    grep -i "whatsappbridge" /var/log/system/latest.log | tail -n "$LINES" || true
fi
