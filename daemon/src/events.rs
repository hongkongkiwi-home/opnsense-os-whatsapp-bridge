//! Event handling: connection lifecycle, pairing progress, inbound messages.

use crate::state::{AppState, StoredMessage};
use whatsapp_rust::wacore::types::events::Event;
use whatsapp_rust::waproto::whatsapp as wa;

pub async fn handle_event(state: &AppState, event: &Event) {
    match event {
        Event::Connected(_) => {
            state.set_connected(true);
            log::info!("connected to whatsapp servers");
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
            log::warn!("pairing qr codes exhausted; restart pairing for a fresh code");
            state.broadcast(serde_json::json!({"event": "pairing_qr_exhausted"}));
        }
        Event::LoggedOut(logout) => {
            state.set_logged_in(false);
            state.set_connected(false);
            log::warn!("logged out by server (on_connect={} reason={:?})", logout.on_connect, logout.reason);
            state.broadcast(serde_json::json!({"event": "logged_out"}));
        }
        Event::Messages(batch) => {
            for inbound in batch.iter() {
                ingest_message(state, inbound);
            }
        }
        _ => {}
    }
}

fn ingest_message(state: &AppState, inbound: &whatsapp_rust::wacore::types::events::InboundMessage) {
    let info = &inbound.info;
    let msg = &inbound.message;
    let (kind, text, mime) = describe(msg);
    if kind == "protocol" || kind == "unknown" {
        return;
    }
    let stored = StoredMessage {
        ts: info.timestamp.as_secs().clamp(0, i64::MAX) as u64,
        chat: info.source.chat.to_string(),
        sender: info.source.sender.to_string(),
        from_me: info.source.is_from_me,
        msg_id: info.id.to_string(),
        kind,
        text,
        mime,
    };
    log::debug!("message {} in {} ({})", stored.msg_id, stored.chat, stored.kind);
    state.store_message(stored.clone());
    state.broadcast(serde_json::json!({"event": "message", "data": stored}));
    crate::webhook::dispatch(state, &serde_json::json!({
        "event": "message",
        "data": stored,
    }));
}

/// Classifies an inbound message into (kind, text, mime).
fn describe(msg: &wa::Message) -> (String, String, Option<String>) {
    if let Some(img) = msg.image_message.as_option() {
        return ("image".into(), img.caption.clone().unwrap_or_default(), img.mimetype.clone());
    }
    if let Some(vid) = msg.video_message.as_option() {
        return ("video".into(), vid.caption.clone().unwrap_or_default(), vid.mimetype.clone());
    }
    if let Some(audio) = msg.audio_message.as_option() {
        let kind = if audio.ptt == Some(true) { "voice" } else { "audio" };
        return (kind.into(), String::new(), audio.mimetype.clone());
    }
    if let Some(doc) = msg.document_message.as_option() {
        let name = doc.file_name.clone().unwrap_or_default();
        return ("document".into(), name, doc.mimetype.clone());
    }
    if let Some(sticker) = msg.sticker_message.as_option() {
        return ("sticker".into(), String::new(), sticker.mimetype.clone());
    }
    if let Some(text) = msg.conversation.as_deref() {
        return ("text".into(), text.to_string(), None);
    }
    if let Some(ext) = msg.extended_text_message.as_option() {
        if let Some(text) = ext.text.as_deref() {
            return ("text".into(), text.to_string(), None);
        }
    }
    if msg.location_message.as_option().is_some() {
        return ("location".into(), String::new(), None);
    }
    if msg.contacts_array_message.as_option().is_some() {
        return ("contacts".into(), String::new(), None);
    }
    if msg.reaction_message.as_option().is_some() {
        return ("reaction".into(), String::new(), None);
    }
    ("unknown".into(), String::new(), None)
}
