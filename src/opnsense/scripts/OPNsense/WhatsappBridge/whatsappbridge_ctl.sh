#!/bin/sh
# Control script for the OPNsense os-whatsapp-bridge plugin.
# Bridges configd actions to the whatsappbridge-daemon REST API.
set -eu

ACTION="${1:-status}"
RC="/usr/local/etc/rc.d/whatsappbridge"
BIN="/usr/local/bin/whatsappbridge-daemon"

read_cfg() {
    # $1 = element path under general, $2 = default
    python3 - "$1" "$2" <<'PY'
import sys, xml.etree.ElementTree as ET
key, default = sys.argv[1], sys.argv[2]
try:
    root = ET.parse("/conf/config.xml").getroot()
    el = root.find(f"./OPNsense/WhatsappBridge/general/{key}")
    print((el.text or "").strip() if el is not None and el.text is not None else default)
except Exception:
    print(default)
PY
}

svc_cmd() {
    [ -x "$RC" ] || return 1
    "$RC" "$1" </dev/null >/dev/null 2>&1 || return $?
}

api() {
    # $1 = method, $2 = path; optional JSON body via $API_BODY.
    # One python process does config lookup + request: this runs on every UI
    # interaction, so the extra interpreter startups are worth avoiding.
    METHOD="$1" PATH_="$2" BODY="${API_BODY:-}" TIMEOUT="${API_TIMEOUT:-30}" python3 - <<'PY'
import json, os, urllib.error, urllib.request, xml.etree.ElementTree as ET

def cfg(key, default):
    try:
        root = ET.parse("/conf/config.xml").getroot()
        el = root.find("./OPNsense/WhatsappBridge/general/" + key)
        text = (el.text or "").strip() if el is not None else ""
        return text or default
    except Exception:
        return default

data_dir = cfg("data_dir", "/var/db/whatsapp-bridge")
port = cfg("listen_port", "9510")
# The daemon binds WHATSAPP_LISTEN, which may be a specific interface
# address rather than a wildcard; connect where it actually listens.
listen = cfg("listen_address", "0.0.0.0").strip()
host_part = listen.strip("[]")
if host_part == "::":
    host = "[::1]"
elif host_part in ("", "0.0.0.0"):
    host = "127.0.0.1"
elif ":" in host_part:
    host = "[" + host_part + "]"
else:
    host = host_part

method = os.environ.get("METHOD", "GET")
path = os.environ.get("PATH_", "/api/v1/status")
body = os.environ.get("BODY", "")
try:
    timeout = float(os.environ.get("TIMEOUT") or 30)
except ValueError:
    timeout = 30.0

token = ""
try:
    with open(os.path.join(data_dir, "api-token")) as fh:
        token = fh.read().strip()
except Exception:
    pass

req = urllib.request.Request("http://%s:%s%s" % (host, port, path), method=method)
req.add_header("Authorization", "Bearer " + token)
data = None
if body:
    data = body.encode()
    req.add_header("Content-Type", "application/json")
try:
    # Loopback only: never route the API call through an http_proxy from the
    # environment.
    opener = urllib.request.build_opener(urllib.request.ProxyHandler({}))
    with opener.open(req, data=data, timeout=timeout) as resp:
        print(resp.read().decode() or "{}")
except urllib.error.HTTPError as e:
    try:
        print(e.read().decode() or "{}")
    except Exception:
        print(json.dumps({"ok": False, "error": f"HTTP {e.code}"}))
except Exception as e:
    print(json.dumps({"ok": False, "error": str(e)}))
PY
}

json_kv() {
    # stdin-free: $1 = key, $2 = value -> "key":"value"
    VALUE_ENV="$2" KEY_ENV="$1" python3 - <<'PY'
import json, os
print(json.dumps({os.environ["KEY_ENV"]: os.environ["VALUE_ENV"]})[1:-1])
PY
}

reconfigure() {
    if [ -x /usr/local/sbin/configctl ]; then
        /usr/local/sbin/configctl template reload OPNsense/WhatsappBridge >/dev/null 2>&1 || true
    fi
    ENABLED="$(read_cfg enabled 0)"
    if [ "$ENABLED" = "1" ]; then
        # Report a failed start instead of a blanket success: the UI claims
        # "saved and applied" and the operator would otherwise chase ghosts.
        if svc_cmd restart || svc_cmd start; then
            echo '{"ok":true,"action":"reconfigure"}'
        else
            echo '{"ok":false,"error":"service failed to start; see Logs"}'
        fi
    else
        svc_cmd stop || true
        echo '{"ok":true,"action":"reconfigure"}'
    fi
}

case "$ACTION" in
    reconfigure) reconfigure ;;
    start)
        svc_cmd start && S_OK=true || S_OK=false
        echo "{\"ok\":${S_OK:-false},\"action\":\"start\"}" ;;
    stop)
        svc_cmd stop && S_OK=true || S_OK=false
        echo "{\"ok\":${S_OK:-false},\"action\":\"stop\"}" ;;
    restart)
        svc_cmd restart && S_OK=true || S_OK=false
        echo "{\"ok\":${S_OK:-false},\"action\":\"restart\"}" ;;
    status)
        INSTALLED="false"; RUNNING="false"; PID=""
        [ -x "$BIN" ] && INSTALLED="true"
        if [ -f /var/run/whatsappbridge.pid ]; then
            PID="$(cat /var/run/whatsappbridge.pid 2>/dev/null || true)"
            if [ -n "$PID" ] && kill -0 "$PID" 2>/dev/null; then
                # PID reuse guard: only trust it if the process is the daemon.
                if ps -o comm= -p "$PID" 2>/dev/null | grep -q whatsappbridge; then
                    RUNNING="true"
                fi
            fi
        fi
        DAEMON="$(API_TIMEOUT=5 api GET /api/v1/status)"
        INSTALLED="$INSTALLED" RUNNING="$RUNNING" PID="$PID" \
        PORT="$(read_cfg listen_port 9510)" DAEMON="$DAEMON" python3 - <<'PY'
import json, os
try:
    daemon = json.loads(os.environ.get("DAEMON", "{}"))
except Exception:
    daemon = {}
out = {
    "ok": True,
    "installed": os.environ.get("INSTALLED") == "true",
    "service_running": os.environ.get("RUNNING") == "true",
    "pid": os.environ.get("PID", ""),
    "listen_port": os.environ.get("PORT", "9510"),
}
for key in ("connected", "logged_in", "session", "device_name", "uptime_secs", "restarts",
            "webhook_enabled", "webhook_last_error", "webhook_dropped", "history_sync",
            "stored_messages", "last_message_ts", "ban", "client_expires_at", "client_outdated",
            "version", "pairing", "phone"):
    if key in daemon:
        out[key] = daemon[key]
sess = daemon.get("session", {})
if daemon.get("ban"):
    out["status"] = "banned"
elif sess.get("logged_in"):
    out["status"] = "running"
elif daemon.get("pairing", {}).get("qr_active") or daemon.get("pairing", {}).get("code_active"):
    out["status"] = "pairing"
elif os.environ.get("RUNNING") == "true":
    out["status"] = "running"
else:
    out["status"] = "stopped"
print(json.dumps(out))
PY
        ;;
    token)
        DATA_DIR="$(read_cfg data_dir /var/db/whatsapp-bridge)" python3 - <<'PY'
import json, os
path = os.path.join(os.environ.get("DATA_DIR", "/var/db/whatsapp-bridge"), "api-token")
try:
    with open(path) as fh:
        token = fh.read().strip()
    print(json.dumps({"ok": True, "token": token}))
except Exception as e:
    print(json.dumps({"ok": False, "error": str(e)}))
PY
        ;;
    paircode)
        PHONE="${2:-}"
        API_BODY="$(PHONE="$PHONE" python3 -c 'import json,os; print(json.dumps({"phone": os.environ["PHONE"]}))')" \
            api POST /api/v1/pair/code
        ;;
    paircancel)  api POST /api/v1/pair/cancel ;;
    pairrestart) api POST /api/v1/pair/restart ;;
    qr)           api GET /api/v1/qr ;;
    logout)       api POST /api/v1/logout ;;
    tools)
        # Only fixed daemon routes are available to the OPNsense tools page.
        # The GUI passes a temp-file path (configd caps requests at 4 KB); the
        # configctl CLI may still pass base64.
        if ! REQUEST="$(python3 - "${2:-}" "${3:-}" <<'PYCTL'
import base64
import json
import os
import sys
from urllib.parse import urlencode

def load_payload(arg):
    if arg.startswith("/"):
        with open(arg, "rb") as fh:
            raw = fh.read(65537)
        try:
            if len(raw) > 65536:
                raise ValueError("payload too large")
            return json.loads(raw)
        finally:
            # Only remove files the GUI created (tempnam prefix wab-).
            if os.path.basename(arg).startswith("wab-"):
                try:
                    os.unlink(arg)
                except OSError:
                    pass
    return json.loads(base64.b64decode(arg, validate=True))

operation, payload = sys.argv[1:]
reads = {"groups": "/groups", "messages": "/messages", "agents": "/mcp/agents",
         "clients": "/mcp/clients", "approvals": "/mcp/pending"}
writes = {
    "contact-check": "/contacts/check", "contact-info": "/contacts/info",
    "group-info": "/groups/info", "group-create": "/groups/create",
    "group-update": "/groups/update", "group-members": "/groups/participants",
    "group-invite": "/groups/invite", "send-media": "/send/media",
    "reaction": "/send/reaction", "edit": "/message/edit",
    "forward": "/message/forward", "revoke": "/message/revoke",
    "read": "/chat/read", "typing": "/chat/typing",
    "agent-create": "/mcp/agents", "agent-revoke": "/mcp/agents/revoke",
    "client-revoke": "/mcp/clients/revoke", "approval": "/mcp/approve",
}
try:
    body = load_payload(payload)
    if not isinstance(body, dict):
        sys.exit(1)
    if operation in reads:
        route = "/api/v1" + reads[operation]
        if operation == "messages":
            route += "?" + urlencode({"limit": 50, "chat": body["chat"]} if body.get("chat") else {"limit": 50})
        print("GET", route)
    elif operation in writes:
        # Binary uploads use the daemon API. This path is for small JSON actions.
        if operation == "send-media" and ("b64" in body or not body.get("url")):
            sys.exit(1)
        print("POST", "/api/v1" + writes[operation], json.dumps(body, separators=(",", ":")))
    else:
        sys.exit(1)
except (OSError, ValueError, TypeError):
    sys.exit(1)
PYCTL
        )"; then
            echo '{"ok":false,"error":"Unsupported tool request"}'
            exit 1
        fi
        METHOD="${REQUEST%% *}"
        REQUEST="${REQUEST#* }"
        ROUTE="${REQUEST%% *}"
        if [ "$METHOD" = POST ]; then
            API_BODY="${REQUEST#* }" api "$METHOD" "$ROUTE"
        else
            api "$METHOD" "$ROUTE"
        fi
        ;;
    sendmedia)
        TO="${2:-}" MTYPE="${3:-}" MURL="${4:-}" MCAP="${5:-}"
        API_BODY="$(TO="$TO" MTYPE="$MTYPE" MURL="$MURL" MCAP="$MCAP" python3 -c 'import json,os
d={"to":os.environ["TO"],"type":os.environ["MTYPE"],"url":os.environ["MURL"]}
c=os.environ.get("MCAP","")
if c:
    d["caption"]=c
print(json.dumps(d))')" \
            api POST /api/v1/send/media
        ;;
    sendtext)
        TO="${2:-}"; TEXT="${3:-}"
        API_BODY="$(TO="$TO" TEXT="$TEXT" python3 -c 'import json,os; print(json.dumps({"to": os.environ["TO"], "text": os.environ["TEXT"]}))')" \
            api POST /api/v1/send/text
        ;;
    sendtextjson)
        # The JSON body arrives in a private temp file: configd truncates
        # command lines at 4096 bytes, and a cut inside a quoted argument can
        # even parse as a silently shortened message.
        FILE="${2:-}"
        API_BODY="$(python3 - "$FILE" <<'PYSTR'
import json, os, sys
path = sys.argv[1]
try:
    with open(path, "rb") as fh:
        raw = fh.read(65537)
    if len(raw) > 65536:
        sys.exit(1)
    body = json.loads(raw)
    if not isinstance(body, dict) or not body.get("to") or not body.get("text"):
        sys.exit(1)
    print(json.dumps(body, separators=(",", ":")))
except Exception:
    sys.exit(1)
finally:
    if os.path.basename(path).startswith("wab-"):
        try:
            os.unlink(path)
        except OSError:
            pass
PYSTR
)" || { echo '{"ok":false,"error":"Unsupported message payload"}'; exit 1; }
        api POST /api/v1/send/text
        ;;
    webhooktest) api POST /api/v1/webhook/test ;;
    mcp-agents)  api GET /api/v1/mcp/agents ;;
    mcp-agent-add)
        NAME="${2:-}"; SCOPES="${3:-read}"
        API_BODY="$(NAME="$NAME" SCOPES="$SCOPES" python3 -c 'import json,os; print(json.dumps({"name": os.environ["NAME"], "scopes": [s for s in os.environ["SCOPES"].replace(",", " ").split()]}))')" \
            api POST /api/v1/mcp/agents
        ;;
    mcp-agent-revoke)
        NAME="${2:-}"
        API_BODY="$(NAME="$NAME" python3 -c 'import json,os; print(json.dumps({"name": os.environ["NAME"]}))')" \
            api POST /api/v1/mcp/agents/revoke
        ;;
    mcp-clients) api GET /api/v1/mcp/clients ;;
    mcp-client-revoke)
        CLIENT_ID="${2:-}"
        API_BODY="$(CID="$CLIENT_ID" python3 -c 'import json,os; print(json.dumps({"client_id": os.environ["CID"]}))')" \
            api POST /api/v1/mcp/clients/revoke
        ;;
    mcp-pending) api GET /api/v1/mcp/pending ;;
    mcp-approve)
        REQUEST_ID="${2:-}"; SCOPES="${3:-}"
        API_BODY="$(RID="$REQUEST_ID" SCOPES="$SCOPES" python3 -c 'import json,os
d={"request_id": os.environ["RID"], "decision": "approve"}
s=[x for x in os.environ.get("SCOPES","").replace(",", " ").split() if x]
if s:
    d["scopes"]=s
print(json.dumps(d))')" \
            api POST /api/v1/mcp/approve
        ;;
    mcp-deny)
        REQUEST_ID="${2:-}"
        API_BODY="$(RID="$REQUEST_ID" python3 -c 'import json,os; print(json.dumps({"request_id": os.environ["RID"], "decision": "deny"}))')" \
            api POST /api/v1/mcp/approve
        ;;
    *)
        echo "{\"ok\":false,\"error\":\"unknown action: ${ACTION}\"}"
        exit 1
        ;;
esac
