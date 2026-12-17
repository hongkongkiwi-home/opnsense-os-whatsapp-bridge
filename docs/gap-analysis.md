# Gap analysis — daemon vs. whatsapp-rust 0.8.0

> **Resolution (2026-12-15):** P0, P1 and P2 items are implemented in release 1.3.0 —
> bounded media download, undecryptable/ban/outdated/expiration handling, receipt-driven
> read flags, pairing UX events, webhook retries, inbound kind coverage, edit/forward,
> voice notes, contact validation and group administration (REST + MCP). 1.3.1 then
> hardened the transport edges (pinned-DNS media fetch with an agent/public-only policy,
> bounded webhook queue, 0600 message store, configd payload files, OAuth resource/code
> handling, CSP on both UIs); see CHANGELOG. Item-by-item notes below are kept for
> reference; §5 rows that remain unexposed (status posting, media re-upload,
> communities/newsletters/business/labels) stay deliberate scope cuts.

Audited 2026-12-15 against the exact pinned sources (`whatsapp-rust` 0.8.0 + `wacore` 0.8.0 from crates.io, published 2026-11-30) and upstream git history (`oxidezap/whatsapp-rust`) through 2026-12-14. Scope: every library touchpoint in `daemon/src` (builder, events, client subsystems, media, storage) — the OPNsense plugin layer was audited separately and conforms.

## 1. Version, MSRV, features — OK

- Pinned `0.8.0` is the newest crates.io release; no drift on crates.io, but ~40 upstream fixes landed since (see §7).
- `rust-version = "1.95"` matches the library's MSRV (1.95).
- Feature set (`sqlite-storage`, `sqlite-storage-bundled`, `tokio-transport`, `tokio-runtime`, `tokio-native`, `signal`) is coherent; TLS provider handled by transport; `SqliteStore::open`, `Bot::builder().with_backend/…`, `bot.spawn()`/`handle.shutdown()` all match current APIs.
- Auto-reconnect: library default is enabled — daemon correctly relies on it and only mirrors state flags.

## 2. Lifecycle & pairing — mostly correct, 3 UX gaps

Correct: QR-exhaustion auto-restart, `LoggedOut`/`StreamReplaced` recovery with manual-logout window, `wait_for_socket_ready` before pair-code, store wipe on logout, `manual_logout_until` suppression.

| Gap | Detail |
|---|---|
| `Event::QrScannedWithoutMultidevice` unhandled | User scans QR with multi-device disabled → UI just shows QR expiring. Should `set_pair_error("enable multi-device …")` so the UI is actionable. |
| `Event::PairingCodeRefresh` unhandled | Server-refreshed pair codes never update `AppState` (stale/expired code shown). If `force_manual`, re-request. |
| `presence().set_unavailable()` never called | Graceful stop/reconfigure leaves "available" presence while offline. Minor. |

## 3. Unhandled `Event` variants (the biggest cluster)

`handle_event_inner` handles 11 variants; everything else falls into `_ => {}`. Operationally relevant ones:

| Event | Why it matters | Suggested handling |
|---|---|---|
| `UndecryptableMessage` | Messages that fail to decrypt (sender-key changes, PDO) vanish without trace. | log::warn + broadcast/webhook `{"event":"undecryptable","chat":…}` (content never available, so privacy-safe). |
| `TemporaryBan` | Server-side ban (code + duration). Daemon keeps "running" while effectively dead. | log::error + status field (`ban_expired_secs`) + webhook; avoid restart hammering. |
| `ClientExpirationChanged` | Server pushed a retirement deadline for this build — fatal for an always-on appliance. | log::error + status field + webhook. |
| `ClientOutdated` / `ConnectFailure` / `StreamError` | Diagnostics for "bridge looks up but isn't". | log + broadcast. |
| `Receipt` | Delivery/read receipts for our outgoing messages — `StoredMessage.read` is currently just `is_from_me`. | Map `message_ids` (+ type) to stored messages; upgrades read/delivered flags, useful to webhook consumers. |
| `GroupUpdate` | Group subject/participant changes. | Optional webhook event. |
| `ChatPresence` / `Presence` | Contact typing/online signals. | Optional webhook event. |
| `IncomingCall` / `MissedCall` / `CallEndedElsewhere` | Calls are otherwise invisible; a bridge that never rings should still report. | Optional webhook event (auto-decline is a policy decision — `voip().reject_call` exists). |
| `AppStateSyncFailed` / `DirtyState` | Sync health. | log + status field. |

## 4. Inbound message coverage — silent drops

`describe()` maps only: image, video, audio (ptt→voice), document, sticker, plain/extended text. `ingest_message` drops `protocol` and `unknown` kinds **before** store/broadcast/webhook. Consequences — nothing below ever reaches the webhook, SSE, or `messages.jsonl`:

- `reaction_message` — inbound reactions invisible.
- `protocol_message` revokes — "message was deleted" invisible.
- `location_message` / `live_location_message`, `contact_message` / `contacts_array_message`, `poll_creation_message`, `album_message`, `template/list/buttons/interactive`, `order_message`.

Recommendation: keep text blank but classify kinds (reaction → `{"event":"message_reaction"}`, revoke → `{"event":"message_revoked"}`, others → kind + empty body) so consumers see *that* something arrived. This is metadata, not content — consistent with the dashboard policy.

## 5. Outbound/feature surface vs. library capabilities

Exposed today: `send/text`, `send/media` (image/video/audio/document/sticker via upload), `send/reaction`, `message/revoke`, `chat/read`, `chat/typing`, `groups` (list only), `media` (download), MCP tools (read/send/admin scopes).

Library capabilities **not** exposed (checked signatures in 0.8.0):

| Capability | Library API | Notes |
|---|---|---|
| Message editing | `Client::edit_message(EditRequest)` (+raw variants) | Natural next endpoint `/api/v1/message/edit`. |
| Forwarding | `Client::forward_message(&Jid, &msg)` | `/api/v1/message/forward`. |
| Voice notes | `AudioOptions::with_ptt/with_waveform/with_duration_seconds` | API has no voice-note path (ptt flag never set). |
| Recipient validation | `contacts().is_on_whatsapp`, `get_user_info`, `find_by_username` | Cheap pre-send check + account info endpoint. |
| Polls | `polls().create/create_quiz/vote/aggregate_votes` | |
| Group admin | `groups()`: create, subject/description, add/remove/promote/demote participants, announce, ephemeral, invite links (`accept_group_invite`, `revoke_request_code`), membership approval | Matches the MCP `admin` scope story. |
| Profile | `profile().set_push_name/set_status_text/set_profile_picture` | Push name only settable via config+restart today. |
| Status posting | `status().send_text/send_image/send_video/revoke` | |
| Media re-request | `media_reupload().request/request_many` | Recover media older than the current session (currently documented as session-only). |
| Communities/newsletters/business/labels | full subsystems | Probably out of scope for a bridge; fine to skip. |

## 6. Media & webhook robustness

- **`DownloadLimits::default()` is unlimited** (`download/budget.rs`: `Default` ⇒ `bounds: None`). `GET /api/v1/media` buffers the whole plaintext in memory — a large file can OOM the router. Use `DownloadLimits::new(wire, plaintext)` bounded to the same 64 MB policy as `fetch_media`, or stream via `download_to_writer`.
- Webhook dispatch is fire-and-forget (single attempt, 10 s timeout, warn on failure). A receiver that is down loses events permanently. Bounded retry with backoff (and/or persist-and-replay) would make the contract at-least-once; document whichever is chosen.
- `fetch_media` SSRF guard, manual redirect validation, v1+v2 HMAC signatures: correct as documented.
- `UploadResponse` / `MediaOptions` non-exhaustive usage in `api.rs` matches the library's `#[non_exhaustive]` guidance.

## 7. Upstream drift since 0.8.0 (watch for 0.8.1)

Notable fixes upstream (2026-12-13/14 batch): named 406 send rejections, sender-key distribution failure exposure, download writer leak fix, media host failover stop on 429/507, group roster corruption recovery, retry-count parsing, read-receipt privacy refresh. Per AGENTS.md, re-check `Bot::builder`/event names when bumping.

## 8. Docs drift (minor)

README's REST reference lists 19 routes but omits `/api/v1/send/reaction`, `/api/v1/message/revoke`, `/api/v1/chat/read`, `/api/v1/chat/typing`, `/api/v1/groups` (mentioned only collectively). Sync the endpoint table.

## Priority actions

- **P0:** bound `DownloadLimits` (§6); handle `UndecryptableMessage` (§3); surface `TemporaryBan`/`ClientExpirationChanged`/`ClientOutdated` (§3).
- **P1:** pairing UX events (§2); webhook retry (§6); inbound kind coverage for reactions/revokes (§4).
- **P2:** edit/forward endpoints, voice notes, recipient validation, group admin, receipt-driven read flags (§5, §3).
