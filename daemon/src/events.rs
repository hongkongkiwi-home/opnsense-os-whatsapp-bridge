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

async fn handle_event_inner(state: &Arc<AppState>, client: &Arc<whatsapp_rust::Client>, event: &Event) {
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
            log::info!("paired as {phone} (business={:?}, platform={:?})", info.business_name, info.platform);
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
            log::info!(
                "qr code refreshed (valid {}s)",
                qr.timeout.as_secs()
            );
            state.broadcast(serde_json::json!({
                "event": "pairing_qr",
                "expires_secs": qr.timeout.as_secs(),
            }));
        }
        Event::PairingCode(pc) => {
            state.set_pair_code(pc.code.clone(), pc.timeout);
            log::info!("pairing code issued: {} (valid {}s)", pc.code, pc.timeout.as_secs());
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
            tokio::spawn(async move {
                tokio::time::sleep(std::time::Duration::from_secs(3)).await;
                // Only restart while the session is still unpaired.
                if !crate::state::AppState::is_logged_in(&st).await {
                    if let Err(e) = crate::start_bot(st.clone(), false).await {
                        log::error!("auto pairing restart failed: {e}");
                    }
                }
            });
        }
        Event::LoggedOut(logout) => {
            state.set_logged_in(false);
            state.set_connected(false);
            log::warn!("logged out by server (on_connect={} reason={:?})", logout.on_connect, logout.reason);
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
    tokio::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_secs(2)).await;
        if crate::state::AppState::is_logged_in(&st).await {
            return;
        }
        log::warn!("auto-recovery: wiping session and restarting pairing ({reason})");
        if let Err(e) = crate::start_bot(st.clone(), true).await {
            log::error!("auto-recovery restart failed: {e}");
        }
    });
}

fn ingest_message(state: &AppState, inbound: &whatsapp_rust::wacore::types::events::InboundMessage) {
    let info = &inbound.info;
    let msg = &inbound.message;
    let (kind, text, mime, media) = describe(msg);
    if kind == "protocol" || kind == "unknown" {
        return;
    }
    let stored = StoredMessage {
        id: 0,
        ts: info.timestamp.as_secs().clamp(0, i64::MAX) as u64,
        chat: info.source.chat.to_string(),
        sender: info.source.sender.to_string(),
        from_me: info.source.is_from_me,
        msg_id: info.id.to_string(),
        kind: kind.clone(),
        text,
        mime,
        read: info.source.is_from_me,
        has_media: media.is_some(),
    };
    log::debug!("message {} in {} ({})", stored.msg_id, stored.chat, stored.kind);
    state.store_message(stored.clone(), media);
    state.broadcast(serde_json::json!({"event": "message", "data": stored}));
    crate::webhook::dispatch(state, &serde_json::json!({
        "event": "message",
        "data": stored,
    }));
}

/// Classifies an inbound message into (kind, text, mime, media-metadata).
fn describe(msg: &wa::Message) -> (String, String, Option<String>, Option<MediaMeta>) {
    use crate::state::MediaMeta;
    fn meta(kind: &str, _url: &Option<String>, direct_path: &Option<String>, media_key: &Option<Vec<u8>>,
            sha: &Option<Vec<u8>>, enc_sha: &Option<Vec<u8>>, length: Option<u64>) -> Option<MediaMeta> {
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
        return ("image".into(), img.caption.clone().unwrap_or_default(), img.mimetype.clone(),
                meta("image", &img.url, &img.direct_path, &img.media_key, &img.file_sha256, &img.file_enc_sha256, img.file_length));
    }
    if let Some(vid) = msg.video_message.as_option() {
        return ("video".into(), vid.caption.clone().unwrap_or_default(), vid.mimetype.clone(),
                meta("video", &vid.url, &vid.direct_path, &vid.media_key, &vid.file_sha256, &vid.file_enc_sha256, vid.file_length));
    }
    if let Some(audio) = msg.audio_message.as_option() {
        let kind = if audio.ptt == Some(true) { "voice" } else { "audio" };
        return (kind.into(), String::new(), audio.mimetype.clone(),
                meta("audio", &audio.url, &audio.direct_path, &audio.media_key, &audio.file_sha256, &audio.file_enc_sha256, audio.file_length));
    }
    if let Some(doc) = msg.document_message.as_option() {
        let name = doc.file_name.clone().unwrap_or_default();
        return ("document".into(), name, doc.mimetype.clone(),
                meta("document", &doc.url, &doc.direct_path, &doc.media_key, &doc.file_sha256, &doc.file_enc_sha256, doc.file_length));
    }
    if let Some(sticker) = msg.sticker_message.as_option() {
        return ("sticker".into(), String::new(), sticker.mimetype.clone(),
                meta("sticker", &sticker.url, &sticker.direct_path, &sticker.media_key, &sticker.file_sha256, &sticker.file_enc_sha256, sticker.file_length));
    }
    if let Some(text) = msg.conversation.as_deref() {
        return ("text".into(), text.to_string(), None, None);
    }
    if let Some(ext) = msg.extended_text_message.as_option() {
        if let Some(text) = ext.text.as_deref() {
            return ("text".into(), text.to_string(), None, None);
        }
    }
    ("unknown".into(), String::new(), None, None)
}
