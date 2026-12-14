# Changelog

All notable changes to this project are documented here. Format based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).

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
