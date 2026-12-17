//! Event handling: connection lifecycle, pairing progress, inbound messages.

use crate::state::{AppState, MediaMeta, StoredMessage};
use std::sync::Arc;
use whatsapp_rust::wacore::types::events::Event;
use whatsapp_rust::waproto::whatsapp as wa;

/// Boxed to break the opaque-type cycle: handle_event → start_bot → the bot's
/// on_event closure → handle_event.
pub fn handle_event<'a>(
    state: &'a Arc<AppState>,
    client: &'a Arc<whatsapp_rust::Client>,
    event: &'a Event,
) -> std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send + 'a>> {
    Box::pin(handle_event_inner(state, client, event))
}

async fn handle_event_inner(
    state: &Arc<AppState>,
    client: &Arc<whatsapp_rust::Client>,
    event: &Event,
) {
    match event {
        Event::Connected(_) => {
            state.set_connected(true);
            log::info!("connected to whatsapp servers");
            if let Err(e) = client.presence().set_available().await {
                log::debug!("presence set_available failed: {e}");
            }
            state.broadcast(serde_json::json!({"event": "connected"}));
        }
        Event::Disconnected(reason) => {
            state.set_connected(false);
            log::info!("disconnected: {reason:?}");
            state.broadcast(serde_json::json!({"event": "disconnected"}));
        }
        Event::PairSuccess(info) => {
            let phone = info.id.to_string();
            log::info!(
                "paired as {phone} (business={:?}, platform={:?})",
                info.business_name,
                info.platform
            );
            state.set_phone(Some(phone.clone()));
            state.set_logged_in(true);
            state.broadcast(serde_json::json!({"event": "pair_success", "phone": phone}));
        }
        Event::PairError(_) => {
            state.set_pair_error("pairing attempt rejected".to_string());
            log::warn!("pair error event");
            state.broadcast(serde_json::json!({"event": "pair_error"}));
        }
        Event::PairingQrCode(qr) => {
            state.set_qr(qr.code.clone(), qr.timeout);
            log::info!("qr code refreshed (valid {}s)", qr.timeout.as_secs());
            state.broadcast(serde_json::json!({
                "event": "pairing_qr",
                "expires_secs": qr.timeout.as_secs(),
            }));
        }
        Event::PairingCode(pc) => {
            state.set_pair_code(pc.code.clone(), pc.timeout);
            // Never log the code itself: it authorises linking a device, and
            // syslog may be readable by less privileged local users.
            log::info!("pairing code issued (valid {}s)", pc.timeout.as_secs());
            state.broadcast(serde_json::json!({
                "event": "pairing_code",
                "expires_secs": pc.timeout.as_secs(),
            }));
        }
        Event::PairingCodeError(err) => {
            state.set_pair_error(err.error.clone());
            log::warn!("pairing code error: {}", err.error);
            state.broadcast(serde_json::json!({
                "event": "pairing_code_error",
                "error": err.error,
            }));
        }
        Event::PairingQrCodesExhausted(_) => {
            // QR refs live ~160s total; WA Web regenerates pairing sessions
            // indefinitely while unpaired, so do the same: schedule a fresh
            // client (which requests new QR refs) shortly after exhaustion.
            log::warn!("pairing qr codes exhausted; auto-restarting pairing session");
            state.broadcast(serde_json::json!({"event": "pairing_qr_exhausted"}));
            let st = state.clone();
            let generation = state.bot_generation();
            tokio::spawn(async move {
                tokio::time::sleep(std::time::Duration::from_secs(3)).await;
                // Only restart while the session is still unpaired and was not
                // rebuilt by someone else in the meantime.
                if st.bot_generation() != generation
                    || crate::state::AppState::is_logged_in(&st).await
                {
                    return;
                }
                if let Err(e) = crate::start_bot(st.clone(), false).await {
                    log::error!("auto pairing restart failed: {e}");
                }
            });
        }
        Event::LoggedOut(logout) => {
            state.set_logged_in(false);
            state.set_connected(false);
            log::warn!(
                "logged out by server (on_connect={} reason={:?})",
                logout.on_connect,
                logout.reason
            );
            state.broadcast(serde_json::json!({"event": "logged_out"}));
            schedule_recovery(state, "logged out by server");
        }
        Event::StreamReplaced(_) => {
            // Another linked device replaced this session; pairing must restart.
            log::warn!("session replaced by a newer linked device");
            state.set_logged_in(false);
            state.set_connected(false);
            state.broadcast(serde_json::json!({"event": "logged_out"}));
            schedule_recovery(state, "session replaced");
        }
        Event::UndecryptableMessage(undecryptable) => {
            // Never carries content, so the notification is privacy-safe. It
            // exists so "the bridge received something" does not silently lie.
            let info = &undecryptable.info;
            log::warn!(
                "undecryptable message {} in {} (unavailable={} mode={:?})",
                info.id,
                info.source.chat,
                undecryptable.is_unavailable,
                undecryptable.decrypt_fail_mode
            );
            let payload = serde_json::json!({
                "event": "undecryptable",
                "chat": info.source.chat.to_string(),
                "sender": info.source.sender.to_string(),
                "msg_id": info.id,
                "unavailable": undecryptable.is_unavailable,
            });
            state.broadcast(payload.clone());
            crate::webhook::dispatch(state, &payload);
        }
        Event::TemporaryBan(ban) => {
            log::error!(
                "server temporary ban: {:?} for {}s{}",
                ban.code,
                ban.expire.as_secs(),
                ban.message
                    .as_deref()
                    .map(|m| format!(" ({m})"))
                    .unwrap_or_default()
            );
            state.set_ban(
                format!("{:?}", ban.code),
                ban.expire.as_secs(),
                ban.message.clone(),
                ban.url.clone(),
            );
            let payload = serde_json::json!({
                "event": "temporary_ban",
                "code": ban.code,
                "expire_secs": ban.expire.as_secs(),
                "message": ban.message,
                "url": ban.url,
            });
            state.broadcast(payload.clone());
            crate::webhook::dispatch(state, &payload);
        }
        Event::ClientExpirationChanged(expiration) => {
            log::error!(
                "client expiration deadline changed: expires_at={:?} version={:?} withdrawn={}",
                expiration.expires_at,
                expiration.version,
                expiration.withdrawn
            );
            state.set_client_expiration(expiration.expires_at);
            let payload = serde_json::json!({
                "event": "client_expiration_changed",
                "expires_at": expiration.expires_at,
                "version": format!("{}.{}.{}", expiration.version.0, expiration.version.1, expiration.version.2),
                "withdrawn": expiration.withdrawn,
            });
            state.broadcast(payload.clone());
            crate::webhook::dispatch(state, &payload);
        }
        Event::ClientOutdated(_) => {
            log::error!("server rejected this build as outdated; update the daemon");
            state.set_client_outdated(true);
            let payload = serde_json::json!({"event": "client_outdated"});
            state.broadcast(payload.clone());
            crate::webhook::dispatch(state, &payload);
        }
        Event::QrScannedWithoutMultidevice(_) => {
            let msg = "phone scanned the QR but multi-device is disabled; enable WhatsApp > Linked devices and rescan".to_string();
            log::warn!("{msg}");
            state.set_pair_error(msg.clone());
            state.broadcast(serde_json::json!({"event": "pair_error", "error": msg}));
        }
        Event::PairingCodeRefresh(refresh) => {
            // The library retires the outstanding pair-code flow on this
            // notification: the consumer must request a replacement code.
            log::warn!(
                "pairing code refreshed by server (force_manual={})",
                refresh.force_manual
            );
            state.clear_pairing();
            let msg = "pairing code was replaced by the server; request a new code".to_string();
            state.set_pair_error(msg.clone());
            let payload = serde_json::json!({
                "event": "pairing_code_refresh",
                "force_manual": refresh.force_manual,
                "error": msg,
            });
            state.broadcast(payload.clone());
            crate::webhook::dispatch(state, &payload);
        }
        Event::Receipt(receipt) => {
            let ids: Vec<String> = receipt
                .message_ids
                .iter()
                .map(|id| id.to_string())
                .collect();
            let chat = receipt.source.chat.to_string();
            if receipt.r#type == whatsapp_rust::wacore::types::presence::ReceiptType::Read {
                state.mark_receipts_read(&chat, &ids);
            }
            let payload = serde_json::json!({
                "event": "receipt",
                "chat": chat,
                "receipt_type": receipt.r#type,
                "message_ids": ids,
            });
            state.broadcast(payload.clone());
            crate::webhook::dispatch(state, &payload);
        }
        Event::Messages(batch) => {
            for inbound in batch.iter() {
                ingest_message(state, inbound);
            }
        }
        _ => {}
    }
}

/// Server-side logouts leave the stored session invalid: wipe the local store
/// and restart a fresh pairing session so a new QR is available. Skipped when
/// the user just logged out themselves (that flow already recovers).
fn schedule_recovery(state: &Arc<AppState>, reason: &str) {
    if state.manual_logout_recent() {
        log::info!("skipping auto-recovery ({reason}): recent manual logout");
        return;
    }
    let st = state.clone();
    let reason = reason.to_string();
    let generation = state.bot_generation();
    tokio::spawn(async move {
        // Give the client's logged-in flag time to settle before wiping a
        // store that might still be usable, but never give up silently: a
        // dead session must end in a fresh pairing offer.
        for attempt in 1..=5u32 {
            tokio::time::sleep(std::time::Duration::from_secs(2 * attempt as u64)).await;
            if st.bot_generation() != generation {
                log::info!("auto-recovery skipped ({reason}): a newer session was started");
                return;
            }
            if crate::state::AppState::is_logged_in(&st).await {
                if attempt < 5 {
                    continue;
                }
                log::warn!(
                    "auto-recovery: session still reports logged-in after 30s; wiping anyway ({reason})"
                );
            }
            log::warn!("auto-recovery: wiping session and restarting pairing ({reason})");
            if let Err(e) = crate::start_bot(st.clone(), true).await {
                log::error!("auto-recovery restart failed: {e}");
            }
            return;
        }
    });
}

fn ingest_message(
    state: &std::sync::Arc<AppState>,
    inbound: &whatsapp_rust::wacore::types::events::InboundMessage,
) {
    let info = &inbound.info;
    let msg = &inbound.message;
    let msg_id = info.id.to_string();
    // The library can redeliver a message after an offline sync/reconnect;
    // storing it twice would duplicate the ring entry, the webhook and the
    // persisted log.
    if state.has_message(&msg_id) {
        log::debug!("ignoring redelivered message {msg_id}");
        return;
    }
    let (kind, text, mime, media) = describe(msg);
    if kind == "unknown" {
        return;
    }
    let stored = StoredMessage {
        id: 0,
        ts: info.timestamp.as_secs().clamp(0, i64::MAX) as u64,
        chat: info.source.chat.to_string(),
        sender: info.source.sender.to_string(),
        from_me: info.source.is_from_me,
        msg_id: msg_id.clone(),
        kind: kind.clone(),
        text,
        mime,
        read: info.source.is_from_me,
        has_media: media.is_some(),
    };
    log::debug!(
        "message {} in {} ({})",
        stored.msg_id,
        stored.chat,
        stored.kind
    );
    // Keep the raw payload for session-bound forwarding (bounded, never
    // persisted). "unknown" was dropped above: not forwardable content.
    {
        use whatsapp_rust::waproto::protobuf::Message as _;
        state.store_raw_message(&stored.msg_id, msg.encode_to_vec());
    }
    state.store_message(stored.clone(), media);
    state.broadcast(serde_json::json!({"event": "message", "data": stored}));
    crate::webhook::dispatch(
        state,
        &serde_json::json!({
            "event": "message",
            "data": stored,
        }),
    );
}

/// Classifies an inbound message into (kind, text, mime, media-metadata).
fn describe(msg: &wa::Message) -> (String, String, Option<String>, Option<MediaMeta>) {
    describe_inner(msg, 0)
}

/// How deep envelope wrappers (view-once/ephemeral/document-with-caption) may
/// nest before classification gives up. Bounds stack usage on hostile input.
const MAX_WRAPPER_DEPTH: u8 = 4;

fn describe_inner(
    msg: &wa::Message,
    depth: u8,
) -> (String, String, Option<String>, Option<MediaMeta>) {
    use crate::state::MediaMeta;
    fn meta(
        kind: &str,
        _url: &Option<String>,
        direct_path: &Option<String>,
        media_key: &Option<Vec<u8>>,
        sha: &Option<Vec<u8>>,
        enc_sha: &Option<Vec<u8>>,
        length: Option<u64>,
    ) -> Option<MediaMeta> {
        Some(MediaMeta {
            direct_path: direct_path.as_ref()?.clone(),
            media_key: media_key.as_ref()?.clone(),
            file_sha256: sha.clone()?,
            file_enc_sha256: enc_sha.clone()?,
            file_length: length.unwrap_or(0),
            kind: kind.to_string(),
        })
    }
    if let Some(img) = msg.image_message.as_option() {
        return (
            "image".into(),
            img.caption.clone().unwrap_or_default(),
            img.mimetype.clone(),
            meta(
                "image",
                &img.url,
                &img.direct_path,
                &img.media_key,
                &img.file_sha256,
                &img.file_enc_sha256,
                img.file_length,
            ),
        );
    }
    if let Some(vid) = msg.video_message.as_option() {
        return (
            "video".into(),
            vid.caption.clone().unwrap_or_default(),
            vid.mimetype.clone(),
            meta(
                "video",
                &vid.url,
                &vid.direct_path,
                &vid.media_key,
                &vid.file_sha256,
                &vid.file_enc_sha256,
                vid.file_length,
            ),
        );
    }
    if let Some(audio) = msg.audio_message.as_option() {
        let kind = if audio.ptt == Some(true) {
            "voice"
        } else {
            "audio"
        };
        return (
            kind.into(),
            String::new(),
            audio.mimetype.clone(),
            meta(
                "audio",
                &audio.url,
                &audio.direct_path,
                &audio.media_key,
                &audio.file_sha256,
                &audio.file_enc_sha256,
                audio.file_length,
            ),
        );
    }
    if let Some(doc) = msg.document_message.as_option() {
        let name = doc.file_name.clone().unwrap_or_default();
        return (
            "document".into(),
            name,
            doc.mimetype.clone(),
            meta(
                "document",
                &doc.url,
                &doc.direct_path,
                &doc.media_key,
                &doc.file_sha256,
                &doc.file_enc_sha256,
                doc.file_length,
            ),
        );
    }
    if let Some(sticker) = msg.sticker_message.as_option() {
        return (
            "sticker".into(),
            String::new(),
            sticker.mimetype.clone(),
            meta(
                "sticker",
                &sticker.url,
                &sticker.direct_path,
                &sticker.media_key,
                &sticker.file_sha256,
                &sticker.file_enc_sha256,
                sticker.file_length,
            ),
        );
    }
    // Envelope wrappers (view-once, ephemeral, caption-carrying forwards):
    // the content lives in the nested message, so classify that instead. The
    // library does not unwrap these before dispatch.
    for wrapper in [
        &msg.view_once_message,
        &msg.view_once_message_v2,
        &msg.view_once_message_v2_extension,
        &msg.ephemeral_message,
        &msg.document_with_caption_message,
    ] {
        if let Some(inner) = wrapper.as_option().and_then(|w| w.message.as_option()) {
            if depth >= MAX_WRAPPER_DEPTH {
                return ("unknown".into(), String::new(), None, None);
            }
            return describe_inner(inner, depth + 1);
        }
    }
    if let Some(reaction) = msg.reaction_message.as_option() {
        return (
            "reaction".into(),
            reaction.text.clone().unwrap_or_default(),
            None,
            None,
        );
    }
    if let Some(protocol) = msg.protocol_message.as_option()
        && protocol.r#type == Some(wa::message::protocol_message::Type::REVOKE)
    {
        // text = id of the message that was revoked (metadata, not content).
        let target = protocol
            .key
            .as_option()
            .and_then(|k| k.id.clone())
            .unwrap_or_default();
        return ("revoke".into(), target, None, None);
    }
    if let Some(loc) = msg.location_message.as_option() {
        let kind = if loc.is_live == Some(true) {
            "live_location"
        } else {
            "location"
        };
        let text = if !loc.name.as_deref().unwrap_or_default().is_empty() {
            loc.name.clone().unwrap_or_default()
        } else {
            format!(
                "{:.5},{:.5}",
                loc.degrees_latitude.unwrap_or(0.0),
                loc.degrees_longitude.unwrap_or(0.0)
            )
        };
        return (kind.into(), text, None, None);
    }
    if let Some(contact) = msg.contact_message.as_option() {
        return (
            "contact".into(),
            contact.display_name.clone().unwrap_or_default(),
            None,
            None,
        );
    }
    if let Some(contacts) = msg.contacts_array_message.as_option() {
        return (
            "contact".into(),
            contacts.display_name.clone().unwrap_or_default(),
            None,
            None,
        );
    }
    for poll in [
        &msg.poll_creation_message,
        &msg.poll_creation_message_v2,
        &msg.poll_creation_message_v3,
    ] {
        if let Some(poll) = poll.as_option() {
            return (
                "poll".into(),
                poll.name.clone().unwrap_or_default(),
                None,
                None,
            );
        }
    }
    if msg.poll_creation_message_v4.is_set()
        || msg.poll_creation_message_v5.is_set()
        || msg.poll_creation_message_v6.is_set()
    {
        return ("poll".into(), String::new(), None, None);
    }
    if let Some(album) = msg.album_message.as_option() {
        let images = album.expected_image_count.unwrap_or(0);
        let videos = album.expected_video_count.unwrap_or(0);
        return (
            "album".into(),
            format!("album ({images} images, {videos} videos)"),
            None,
            None,
        );
    }
    if let Some(invite) = msg.group_invite_message.as_option() {
        return (
            "group_invite".into(),
            invite.group_name.clone().unwrap_or_default(),
            None,
            None,
        );
    }
    if let Some(order) = msg.order_message.as_option() {
        let text = if !order.order_title.as_deref().unwrap_or_default().is_empty() {
            order.order_title.clone().unwrap_or_default()
        } else {
            order.message.clone().unwrap_or_default()
        };
        return ("order".into(), text, None, None);
    }
    if let Some(tpl) = msg.template_message.as_option() {
        // Best-effort visible text; structure/buttons are not captured.
        let text = tpl
            .hydrated_template
            .as_option()
            .and_then(|h| h.hydrated_content_text.clone())
            .unwrap_or_default();
        return ("template".into(), text, None, None);
    }
    if let Some(list) = msg.list_message.as_option() {
        let text = if !list.title.as_deref().unwrap_or_default().is_empty() {
            list.title.clone().unwrap_or_default()
        } else {
            list.description.clone().unwrap_or_default()
        };
        return ("list".into(), text, None, None);
    }
    if let Some(interactive) = msg.interactive_message.as_option() {
        let text = interactive
            .body
            .as_option()
            .and_then(|b| b.text.clone())
            .unwrap_or_default();
        return ("interactive".into(), text, None, None);
    }
    if let Some(text) = msg.conversation.as_deref() {
        return ("text".into(), text.to_string(), None, None);
    }
    if let Some(ext) = msg.extended_text_message.as_option()
        && let Some(text) = ext.text.as_deref()
    {
        return ("text".into(), text.to_string(), None, None);
    }
    ("unknown".into(), String::new(), None, None)
}
