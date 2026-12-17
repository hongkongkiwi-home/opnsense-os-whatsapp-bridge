# Changelog

All notable changes to this project are documented here. Format based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).

## [1.3.1] - 2026-12-15

### Fixed
- **History sync was inverted.** The Volt template rendered `whatsappbridge_skip_history_sync` as the *opposite* of the Settings checkbox, so the default ("Skip History Sync" enabled) actually requested a full chat backfill on pairing. The template now maps the field straight through.
- **Outbound media fetch could loop forever.** `fetch_media` documented "up to 3 redirects" but had no counter; a redirect cycle hung the request. It now stops after 3 hops.
- **Outbound media fetch buffered before enforcing the size cap**, so an oversized or length-lying response could exhaust the daemon's memory. The body is now streamed under a hard cap, with an early `Content-Length` rejection.
- **SSRF bypass via IPv4-mapped IPv6.** `http://[::ffff:127.0.0.1]/…` (and other `::`-compatible forms) reached the loopback despite the guard. Also refused now: `0.0.0.0/8`, broadcast and multicast targets.
- **Relative redirects dropped the port.** A `Location: /next.jpg` from `http://host:8080/…` resolved to port 80. The authority (including a bracketed IPv6 literal) is now rebuilt correctly.
- **`http://[::1]/x` (bracketed IPv6, no port) parsed into a garbage host.**
- **Base64 media uploads bypassed the size cap** and the URL path ignored the origin's `Content-Type`. Both send paths now share one validated reader capped at 64 MiB.
- **`/api/v1/webhook/test` reported success with no webhook configured**; it now returns 409 with a reason.
- **`POST /api/v1/chat/read` marked messages read locally before WhatsApp confirmed**, so a failed send left the bridge reporting a chat as read.
- **`POST /api/v1/logout` armed the manual-logout suppression window even when it returned 409 "not paired"**, blocking server-side auto-recovery for 30 s. Same fix for the MCP `whatsapp_logout` tool.
- **The UI Log Level dropdown rendered empty**: the form field had no `<Options>` list.
- **The `whatsappbridge_ctl.sh` API client only ever connected to 127.0.0.1**, so a non-wildcard `listen_address` made the OPNsense UI report the (healthy) daemon as unavailable. It now connects to the configured address, and the status probe times out after 5 s instead of 60 s.
- **`daemon(8) -r` respawned without a delay**, so a bind failure (port taken, bad `WHATSAPP_LISTEN`) spun the binary as fast as the kernel could fork. Added `-R 10`.
- **`uninstall.sh` left `/usr/local/etc/rc.conf.d/whatsappbridge`** behind, keeping the daemon enabled after removal.
- **CI was red**: `cargo clippy -D warnings` failed on `io_other_error` and `blocks_in_conditions`.
- Deeply nested view-once/ephemeral wrapper messages could recurse without bound; classification now stops at 4 levels.
- **Message history could become world-readable after a restart.** Boot compaction rewrote `messages.jsonl` with the default umask (0644) and `read-chats.json` was written non-atomically; both are now tmp+rename with mode 0600, and the log is compacted periodically while the daemon runs instead of only at boot.
- **Boot slurped the whole message log** before applying retention (an oversized file could exhaust a small router's memory); it now streams a bounded tail with a 1 MiB line cap. Reloaded messages also no longer advertise `has_media`, since the media keys are session-only.
- **Redelivered messages were stored twice** (ring, webhook, `messages.jsonl`) after a reconnect or offline sync; message ids in the retained ring are deduped.
- **Auto-recovery gave up too early** when the client still reported "logged in" 2 s after a server logout; it now retries for ~30 s and never wipes a session that a newer bot generation replaced.
- **Pairing codes were written to syslog in cleartext**; only the TTL is logged now.
- **IPv4 clients were locked out on a dual-stack (`::`) listener**: `ip_allowed` compared `::ffff:a.b.c.d` peers as IPv6. Peer addresses are canonicalised before CIDR matching.
- **`GET /api/v1/messages?chat=` compared raw strings**, so a phone number never matched a stored jid; it is normalised now.
- **A malformed percent-escape** (`%1` followed by a multi-byte UTF-8 character) panicked the OAuth URL decoder.
- **Authorization codes stayed valid after a failed PKCE/redirect/resource check**; a presented code is now burned (RFC 6749 single use).
- **The OAuth authorize endpoint accepted any `resource` value** and any `state` length; the resource must be this daemon's MCP URL (RFC 8707) and `state` is capped at 512 characters.
- **Redirect URI policy tightened**: plain `http` only for loopback (RFC 8252), no `#` fragments, and `javascript:`/`data:`/`file:`-style schemes are refused.
- **`whatsapp_status` leaked the live pairing code to `read`-scope agents**; it is redacted unless the caller holds `admin`.
- **MCP JSON-RPC batches had no size cap**, tool calls no concurrency bound, and the protocol-version header was enforced on the OAuth endpoints (breaking token exchange for older clients). Batches are capped at 32, tool calls run under a 4-permit semaphore, and the version check applies to `/mcp` only.
- **The embedded web UI's QR buttons disabled themselves permanently** (`event.currentTarget` is null after `await`), non-text messages rendered `[undefined]`, the token gate re-focused on every failed poll, and changing the token left SSE/MCP polling dead. The page is also served with a CSP, `X-Frame-Options`, `nosniff` and a per-response script nonce now.
- **`send_text`/`edit` accepted arbitrarily long text** and `parse_target` silently extracted digits from arbitrary strings; both are validated (64 KiB, 6–20 digits, allowed separators only).
- **`logout` could hang on a wedged socket** (bounded to 15 s now), and any endpoint accepted a 128 MiB JSON body (2 MiB now, 96 MiB only on the media route).
- **The shared HTTP client had no connect/read timeout**, so a wedged WhatsApp media transfer could hang forever.
- **`/api/v1/webhook/test` claimed "dispatched" without knowing the outcome**; it now delivers synchronously and reports the receiver's HTTP status.
- **MCP OAuth pages** had no CSP and used an inline-script refresh; they now use a meta refresh with strict headers, and the authorization redirect carries `Cache-Control: no-store`.
- **The OPNsense UI's own messages/tool payloads could be truncated by configd's 4 KB request cap** (a cut at a quote boundary could even send a shortened message silently); large payloads now travel via a private temp file and the backend rejects anything still too large.

### Added
- `GET /api/v1/messages?since_id=N` for incremental polling, and a `{"event":"lagged","missed":N}` SSE notice so consumers can resync instead of silently missing events.
- `POST /api/v1/send/media` derives a document filename from the URL's last path segment when none is given, and accepts the origin `Content-Type`.
- MCP `whatsapp_send_media` gained `voice` (push-to-talk) and `duration`, matching the REST handler.
- `webhook_dropped` in `/api/v1/status` (events lost to a full webhook queue).
- A `sendtextjson` configd action and temp-file payloads for `tools`, so long messages and tool JSON no longer hit configd's 4 KB limit.
- Release artifacts include `SHA256SUMS`; `install.sh` verifies the package/binary against it, and `deploy.sh` uploads the daemon atomically.

### Changed
- `POST /api/v1/send/media` and MCP media sends share one payload reader (`api::read_media_payload`), removing the duplicated base64/URL logic; base64 `data:` URIs keep their declared type.
- Webhook delivery runs through a bounded queue (512 events, 4 workers): no unbounded task spawn, no retry on a 4xx rejection (except 408/429), a fresh timestamp per attempt, URL-free error strings, and results ordered by sequence so a late failure cannot mask a newer success.
- Outbound media fetches pin the validated DNS answers for the request (no rebinding TOCTOU), disable proxies, and enforce a 300 s total deadline; MCP agents may only fetch public addresses.
- OAuth dynamic client registration is capped at 64 registrations; idle entries (never reached a pending request or a token) are reclaimed oldest-first, and expired token sets are pruned so `mcp-oauth.json` cannot grow without bound. The cache also revalidates on file length, not just mtime.
- `GET /api/v1/mcp/agents` returns `token_id` (an 8-hex SHA-256 hint) instead of leaking the first 12 characters of a live agent token.
- `GET /api/v1/media` returns 404 (was 400) when no stored media matches the id, and downloads carry a safe filename extension plus `nosniff`.
- `whatsappbridge_ctl.sh` does one Python pass for config lookup + request instead of three, ignores proxy environment variables, and connects to the configured (non-wildcard) listen address.
- The rendered `/etc/rc.conf.d/whatsappbridge` is mode 0600 (`+TARGETS`) because it can contain the webhook secret; the Volt template brackets IPv6 listen addresses (`::` → `[::]:9510`).
- `tokenAction` is POST-only, and `reconfigure` reports a failed service start instead of a blanket success.
- Plugin scripts are executable in the git index; the official `make package` build previously installed them non-executable.
- Version 1.3.1 across Makefile / Cargo.toml / plugin version metadata.

## [1.3.0] - 2026-12-15

### Added
- Message edit and forward: `POST /api/v1/message/edit` (own messages) and `/api/v1/message/forward` (session-bound raw payloads, bounded ring).
- Group administration: `/api/v1/groups/create|info|update|participants|invite` plus MCP admin tools `whatsapp_create_group`, `whatsapp_group_participants`.
- Recipient validation: `POST /api/v1/contacts/check` (registered / business name) and `/api/v1/contacts/info` (about/status, picture, business) plus MCP read tool `whatsapp_check_contact`.
- Voice notes: `type: "voice"` (push-to-talk) and an optional `duration` field on `/api/v1/send/media` (audio/video).
- Inbound coverage: reactions, message revocations, locations, live locations, contacts, polls, albums, group invites, orders and template/list/interactive messages are now stored, broadcast and webhooked (text-only metadata for structured kinds); view-once/ephemeral wrappers are unwrapped.
- New webhook/SSE events: `receipt` (flips stored `read` flags on read receipts), `undecryptable`, `temporary_ban`, `client_expiration_changed`, `client_outdated`, `pairing_code_refresh`.
- `/api/v1/status` now reports `last_message_ts`, `ban`, `client_expires_at`, `client_outdated` and `webhook_last_error`; the dashboard widget shows banned/outdated states.
- Webhook deliveries retry 3 times with backoff; last failure is surfaced in status.

### Changed
- Media download (`GET /api/v1/media`) is now bounded at 64 MiB plaintext (68 MiB wire) via the library's streaming download path; the bundled HTTP client implements async streaming.
- Pairing-code refreshes and QR scans without multi-device now surface actionable errors instead of silent expiry.
- Device presence is set unavailable on graceful stop/reconfigure.

### Fixed
- Server ban / outdated-build / expiration events were silently ignored (`_ => {}`).
- Daemon restart loop: the graceful-shutdown `select!` raced the HTTP server against a bare 8-second sleep, so every instance exited after 8s and `daemon(8) -r` respawned it indefinitely. The drain window now only starts after a real shutdown signal.
- `service whatsappbridge stop/restart` never stopped the service: `daemon(8) -r` respawns the child whenever it exits, so rc.d now signals the supervisor first. Bot shutdown (and presence cleanup) is bounded to 10s/5s so a wedged socket cannot stall the stop either.
- README REST reference was missing 5 endpoints.

## [1.2.2] - 2026-12-15

### Changed
- Dashboard widget is setup/status oriented only: no message content is exposed on the dashboard. Shows pairing/connection state (linked to the setup page when attention is needed), phone, uptime, stored-message count, webhook state, and a content-free last-activity timestamp.
- Daemon status (`/api/v1/status`) now includes `last_message_ts` (timestamp of the newest stored message) for dashboards.

## [1.1.0] - 2026-12-14

### Added
- Received media download: `GET /api/v1/media?id=…` decrypts media of stored messages (session-bound).
- Message actions: reactions (`send/reaction`), revoke-for-everyone (`message/revoke`), chat mark-read (`chat/read`), typing indicators (`chat/typing`), joined groups list (`groups`).
- Received messages persisted to `messages.jsonl` and reloaded on restart.
- Automatic re-pairing: QR sessions regenerate while unpaired; server-side logouts (device removed / session replaced) wipe the store and restart pairing automatically.
- Presence: device marks itself available on connect.
- Web UI: per-message actions (reactions / mark read / media download), media sender (type + URL + caption), API-exposure indicator, copy-curl examples.

### Fixed
- Status API exposes pairing countdown fields (UI countdowns were dead).
- rc.d: values containing spaces (default device name) corrupted the daemon command line.
- Daemon shutdown could hang on open SSE connections.
- deploy: stop the service before replacing the binary ("Text file busy"); remote stop via POSIX sh (csh incompatibility).
- CI: FreeBSD VM build OOM (LTO/job caps, target-dir sync removal).

### Changed
- Version 1.1.0 across Makefile / Cargo.toml / plugin version metadata.

## [1.0.0] - 2026-12-14

### Added
- Always-on WhatsApp bridge daemon (`whatsappbridge-daemon`, Rust, built on whatsapp-rust 0.8) with a token-protected REST + SSE API on the router.
- QR-code and phone-number pairing flows surfaced in the OPNsense UI (inline SVG QR, pairing-code entry, cancel/unlink).
- Send text and media (image/video/audio/document/sticker) by URL or base64; recent-message ring buffer with configurable retention.
- Signed JSON webhooks (HMAC-SHA256 `X-WAB-Signature`), live SSE event stream, webhook test button.
- OPNsense service management: rc.d unit with `daemon(8)` supervision, boot syshook autostart, configd start/stop/restart/reconfigure.
- Settings model (listen address/port, data dir, device name, webhook URL/secret, CIDR allow-list, history-sync skip, retention, log level) with template-rendered rc.conf.d env vars.
- Dashboard widget, syslog-ng filter, API token reveal/copy, test-send, log viewer.
- Build tooling: FreeBSD cross-compile script (rust-lld + sysroot, C deps supported), native pkg builder, deploy/install/uninstall scripts, GitHub Actions test + release pipeline.
