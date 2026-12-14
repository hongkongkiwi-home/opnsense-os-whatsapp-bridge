# AGENTS.md — OPNsense WhatsApp Bridge (`os-whatsapp-bridge`)

## Architecture
- **Rust daemon (`daemon/`):** single FreeBSD binary (`whatsappbridge-daemon`) built on the [whatsapp-rust](https://github.com/oxidezap/whatsapp-rust) multi-device library. Serves the token-authenticated REST + SSE API (axum), renders pairing QRs (SVG), dispatches HMAC-signed webhooks, keeps a bounded in-memory message ring, and hosts a self-contained web UI (`daemon/src/webui.rs`, no CDN).
- **OPNsense MVC plugin (`src/opnsense/mvc/`):** PHP 8 + Volt under `OPNsense\WhatsappBridge`; model persists to `/conf/config.xml` (`<OPNsense><WhatsappBridge><general>`); ACL `page-services-whatsappbridge`; dashboard widget (`WhatsappBridge.js`).
- **Configd (`src/opnsense/service/`):** `actions_whatsappbridge.conf` → `whatsappbridge_ctl.sh` (python3: reads `/conf/config.xml`, calls the daemon API on 127.0.0.1 with the token from `<data_dir>/api-token`); Volt template renders `/etc/rc.conf.d/whatsappbridge` env vars.
- **Service (`src/etc/`):** `rc.d/whatsappbridge` runs the daemon under `daemon(8)` (`-S -T whatsappbridge` syslog tag, pidfile `/var/run/whatsappbridge.pid`); `rc.syshook.d/start/91-*` autostarts on boot; syslog filter routes daemon logs.

## Commands
```sh
# PHP syntax & unit tests
find src tests -name '*.php' -print0 | xargs -0 -n1 php -l
php tests/php_unit_test.php

# Daemon unit tests (stable toolchain; lock_api needs >=1.86)
cd daemon && cargo +stable test

# Cross-compile the FreeBSD amd64 daemon from macOS/Linux (rustup + clang; downloads a FreeBSD sysroot on first run)
sh scripts/build-freebsd.sh

# Deploy plugin + daemon to OPNsense over SSH
./scripts/deploy.sh root@192.168.30.1

# Stage / build the FreeBSD .pkg (pkg create runs on FreeBSD)
sh scripts/build-pkg.sh
```

## Non-Obvious Invariants
- **Daemon API contract:** all `/api/v1/*` endpoints (except `/healthz` and the web UI shell) require `Authorization: Bearer <token>`; optional `WHATSAPP_ALLOWED_CIDR` gates client IPs in-process. `GET /api/v1/qr` returns `409` when no pairing is active.
- **Token location:** `<data_dir>/api-token`, generated at first start, chmod 0600. The ctl script reads it directly (root) — never log or echo it.
- **Logout wipes state:** `POST /api/v1/logout` shuts the bot down, deletes the sqlite store in `<data_dir>` and rebuilds a fresh pairing session; session data lives only in `<data_dir>/whatsapp.db*`.
- **Auto-recovery:** QR exhaustion while unpaired auto-restarts pairing after 3s; server-side logouts (`LoggedOut` / `StreamReplaced`) auto-wipe the store and restart pairing — skipped within 30s of a manual logout (`manual_logout_until` in AppState).
- **Media keys stay in memory:** `MediaMeta` (direct_path/media_key/hashes) lives only in the ring-buffer side map — served by `GET /api/v1/media?id=…` while the session is live, never serialized to webhooks/API/lists or `messages.jsonl`.
- **Messages persist** in `<data_dir>/messages.jsonl` (safe fields only) and are reloaded on boot; media download therefore only covers the current daemon run. Boot keeps the *newest* `message_retention` entries and compacts the file to them; `mark_chat_read` state lives in the `read-chats.json` sidecar.
- **fetch_media is SSRF-guarded**: http(s) only; loopback/link-local/unspecified targets rejected per hop (`webhook::validate_media_url`), manual redirect follow (max 3) on the no-redirect `http_media` client. Webhook payloads carry `X-WAB-Signature` (v1, body-only) *and* `X-WAB-Signature-V2` over `"<X-WAB-Timestamp>.<body>"` — prefer v2.
- **Media options structs are `#[non_exhaustive]`** (whatsapp-rust): construct via `Default::default()` + field assignment, never struct literals — same for event payloads (`PairingQrCode`, …) which are also non-exhaustive.
- **whatsapp-rust versions:** MSRV is stable Rust (check `daemon/Cargo.toml` `rust-version`); the library moves fast, re-check `Bot::builder`/event names after bumps. TLS provider (ring) is installed by the transport crate itself.
- **Non-exhaustive JSON:** `MessageInfo.timestamp.as_secs()`, `SendResult { message_id, to }`, `UploadResponse { url, direct_path, media_key, file_sha256, file_enc_sha256, file_length, … }` are the wire facts relied on by `api.rs`/`events.rs`.
- **OPNsense cache & migrations:** after deploying MVC/Menu/ACL/Model changes run `configd restart`, `run_migrations.php OPNsense/WhatsappBridge`, `configctl template reload OPNsense/WhatsappBridge`, and `/usr/local/etc/rc.configure_plugins POST_INSTALL` (deploy.sh does all of this).
- **Version bump:** Makefile `PLUGIN_VERSION`, `daemon/Cargo.toml` `version`, and `src/opnsense/version/whatsapp-bridge` move together (the PHP test asserts Makefile == version file).
