# Changelog

All notable changes to this project are documented here. Format based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).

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
