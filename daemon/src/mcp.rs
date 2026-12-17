//! MCP (Model Context Protocol) server embedded in the daemon.
//!
//! Exposes the bridge to downstream AI agents over the MCP Streamable HTTP
//! transport (protocol version 2025-06-18) at `POST /mcp`, plus the OAuth 2.1
//! authorization endpoints the spec requires clients to discover:
//!
//! * `GET /.well-known/oauth-protected-resource` (RFC 9728 metadata)
//! * `GET /.well-known/oauth-authorization-server` (RFC 8414 metadata)
//! * `POST /oauth/register` (RFC 7591 dynamic client registration)
//! * `GET /oauth/authorize` (parks the request in the admin approval queue)
//! * `GET /oauth/authorize/wait` (page the client's browser polls; 302s with
//!   the code once an admin approves, or shows the denial)
//! * `POST /oauth/token` (authorization_code + refresh_token grants, PKCE S256)
//!
//! The router is only mounted when `WHATSAPP_MCP_ENABLED=1`, so the feature is
//! off by default. `/mcp` is authenticated separately from the master API
//! token: per-agent tokens (`mcp-agents.json`) or OAuth access tokens
//! (`mcp-oauth.json`), each with a scope set (`read`/`send`/`admin`) that
//! gates the visible tool list. Admin tools (pairing, logout, revoke) require
//! the `admin` scope, which is never granted by default.

use crate::mcp_auth::{
    Caller, PENDING_TTL_SECS, PendingAuth, canonical_resource, constant_time_eq, has_scope, new_id,
    now_unix, parse_scopes,
};
use crate::state::AppState;
use axum::body::Bytes;
use axum::extract::{ConnectInfo, FromRequestParts, Request, State};
use axum::http::request::Parts;
use axum::http::{HeaderMap, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Extension, Json, Router};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

type SharedState = Arc<AppState>;

const PROTOCOL_VERSION: &str = "2025-06-18";
/// Assumed when a client omits MCP-Protocol-Version (backwards compatibility).
const FALLBACK_PROTOCOL_VERSION: &str = "2025-03-26";
const SUPPORTED_VERSIONS: [&str; 2] = ["2025-06-18", "2025-03-26"];
/// POST bodies carry send_media base64 payloads; allow room for them.
const MAX_BODY_BYTES: usize = 32 * 1024 * 1024;
/// A JSON-RPC batch may not fan out into an unbounded number of tool calls.
const MAX_BATCH: usize = 32;

/// Mounted by `api::router` only when `cfg.mcp_enabled`.
pub fn router(state: SharedState) -> Router<SharedState> {
    Router::new()
        .route("/mcp", post(mcp_post).get(mcp_get).delete(mcp_delete))
        .route(
            "/.well-known/oauth-protected-resource",
            get(oauth_protected_resource),
        )
        .route(
            "/.well-known/oauth-authorization-server",
            get(oauth_authorization_server),
        )
        .route("/oauth/register", post(oauth_register))
        .route("/oauth/authorize", get(oauth_authorize))
        .route("/oauth/authorize/wait", get(oauth_authorize_wait))
        .route("/oauth/token", post(oauth_token))
        .route_layer(middleware::from_fn_with_state(state.clone(), mcp_gate_mw))
        .layer(axum::extract::DefaultBodyLimit::max(MAX_BODY_BYTES))
}

// ------------------------------------------------------------------ middleware

async fn mcp_gate_mw(
    State(state): State<SharedState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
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
    // DNS-rebinding guard: reject cross-origin browser requests.
    if let (Some(origin), Some(host)) = (
        headers.get(header::ORIGIN).and_then(|v| v.to_str().ok()),
        headers.get(header::HOST).and_then(|v| v.to_str().ok()),
    ) {
        let origin_host = origin_host_of(origin);
        if !origin_host.is_empty() && !constant_time_eq(origin_host.as_bytes(), host.as_bytes()) {
            return (
                StatusCode::FORBIDDEN,
                Json(json!({"ok": false, "error": "origin not allowed"})),
            )
                .into_response();
        }
    }
    // Bearer auth applies only to the MCP endpoint itself; the OAuth and
    // well-known routes are unauthenticated by design and do not carry an
    // MCP-Protocol-Version header.
    if request.uri().path() != "/mcp" {
        return next.run(request).await;
    }
    if let Err(e) = protocol_version_ok(&headers) {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({"ok": false, "error": e})),
        )
            .into_response();
    }
    let Some(token) = bearer_token(&headers) else {
        return unauthorized_challenge(&state, &headers, "missing bearer token");
    };
    let resource = canonical_resource(state.cfg.mcp_base_url.as_deref(), host_of(&headers));
    let store = state.mcp_store();
    let caller = store
        .agent_for_token(&token)
        .or_else(|| store.oauth_token_for(&token, &resource));
    let Some(caller) = caller else {
        return unauthorized_challenge(&state, &headers, "invalid or expired token");
    };
    let mut request = request;
    request.extensions_mut().insert(caller);
    next.run(request).await
}

fn origin_host_of(origin: &str) -> &str {
    origin
        .trim_start_matches("http://")
        .trim_start_matches("https://")
        .split('/')
        .next()
        .unwrap_or("")
}

fn host_of(headers: &HeaderMap) -> Option<&str> {
    headers.get(header::HOST).and_then(|v| v.to_str().ok())
}

fn bearer_token(headers: &HeaderMap) -> Option<String> {
    let raw = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())?;
    // RFC 6750: the scheme is case-insensitive.
    let (scheme, token) = raw.split_once(' ')?;
    if !scheme.eq_ignore_ascii_case("bearer") {
        return None;
    }
    let token = token.trim();
    (!token.is_empty()).then(|| token.to_string())
}

fn protocol_version_ok(headers: &HeaderMap) -> Result<(), String> {
    match headers
        .get("mcp-protocol-version")
        .and_then(|v| v.to_str().ok())
    {
        None => Ok(()),
        Some(v) if SUPPORTED_VERSIONS.contains(&v) => Ok(()),
        Some(v) => Err(format!("unsupported MCP-Protocol-Version '{v}'")),
    }
}

/// 401 carrying the RFC 9728 challenge so spec-compliant clients (Claude Code,
/// Cursor, ...) kick off OAuth discovery on their own.
fn unauthorized_challenge(state: &SharedState, headers: &HeaderMap, msg: &str) -> Response {
    let base = metadata_base(state, headers)
        .trim_end_matches('/')
        .to_string();
    let challenge =
        format!("Bearer resource_metadata=\"{base}/.well-known/oauth-protected-resource\"");
    (
        StatusCode::UNAUTHORIZED,
        [(header::WWW_AUTHENTICATE, challenge)],
        Json(json!({"ok": false, "error": msg})),
    )
        .into_response()
}

fn metadata_base(state: &SharedState, headers: &HeaderMap) -> String {
    if let Some(base) = state.cfg.mcp_base_url.as_deref() {
        return base.trim_end_matches('/').to_string();
    }
    let host = host_of(headers).unwrap_or("127.0.0.1");
    format!("http://{}", host.trim())
}

async fn mcp_get() -> Response {
    // No server->client SSE stream in this stateless server.
    (StatusCode::METHOD_NOT_ALLOWED, [("allow", "POST, DELETE")]).into_response()
}

async fn mcp_delete() -> Response {
    (StatusCode::METHOD_NOT_ALLOWED, [("allow", "POST")]).into_response()
}

// ------------------------------------------------------------------- transport

async fn mcp_post(
    State(state): State<SharedState>,
    Extension(caller): Extension<Caller>,
    body: Bytes,
) -> Response {
    let msg: Value = match serde_json::from_slice(&body) {
        Ok(v) => v,
        Err(e) => return rpc_http(rpc_error(None, -32700, &format!("parse error: {e}"))),
    };
    // JSON-RPC batch (supported by 2025-03-26 clients; removed in 2025-06-18).
    if let Some(items) = msg.as_array() {
        if items.len() > MAX_BATCH {
            return rpc_http(rpc_error(
                None,
                -32600,
                &format!("batch too large (max {MAX_BATCH} requests)"),
            ));
        }
        let mut out = Vec::new();
        for item in items {
            if let Some(resp) = dispatch(&state, &caller, item).await {
                out.push(resp);
            }
        }
        if out.is_empty() {
            return StatusCode::ACCEPTED.into_response();
        }
        return rpc_http(Value::Array(out));
    }
    match dispatch(&state, &caller, &msg).await {
        Some(resp) => rpc_http(resp),
        None => StatusCode::ACCEPTED.into_response(),
    }
}

fn rpc_http(body: Value) -> Response {
    (StatusCode::OK, Json(body)).into_response()
}

fn rpc_result(id: &Value, result: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "result": result})
}

fn rpc_error(id: Option<&Value>, code: i64, message: &str) -> Value {
    let mut e = json!({"jsonrpc": "2.0", "error": {"code": code, "message": message}});
    e["id"] = id.cloned().unwrap_or(Value::Null);
    e
}

fn is_notification(msg: &Value) -> bool {
    matches!(msg.get("id"), None | Some(Value::Null))
}

async fn dispatch(state: &SharedState, caller: &Caller, msg: &Value) -> Option<Value> {
    let method = msg.get("method").and_then(|v| v.as_str())?;
    let id = msg.get("id").cloned().unwrap_or(Value::Null);
    let params = msg.get("params").cloned().unwrap_or_else(|| json!({}));
    let respond = |result: Value| Some(rpc_result(&id, result));

    match method {
        // Notifications: accept and stay silent (202).
        "notifications/initialized"
        | "notifications/cancelled"
        | "notifications/roots/list_changed"
            if is_notification(msg) =>
        {
            None
        }
        "initialize" => {
            let requested = params
                .get("protocolVersion")
                .and_then(|v| v.as_str())
                .unwrap_or(FALLBACK_PROTOCOL_VERSION);
            let negotiated = if SUPPORTED_VERSIONS.contains(&requested) {
                requested.to_string()
            } else {
                PROTOCOL_VERSION.to_string()
            };
            let granted = caller.scopes.join(" ");
            respond(json!({
                "protocolVersion": negotiated,
                "capabilities": {"tools": {"listChanged": false}},
                "serverInfo": {
                    "name": "whatsappbridge",
                    "title": "OPNsense WhatsApp Bridge",
                    "version": crate::state::DAEMON_VERSION,
                },
                "instructions": format!(
                    "Tools for controlling the WhatsApp bridge on this OPNsense firewall. \
                     Granted scopes: {granted}. Send tools must be explicitly granted; \
                     admin tools (pairing, logout, revoke) require the admin scope."
                ),
            }))
        }
        "ping" => respond(json!({})),
        "tools/list" => respond(json!({"tools": tools_for(caller)})),
        "tools/call" => {
            let name = params.get("name").and_then(|v| v.as_str()).unwrap_or("");
            let args = params
                .get("arguments")
                .cloned()
                .unwrap_or_else(|| json!({}));
            let kind = if caller.is_oauth {
                format!("oauth:{}", caller.client_id.as_deref().unwrap_or("?"))
            } else {
                format!("agent:{}", caller.name)
            };
            log::info!("mcp tool call {name} by {kind}");
            match execute_tool(state, caller, name, args).await {
                Ok(v) => respond(json!({
                    "content": [{"type": "text", "text": serde_json::to_string(&v).unwrap_or_default()}],
                    "isError": false,
                })),
                Err(e) => respond(json!({
                    "content": [{"type": "text", "text": e}],
                    "isError": true,
                })),
            }
        }
        _ if is_notification(msg) => None,
        _ => Some(rpc_error(
            Some(&id),
            -32601,
            &format!("method not found: {method}"),
        )),
    }
}

// --------------------------------------------------------------- tool registry

struct ToolDef {
    name: &'static str,
    scope: &'static str,
    description: &'static str,
    schema: Value,
    read_only: bool,
    destructive: bool,
}

impl ToolDef {
    fn to_json(&self) -> Value {
        json!({
            "name": self.name,
            "description": self.description,
            "inputSchema": self.schema,
            // Both hints are always present: omitted destructiveHint is
            // treated as "may destroy" by some clients.
            "annotations": {
                "readOnlyHint": self.read_only,
                "destructiveHint": self.destructive,
                "idempotentHint": self.read_only,
            },
        })
    }
}

/// Object schema with string properties; `required` pairs marked true.
fn str_schema(pairs: &[(&str, &str, bool)]) -> Value {
    let mut properties = serde_json::Map::new();
    let mut required = Vec::new();
    for (name, desc, req) in pairs {
        properties.insert(
            (*name).to_string(),
            json!({"type": "string", "description": desc}),
        );
        if *req {
            required.push((*name).to_string());
        }
    }
    json!({"type": "object", "properties": properties, "required": required})
}

fn add_prop(schema: &mut Value, name: &str, def: Value) {
    schema["properties"][name] = def;
}

fn tool_defs() -> Vec<ToolDef> {
    vec![
        ToolDef {
            name: "whatsapp_status",
            scope: "read",
            description: "Bridge status: connected, paired phone, session state, uptime.",
            schema: str_schema(&[]),
            read_only: true,
            destructive: false,
        },
        ToolDef {
            name: "whatsapp_list_groups",
            scope: "read",
            description: "List WhatsApp groups the device participates in (jid, subject, participant count).",
            schema: str_schema(&[]),
            read_only: true,
            destructive: false,
        },
        ToolDef {
            name: "whatsapp_get_messages",
            scope: "read",
            description: "Recently received messages from the in-memory ring.",
            schema: {
                let mut s = str_schema(&[]);
                add_prop(
                    &mut s,
                    "chat",
                    json!({"type": "string", "description": "optional chat jid/phone to filter by"}),
                );
                add_prop(
                    &mut s,
                    "limit",
                    json!({"type": "integer", "minimum": 1, "maximum": 1000, "description": "max messages (default 50)"}),
                );
                s
            },
            read_only: true,
            destructive: false,
        },
        ToolDef {
            name: "whatsapp_send_text",
            scope: "send",
            description: "Send a text message to a phone number or chat jid.",
            schema: str_schema(&[
                ("to", "recipient phone number (international) or jid", true),
                ("text", "message body", true),
            ]),
            read_only: false,
            destructive: false,
        },
        ToolDef {
            name: "whatsapp_send_media",
            scope: "send",
            description: "Send an image/video/audio/voice/document/sticker. Payload via base64 (`b64`) or URL (`url`).",
            schema: {
                let mut s = str_schema(&[("to", "recipient phone number or jid", true)]);
                add_prop(
                    &mut s,
                    "type",
                    json!({"type": "string", "enum": ["image", "video", "audio", "voice", "document", "sticker"], "description": "media kind (default image)"}),
                );
                add_prop(
                    &mut s,
                    "b64",
                    json!({"type": "string", "description": "base64-encoded media bytes (64 MiB max)"}),
                );
                add_prop(
                    &mut s,
                    "url",
                    json!({"type": "string", "description": "URL the daemon fetches the media from"}),
                );
                add_prop(
                    &mut s,
                    "caption",
                    json!({"type": "string", "description": "optional caption"}),
                );
                add_prop(
                    &mut s,
                    "filename",
                    json!({"type": "string", "description": "filename for documents (defaults to the URL's last path segment)"}),
                );
                add_prop(
                    &mut s,
                    "mime",
                    json!({"type": "string", "description": "optional mime override"}),
                );
                add_prop(
                    &mut s,
                    "duration",
                    json!({"type": "integer", "description": "duration in seconds for audio/video/voice notes"}),
                );
                s
            },
            read_only: false,
            destructive: false,
        },
        ToolDef {
            name: "whatsapp_send_reaction",
            scope: "send",
            description: "React to a message with an emoji (empty emoji removes the reaction).",
            schema: {
                let mut s = str_schema(&[
                    ("to", "chat jid or phone the message belongs to", true),
                    ("msg_id", "WhatsApp message id", true),
                    ("emoji", "emoji to react with; empty removes", true),
                ]);
                add_prop(
                    &mut s,
                    "sender",
                    json!({"type": "string", "description": "original sender jid in group chats"}),
                );
                add_prop(
                    &mut s,
                    "from_me",
                    json!({"type": "boolean", "description": "react to your own message"}),
                );
                s
            },
            read_only: false,
            destructive: false,
        },
        ToolDef {
            name: "whatsapp_mark_chat_read",
            scope: "send",
            description: "Mark all messages in a chat as read.",
            schema: str_schema(&[("chat", "chat jid or phone", true)]),
            read_only: false,
            destructive: false,
        },
        ToolDef {
            name: "whatsapp_set_typing",
            scope: "send",
            description: "Show or stop the typing indicator in a chat.",
            schema: {
                let mut s = str_schema(&[("to", "chat jid or phone", true)]);
                add_prop(
                    &mut s,
                    "typing",
                    json!({"type": "boolean", "description": "true to show composing, false to stop (default true)"}),
                );
                s
            },
            read_only: false,
            destructive: false,
        },
        ToolDef {
            name: "whatsapp_revoke_message",
            scope: "admin",
            description: "Delete a message for everyone: own messages, or any message in a group this device administers (admin scope).",
            schema: {
                let mut s = str_schema(&[
                    ("to", "chat jid or phone", true),
                    ("msg_id", "WhatsApp message id", true),
                ]);
                add_prop(
                    &mut s,
                    "sender",
                    json!({"type": "string", "description": "original sender jid in group chats"}),
                );
                add_prop(
                    &mut s,
                    "from_me",
                    json!({"type": "boolean", "description": "message was sent by this device"}),
                );
                s
            },
            read_only: false,
            destructive: true,
        },
        ToolDef {
            name: "whatsapp_edit_message",
            scope: "send",
            description: "Edit the text of a message previously sent by this device (chat + msg_id).",
            schema: str_schema(&[
                ("chat", "chat jid or phone the message belongs to", true),
                (
                    "msg_id",
                    "WhatsApp message id of the original message",
                    true,
                ),
                ("text", "replacement message body", true),
            ]),
            read_only: false,
            destructive: false,
        },
        ToolDef {
            name: "whatsapp_check_contact",
            scope: "read",
            description: "Check whether phone numbers/JIDs are registered on WhatsApp (and business names).",
            schema: str_schema(&[(
                "users",
                "comma-separated phone numbers or jids to check",
                true,
            )]),
            read_only: true,
            destructive: false,
        },
        ToolDef {
            name: "whatsapp_create_group",
            scope: "admin",
            description: "Create a WhatsApp group with the given subject and initial members (admin scope).",
            schema: {
                let mut s = str_schema(&[("subject", "group subject", true)]);
                add_prop(
                    &mut s,
                    "members",
                    json!({"type": "string", "description": "comma-separated member phone numbers or jids"}),
                );
                s
            },
            read_only: false,
            destructive: false,
        },
        ToolDef {
            name: "whatsapp_group_participants",
            scope: "admin",
            description: "Add, remove, promote or demote participants of a group (admin scope).",
            schema: {
                let mut s = str_schema(&[
                    ("jid", "group jid", true),
                    (
                        "members",
                        "comma-separated member phone numbers or jids",
                        true,
                    ),
                ]);
                add_prop(
                    &mut s,
                    "action",
                    json!({
                        "type": "string",
                        "enum": ["add", "remove", "promote", "demote"],
                        "description": "participant change to apply (default add)",
                    }),
                );
                s
            },
            read_only: false,
            destructive: true,
        },
        ToolDef {
            name: "whatsapp_pair_start",
            scope: "admin",
            description: "Start device pairing and return a pairing code for the given phone number (admin scope).",
            schema: str_schema(&[(
                "phone",
                "phone number of this device, international format, digits",
                true,
            )]),
            read_only: false,
            destructive: false,
        },
        ToolDef {
            name: "whatsapp_pair_cancel",
            scope: "admin",
            description: "Cancel an in-progress pairing code flow (admin scope).",
            schema: str_schema(&[]),
            read_only: false,
            destructive: false,
        },
        ToolDef {
            name: "whatsapp_pair_restart",
            scope: "admin",
            description: "Restart the WhatsApp bot session (admin scope).",
            schema: str_schema(&[]),
            read_only: false,
            destructive: false,
        },
        ToolDef {
            name: "whatsapp_logout",
            scope: "admin",
            description: "Unlink the WhatsApp device and wipe the local session; a fresh pairing is required afterwards (admin scope).",
            schema: str_schema(&[]),
            read_only: false,
            destructive: true,
        },
    ]
}

fn tools_for(caller: &Caller) -> Vec<Value> {
    tool_defs()
        .iter()
        .filter(|t| has_scope(&caller.scopes, t.scope))
        .map(ToolDef::to_json)
        .collect()
}

async fn execute_tool(
    state: &SharedState,
    caller: &Caller,
    name: &str,
    args: Value,
) -> Result<Value, String> {
    let tools = tool_defs();
    let def = match tools.iter().find(|t| t.name == name) {
        Some(def) => def,
        None => return Err(format!("unknown tool '{name}'")),
    };
    if !has_scope(&caller.scopes, def.scope) {
        return Err(format!(
            "insufficient scope: '{name}' requires '{}' (granted: {})",
            def.scope,
            caller.scopes.join(" ")
        ));
    }
    // Bound concurrent tool work: media sends hold up to 64 MiB in memory.
    let permits = TOOL_PERMITS.get_or_init(|| tokio::sync::Semaphore::new(4));
    let _permit = tokio::time::timeout(Duration::from_secs(30), permits.acquire())
        .await
        .map_err(|_| "server busy: too many concurrent tool calls".to_string())?
        .map_err(|_| "server shutting down".to_string())?;
    let s = |key: &str| args.get(key).and_then(|v| v.as_str());
    match name {
        "whatsapp_status" => Ok(status_for_caller(state, caller)),
        "whatsapp_list_groups" => {
            let client = require_client(state).await?;
            let list = client
                .groups()
                .list_participating()
                .await
                .map_err(|e| format!("groups query failed: {e}"))?;
            Ok(json!({"groups": list
                .iter()
                .map(|g| json!({
                    "jid": g.id.to_string(),
                    "subject": g.subject,
                    "participants": g.participant_count,
                }))
                .collect::<Vec<_>>()}))
        }
        "whatsapp_get_messages" => {
            let limit = args.get("limit").and_then(|v| v.as_u64()).unwrap_or(50) as usize;
            let chat = s("chat");
            Ok(json!({"messages": state.recent_messages(chat, limit.min(1000))}))
        }
        "whatsapp_send_text" => {
            let to = parse_target(s("to").ok_or("missing 'to' argument")?)?;
            let text = s("text").ok_or("missing 'text' argument")?;
            if text.is_empty() {
                return Err("'text' must not be empty".into());
            }
            if text.len() > crate::api::MAX_TEXT_BYTES {
                return Err(format!(
                    "'text' exceeds the {} byte limit",
                    crate::api::MAX_TEXT_BYTES
                ));
            }
            let client = require_client(state).await?;
            let result = client
                .send_text(to, text.to_string())
                .await
                .map_err(|e| format!("send failed: {e}"))?;
            Ok(json!({
                "ok": true,
                "message_id": result.message_id.to_string(),
                "to": result.to.to_string(),
            }))
        }
        "whatsapp_send_media" => send_media_tool(state, &args).await,
        "whatsapp_send_reaction" => {
            let to = parse_target(s("to").ok_or("missing 'to' argument")?)?;
            let msg_id = s("msg_id").ok_or("missing 'msg_id' argument")?;
            let emoji = s("emoji").unwrap_or("").to_string();
            let from_me = args
                .get("from_me")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let sender = optional_jid(s("sender"))?;
            let client = require_client(state).await?;
            let target = message_ref(&to, msg_id, sender.as_ref(), from_me)?;
            client
                .send_reaction(&target, &emoji)
                .await
                .map(|r| json!({"ok": true, "message_id": r.message_id.to_string()}))
                .map_err(|e| format!("reaction failed: {e}"))
        }
        "whatsapp_mark_chat_read" => {
            let chat = parse_target(s("chat").ok_or("missing 'chat' argument")?)?;
            let client = require_client(state).await?;
            let flipped = state.mark_chat_read(&chat.to_string());
            client
                .chat_actions()
                .mark_chat_as_read(&chat, true, None)
                .await
                .map(|_| json!({"ok": true, "chat": chat.to_string(), "messages_marked": flipped}))
                .map_err(|e| format!("mark read failed: {e}"))
        }
        "whatsapp_set_typing" => {
            let to = parse_target(s("to").ok_or("missing 'to' argument")?)?;
            let typing = args.get("typing").and_then(|v| v.as_bool()).unwrap_or(true);
            let client = require_client(state).await?;
            let res = if typing {
                client.chatstate().send_composing(&to).await
            } else {
                client.chatstate().send_paused(&to).await
            };
            res.map(|_| json!({"ok": true, "typing": typing}))
                .map_err(|e| format!("typing indicator failed: {e}"))
        }
        "whatsapp_revoke_message" => {
            let to = parse_target(s("to").ok_or("missing 'to' argument")?)?;
            let msg_id = s("msg_id").ok_or("missing 'msg_id' argument")?;
            let from_me = args
                .get("from_me")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let sender = optional_jid(s("sender"))?;
            let client = require_client(state).await?;
            let target = message_ref(&to, msg_id, sender.as_ref(), from_me)?;
            client
                .revoke_message(&target)
                .await
                .map(|r| json!({"ok": true, "message_id": r.message_id.to_string()}))
                .map_err(|e| format!("revoke failed: {e}"))
        }
        "whatsapp_edit_message" => {
            let chat = parse_target(s("chat").ok_or("missing 'chat' argument")?)?;
            let msg_id = s("msg_id").ok_or("missing 'msg_id' argument")?;
            let text = s("text").ok_or("missing 'text' argument")?;
            if text.is_empty() {
                return Err("text must not be empty".into());
            }
            if text.len() > crate::api::MAX_TEXT_BYTES {
                return Err(format!(
                    "text exceeds the {} byte limit",
                    crate::api::MAX_TEXT_BYTES
                ));
            }
            let stored = state
                .stored_message(&chat.to_string(), msg_id)
                .ok_or("message not found in the session log")?;
            if !stored.from_me {
                return Err("only messages sent by this device can be edited".into());
            }
            let client = require_client(state).await?;
            let reference = message_ref(&chat, msg_id, None, true)?;
            let mut content = whatsapp_rust::waproto::whatsapp::Message::default();
            content.conversation = Some(text.to_string());
            client
                .edit_message(whatsapp_rust::EditRequest::new(reference, content))
                .await
                .map(|r| json!({"ok": true, "message_id": r.message_id.to_string()}))
                .map_err(|e| format!("edit failed: {e}"))
        }
        "whatsapp_check_contact" => {
            let raw = s("users").ok_or("missing 'users' argument")?;
            let jids = raw
                .split(',')
                .map(str::trim)
                .filter(|p| !p.is_empty())
                .map(parse_target)
                .collect::<Result<Vec<whatsapp_rust::Jid>, String>>()?;
            if jids.is_empty() || jids.len() > 200 {
                return Err("users must contain 1..200 entries".into());
            }
            let client = require_client(state).await?;
            client
                .contacts()
                .is_on_whatsapp(&jids)
                .await
                .map(|list| {
                    json!({"ok": true, "users": list.iter().map(|r| json!({
                        "jid": r.jid.to_string(),
                        "registered": r.is_registered,
                        "business": r.is_business,
                        "verified_name": r.verified_name.as_ref()
                            .and_then(|v| v.name.clone()),
                    })).collect::<Vec<_>>()})
                })
                .map_err(|e| format!("contacts query failed: {e}"))
        }
        "whatsapp_create_group" => {
            let subject = s("subject").ok_or("missing 'subject' argument")?;
            let members = match s("members") {
                Some(raw) => raw
                    .split(',')
                    .map(str::trim)
                    .filter(|p| !p.is_empty())
                    .map(parse_target)
                    .collect::<Result<Vec<whatsapp_rust::Jid>, String>>()?,
                None => Vec::new(),
            };
            let mut options = whatsapp_rust::wacore::iq::groups::GroupCreateOptions::new(subject);
            options.participants = members
                .into_iter()
                .map(whatsapp_rust::GroupParticipantOptions::new)
                .collect();
            let client = require_client(state).await?;
            client
                .groups()
                .create_group(options)
                .await
                .map(|r| json!({"ok": true, "jid": r.metadata.id.to_string()}))
                .map_err(|e| format!("group creation failed: {e}"))
        }
        "whatsapp_group_participants" => {
            let jid = parse_target(s("jid").ok_or("missing 'jid' argument")?)?;
            if jid.server != whatsapp_rust::Server::Group {
                return Err("jid must be a group jid".into());
            }
            let action = s("action").unwrap_or("add").to_ascii_lowercase();
            let raw = s("members").ok_or("missing 'members' argument")?;
            let members = raw
                .split(',')
                .map(str::trim)
                .filter(|p| !p.is_empty())
                .map(parse_target)
                .collect::<Result<Vec<whatsapp_rust::Jid>, String>>()?;
            if members.is_empty() {
                return Err("missing 'members' argument".into());
            }
            let client = require_client(state).await?;
            let outcome = match action.as_str() {
                "add" => {
                    client
                        .groups()
                        .add_participants(jid.clone(), &members)
                        .await
                }
                "remove" => {
                    client
                        .groups()
                        .remove_participants(jid.clone(), &members)
                        .await
                }
                "promote" => {
                    client
                        .groups()
                        .promote_participants(jid.clone(), &members)
                        .await
                }
                "demote" => {
                    client
                        .groups()
                        .demote_participants(jid.clone(), &members)
                        .await
                }
                other => {
                    return Err(format!(
                        "unsupported action '{other}' (add|remove|promote|demote)"
                    ));
                }
            };
            outcome
                .map(|responses| {
                    json!({"ok": true, "action": action, "results": responses.iter().map(|r| json!({
                        "jid": r.jid.to_string(),
                        "ok": r.is_ok(),
                        "error": r.error,
                    })).collect::<Vec<_>>()})
                })
                .map_err(|e| format!("participant update failed: {e}"))
        }
        "whatsapp_pair_start" => {
            if state.is_logged_in().await {
                return Err("already paired; whatsapp_logout first to relink".into());
            }
            let phone = s("phone").ok_or("missing 'phone' argument")?;
            let digits: String = phone.chars().filter(|c| c.is_ascii_digit()).collect();
            if digits.len() < 6 {
                return Err("phone must be an international number, digits only".into());
            }
            let client = state
                .client()
                .await
                .ok_or("bot is not running; use whatsapp_pair_restart first")?;
            client
                .wait_for_socket_ready(Duration::from_secs(20))
                .await
                .map_err(|_| {
                    "whatsapp socket not ready; try again or restart pairing".to_string()
                })?;
            let options = whatsapp_rust::pair_code::PairCodeOptions {
                phone_number: digits,
                show_push_notification: true,
                ..Default::default()
            };
            let code = client.pair_with_code(options).await.map_err(|e| {
                state.set_pair_error(e.to_string());
                format!("pairing failed: {e}")
            })?;
            state.set_pair_code(code.clone(), Duration::from_secs(180));
            Ok(json!({"ok": true, "code": code, "expires_secs": 180}))
        }
        "whatsapp_pair_cancel" => {
            if let Some(client) = state.client().await {
                client.cancel_pair_code().await;
            }
            state.clear_pairing();
            Ok(json!({"ok": true}))
        }
        "whatsapp_pair_restart" => {
            crate::start_bot(state.clone(), false).await?;
            tokio::time::sleep(Duration::from_millis(500)).await;
            Ok(state.status())
        }
        "whatsapp_logout" => {
            if let Some(client) = state.client().await {
                if !client.is_logged_in() {
                    return Err("not paired".into());
                }
                state.note_manual_logout();
                let report = client.logout().await;
                log::info!("mcp logout completed: {:?}", report.shutdown);
            } else {
                state.note_manual_logout();
            }
            crate::start_bot(state.clone(), true).await?;
            Ok(json!({"ok": true, "message": "device unlinked; scan a fresh qr to pair again"}))
        }
        _ => Err(format!("unknown tool '{name}'")),
    }
}

fn optional_jid(raw: Option<&str>) -> Result<Option<whatsapp_rust::Jid>, String> {
    match raw {
        None | Some("") => Ok(None),
        Some(raw) => Ok(Some(parse_target(raw)?)),
    }
}

/// Concurrency limiter for tool execution (media sends are memory-heavy).
static TOOL_PERMITS: OnceLock<tokio::sync::Semaphore> = OnceLock::new();

/// Status payload for an MCP agent. Read-only callers must not receive the
/// live pairing code: it lets whoever reads it link a device (an admin-only
/// capability), so it is redacted unless the caller holds `admin`.
fn status_for_caller(state: &SharedState, caller: &Caller) -> Value {
    let mut status = state.status();
    if !has_scope(&caller.scopes, "admin")
        && let Some(pairing) = status.get_mut("pairing").and_then(|v| v.as_object_mut())
    {
        pairing.insert("pair_code".to_string(), Value::String(String::new()));
        pairing.insert("pair_code_redacted".to_string(), Value::Bool(true));
    }
    status
}

/// Jid parse shared with the REST handlers.
fn parse_target(raw: &str) -> Result<whatsapp_rust::Jid, String> {
    crate::api::parse_target(raw)
}

fn message_ref<'a>(
    to: &'a whatsapp_rust::Jid,
    msg_id: &str,
    sender: Option<&'a whatsapp_rust::Jid>,
    from_me: bool,
) -> Result<whatsapp_rust::MessageRef<'a>, String> {
    let id = whatsapp_rust::MessageId::new(msg_id).map_err(|e| format!("invalid msg_id: {e}"))?;
    whatsapp_rust::MessageRef::new(to, id, sender, from_me)
        .map_err(|e| format!("invalid message reference: {e}"))
}

async fn require_client(state: &SharedState) -> Result<Arc<whatsapp_rust::Client>, String> {
    let client = state
        .client()
        .await
        .ok_or("bot is not running; use whatsapp_pair_restart")?;
    if !client.is_logged_in() {
        return Err("not paired; pair this device first (qr or pairing code)".into());
    }
    Ok(client)
}

/// Mirrors the REST `POST /api/v1/send/media` handler.
async fn send_media_tool(state: &SharedState, args: &Value) -> Result<Value, String> {
    let s = |key: &str| args.get(key).and_then(|v| v.as_str());
    let to = parse_target(s("to").ok_or("missing 'to' argument")?)?;
    let media_kind = s("type").unwrap_or("image").to_ascii_lowercase();
    // Validate the kind before fetching/decoding up to 64 MiB for it.
    let media_type = match media_kind.as_str() {
        "image" => whatsapp_rust::wacore::download::MediaType::Image,
        "video" => whatsapp_rust::wacore::download::MediaType::Video,
        "audio" | "voice" => whatsapp_rust::wacore::download::MediaType::Audio,
        "document" => whatsapp_rust::wacore::download::MediaType::Document,
        "sticker" => whatsapp_rust::wacore::download::MediaType::Sticker,
        other => {
            return Err(format!(
                "unsupported media type '{other}' (image|video|audio|voice|document|sticker)"
            ));
        }
    };
    let caption = s("caption").map(|v| v.to_string());
    let filename = s("filename")
        .map(|v| v.to_string())
        .or_else(|| s("url").and_then(crate::api::filename_from_url));
    let mime_override = s("mime").map(|v| v.to_string());
    let duration_secs = args
        .get("duration")
        .and_then(|v| v.as_u64())
        .map(|v| v.min(u32::MAX as u64) as u32);

    // Agents get the strict policy: media URLs must resolve to public
    // addresses, so a send-scoped token cannot read internal HTTP responses.
    let (bytes, fetched_mime) = crate::api::read_media_payload(args, false).await?;
    let mime_override = mime_override.or(fetched_mime);
    if bytes.is_empty() {
        return Err("media payload is empty".into());
    }
    let client = require_client(state).await?;
    let upload = client
        .upload(
            bytes,
            media_type,
            whatsapp_rust::upload::UploadOptions::default(),
        )
        .await
        .map_err(|e| format!("upload failed: {e}"))?;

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
            if let Some(d) = duration_secs {
                opts.duration_seconds = Some(d);
            }
            whatsapp_rust::media::video_message(upload, opts)
        }
        "audio" | "voice" => {
            let mut opts = whatsapp_rust::media::AudioOptions::default();
            opts.mimetype = mime_override;
            if media_kind == "voice" {
                opts.ptt = Some(true);
            }
            if let Some(d) = duration_secs {
                opts.duration_seconds = Some(d);
            }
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
            let mut m = whatsapp_rust::waproto::whatsapp::Message::default();
            m.sticker_message =
                whatsapp_rust::protobuf::MessageField::some(wa_sticker(&upload, mime_override));
            m
        }
        _ => unreachable!("media type validated above"),
    };
    let result = client
        .send_message(to, message)
        .await
        .map_err(|e| format!("send failed: {e}"))?;
    Ok(json!({
        "ok": true,
        "message_id": result.message_id.to_string(),
        "to": result.to.to_string(),
    }))
}

/// Sticker message builder keeping the non_exhaustive protobuf struct out of
/// the match arm.
fn wa_sticker(
    upload: &whatsapp_rust::upload::UploadResponse,
    mime: Option<String>,
) -> whatsapp_rust::waproto::whatsapp::message::StickerMessage {
    let mut s = whatsapp_rust::waproto::whatsapp::message::StickerMessage::default();
    s.url = Some(upload.url.clone());
    s.direct_path = Some(upload.direct_path.clone());
    s.media_key = Some(upload.media_key.to_vec());
    s.file_sha256 = Some(upload.file_sha256.to_vec());
    s.file_enc_sha256 = Some(upload.file_enc_sha256.to_vec());
    s.file_length = Some(upload.file_length);
    s.mimetype = Some(mime.unwrap_or_else(|| "image/webp".to_string()));
    s
}

// ---------------------------------------------------------------- oauth: RS

async fn oauth_protected_resource(
    State(state): State<SharedState>,
    headers: HeaderMap,
) -> Response {
    let base = metadata_base(&state, &headers)
        .trim_end_matches('/')
        .to_string();
    Json(json!({
        "resource": canonical_resource(state.cfg.mcp_base_url.as_deref(), host_of(&headers)),
        "resource_metadata": format!("{base}/.well-known/oauth-protected-resource"),
        "authorization_servers": [base],
        "scopes_supported": crate::mcp_auth::SCOPES,
        "bearer_methods_supported": ["header"],
    }))
    .into_response()
}

async fn oauth_authorization_server(
    State(state): State<SharedState>,
    headers: HeaderMap,
) -> Response {
    let base = metadata_base(&state, &headers)
        .trim_end_matches('/')
        .to_string();
    Json(json!({
        "issuer": base,
        "authorization_endpoint": format!("{base}/oauth/authorize"),
        "token_endpoint": format!("{base}/oauth/token"),
        "registration_endpoint": format!("{base}/oauth/register"),
        "response_types": ["code"],
        "response_modes": ["query"],
        "grant_types": ["authorization_code", "refresh_token"],
        "code_challenge_methods": ["S256"],
        "token_endpoint_auth_methods": ["none"],
        "scopes_supported": crate::mcp_auth::SCOPES,
    }))
    .into_response()
}

// ---------------------------------------------------------------- oauth: AS

/// RFC 7591 dynamic client registration. Open by design: tokens are only
/// issued after the human approval step in the admin queue.
async fn oauth_register(State(state): State<SharedState>, body: Bytes) -> Response {
    let req: Value = match serde_json::from_slice(&body) {
        Ok(v) => v,
        Err(e) => {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({
                    "error": "invalid_client_metadata",
                    "error_description": format!("parse error: {e}"),
                })),
            )
                .into_response();
        }
    };
    let uris: Vec<String> = req
        .get("redirect_uris")
        .and_then(|v| v.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|v| v.as_str().map(|s| s.to_string()))
                .collect()
        })
        .unwrap_or_default();
    let name = req
        .get("client_name")
        .and_then(|v| v.as_str())
        .unwrap_or("mcp client");
    let store = state.mcp_store();
    match store.register_client(name, &uris) {
        Ok(client) => (
            StatusCode::CREATED,
            Json(json!({
                "client_id": client.client_id,
                "client_id_issued_at": client.created_unix,
                "client_name": client.client_name,
                "redirect_uris": client.redirect_uris,
                "grant_types": ["authorization_code", "refresh_token"],
                "response_types": ["code"],
                "token_endpoint_auth_method": "none",
                "scope": crate::mcp_auth::SCOPES.join(" "),
            })),
        )
            .into_response(),
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(json!({"error": "invalid_redirect_uri", "error_description": e})),
        )
            .into_response(),
    }
}

/// Authorization request: validates the client and parks the request in the
/// admin approval queue. Approval happens via the daemon web UI or
/// `configctl whatsappbridge mcpapprove <id>`.
async fn oauth_authorize(
    State(state): State<SharedState>,
    QueryRaw(query): QueryRaw,
    headers: HeaderMap,
) -> Response {
    let base = metadata_base(&state, &headers)
        .trim_end_matches('/')
        .to_string();
    let get = |key: &str| query.get(key).map(|s| s.as_str()).unwrap_or("");
    if get("response_type") != "code" {
        return error_page("unsupported_response_type", "response_type must be 'code'");
    }
    let store = state.mcp_store();
    let client_id = get("client_id").to_string();
    let Some(client) = store.client(&client_id) else {
        return error_page("invalid_request", "unknown client_id");
    };
    let redirect_uri = get("redirect_uri").to_string();
    if redirect_uri.is_empty() || !client.redirect_uris.contains(&redirect_uri) {
        // Exact match against registered URIs (redirect protection).
        return error_page(
            "invalid_request",
            "redirect_uri does not match a registered URI",
        );
    }
    let scopes = match parse_scopes(get("scope")) {
        Ok(s) => s,
        Err(e) => return error_page("invalid_scope", &e),
    };
    let code_challenge = get("code_challenge").to_string();
    // RFC 7636: 43-128 characters of the base64url alphabet.
    let challenge_ok = (43..=128).contains(&code_challenge.len())
        && code_challenge
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'));
    if get("code_challenge_method") != "S256" || !challenge_ok {
        return error_page(
            "invalid_request",
            "PKCE S256 code_challenge (43-128 base64url chars) is required",
        );
    }
    let resource = get("resource").to_string();
    if resource.is_empty() {
        return error_page(
            "invalid_request",
            "resource parameter is required (RFC 8707)",
        );
    }
    // The resource is the audience the token is bound to: it must be this
    // daemon's own MCP endpoint, never an arbitrary URI.
    let expected = canonical_resource(state.cfg.mcp_base_url.as_deref(), host_of(&headers));
    if resource != expected {
        return error_page("invalid_target", &format!("resource must be '{expected}'"));
    }
    let oauth_state = get("state").to_string();
    if oauth_state.len() > 512 {
        return error_page("invalid_request", "state is limited to 512 characters");
    }

    let pending = PendingAuth {
        request_id: new_id("wabreq_"),
        client_id: client.client_id.clone(),
        client_name: client.client_name.clone(),
        redirect_uri,
        scope: scopes.join(" "),
        resource,
        code_challenge,
        state: oauth_state,
        created_unix: now_unix(),
        expires_unix: now_unix() + PENDING_TTL_SECS,
    };
    let request_id = pending.request_id.clone();
    if let Err(e) = store.add_pending(pending) {
        return html_page(
            StatusCode::INTERNAL_SERVER_ERROR,
            &format!("<h2>Error</h2><p>{}</p>", html_escape(&e)),
        );
    }
    let wait_url = format!("{base}/oauth/authorize/wait?request_id={request_id}");
    html_page(
        StatusCode::OK,
        &format!(
            "<h2>Pending admin approval</h2>\
             <p>Client <b>{}</b> requests access with scopes: <b>{}</b>.</p>\
             <p>An administrator must approve this request in the WhatsApp Bridge web UI \
             under <b>MCP for AI agents</b> or via \
             <code>configctl whatsappbridge mcpapprove {}</code>.</p>\
             <p id=\"status\">Waiting for approval&hellip; <a href=\"{}\">this page</a> redirects \
             automatically once approved. Keep it open.</p>",
            html_escape(&client.client_name),
            html_escape(&scopes.join(" ")),
            html_escape(&request_id),
            html_escape(&wait_url),
        ),
    )
}

/// Polled by the authorize page: 302 to the client callback once approved,
/// shows the denial when denied, and otherwise re-renders itself.
async fn oauth_authorize_wait(
    State(state): State<SharedState>,
    QueryRaw(query): QueryRaw,
) -> Response {
    let request_id = query.get("request_id").map(|s| s.as_str()).unwrap_or("");
    if request_id.is_empty() {
        return error_page("invalid_request", "missing request_id");
    }
    let store = state.mcp_store();
    if store.is_denied(request_id) {
        return html_page(
            StatusCode::FORBIDDEN,
            "<h2>Access denied</h2><p>The administrator denied this authorization request. \
             You can close this page.</p>",
        );
    }
    if let Some(code) = store.code_for_request(request_id) {
        let mut location = code.redirect_uri.clone();
        let query = match code.state.is_empty() {
            true => format!("code={}", crate::api::urlencode(&code.code)),
            false => format!(
                "code={}&state={}",
                crate::api::urlencode(&code.code),
                crate::api::urlencode(&code.state)
            ),
        };
        let sep = if location.contains('?') { '&' } else { '?' };
        match location.find('#') {
            Some(pos) => location.insert_str(pos, &format!("{sep}{query}")),
            None => {
                location.push(sep);
                location.push_str(&query);
            }
        }
        return (
            StatusCode::FOUND,
            [
                (header::LOCATION, location),
                (header::CACHE_CONTROL, "no-store".to_string()),
            ],
        )
            .into_response();
    }
    if store.get_pending(request_id).is_some() {
        return html_page_with(
            StatusCode::OK,
            "<h2>Pending admin approval&hellip;</h2>\
             <p>This page refreshes automatically once an administrator decides.</p>",
            Some(4),
        );
    }
    html_page(
        StatusCode::NOT_FOUND,
        "<h2>Request not found</h2><p>It expired, was already completed, or never existed. \
         Close this page and reconnect the MCP client.</p>",
    )
}

/// Token endpoint: authorization_code (PKCE S256) and refresh_token grants.
async fn oauth_token(State(state): State<SharedState>, body: Bytes) -> Response {
    let form = parse_form(&body);
    let get = |key: &str| form.get(key).cloned().unwrap_or_default();
    let grant_type = get("grant_type");
    let client_id = get("client_id");
    if client_id.is_empty() {
        return token_error(
            StatusCode::UNAUTHORIZED,
            "invalid_client",
            "client_id is required",
        );
    }
    let store = state.mcp_store();
    if store.client(&client_id).is_none() {
        return token_error(
            StatusCode::UNAUTHORIZED,
            "invalid_client",
            "unknown client_id",
        );
    }
    let resource = {
        let r = get("resource");
        if r.is_empty() { None } else { Some(r) }
    };
    let token = match grant_type.as_str() {
        "authorization_code" => store.redeem_code(
            &get("code"),
            &client_id,
            &get("redirect_uri"),
            &get("code_verifier"),
            resource.as_deref(),
        ),
        "refresh_token" => store.refresh(&get("refresh_token"), &client_id, resource.as_deref()),
        other => {
            return token_error(
                StatusCode::BAD_REQUEST,
                "unsupported_grant_type",
                &format!("unsupported grant_type '{other}'"),
            );
        }
    };
    match token {
        Ok(token) => (
            [
                (header::CACHE_CONTROL, "no-store"),
                (header::PRAGMA, "no-cache"),
            ],
            Json(json!({
                "access_token": token.access_token,
                "token_type": "Bearer",
                "expires_in": token.access_expires_unix.saturating_sub(now_unix()),
                "refresh_token": token.refresh_token,
                "scope": token.scope,
            })),
        )
            .into_response(),
        Err(e) => token_error(StatusCode::BAD_REQUEST, "invalid_grant", &e),
    }
}

fn token_error(status: StatusCode, code: &str, description: &str) -> Response {
    (
        status,
        [(header::CACHE_CONTROL, "no-store")],
        Json(json!({"error": code, "error_description": description})),
    )
        .into_response()
}

// ------------------------------------------------------------------ utilities

/// Tiny query-string extractor keeping this module free of extra deps.
struct QueryRaw(HashMap<String, String>);

impl<S: Send + Sync> FromRequestParts<S> for QueryRaw {
    type Rejection = Response;
    async fn from_request_parts(parts: &mut Parts, _state: &S) -> Result<Self, Self::Rejection> {
        Ok(QueryRaw(urldecode_pairs(parts.uri.query().unwrap_or(""))))
    }
}

fn urldecode_pairs(raw: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for pair in raw.split('&') {
        let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
        map.insert(urldecode(k), urldecode(v));
    }
    map
}

fn urldecode(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            // Decode over bytes: slicing the &str at arbitrary indices would
            // panic on a multi-byte UTF-8 character after '%'.
            b'%' if i + 2 < bytes.len() => {
                let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).ok();
                if let Some(v) = hex.and_then(|h| u8::from_str_radix(h, 16).ok()) {
                    out.push(v);
                    i += 3;
                } else {
                    out.push(b'%');
                    i += 1;
                }
            }
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn parse_form(body: &Bytes) -> HashMap<String, String> {
    urldecode_pairs(String::from_utf8_lossy(body).trim())
}

fn html_escape(raw: &str) -> String {
    raw.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn html_page(status: StatusCode, body: &str) -> Response {
    html_page_with(status, body, None)
}

/// Renders a tiny self-contained page. `refresh_secs` uses a meta refresh
/// rather than an inline script so a strict CSP can be served with it.
fn html_page_with(status: StatusCode, body: &str, refresh_secs: Option<u32>) -> Response {
    let refresh = refresh_secs
        .map(|secs| format!("<meta http-equiv=\"refresh\" content=\"{secs}\">"))
        .unwrap_or_default();
    (
        status,
        [
            (header::CONTENT_TYPE, "text/html; charset=utf-8".to_string()),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff".to_string()),
            (header::X_FRAME_OPTIONS, "DENY".to_string()),
            (header::REFERRER_POLICY, "no-referrer".to_string()),
            (
                header::CONTENT_SECURITY_POLICY,
                "default-src 'none'; style-src 'unsafe-inline'; base-uri 'none'; \
                 form-action 'none'; frame-ancestors 'none'"
                    .to_string(),
            ),
        ],
        format!(
            "<!doctype html><html><head><meta charset=\"utf-8\">{refresh}\
             <title>WhatsApp Bridge MCP</title>\
             <style>body{{font-family:sans-serif;max-width:36em;margin:3rem auto;padding:0 1rem}}\
             code{{background:#f4f4f4;padding:.1em .3em}}</style></head>\
             <body>{body}</body></html>"
        ),
    )
        .into_response()
}

fn error_page(code: &str, description: &str) -> Response {
    html_page(
        StatusCode::BAD_REQUEST,
        &format!(
            "<h2>Authorization error</h2><p><code>{}</code></p><p>{}</p>",
            html_escape(code),
            html_escape(description)
        ),
    )
}
