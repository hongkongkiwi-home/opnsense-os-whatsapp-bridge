//! HTTP API: token-authenticated REST + SSE endpoints plus the embedded web UI.

use crate::state::AppState;
use axum::extract::{DefaultBodyLimit, Query, Request, State};
use axum::http::{HeaderMap, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response, Sse};
use axum::body::Body;
use axum::routing::{get, post};
use axum::{Json, Router};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::convert::Infallible;
use std::sync::Arc;
use std::time::Duration;
use tokio_stream::StreamExt;
use whatsapp_rust::waproto::whatsapp as wa;

/// GET /api/v1/media?id=<stored message id> — downloads and decrypts the
/// media attached to a received message. Requires an active session.
async fn media_download(
    State(state): State<SharedState>,
    Query(params): Query<HashMap<String, String>>,
) -> Response {
    let id: u64 = match params.get("id").and_then(|v| v.parse().ok()) {
        Some(id) => id,
        None => return bad_request("missing 'id' query parameter".into()),
    };
    let (msg, media) = match state.message_with_media(id) {
        Some(v) => v,
        None => return bad_request(format!("no stored media for id {id}")),
    };
    let client = match state.client().await {
        Some(c) => c,
        None => return unavailable("bot is not running".into()),
    };
    let media_type = match media.kind.as_str() {
        "image" => whatsapp_rust::wacore::download::MediaType::Image,
        "video" => whatsapp_rust::wacore::download::MediaType::Video,
        "audio" | "voice" => whatsapp_rust::wacore::download::MediaType::Audio,
        "document" => whatsapp_rust::wacore::download::MediaType::Document,
        "sticker" => whatsapp_rust::wacore::download::MediaType::Sticker,
        other => return bad_request(format!("message kind '{other}' is not downloadable")),
    };
    let params = match whatsapp_rust::download::DownloadParams::encrypted(
        &media.direct_path,
        &media.media_key,
        &media.file_sha256,
        &media.file_enc_sha256,
        media.file_length,
        media_type,
    ) {
        Ok(p) => p,
        Err(e) => return bad_request(format!("invalid media parameters: {e}")),
    };
    match client
        .download(&params, whatsapp_rust::download::DownloadLimits::default())
        .await
    {
        Ok(bytes) => {
            // Header values must be visible-ASCII without control characters;
            // mime comes from remote messages, so filter aggressively.
            let mime: String = msg
                .mime
                .unwrap_or_else(|| "application/octet-stream".into())
                .chars()
                .filter(|c| c.is_ascii_alphanumeric() || matches!(*c, '/' | '.' | '-' | '+' | ';' | ' ' | '='))
                .collect();
            let mime = mime.trim().to_string();
            let mime = if mime.is_empty() { "application/octet-stream".to_string() } else { mime };
            (
                StatusCode::OK,
                [
                    (axum::http::header::CONTENT_TYPE, mime),
                    (
                        axum::http::header::CONTENT_DISPOSITION,
                        format!("attachment; filename=\"media-{id}\""),
                    ),
                ],
                Body::from(bytes),
            )
                .into_response()
        }
        Err(e) => (
            StatusCode::BAD_GATEWAY,
            Json(json!({"ok": false, "error": format!("media download failed: {e}")})),
        )
            .into_response(),
    }
}

async fn send_reaction(State(state): State<SharedState>, Json(body): Json<Value>) -> Response {
    let Some(to) = body.get("to").and_then(|v| v.as_str()) else {
        return bad_request("missing 'to' field".into());
    };
    let Some(msg_id) = body.get("msg_id").and_then(|v| v.as_str()) else {
        return bad_request("missing 'msg_id' field".into());
    };
    let emoji = body
        .get("emoji")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let from_me = body.get("from_me").and_then(|v| v.as_bool()).unwrap_or(false);
    let sender_raw = body.get("sender").and_then(|v| v.as_str()).unwrap_or("");
    let to_jid = match parse_target(to) {
        Ok(j) => j,
        Err(e) => return bad_request(e),
    };
    let sender = if sender_raw.is_empty() {
        None
    } else {
        match parse_target(sender_raw) {
            Ok(j) => Some(j),
            Err(e) => return bad_request(e),
        }
    };
    let client = match require_client(&state).await {
        Ok(c) => c,
        Err(resp) => return resp,
    };
    let id = match whatsapp_rust::MessageId::new(msg_id) {
        Ok(id) => id,
        Err(e) => return bad_request(format!("invalid msg_id: {e}")),
    };
    let target = match whatsapp_rust::MessageRef::new(&to_jid, id, sender.as_ref(), from_me) {
        Ok(t) => t,
        Err(e) => return bad_request(format!("invalid message reference: {e}")),
    };
    match client.send_reaction(&target, &emoji).await {
        Ok(result) => Json(json!({"ok": true, "message_id": result.message_id.to_string()})).into_response(),
        Err(e) => (
            StatusCode::BAD_GATEWAY,
            Json(json!({"ok": false, "error": format!("reaction failed: {e}")})),
        )
            .into_response(),
    }
}

async fn revoke_message(State(state): State<SharedState>, Json(body): Json<Value>) -> Response {
    let (Some(to), Some(msg_id)) = (
        body.get("to").and_then(|v| v.as_str()),
        body.get("msg_id").and_then(|v| v.as_str()),
    ) else {
        return bad_request("missing 'to' / 'msg_id' fields".into());
    };
    let from_me = body.get("from_me").and_then(|v| v.as_bool()).unwrap_or(false);
    let sender_raw = body.get("sender").and_then(|v| v.as_str()).unwrap_or("");
    let to_jid = match parse_target(to) {
        Ok(j) => j,
        Err(e) => return bad_request(e),
    };
    let sender = if sender_raw.is_empty() {
        None
    } else {
        match parse_target(sender_raw) {
            Ok(j) => Some(j),
            Err(e) => return bad_request(e),
        }
    };
    let client = match require_client(&state).await {
        Ok(c) => c,
        Err(resp) => return resp,
    };
    let id = match whatsapp_rust::MessageId::new(msg_id) {
        Ok(id) => id,
        Err(e) => return bad_request(format!("invalid msg_id: {e}")),
    };
    let target = match whatsapp_rust::MessageRef::new(&to_jid, id, sender.as_ref(), from_me) {
        Ok(t) => t,
        Err(e) => return bad_request(format!("invalid message reference: {e}")),
    };
    match client.revoke_message(&target).await {
        Ok(result) => Json(json!({"ok": true, "message_id": result.message_id.to_string()})).into_response(),
        Err(e) => (
            StatusCode::BAD_GATEWAY,
            Json(json!({"ok": false, "error": format!("revoke failed: {e}")})),
        )
            .into_response(),
    }
}

async fn chat_read(State(state): State<SharedState>, Json(body): Json<Value>) -> Response {
    let Some(chat) = body.get("chat").and_then(|v| v.as_str()) else {
        return bad_request("missing 'chat' field (chat jid)".into());
    };
    let chat_jid = match parse_target(chat) {
        Ok(j) => j,
        Err(e) => return bad_request(e),
    };
    let client = match require_client(&state).await {
        Ok(c) => c,
        Err(resp) => return resp,
    };
    let flipped = state.mark_chat_read(&chat_jid.to_string());
    match client.chat_actions().mark_chat_as_read(&chat_jid, true, None).await {
        Ok(()) => Json(json!({"ok": true, "chat": chat_jid.to_string(), "messages_marked": flipped})).into_response(),
        Err(e) => (
            StatusCode::BAD_GATEWAY,
            Json(json!({"ok": false, "error": format!("mark read failed: {e}")})),
        )
            .into_response(),
    }
}

async fn chat_typing(State(state): State<SharedState>, Json(body): Json<Value>) -> Response {
    let Some(to) = body.get("to").and_then(|v| v.as_str()) else {
        return bad_request("missing 'to' field".into());
    };
    let typing = body.get("typing").and_then(|v| v.as_bool()).unwrap_or(true);
    let to_jid = match parse_target(to) {
        Ok(j) => j,
        Err(e) => return bad_request(e),
    };
    let client = match require_client(&state).await {
        Ok(c) => c,
        Err(resp) => return resp,
    };
    let res = if typing {
        client.chatstate().send_composing(&to_jid).await
    } else {
        client.chatstate().send_paused(&to_jid).await
    };
    match res {
        Ok(()) => Json(json!({"ok": true, "typing": typing})).into_response(),
        Err(e) => (
            StatusCode::BAD_GATEWAY,
            Json(json!({"ok": false, "error": format!("typing indicator failed: {e}")})),
        )
            .into_response(),
    }
}

async fn groups(State(state): State<SharedState>) -> Response {
    let client = match require_client(&state).await {
        Ok(c) => c,
        Err(resp) => return resp,
    };
    match client.groups().list_participating().await {
        Ok(list) => {
            let items: Vec<Value> = list
                .iter()
                .map(|g| {
                    json!({
                        "jid": g.id.to_string(),
                        "subject": g.subject,
                        "participants": g.participant_count,
                    })
                })
                .collect();
            Json(json!({"ok": true, "groups": items})).into_response()
        }
        Err(e) => (
            StatusCode::BAD_GATEWAY,
            Json(json!({"ok": false, "error": format!("groups query failed: {e}")})),
        )
            .into_response(),
    }
}



type SharedState = Arc<AppState>;

pub fn router(state: SharedState) -> Router {
    // Master-token protected REST + admin endpoints.
    let protected = Router::new()
        .route("/api/v1/status", get(status))
        .route("/api/v1/config", get(config_dump))
        .route("/api/v1/qr", get(qr_endpoint))
        .route("/api/v1/pair/code", post(pair_code))
        .route("/api/v1/pair/cancel", post(pair_cancel))
        .route("/api/v1/pair/restart", post(pair_restart))
        .route("/api/v1/logout", post(logout))
        .route("/api/v1/send/text", post(send_text))
        .route("/api/v1/send/media", post(send_media))
        .route("/api/v1/send/reaction", post(send_reaction))
        .route("/api/v1/message/revoke", post(revoke_message))
        .route("/api/v1/chat/read", post(chat_read))
        .route("/api/v1/chat/typing", post(chat_typing))
        .route("/api/v1/groups", get(groups))
        .route("/api/v1/media", get(media_download))
        .route("/api/v1/messages", get(messages))
        .route("/api/v1/events", get(events))
        .route("/api/v1/webhook/test", post(webhook_test))
        // MCP administration (agent tokens + OAuth approval queue).
        .route(
            "/api/v1/mcp/agents",
            get(mcp_agents_list).post(mcp_agent_create),
        )
        .route("/api/v1/mcp/agents/revoke", post(mcp_agent_revoke))
        .route("/api/v1/mcp/clients", get(mcp_clients_list))
        .route("/api/v1/mcp/clients/revoke", post(mcp_client_revoke))
        .route("/api/v1/mcp/pending", get(mcp_pending_list))
        .route("/api/v1/mcp/approve", post(mcp_approve))
        .layer(middleware::from_fn_with_state(state.clone(), auth));
    // MCP + OAuth endpoints carry their own (scoped) auth; only mounted when
    // WHATSAPP_MCP_ENABLED=1 so the feature is off by default.
    let mcp = if state.cfg.mcp_enabled {
        crate::mcp::router(state.clone())
    } else {
        Router::new()
    };
    Router::new()
        .route("/healthz", get(health))
        .route("/", get(webui))
        .merge(protected)
        .merge(mcp)
        // axum defaults to a 2 MiB body limit, which breaks the documented
        // base64 media path; 128 MiB covers a 64 MiB fetch + b64 overhead
        // while still capping request sizes.
        .layer(DefaultBodyLimit::max(128 * 1024 * 1024))
        .with_state(state)
}

async fn health() -> impl IntoResponse {
    Json(json!({
        "ok": true,
        "service": "whatsappbridge-daemon",
        "version": crate::state::DAEMON_VERSION,
    }))
}

async fn webui() -> impl IntoResponse {
    (
        [(axum::http::header::CONTENT_TYPE, "text/html; charset=utf-8")],
        crate::webui::HTML,
    )
}

// ---------------------------------------------------------------- middleware

async fn auth(
    State(state): State<SharedState>,
    axum::extract::ConnectInfo(peer): axum::extract::ConnectInfo<std::net::SocketAddr>,
    headers: HeaderMap,
    request: Request,
    next: Next,
) -> Response {
    if !state.cfg.ip_allowed(peer.ip()) {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({"ok": false, "error": "client address not in allowed cidrs"})),
        )
            .into_response();
    }
    let supplied = headers
        .get("authorization")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
        .or_else(|| {
            headers
                .get("x-api-token")
                .and_then(|v| v.to_str().ok())
                .map(|v| v.trim().to_string())
                .filter(|v| !v.is_empty())
        })
        .or_else(|| token_from_query(&request, request.uri().path()));
    let Some(supplied) = supplied else {
        return unauthorized("missing api token");
    };
    if !constant_time_eq(supplied.as_bytes(), state.token.as_bytes()) {
        return unauthorized("invalid api token");
    }
    next.run(request).await
}

/// Query-string token fallback: only for the SSE endpoint, whose EventSource
/// clients cannot set headers. Everything else must use headers so tokens do
/// not leak into URLs, proxies and logs.
fn token_from_query(request: &Request, path: &str) -> Option<String> {
    if path != "/api/v1/events" {
        return None;
    }
    request.uri().query().and_then(|q| {
        q.split('&').find_map(|pair| {
            let (k, v) = pair.split_once('=')?;
            (k == "token").then(|| v.to_string())
        })
    })
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

fn unauthorized(msg: &str) -> Response {
    (StatusCode::UNAUTHORIZED, Json(json!({"ok": false, "error": msg}))).into_response()
}

fn bad_request(msg: String) -> Response {
    (StatusCode::BAD_REQUEST, Json(json!({"ok": false, "error": msg}))).into_response()
}

fn conflict(msg: String) -> Response {
    (StatusCode::CONFLICT, Json(json!({"ok": false, "error": msg}))).into_response()
}

fn unavailable(msg: String) -> Response {
    (
        StatusCode::SERVICE_UNAVAILABLE,
        Json(json!({"ok": false, "error": msg})),
    )
        .into_response()
}

// ------------------------------------------------------------------- handlers

async fn status(State(state): State<SharedState>) -> impl IntoResponse {
    Json(state.status())
}

async fn config_dump(State(state): State<SharedState>) -> impl IntoResponse {
    Json(state.config_summary())
}

async fn qr_endpoint(State(state): State<SharedState>) -> Response {
    match state.qr() {
        Some((svg, code, expires_secs)) => Json(json!({
            "ok": true,
            "active": true,
            "qr_text": code,
            "qr_svg": svg,
            "expires_secs": expires_secs,
        }))
        .into_response(),
        None => conflict("no active pairing qr; POST /api/v1/pair/restart to generate one".into()),
    }
}

async fn pair_code(State(state): State<SharedState>, Json(body): Json<Value>) -> Response {
    if state.is_logged_in().await {
        return conflict("already paired; POST /api/v1/logout first to relink".into());
    }
    let Some(phone) = body.get("phone").and_then(|v| v.as_str()) else {
        return bad_request("missing 'phone' field".into());
    };
    let digits: String = phone.chars().filter(|c| c.is_ascii_digit()).collect();
    if digits.len() < 6 {
        return bad_request("phone must be an international number, digits only".into());
    }
    let Some(client) = state.client().await else {
        return unavailable("bot is not running; POST /api/v1/pair/restart first".into());
    };
    if client
        .wait_for_socket_ready(Duration::from_secs(20))
        .await
        .is_err()
    {
        return unavailable("whatsapp socket not ready; try again or restart pairing".into());
    }
    let options = whatsapp_rust::pair_code::PairCodeOptions {
        phone_number: digits,
        show_push_notification: true,
        ..Default::default()
    };
    match client.pair_with_code(options).await {
        Ok(code) => {
            state.set_pair_code(code.clone(), Duration::from_secs(180));
            Json(json!({"ok": true, "code": code, "expires_secs": 180})).into_response()
        }
        Err(e) => {
            let msg = e.to_string();
            state.set_pair_error(msg.clone());
            (
                StatusCode::BAD_GATEWAY,
                Json(json!({"ok": false, "error": msg})),
            )
                .into_response()
        }
    }
}

async fn pair_cancel(State(state): State<SharedState>) -> Response {
    if let Some(client) = state.client().await {
        client.cancel_pair_code().await;
    }
    state.clear_pairing();
    Json(json!({"ok": true})).into_response()
}

async fn pair_restart(State(state): State<SharedState>) -> Response {
    match crate::start_bot(state.clone(), false).await {
        Ok(()) => {
            tokio::time::sleep(Duration::from_millis(500)).await;
            Json(state.status()).into_response()
        }
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({"ok": false, "error": e})),
        )
            .into_response(),
    }
}

async fn logout(State(state): State<SharedState>) -> Response {
    state.note_manual_logout();
    if let Some(client) = state.client().await {
        if !client.is_logged_in() {
            return conflict("not paired".into());
        }
        let report = client.logout().await;
        log::info!("logout completed: {:?}", report.shutdown);
    }
    // Wipe the local session so the next pairing is clean.
    if let Err(e) = crate::start_bot(state.clone(), true).await {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({"ok": false, "error": e})),
        )
            .into_response();
    }
    Json(json!({"ok": true, "message": "device unlinked; scan a fresh qr to pair again"}))
        .into_response()
}

/// Parses `to`/`chat`/`sender` style strings into JIDs. Shared with the MCP tools.
pub(crate) fn parse_target(raw: &str) -> Result<whatsapp_rust::Jid, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("target jid is empty".into());
    }
    if trimmed.contains('@') {
        return trimmed
            .parse()
            .map_err(|_| format!("invalid jid '{trimmed}'"));
    }
    let digits: String = trimmed.chars().filter(|c| c.is_ascii_digit()).collect();
    if digits.len() < 6 {
        return Err(format!("invalid phone number '{trimmed}'"));
    }
    format!("{digits}@s.whatsapp.net")
        .parse()
        .map_err(|_| format!("invalid phone number '{trimmed}'"))
}

async fn require_client(state: &SharedState) -> Result<Arc<whatsapp_rust::Client>, Response> {
    let Some(client) = state.client().await else {
        return Err(unavailable(
            "bot is not running; POST /api/v1/pair/restart".into(),
        ));
    };
    if !client.is_logged_in() {
        return Err(conflict(
            "not paired; pair this device first (qr or pairing code)".into(),
        ));
    }
    Ok(client)
}

async fn send_text(State(state): State<SharedState>, Json(body): Json<Value>) -> Response {
    let Some(to_raw) = body.get("to").and_then(|v| v.as_str()) else {
        return bad_request("missing 'to' field (phone number or jid)".into());
    };
    let Some(text) = body.get("text").and_then(|v| v.as_str()) else {
        return bad_request("missing 'text' field".into());
    };
    if text.is_empty() {
        return bad_request("'text' must not be empty".into());
    }
    let to = match parse_target(to_raw) {
        Ok(jid) => jid,
        Err(e) => return bad_request(e),
    };
    let client = match require_client(&state).await {
        Ok(c) => c,
        Err(resp) => return resp,
    };
    match client.send_text(to.clone(), text.to_string()).await {
        Ok(result) => Json(json!({
            "ok": true,
            "message_id": result.message_id.to_string(),
            "to": result.to.to_string(),
        }))
        .into_response(),
        Err(e) => (
            StatusCode::BAD_GATEWAY,
            Json(json!({"ok": false, "error": format!("send failed: {e}")})),
        )
            .into_response(),
    }
}

async fn send_media(State(state): State<SharedState>, Json(body): Json<Value>) -> Response {
    let Some(to_raw) = body.get("to").and_then(|v| v.as_str()) else {
        return bad_request("missing 'to' field (phone number or jid)".into());
    };
    let to = match parse_target(to_raw) {
        Ok(jid) => jid,
        Err(e) => return bad_request(e),
    };
    let media_kind = body
        .get("type")
        .and_then(|v| v.as_str())
        .unwrap_or("image")
        .to_ascii_lowercase();
    let caption = body
        .get("caption")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());
    let filename = body
        .get("filename")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());
    let mime_override = body
        .get("mime")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());

    let bytes: Vec<u8> = if let Some(b64) = body.get("b64").and_then(|v| v.as_str()) {
        let stripped = b64.split(',').next_back().unwrap_or(b64);
        match base64::Engine::decode(&base64::engine::general_purpose::STANDARD, stripped.trim()) {
            Ok(bytes) => bytes,
            Err(e) => return bad_request(format!("invalid base64 payload: {e}")),
        }
    } else if let Some(url) = body.get("url").and_then(|v| v.as_str()) {
        match crate::webhook::fetch_media(&state, url, 64 * 1024 * 1024).await {
            Ok((bytes, _)) => bytes,
            Err(e) => return bad_request(e),
        }
    } else {
        return bad_request("provide either 'url' or 'b64' for the media payload".into());
    };
    if bytes.is_empty() {
        return bad_request("media payload is empty".into());
    }

    let client = match require_client(&state).await {
        Ok(c) => c,
        Err(resp) => return resp,
    };
    let media_type = match media_kind.as_str() {
        "image" => whatsapp_rust::wacore::download::MediaType::Image,
        "video" => whatsapp_rust::wacore::download::MediaType::Video,
        "audio" => whatsapp_rust::wacore::download::MediaType::Audio,
        "document" => whatsapp_rust::wacore::download::MediaType::Document,
        "sticker" => whatsapp_rust::wacore::download::MediaType::Sticker,
        other => {
            return bad_request(format!(
                "unsupported media type '{other}' (image|video|audio|document|sticker)"
            ))
        }
    };
    let upload = match client
        .upload(
            bytes,
            media_type,
            whatsapp_rust::upload::UploadOptions::default(),
        )
        .await
    {
        Ok(upload) => upload,
        Err(e) => {
            return (
                StatusCode::BAD_GATEWAY,
                Json(json!({"ok": false, "error": format!("upload failed: {e}")})),
            )
                .into_response()
        }
    };

    // media::* option structs are #[non_exhaustive]: mutate a default instead
    // of using a struct literal.
    let message = match media_kind.as_str() {
        "image" => {
            let mut opts = whatsapp_rust::media::ImageOptions::default();
            opts.caption = caption;
            opts.mimetype = mime_override;
            whatsapp_rust::media::image_message(upload, opts)
        }
        "video" => {
            let mut opts = whatsapp_rust::media::VideoOptions::default();
            opts.caption = caption;
            opts.mimetype = mime_override;
            whatsapp_rust::media::video_message(upload, opts)
        }
        "audio" => {
            let mut opts = whatsapp_rust::media::AudioOptions::default();
            opts.mimetype = mime_override;
            whatsapp_rust::media::audio_message(upload, opts)
        }
        "document" => {
            let mut opts = whatsapp_rust::media::DocumentOptions::default();
            opts.caption = caption;
            opts.mimetype = mime_override;
            opts.file_name = filename;
            whatsapp_rust::media::document_message(upload, opts)
        }
        "sticker" => {
            let mut s = wa::message::StickerMessage::default();
            s.url = Some(upload.url.clone());
            s.direct_path = Some(upload.direct_path.clone());
            s.media_key = Some(upload.media_key.to_vec());
            s.file_sha256 = Some(upload.file_sha256.to_vec());
            s.file_enc_sha256 = Some(upload.file_enc_sha256.to_vec());
            s.file_length = Some(upload.file_length);
            s.mimetype = Some(mime_override.unwrap_or_else(|| "image/webp".to_string()));
            let mut m = wa::Message::default();
            m.sticker_message = whatsapp_rust::protobuf::MessageField::some(s);
            m
        }
        _ => unreachable!("media type validated above"),
    };

    match client.send_message(to.clone(), message).await {
        Ok(result) => Json(json!({
            "ok": true,
            "message_id": result.message_id.to_string(),
            "to": result.to.to_string(),
        }))
        .into_response(),
        Err(e) => (
            StatusCode::BAD_GATEWAY,
            Json(json!({"ok": false, "error": format!("send failed: {e}")})),
        )
            .into_response(),
    }
}

async fn messages(
    State(state): State<SharedState>,
    Query(params): Query<HashMap<String, String>>,
) -> impl IntoResponse {
    let limit: usize = params
        .get("limit")
        .and_then(|v| v.parse().ok())
        .unwrap_or(50);
    let chat = params.get("chat").map(|s| s.as_str());
    Json(json!({
        "ok": true,
        "messages": state.recent_messages(chat, limit),
    }))
}

async fn webhook_test(State(state): State<SharedState>) -> impl IntoResponse {
    let payload = json!({
        "event": "webhook_test",
        "data": {"version": crate::state::DAEMON_VERSION},
    });
    crate::webhook::dispatch(&state, &payload);
    Json(json!({"ok": true, "message": "test event dispatched"}))
}

async fn events(
    State(state): State<SharedState>,
) -> Sse<impl tokio_stream::Stream<Item = Result<axum::response::sse::Event, Infallible>>> {
    let rx = state.subscribe();
    let stream = tokio_stream::wrappers::BroadcastStream::new(rx).filter_map(|item| {
        item.ok()
            .map(|value| Ok(axum::response::sse::Event::default().data(value.to_string())))
    });
    Sse::new(stream).keep_alive(axum::response::sse::KeepAlive::default())
}

// ------------------------------------------------------- MCP admin endpoints
//
// These stay behind the master API token so the OPNsense UI and the ctl
// script can manage agent tokens and approve OAuth requests even though the
// MCP endpoint itself uses separate, scoped credentials.

fn mcp_store_or_conflict(state: &SharedState) -> Result<std::sync::Arc<crate::mcp_auth::McpStore>, Response> {
    state
        .mcp
        .clone()
        .ok_or_else(|| conflict("mcp endpoint is disabled (WHATSAPP_MCP_ENABLED)".into()))
}

async fn mcp_agents_list(State(state): State<SharedState>) -> Response {
    let store = match mcp_store_or_conflict(&state) {
        Ok(s) => s,
        Err(resp) => return resp,
    };
    let agents: Vec<Value> = store
        .list_agents()
        .iter()
        .map(|a| {
            json!({
                "name": a.name,
                "scopes": a.scopes,
                "enabled": a.enabled,
                "created_unix": a.created_unix,
                "token_prefix": a.token.chars().take(12).collect::<String>(),
            })
        })
        .collect();
    Json(json!({"ok": true, "agents": agents})).into_response()
}

async fn mcp_agent_create(State(state): State<SharedState>, Json(body): Json<Value>) -> Response {
    let store = match mcp_store_or_conflict(&state) {
        Ok(s) => s,
        Err(resp) => return resp,
    };
    let name = body.get("name").and_then(|v| v.as_str()).unwrap_or("");
    let scopes = match body.get("scopes").and_then(|v| v.as_array()) {
        Some(items) => items
            .iter()
            .filter_map(|v| v.as_str().map(|s| s.to_string()))
            .collect::<Vec<_>>(),
        None => vec!["read".to_string()],
    };
    let scopes = match crate::mcp_auth::parse_scopes(&scopes.join(" ")) {
        Ok(s) => s,
        Err(e) => return bad_request(e),
    };
    match store.create_agent(name, &scopes) {
        Ok(agent) => {
            log::info!(
                "mcp agent '{}' created with scopes [{}] (admin: {})",
                agent.name,
                agent.scopes.join(","),
                crate::mcp_auth::has_scope(&agent.scopes, "admin")
            );
            // The full token is returned exactly once, at creation.
            Json(json!({
                "ok": true,
                "agent": {
                    "name": agent.name,
                    "token": agent.token,
                    "scopes": agent.scopes,
                    "enabled": agent.enabled,
                }
            }))
            .into_response()
        }
        Err(e) => bad_request(e),
    }
}

async fn mcp_agent_revoke(State(state): State<SharedState>, Json(body): Json<Value>) -> Response {
    let store = match mcp_store_or_conflict(&state) {
        Ok(s) => s,
        Err(resp) => return resp,
    };
    let name = body.get("name").and_then(|v| v.as_str()).unwrap_or("");
    match store.revoke_agent(name) {
        Ok(true) => {
            log::info!("mcp agent '{}' revoked", name);
            Json(json!({"ok": true, "revoked": name})).into_response()
        }
        Ok(false) => not_found(format!("no agent named '{name}'")),
        Err(e) => bad_request(e),
    }
}

async fn mcp_clients_list(State(state): State<SharedState>) -> Response {
    let store = match mcp_store_or_conflict(&state) {
        Ok(s) => s,
        Err(resp) => return resp,
    };
    let now = crate::mcp_auth::now_unix();
    let clients: Vec<Value> = store
        .list_clients()
        .iter()
        .map(|c| {
            json!({
                "client_id": c.client_id,
                "client_name": c.client_name,
                "redirect_uris": c.redirect_uris,
                "created_unix": c.created_unix,
                "active_tokens": store.client_token_count(&c.client_id, now),
            })
        })
        .collect();
    Json(json!({"ok": true, "clients": clients})).into_response()
}

async fn mcp_client_revoke(State(state): State<SharedState>, Json(body): Json<Value>) -> Response {
    let store = match mcp_store_or_conflict(&state) {
        Ok(s) => s,
        Err(resp) => return resp,
    };
    let client_id = body.get("client_id").and_then(|v| v.as_str()).unwrap_or("");
    match store.revoke_client(client_id) {
        Ok(true) => {
            log::info!("mcp oauth client '{}' revoked", client_id);
            Json(json!({"ok": true, "revoked": client_id})).into_response()
        }
        Ok(false) => not_found(format!("no oauth client '{client_id}'")),
        Err(e) => bad_request(e),
    }
}

async fn mcp_pending_list(State(state): State<SharedState>) -> Response {
    let store = match mcp_store_or_conflict(&state) {
        Ok(s) => s,
        Err(resp) => return resp,
    };
    let pending: Vec<Value> = store
        .list_pending()
        .iter()
        .map(|p| {
            json!({
                "request_id": p.request_id,
                "client_id": p.client_id,
                "client_name": p.client_name,
                "redirect_uri": p.redirect_uri,
                "scope": p.scope,
                "resource": p.resource,
                "expires_unix": p.expires_unix,
            })
        })
        .collect();
    Json(json!({"ok": true, "pending": pending})).into_response()
}

async fn mcp_approve(State(state): State<SharedState>, Json(body): Json<Value>) -> Response {
    let store = match mcp_store_or_conflict(&state) {
        Ok(s) => s,
        Err(resp) => return resp,
    };
    let request_id = body.get("request_id").and_then(|v| v.as_str()).unwrap_or("");
    let decision = body.get("decision").and_then(|v| v.as_str()).unwrap_or("approve");
    if decision == "deny" {
        return match store.deny_pending(request_id) {
            Ok(true) => Json(json!({"ok": true, "denied": request_id})).into_response(),
            Ok(false) => not_found(format!("no pending request '{request_id}'")),
            Err(e) => bad_request(e),
        };
    }
    let scopes_override = body.get("scopes").and_then(|v| v.as_array()).map(|items| {
        items
            .iter()
            .filter_map(|v| v.as_str().map(|s| s.to_string()))
            .collect::<Vec<_>>()
    });
    if let Some(scopes) = &scopes_override {
        for s in scopes {
            if !crate::mcp_auth::SCOPES.contains(&s.as_str()) {
                return bad_request(format!("unsupported scope '{s}'"));
            }
        }
    }
    match store.approve_pending(request_id, scopes_override.as_deref()) {
        Ok((code, redirect_uri, oauth_state)) => {
            log::info!("mcp oauth request '{}' approved (scope: {})", request_id, code.scope);
            // Build the full redirect URL so an admin can recover a client
            // whose waiting page was already closed.
            let sep = if redirect_uri.contains('?') { '&' } else { '?' };
            let mut redirect_url = format!("{redirect_uri}{sep}code={}", code.code);
            if !oauth_state.is_empty() {
                redirect_url.push_str(&format!("&state={}", oauth_state));
            }
            Json(json!({
                "ok": true,
                "approved": request_id,
                "code": code.code,
                "redirect_uri": redirect_uri,
                "redirect_url": redirect_url,
                "expires_unix": code.expires_unix,
            }))
            .into_response()
        }
        Err(e) => bad_request(e),
    }
}

fn not_found(msg: String) -> Response {
    (StatusCode::NOT_FOUND, Json(json!({"ok": false, "error": msg}))).into_response()
}
