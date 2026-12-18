<div align="center">

# os-whatsapp-bridge

**Always-on WhatsApp bridge for OPNsense — link your phone to your router and drive WhatsApp from any LAN automation through a token-protected REST + SSE API (with an optional [MCP](#mcp-endpoint-ai-agents) server for AI agents).**

<p>
  <a href="https://github.com/hongkongkiwi-selfhosted/opnsense-os-whatsapp-bridge/actions/workflows/release.yml"><img src="https://github.com/hongkongkiwi-selfhosted/opnsense-os-whatsapp-bridge/actions/workflows/release.yml/badge.svg" alt="CI Status" /></a>
  <a href="https://github.com/hongkongkiwi-selfhosted/opnsense-os-whatsapp-bridge/releases/latest"><img src="https://img.shields.io/github/v/release/hongkongkiwi-selfhosted/opnsense-os-whatsapp-bridge?label=release" alt="Latest Release" /></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/License-BSD--2--Clause-blue.svg" alt="License: BSD-2-Clause" /></a>
  <img src="https://img.shields.io/badge/OPNsense-24%20%2F%2025%20%2F%2026-D94F00.svg" alt="OPNsense 24 / 25 / 26" />
  <img src="https://img.shields.io/badge/FreeBSD-14%20amd64-AB2B28.svg" alt="FreeBSD 14 amd64" />
</p>

</div>

---

Always-on **WhatsApp bridge for OPNsense** — link your phone to your router and drive WhatsApp from any LAN automation through a token-protected REST + SSE API (with an optional [MCP](#mcp-endpoint-ai-agents) server for AI agents). Part of the [hongkongkiwi-selfhosted](https://github.com/hongkongkiwi-selfhosted) OPNsense plugin collection ([opnsense-packages](https://github.com/hongkongkiwi-selfhosted/opnsense-packages)).

The daemon is a single Rust binary built on [whatsapp-rust](https://github.com/oxidezap/whatsapp-rust) (the actively maintained pure-Rust WhatsApp multi-device library, MIT), managed through the OPNsense UI with configd service controls, syslog integration and a dashboard widget.

> ⚠️ **Unofficial client.** Linking a companion device to WhatsApp with this bridge is the same mechanism WhatsApp Web uses, but it is not an official Meta product and automated use may violate Meta's Terms of Service. Use a spare number if you are not comfortable with the risk of account restrictions.

## Features

- **Always running** — rc.d service with `daemon(8)` supervision, autostart on boot, configd start/stop/restart
- **Pairing from the UI** — scan a QR (rendered inline) or request an 8-character pairing code, then manage the linked account from Overview
- **REST API** — send text and media (image / video / audio / voice / document / sticker by URL or base64), read status, list recent messages
- **SSE event stream** — live `message`, `receipt`, `connected`, `disconnected`, `pairing_qr`, `pairing_code`, `pair_success`, and health/ban events
- **Webhooks** — every event POSTed as JSON to your URL, HMAC-SHA256 signed (`X-WAB-Signature-V2` + `X-WAB-Timestamp`, with legacy `X-WAB-Signature`)
- **MCP server (opt-in)** — embedded [Model Context Protocol](https://modelcontextprotocol.io) endpoint (`POST /mcp`) with OAuth 2.1 + PKCE and scoped per-agent tokens (`read` / `send` / `admin`)
- **Security** — API token (auto-generated, stored 0600 in the data dir), optional CIDR allow-list, configurable message retention
- **Self-healing** — auto-reconnect with backoff, QR auto-regeneration while unpaired, automatic wipe + re-pair after server-side logouts (device removed / session replaced), received messages persisted to `messages.jsonl`
- **Message, group & contact actions** — reactions, read receipts (chat-wide app-state sync), typing indicators, edit, forward, revoke-for-everyone, group/contact queries & management, and downloads of received media via `/api/v1/media?id=…`
- **UI** — Overview, Settings, API & webhooks, Logs, and a dashboard widget that shows status without message content

## Installation

### Via the `opnsense-packages` repository (recommended)

`os-whatsapp-bridge` is published in the unified [hongkongkiwi-selfhosted/opnsense-packages](https://github.com/hongkongkiwi-selfhosted/opnsense-packages) package repository so installs and upgrades work directly through OPNsense's plugin manager (`pkg`).

The latest catalog release is `v1.2.1`; `main` currently tracks `1.3.1` (see [CHANGELOG.md](CHANGELOG.md)).

1. Register the package repository once on the OPNsense firewall (as `root`):

   ```sh
   fetch -o /tmp/bootstrap.sh https://github.com/hongkongkiwi-selfhosted/opnsense-packages/releases/latest/download/bootstrap.sh && sh /tmp/bootstrap.sh
   ```

2. Install the plugin from **System → Firmware → Plugins** in the OPNsense UI (search for `os-whatsapp-bridge`), or from the CLI:

   ```sh
   pkg install os-whatsapp-bridge
   ```

### 1-line installer (latest GitHub release)

Downloads and installs the latest `.pkg` from [GitHub Releases](https://github.com/hongkongkiwi-selfhosted/opnsense-os-whatsapp-bridge/releases/latest) (falling back to source + the prebuilt `amd64` daemon binary):

```sh
# on the OPNsense firewall, as root
fetch -o - https://raw.githubusercontent.com/hongkongkiwi-selfhosted/opnsense-os-whatsapp-bridge/main/scripts/install.sh | sh
```

You can also download a specific `os-whatsapp-bridge-<version>.pkg` asset from [Releases](https://github.com/hongkongkiwi-selfhosted/opnsense-os-whatsapp-bridge/releases/latest) and run `pkg add -f os-whatsapp-bridge-<version>.pkg`.

### From your dev machine

```sh
git clone https://github.com/hongkongkiwi-selfhosted/opnsense-os-whatsapp-bridge
cd opnsense-os-whatsapp-bridge
./scripts/deploy.sh root@192.168.30.1     # builds the FreeBSD daemon, syncs everything, reloads OPNsense
```

### From source on the firewall

```sh
pkg install rust git
git clone https://github.com/hongkongkiwi-selfhosted/opnsense-os-whatsapp-bridge
cd opnsense-os-whatsapp-bridge
sh scripts/build-freebsd.sh
sh scripts/build-pkg.sh
pkg add -f dist/os-whatsapp-bridge-*.pkg
```

### Uninstall

Remove the package via **System → Firmware → Plugins** or `pkg remove os-whatsapp-bridge` (or `sh scripts/uninstall.sh` if installed outside `pkg`). Linked-device session data in `/var/db/whatsapp-bridge` is preserved until you remove it manually.

## Getting started

1. Open **Services → Messaging Bridges → WhatsApp → Settings**. Enable the bridge, review the listen address and port (default `0.0.0.0:9510`) and select **Save & Apply**.
2. On **Overview**, scan the QR code under **Linked devices → Link a device** on your phone. Choose **Generate QR code** if none is active. To link without a camera, enter your international number and choose **Get code**.
3. Once connected, use **Overview** to send text or media. **Unlink account** clears the saved session after confirmation.
4. Use **API & webhooks → Copy token** to get the API token without displaying it. Configure the webhook in **Settings**, then send a test event from **API & webhooks**. Check **Logs** if the bridge cannot connect.

The **Tools** tab has phone-number lookup, group creation and administration, and actions for messages retained by the bridge. Forwarding depends on the current daemon session. To set up an MCP client, enable MCP in **Settings** and use **Tools → AI agent credentials** to create a token or review OAuth requests.

In **Overview → Send a message**, select **Media** for attachments and voice notes by URL. WhatsApp voice and video calls are outside the bridge's current API. File uploads and received-media downloads use the API below.

## REST API

Base URL: `http://<router-ip>:9510` — all `/api/v1/*` endpoints need `Authorization: Bearer <token>` (the `?token=` query fallback is accepted on the SSE `/api/v1/events` endpoint only, for EventSource clients that cannot set headers).

| Method | Path | Description |
| --- | --- | --- |
| GET | `/healthz` | Liveness probe (no auth) |
| GET | `/` | Self-contained web UI (no auth; asks for the token in-browser) |
| GET | `/api/v1/status` | Session + connection + pairing state |
| GET | `/api/v1/config` | Effective runtime config (no secrets) |
| GET | `/api/v1/qr` | Current pairing QR as inline SVG (`409` when idle) |
| POST | `/api/v1/pair/code` | `{"phone": "+64211234567"}` → 8-char pairing code |
| POST | `/api/v1/pair/cancel` | Cancel an outstanding pairing attempt |
| POST | `/api/v1/pair/restart` | Fresh pairing session (new QR) |
| POST | `/api/v1/logout` | Unlink the device and wipe the local session |
| POST | `/api/v1/send/text` | `{"to": "+64…", "text": "hi"}` |
| POST | `/api/v1/send/media` | `{"to": "…", "type": "image\|video\|audio\|voice\|document\|sticker", "url": "https://…", "b64": "…", "caption": "…", "filename": "…", "mime": "…", "duration": 30}` (`voice` = push-to-talk audio note; URL or base64, max 64 MiB) |
| POST | `/api/v1/send/reaction` | `{"to": "…", "msg_id": "…", "emoji": "👍", "sender": "…", "from_me": false}` (empty emoji removes) |
| POST | `/api/v1/message/revoke` | Delete-for-everyone a previously sent message (`{"to", "msg_id", "sender", "from_me"}`) |
| POST | `/api/v1/message/edit` | Edit the text of a message this device sent (`{"chat", "msg_id", "text"}`) |
| POST | `/api/v1/message/forward` | Forward a session message (`{"to", "chat", "msg_id"}`; session-bound) |
| POST | `/api/v1/chat/read` | Mark a chat read (`{"chat": "<jid>"}`) |
| POST | `/api/v1/chat/typing` | `{"to": "…", "typing": true}` |
| GET | `/api/v1/groups` | Groups this device participates in |
| POST | `/api/v1/groups/create` | `{"subject": "…", "members": ["+64…"]}` |
| POST | `/api/v1/groups/info` | Full metadata for `{"jid"}` (subject, description, settings, participants) |
| POST | `/api/v1/groups/update` | `{"jid", "subject"?, "description"? (string or null), "announce"?, "locked"?, "ephemeral_secs"?}` |
| POST | `/api/v1/groups/participants` | `{"jid", "action": "add\|remove\|promote\|demote", "members": [...]}` |
| POST | `/api/v1/groups/invite` | `{"jid", "reset": false}` → invite link |
| POST | `/api/v1/contacts/check` | `{"users": ["+64…"]}` → registered on WhatsApp / business name |
| POST | `/api/v1/contacts/info` | `{"users": ["+64…"]}` → about/status, picture id, business name |
| GET | `/api/v1/media?id=…` | Download media of a stored message (decrypted; 64 MiB plaintext cap, 404 when unknown/expired; session-bound) |
| GET | `/api/v1/messages?chat=<jid-or-phone>&limit=50&since_id=N` | Recent received messages (ring buffer, capped by retention; newest first). `chat` accepts a phone number or jid; with `since_id` only newer messages are returned, oldest first, so a poller can advance the cursor |
| GET | `/api/v1/events` | Server-sent events: `message`, `receipt`, `undecryptable`, `temporary_ban`, `lagged`, `connected`, `disconnected`, `pairing_qr`, `pairing_code`, `pair_success`, `logged_out`, … |
| POST | `/api/v1/webhook/test` | Deliver a test event synchronously and report the receiver's HTTP status (`409` when no webhook is configured) |

`to` accepts a bare international number (`+64211234567` → `…@s.whatsapp.net`) or a full JID (`123456789@g.us` for groups).

### Examples

```sh
TOKEN=$(cat /var/db/whatsapp-bridge/api-token)
BASE=http://192.168.30.1:9510

# status
curl -s -H "Authorization: Bearer $TOKEN" $BASE/api/v1/status | jq

# send a text
curl -s -X POST -H "Authorization: Bearer $TOKEN" -H 'Content-Type: application/json' \
     -d '{"to":"+64211234567","text":"Hello from the router"}' \
     $BASE/api/v1/send/text

# send an image by URL
curl -s -X POST -H "Authorization: Bearer $TOKEN" -H 'Content-Type: application/json' \
     -d '{"to":"+64211234567","type":"image","url":"https://example.com/cat.jpg","caption":"meow"}' \
     $BASE/api/v1/send/media

# live event stream
curl -N -H "Authorization: Bearer $TOKEN" $BASE/api/v1/events
```

### Webhook payload

```json
{
  "event": "message",
  "data": {
    "ts": 1765700000, "chat": "64211234567@s.whatsapp.net", "sender": "64211234567@s.whatsapp.net",
    "from_me": false, "msg_id": "3EB0…", "type": "text", "text": "ping", "mime": null
  }
}
```

Signature headers: `X-WAB-Signature: sha256=<hex hmac-sha256(secret, body)>` (v1, body only) and `X-WAB-Signature-V2: sha256=<hex hmac-sha256(secret, "<X-WAB-Timestamp>.<body>")>` with an `X-WAB-Timestamp` (unix seconds) header. Prefer v2 and reject timestamps older than a few minutes — v1 is replayable. The secret is the configured **Webhook Secret**, falling back to the API token (a warning is logged when the fallback is active — set a dedicated secret so receivers do not hold full API credentials).

`POST /api/v1/send/media` and the MCP media tool fetch URLs with SSRF protection: http(s) only, no proxies, and the validated DNS answers are pinned for the request (a re-resolve cannot redirect it). The firewall itself, loopback, link-local, multicast and IPv4-mapped forms are always rejected, at every redirect hop (up to 3). For the MCP tool, non-public targets are rejected as well, so an agent with `send` scope cannot read internal HTTP responses out through WhatsApp; the admin REST path may still fetch from a LAN media server. Base64 payloads are capped at 64 MiB, JSON bodies at 2 MiB (96 MiB on the media route), and message text at 64 KiB.

Webhook events go through a bounded queue (512 events, 4 workers). Deliveries are retried up to 3 times with exponential backoff; 4xx responses other than 408/429 are not retried, and a success clears the error. `webhook_last_error` and `webhook_dropped` in `/api/v1/status` report the last failure and any events dropped because the queue was full. Webhooks are best-effort at-least-once per delivery — receivers should tolerate repeats and gaps (there is no durable replay queue). `POST /api/v1/webhook/test` delivers synchronously, so the UI can show the receiver's HTTP status.

## MCP endpoint (AI agents)

The daemon embeds an [MCP](https://modelcontextprotocol.io) server so downstream AI agents (Claude Code, Cursor, …) can control WhatsApp. It is **off by default** and uses credentials that are fully separate from the API token above.

Enable it in *Services → Messaging Bridges → WhatsApp → Settings → Enable MCP Endpoint* (or `WHATSAPP_MCP_ENABLED=1`), then reload. Optional **MCP Base URL** pins the OAuth discovery URLs when accessed behind a proxy or a stable hostname (e.g. `http://fw.lan:9510`).

### Authentication

Two credential kinds, both stored under the data dir and reloadable without a restart:

* **Static agent tokens** — `<data_dir>/mcp-agents.json`, managed from the web UI or:
  ```sh
  # create an agent; the token is shown once
  configctl whatsappbridge mcpagentadd claude-home 'read send'
  # list / revoke
  configctl whatsappbridge mcpagents
  configctl whatsappbridge mcpagentrevoke claude-home
  ```
  Agents authenticate with `Authorization: Bearer wabag_…`.
* **OAuth 2.1 per the MCP spec** — the daemon is its own authorization server: RFC 9728 protected-resource metadata, RFC 8414 server metadata, RFC 7591 dynamic client registration, authorization-code + PKCE (S256 only), refresh-token rotation, and RFC 8707 resource binding. Spec-compliant clients discover everything from the `401` challenge on `POST /mcp`. Registration is open by design, but **tokens are only issued after a human approves the queued request** in the web UI (or `configctl whatsappbridge mcppending` / `mcpapprove <id> [scopes]` / `mcpdeny <id>`).

Hardening on that flow: redirect URIs must be HTTPS (plain HTTP only for loopback callbacks), the requested `resource` must be this daemon's MCP URL, a presented authorization code is burned even when PKCE/redirect checks fail, at most 64 clients are registered (idle ones are reclaimed), JSON-RPC batches are capped at 32, and the approval screen shows the client, scopes and redirect URI so `admin` is an explicit choice. A `read`-scope agent sees the pairing state but not the live pairing code (that needs `admin`).

### Scopes and tools

Every credential carries a scope set that gates the visible tools. `admin` is never granted by default:

| Scope | Tools |
| --- | --- |
| `read` | `whatsapp_status`, `whatsapp_list_groups`, `whatsapp_get_messages`, `whatsapp_check_contact` |
| `send` | `whatsapp_send_text`, `whatsapp_send_media`, `whatsapp_send_reaction`, `whatsapp_edit_message`, `whatsapp_mark_chat_read`, `whatsapp_set_typing` |
| `admin` | `whatsapp_pair_start`, `whatsapp_pair_cancel`, `whatsapp_pair_restart`, `whatsapp_logout`, `whatsapp_revoke_message`, `whatsapp_create_group`, `whatsapp_group_participants` |

MCP admin endpoints (master API token): `GET/POST /api/v1/mcp/agents`, `POST /api/v1/mcp/agents/revoke`, `GET /api/v1/mcp/clients`, `POST /api/v1/mcp/clients/revoke`, `GET /api/v1/mcp/pending`, `POST /api/v1/mcp/approve` (`{"request_id": "…", "decision": "approve"\|"deny", "scopes": […]?}`).

### Claude Code example

```sh
claude mcp add --transport http whatsappbridge http://192.168.30.1:9510/mcp
```

The client gets a `401` challenge, opens the OAuth flow, and the request appears in the daemon web UI for approval. Prefer scripting? Create a static agent token and configure the client's `Authorization` header instead.

> Note: the API is plain HTTP on your LAN. The MCP endpoint honors the same CIDR allow-list as the REST API (`Allowed CIDRs` setting); keep agent credentials inside trusted networks.

## Settings

| Setting | Default | Notes |
| --- | --- | --- |
| Enable | off | Master switch (rc.d + boot autostart) |
| Listen address / port | `0.0.0.0:9510` | API bind; restrict via CIDRs below. IPv6 literals are bracketed automatically (`::` → `[::]:9510`) |
| Data directory | `/var/db/whatsapp-bridge` | Session store (`whatsapp.db`) + `api-token` |
| Device name | `OPNsense Bridge` | Shown in WhatsApp → Linked devices |
| Webhook URL / secret | empty | Signed event delivery |
| Allowed CIDRs | empty | Comma-separated API allow-list (e.g. `192.168.1.0/24`) |
| Enable MCP Endpoint | off | Expose `POST /mcp` + OAuth 2.1 for AI agents |
| MCP Base URL | empty | External URL for OAuth discovery behind a proxy/hostname |
| Skip history sync | on | Don't backfill chat history after pairing (lighter) |
| Message retention | `500` | Received-message ring buffer size (`10`–`100000`) |
| Log level | `info` | `error` / `warn` / `info` / `debug` / `trace` |

## Development

```sh
# PHP syntax & unit tests
find src tests -name '*.php' -print0 | xargs -0 -n1 php -l
php tests/php_unit_test.php

# Daemon unit tests (stable Rust)
cd daemon && cargo test

# Cross-compile the FreeBSD daemon from macOS/Linux (needs rustup + clang)
sh scripts/build-freebsd.sh

# Deploy plugin + daemon to OPNsense over SSH
./scripts/deploy.sh root@192.168.30.1

# Stage / build the FreeBSD .pkg (pkg create runs on FreeBSD)
sh scripts/build-pkg.sh
```

See [AGENTS.md](AGENTS.md) for the architecture map and repo invariants, and [CHANGELOG.md](CHANGELOG.md) for release history.

## Architecture

```
daemon/           Rust daemon: whatsapp-rust session + axum REST/SSE API + MCP + webhooks + embedded UI
src/etc/          rc.d service, plugins.inc.d registration, boot syshook
src/opnsense/     MVC UI (models/controllers/views), configd actions, templates, widget, syslog config
scripts/          build-freebsd.sh, build-pkg.sh, deploy.sh, install.sh, uninstall.sh
.github/          CI: PHP/XML/shell tests + cargo test + native FreeBSD pkg build & release
```

## TrueNAS / Docker

Also packaged as a TrueNAS SCALE app in [`truenas-packages`](https://github.com/hongkongkiwi-selfhosted/truenas-packages/tree/main/apps/whatsapp-bridge): container image `ghcr.io/hongkongkiwi-selfhosted/opnsense-os-whatsapp-bridge` built from this repository's `Dockerfile`.

## Related OPNsense Plugins

Part of the [`hongkongkiwi-selfhosted`](https://github.com/hongkongkiwi-selfhosted) OPNsense plugin collection:

- **[`opnsense-packages`](https://github.com/hongkongkiwi-selfhosted/opnsense-packages)** — Unified signed FreeBSD/OPNsense `pkg` repository.
- **[`os-wechat-bridge`](https://github.com/hongkongkiwi-selfhosted/opnsense-os-wechat-bridge)** — Always-on pure-Rust WeChat (iLink) bridge with REST + SSE API.
- **[`os-rustdesk-server`](https://github.com/hongkongkiwi-selfhosted/opnsense-os-rustdesk-server)** — Self-hosted RustDesk ID/rendezvous (`hbbs`) and relay (`hbbr`) server.

## License

[BSD-2-Clause](LICENSE). Maintained by [hongkongkiwi-selfhosted](https://github.com/hongkongkiwi-selfhosted). WhatsApp and the `whatsapp-rust` library are unaffected third parties; this plugin is not affiliated with Meta.
