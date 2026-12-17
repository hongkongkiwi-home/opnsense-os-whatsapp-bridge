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
- **Daemon API contract:** all `/api/v1/*` endpoints (except `/healthz` and the web UI shell) require `Authorization: Bearer <token>`; optional `WHATSAPP_ALLOWED_CIDR` gates client IPs in-process. `GET /api/v1/qr` returns `409` when no pairing is active. JSON bodies are capped at 2 MiB; `/api/v1/send/media` alone accepts 96 MiB (64 MiB payload + base64), and text is capped at 64 KiB.
- **Token location:** `<data_dir>/api-token`, generated at first start, chmod 0600 from creation. The ctl script reads it directly (root) — never log or echo it. `tokenAction` is POST-only.
- **Logout wipes state:** `POST /api/v1/logout` shuts the bot down, deletes the sqlite store in `<data_dir>` and rebuilds a fresh pairing session; session data lives only in `<data_dir>/whatsapp.db*`.
- **Auto-recovery:** QR exhaustion while unpaired auto-restarts pairing after 3s; server-side logouts (`LoggedOut` / `StreamReplaced`) auto-wipe the store and restart pairing — retried for up to 30s, skipped within 30s of a manual logout, and abandoned if a newer bot generation was started meanwhile (`bot_generation`).
- **Media keys stay in memory:** `MediaMeta` (direct_path/media_key/hashes) lives only in the ring-buffer side map — served by `GET /api/v1/media?id=…` while the session is live, never serialized to webhooks/API/lists or `messages.jsonl`.
- **Messages persist** in `<data_dir>/messages.jsonl` (safe fields only) and are reloaded on boot; media download therefore only covers the current daemon run. Boot keeps the *newest* `message_retention` entries and rewrites the file with mode 0600; a long-running daemon compacts it again once it doubles the retention. Redelivered message ids are ignored (dedup ring). `mark_chat_read` state lives in the `read-chats.json` sidecar (atomic, 0600).
- **fetch_media is SSRF-guarded**: http(s) only, no proxies, resolved addresses are validated *and pinned* for the request (`resolve_to_addrs`), manual redirect follow (max 3, total 300s). Loopback/link-local/multicast/IPv4-mapped targets are always rejected; private/ULA/CGNAT targets are rejected for MCP agents but allowed for the admin REST path (LAN media servers). Payload capped at 64 MiB by streaming.
- **Webhooks** go through a bounded queue (512) drained by 4 workers, 3 attempts with backoff, no retry on 4xx except 408/429, fresh timestamp per attempt; `webhook_last_error`/`webhook_dropped` surface failures. Webhook payloads carry `X-WAB-Signature` (v1, body-only) *and* `X-WAB-Signature-V2` over `"<X-WAB-Timestamp>.<body>"` — prefer v2.
- **Media options structs are `#[non_exhaustive]`** (whatsapp-rust): construct via `Default::default()` + field assignment, never struct literals — same for event payloads (`PairingQrCode`, …) which are also non-exhaustive.
- **whatsapp-rust versions:** MSRV is stable Rust (check `daemon/Cargo.toml` `rust-version`); the library moves fast, re-check `Bot::builder`/event names after bumps. TLS provider (ring) is installed by the transport crate itself.
- **Non-exhaustive JSON:** `MessageInfo.timestamp.as_secs()`, `SendResult { message_id, to }`, `UploadResponse { url, direct_path, media_key, file_sha256, file_enc_sha256, file_length, … }` are the wire facts relied on by `api.rs`/`events.rs`.
- **OPNsense cache & migrations:** after deploying MVC/Menu/ACL/Model changes run `configd restart`, `run_migrations.php OPNsense/WhatsappBridge`, `configctl template reload OPNsense/WhatsappBridge`, and `/usr/local/etc/rc.configure_plugins POST_INSTALL` (deploy.sh does all of this).
- **configd payloads:** configd reads at most 4096 bytes per request and shlex-splits it, so large data never travels as a parameter. `tools` and `sendtextjson` take a private temp-file path (`tempnam(...,'wab-')`, 0600, removed after reading); small parameters stay inline.
- **Rendered env file is 0600:** `+TARGETS` has the 4th field `600` because `/etc/rc.conf.d/whatsappbridge` can contain the webhook secret.
- **Scripts must be executable in git:** `git ls-files -s` mode `100755` for `src/opnsense/scripts/**`, `src/etc/rc.d/*`, `src/etc/rc.syshook.d/start/*` and `scripts/*.sh`; the package build preserves modes, and CI fails otherwise.
- **IPv6 listen addresses** are bracketed by the Volt template (`::` → `[::]:9510`); the ctl script maps wildcard binds to loopback for its API calls.
- **Version bump:** Makefile `PLUGIN_VERSION`, `daemon/Cargo.toml` `version`, and `src/opnsense/version/whatsapp-bridge` move together (the PHP test asserts Makefile == version file).
