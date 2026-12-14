# Changelog

All notable changes to this project are documented here. Format based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).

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
