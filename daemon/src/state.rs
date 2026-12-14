//! Shared runtime state: connection snapshot, pairing progress, message ring log.

use serde::Serialize;
use std::collections::{HashSet, VecDeque};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};
use whatsapp_rust::bot::BotHandle;

pub const DAEMON_VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Debug, Clone, Serialize, serde::Deserialize)]
pub struct StoredMessage {
    pub id: u64,
    pub ts: u64,
    pub chat: String,
    pub sender: String,
    #[serde(rename = "from_me")]
    pub from_me: bool,
    pub msg_id: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub text: String,
    pub mime: Option<String>,
    pub read: bool,
    /// True when the original message carried downloadable media that this
    /// daemon can fetch via GET /api/v1/media?id=… (session-bound; media
    /// keys are never serialized out).
    pub has_media: bool,
}

/// Private per-message metadata for downloading received media. Never
/// serialized to API/webhook output.
#[derive(Debug, Clone)]
pub struct MediaMeta {
    pub direct_path: String,
    pub media_key: Vec<u8>,
    pub file_sha256: Vec<u8>,
    pub file_enc_sha256: Vec<u8>,
    pub file_length: u64,
    /// daemon media-kind string: image|video|audio|document|sticker|voice
    pub kind: String,
}

#[derive(Default)]
struct Pairing {
    qr_code: Option<String>,
    qr_expires: Option<Instant>,
    pair_code: Option<String>,
    pair_code_expires: Option<Instant>,
    last_error: Option<String>,
}

#[derive(Default)]
struct Inner {
    connected: bool,
    phone: Option<String>,
    pairing: Pairing,
    messages: VecDeque<StoredMessage>,
    media: std::collections::HashMap<u64, MediaMeta>,
    /// Chats the user marked as read (persisted as a small sidecar so the
    /// flag survives restarts without rewriting messages.jsonl).
    read_chats: HashSet<String>,
    restarts: u64,
    next_msg_id: u64,
    /// Server-side temporary ban, surfaced via status/webhook (see BanInfo).
    ban: Option<BanInfo>,
    /// Server-pushed retirement deadline for this build (unix seconds).
    client_expires_at: Option<i64>,
    /// Server reported this library build as outdated at connect.
    client_outdated: bool,
    /// Description of the last failed webhook delivery; cleared on success.
    webhook_last_error: Option<String>,
    /// Raw serialized wa::Message per WhatsApp message id, session-bound and
    /// bounded, so forwards can reconstruct the original payload. Never
    /// persisted to disk or serialized into webhooks/API output.
    raw_messages: std::collections::HashMap<String, Vec<u8>>,
    raw_order: VecDeque<String>,
}

/// Bounded number of raw messages kept for forwarding.
const RAW_MESSAGE_MAX: usize = 500;

/// Server-side temporary ban state, reported by `/api/v1/status`.
#[derive(Debug, Clone, Serialize)]
pub struct BanInfo {
    pub code: String,
    pub expire_secs: u64,
    pub expires_at: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
}

pub struct AppState {
    pub cfg: crate::config::Config,
    pub token: String,
    pub http: reqwest::Client,
    /// No-redirect client for outbound media fetches (SSRF-safe hops).
    pub http_media: reqwest::Client,
    /// Running bot instance; replaced on pair/restart and logout.
    pub bot_handle: tokio::sync::Mutex<Option<BotHandle>>,
    /// Serializes session rebuilds.
    pub restart_lock: tokio::sync::Mutex<()>,
    /// Set right before a user-initiated logout so server-side LoggedOut
    /// events during that flow do not trigger auto-recovery.
    pub manual_logout_until: std::sync::atomic::AtomicU64,
    /// MCP credential store (agent tokens + OAuth), present only when the
    /// MCP endpoint is enabled via WHATSAPP_MCP_ENABLED.
    pub mcp: Option<Arc<crate::mcp_auth::McpStore>>,
    started: Instant,
    inner: Mutex<Inner>,
    events: tokio::sync::broadcast::Sender<serde_json::Value>,
    /// Set after the first persist failure so we warn once, not per message.
    persist_warned: std::sync::atomic::AtomicBool,
}

impl AppState {
    pub fn new(cfg: crate::config::Config, token: String) -> Self {
        let (events, _) = tokio::sync::broadcast::channel(512);
        let http = reqwest::Client::builder()
            .user_agent(concat!("whatsappbridge-daemon/", env!("CARGO_PKG_VERSION")))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());
        // Media fetches follow no automatic redirects: webhook::fetch_media
        // re-validates each hop against loopback/link-local targets instead.
        let http_media = reqwest::Client::builder()
            .user_agent(concat!("whatsappbridge-daemon/", env!("CARGO_PKG_VERSION")))
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());
        let state = Self {
            mcp: cfg
                .mcp_enabled
                .then(|| Arc::new(crate::mcp_auth::McpStore::new(&cfg.data_dir.clone()))),
            cfg,
            token,
            http,
            http_media,
            bot_handle: tokio::sync::Mutex::new(None),
            restart_lock: tokio::sync::Mutex::new(()),
            manual_logout_until: std::sync::atomic::AtomicU64::new(0),
            started: Instant::now(),
            inner: Mutex::new(Inner::default()),
            events,
            persist_warned: std::sync::atomic::AtomicBool::new(false),
        };
        state.load_persisted_messages();
        state
    }

    /// The MCP credential store; only present when the MCP endpoint is on.
    pub fn mcp_store(&self) -> Arc<crate::mcp_auth::McpStore> {
        self.mcp
            .clone()
            .expect("mcp store accessed while MCP is disabled")
    }

    pub fn broadcast(&self, value: serde_json::Value) {
        let _ = self.events.send(value);
    }

    pub fn subscribe(&self) -> tokio::sync::broadcast::Receiver<serde_json::Value> {
        self.events.subscribe()
    }

    pub fn store_message(&self, mut msg: StoredMessage, media: Option<MediaMeta>) {
        {
            let mut inner = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
            inner.next_msg_id += 1;
            msg.id = inner.next_msg_id;
            if let Some(meta) = &media {
                inner.media.insert(msg.id, meta.clone());
                msg.has_media = true;
            }
            inner.messages.push_back(msg.clone());
            while inner.messages.len() > self.cfg.message_retention {
                let dropped = inner.messages.pop_front();
                if let Some(d) = dropped {
                    inner.media.remove(&d.id);
                }
            }
        }
        self.persist_message(&msg);
    }

    /// Appends the message to <data_dir>/messages.jsonl so received history
    /// survives daemon restarts (session-internal media keys are never
    /// persisted — media download therefore only covers the current run).
    fn persist_message(&self, msg: &StoredMessage) {
        use std::io::Write;
        let path = self.cfg.data_dir.join("messages.jsonl");
        #[cfg(unix)]
        let result = {
            use std::os::unix::fs::OpenOptionsExt;
            std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .mode(0o600)
                .open(&path)
                .and_then(|mut f| {
                    let line = serde_json::to_string(msg)?;
                    writeln!(f, "{line}")
                })
        };
        #[cfg(not(unix))]
        let result = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
            .and_then(|mut f| {
                let line = serde_json::to_string(msg)?;
                writeln!(f, "{line}")
            });
        if let Err(e) = result {
            // Warn once per process: a full /var would otherwise spam syslog
            // per message while the in-memory ring keeps working.
            if !self
                .persist_warned
                .swap(true, std::sync::atomic::Ordering::Relaxed)
            {
                log::error!(
                    "cannot persist messages to {}: {e} (further failures silent)",
                    path.display()
                );
            }
        }
    }

    fn read_chats_path(&self) -> std::path::PathBuf {
        self.cfg.data_dir.join("read-chats.json")
    }

    /// Loads previously received messages back into the ring buffer, keeping
    /// the *newest* `message_retention` entries, re-applies persisted
    /// read-state, and compacts messages.jsonl down to the retained tail so
    /// the file cannot grow without bound.
    pub fn load_persisted_messages(&self) {
        let path = self.cfg.data_dir.join("messages.jsonl");
        // Files created before the 0600 hardening keep their old mode; fix on boot.
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
            let _ = std::fs::set_permissions(
                self.read_chats_path(),
                std::fs::Permissions::from_mode(0o600),
            );
        }
        let Ok(content) = std::fs::read_to_string(&path) else { return };
        let mut loaded: VecDeque<StoredMessage> = content
            .lines()
            .filter_map(|l| serde_json::from_str::<StoredMessage>(l).ok())
            .collect();
        // The file is oldest-first: drop from the front so the newest survive.
        let retention = self.cfg.message_retention;
        let excess = loaded.len().saturating_sub(retention);
        loaded.drain(0..excess);
        let read_chats: HashSet<String> = std::fs::read_to_string(self.read_chats_path())
            .ok()
            .and_then(|raw| serde_json::from_str(&raw).ok())
            .unwrap_or_default();
        for m in &mut loaded {
            if read_chats.contains(&m.chat) {
                m.read = true;
            }
        }
        {
            let mut inner = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
            for m in &loaded {
                inner.next_msg_id = inner.next_msg_id.max(m.id);
            }
            inner.messages = loaded.clone();
            inner.read_chats = read_chats;
        }
        // Compact: rewrite the store with only the retained tail (atomic
        // tmp+rename; a torn write would just cost one bad line on next load).
        let mut out = String::with_capacity(loaded.len() * 128);
        for m in &loaded {
            if let Ok(line) = serde_json::to_string(m) {
                out.push_str(&line);
                out.push('\n');
            }
        }
        let tmp = path.with_extension("jsonl.tmp");
        if std::fs::write(&tmp, out).is_ok() {
            let _ = std::fs::rename(&tmp, &path);
        }
    }

    pub fn recent_messages(&self, chat: Option<&str>, limit: usize) -> Vec<StoredMessage> {
        let inner = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        inner
            .messages
            .iter()
            .rev()
            .filter(|m| chat.is_none_or(|c| m.chat == c))
            .take(limit.clamp(1, 1000))
            .cloned()
            .collect()
    }

    pub fn set_connected(&self, connected: bool) {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner).connected = connected;
    }

    /// Marks every stored incoming message of `chat` as read. Returns the
    /// number of messages flipped. The chat is remembered in a sidecar file
    /// so the read-state survives restarts.
    pub fn mark_chat_read(&self, chat: &str) -> usize {
        let mut inner = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        let mut n = 0;
        for m in inner.messages.iter_mut() {
            if m.chat == chat && !m.from_me && !m.read {
                m.read = true;
                n += 1;
            }
        }
        if n > 0 || inner.read_chats.insert(chat.to_string()) {
            let raw = serde_json::to_string(&inner.read_chats).unwrap_or_else(|_| "[]".into());
            let _ = std::fs::write(self.read_chats_path(), raw);
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = std::fs::set_permissions(
                    self.read_chats_path(),
                    std::fs::Permissions::from_mode(0o600),
                );
            }
        }
        n
    }

    /// Stored message + its (private) media metadata, by id.
    pub fn message_with_media(&self, id: u64) -> Option<(StoredMessage, MediaMeta)> {
        let inner = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        let meta = inner.media.get(&id)?.clone();
        let msg = inner.messages.iter().find(|m| m.id == id)?.clone();
        Some((msg, meta))
    }

    pub fn note_manual_logout(&self) {
        self.manual_logout_until.store(
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_millis() as u64 + 30_000)
                .unwrap_or(0),
            std::sync::atomic::Ordering::Relaxed,
        );
    }

    pub fn manual_logout_recent(&self) -> bool {
        let until = self
            .manual_logout_until
            .load(std::sync::atomic::Ordering::Relaxed);
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| (d.as_millis() as u64) < until)
            .unwrap_or(false)
    }

    pub fn set_logged_in(&self, _logged_in: bool) {
        // Logged-in state is read live from the client; pairing state resets.
        let mut inner = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        inner.pairing.qr_code = None;
        inner.pairing.qr_expires = None;
        inner.pairing.pair_code = None;
        inner.pairing.pair_code_expires = None;
    }

    pub fn set_phone(&self, phone: Option<String>) {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner).phone = phone;
    }

    pub fn set_pair_error(&self, err: String) {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner).pairing.last_error = Some(err);
    }

    pub fn set_qr(&self, code: String, ttl: Duration) {
        let mut inner = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        inner.pairing.qr_code = Some(code);
        inner.pairing.qr_expires = Some(Instant::now() + ttl);
    }

    pub fn set_pair_code(&self, code: String, ttl: Duration) {
        let mut inner = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        inner.pairing.pair_code = Some(code);
        inner.pairing.pair_code_expires = Some(Instant::now() + ttl);
    }

    pub fn clear_pairing(&self) {
        let mut inner = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        inner.pairing = Pairing::default();
    }

    pub fn note_restart(&self) {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner).restarts += 1;
    }
    /// Records a server-side temporary ban; `/api/v1/status` reports it until
    /// the deadline passes.
    pub fn set_ban(&self, code: String, expire_secs: u64, message: Option<String>, url: Option<String>) {
        let expires_at = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs() + expire_secs)
            .unwrap_or(0);
        let mut inner = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        inner.ban = Some(BanInfo { code, expire_secs, expires_at, message, url });
    }
    /// Records the server-pushed retirement deadline for this build.
    pub fn set_client_expiration(&self, expires_at: Option<i64>) {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner).client_expires_at = expires_at;
    }
    pub fn set_client_outdated(&self, outdated: bool) {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner).client_outdated = outdated;
    }
    /// Records the last webhook delivery failure (cleared by a success).
    pub fn set_webhook_error(&self, error: Option<String>) {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner).webhook_last_error = error;
    }
    /// Keeps the raw serialized message for session-bound forwarding. Bounded;
    /// the oldest entry is evicted first. Never persisted to disk.
    pub fn store_raw_message(&self, msg_id: &str, bytes: Vec<u8>) {
        if msg_id.is_empty() || bytes.is_empty() {
            return;
        }
        let mut inner = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        if inner.raw_messages.contains_key(msg_id) {
            return;
        }
        inner.raw_messages.insert(msg_id.to_string(), bytes);
        inner.raw_order.push_back(msg_id.to_string());
        while inner.raw_order.len() > RAW_MESSAGE_MAX {
            let dropped = inner.raw_order.pop_front();
            if let Some(id) = dropped {
                inner.raw_messages.remove(&id);
            }
        }
    }
    /// The raw serialized message bytes for a WhatsApp message id, when that
    /// message was received during the current daemon run.
    pub fn raw_message(&self, msg_id: &str) -> Option<Vec<u8>> {
        self.inner
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .raw_messages
            .get(msg_id)
            .cloned()
    }
    /// Looks up a stored message by chat + WhatsApp message id (newest match).
    pub fn stored_message(&self, chat: &str, msg_id: &str) -> Option<StoredMessage> {
        let inner = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        inner
            .messages
            .iter()
            .rev()
            .find(|m| m.chat == chat && m.msg_id == msg_id)
            .cloned()
    }
    /// Applies a read receipt: flips `read` on matching stored messages.
    /// Returns how many messages were updated.
    pub fn mark_receipts_read(&self, chat: &str, ids: &[String]) -> usize {
        if ids.is_empty() {
            return 0;
        }
        let mut inner = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        let mut n = 0;
        for m in inner.messages.iter_mut() {
            if m.chat == chat && ids.iter().any(|id| id == &m.msg_id) && !m.read {
                m.read = true;
                n += 1;
            }
        }
        n
    }

    /// The running bot's client, if a session is active.
    pub async fn client(&self) -> Option<std::sync::Arc<whatsapp_rust::Client>> {
        let handle = self.bot_handle.lock().await;
        handle.as_ref().map(|h| h.client())
    }

    /// Whether the active session is paired (logged in).
    pub async fn is_logged_in(&self) -> bool {
        self.client().await.map(|c| c.is_logged_in()).unwrap_or(false)
    }

    /// Live session info derived from the current client, when one is running.
    pub fn session_info(&self) -> serde_json::Value {
        match self.bot_handle.try_lock() {
            Ok(handle) => match handle.as_ref() {
                Some(handle) => {
                    let client = handle.client();
                    let pn = client.pn().map(|j| j.to_string());
                    serde_json::json!({
                        "running": true,
                        "logged_in": client.is_logged_in(),
                        "socket_connected": client.is_socket_connected(),
                        "phone": pn,
                    })
                }
                None => serde_json::json!({"running": false, "logged_in": false, "socket_connected": false, "phone": null}),
            },
            // A rebuild is in flight; report the paused state.
            Err(_) => serde_json::json!({"running": false, "logged_in": false, "socket_connected": false, "phone": null}),
        }
    }

    pub fn qr(&self) -> Option<(String, String, u64)> {
        let inner = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        let now = Instant::now();
        let expires = inner.pairing.qr_expires?;
        if expires <= now {
            return None;
        }
        let code = inner.pairing.qr_code.clone()?;
        let svg = qr_svg(&code).unwrap_or_default();
        Some((svg, code, expires.duration_since(now).as_secs()))
    }

    pub fn status(&self) -> serde_json::Value {
        let now = Instant::now();
        let qr_expires_secs;
        let code_expires_secs;
        let pair_code;
        let stored_messages;
        let restarts;
        let connected;
        let last_message_ts;
        let ban;
        let client_expires_at;
        let client_outdated;
        let webhook_last_error;
        {
            let inner = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
            connected = inner.connected;
            let now_secs = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0);
            // Bans expire silently: only surface a deadline still in the future.
            ban = inner
                .ban
                .clone()
                .filter(|b| b.expires_at > now_secs);
            client_expires_at = inner.client_expires_at;
            client_outdated = inner.client_outdated;
            webhook_last_error = inner.webhook_last_error.clone();
            qr_expires_secs = inner
                .pairing
                .qr_expires
                .filter(|e| *e > now)
                .map(|e| e.duration_since(now).as_secs())
                .unwrap_or(0);
            code_expires_secs = inner
                .pairing
                .pair_code_expires
                .filter(|e| *e > now)
                .map(|e| e.duration_since(now).as_secs())
                .unwrap_or(0);
            pair_code = inner
                .pairing
                .pair_code_expires
                .filter(|e| *e > now)
                .and_then(|_| inner.pairing.pair_code.clone())
                .unwrap_or_default();
            stored_messages = inner.messages.len();
            restarts = inner.restarts;
            // Timestamp of the newest stored message: an activity signal for
            // dashboards without exposing any message content.
            last_message_ts = inner.messages.back().map(|m| m.ts);
        }
        serde_json::json!({
            "ok": true,
            "version": DAEMON_VERSION,
            "connected": connected,
            "session": self.session_info(),
            "device_name": self.cfg.device_name,
            "uptime_secs": self.started.elapsed().as_secs(),
            "restarts": restarts,
            "webhook_enabled": self.cfg.webhook_url.is_some(),
            "history_sync": !self.cfg.skip_history_sync,
            "stored_messages": stored_messages,
            "last_message_ts": last_message_ts,
            "ban": ban,
            "client_expires_at": client_expires_at,
            "client_outdated": client_outdated,
            "webhook_last_error": webhook_last_error,
            "listen": self.cfg.listen.to_string(),
            "pairing": {
                "qr_active": qr_expires_secs > 0,
                "code_active": code_expires_secs > 0,
                "pair_code": pair_code,
                "qr_expires_secs": qr_expires_secs,
                "pair_code_expires_secs": code_expires_secs,
                "last_error": self.last_pair_error(),
            },
        })
    }

    fn last_pair_error(&self) -> Option<String> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner).pairing.last_error.clone()
    }

    pub fn config_summary(&self) -> serde_json::Value {
        serde_json::json!({
            "ok": true,
            "listen": self.cfg.listen.to_string(),
            "data_dir": self.cfg.data_dir.display().to_string(),
            "device_name": self.cfg.device_name,
            "webhook_enabled": self.cfg.webhook_url.is_some(),
            "webhook_signed": true,
            "history_sync": !self.cfg.skip_history_sync,
            "message_retention": self.cfg.message_retention,
            "allowed_cidrs": self.cfg.allowed_cidrs.iter()
                .map(|(ip, bits)| format!("{ip}/{bits}"))
                .collect::<Vec<_>>(),
            "version": DAEMON_VERSION,
        })
    }
}

/// Renders a QR payload as a compact inline SVG string.
pub fn qr_svg(payload: &str) -> Option<String> {
    use qrcode::render::svg;
    let code = qrcode::QrCode::new(payload.as_bytes()).ok()?;
    Some(
        code.render::<svg::Color>()
            .dark_color(svg::Color("#111827"))
            .light_color(svg::Color("#ffffff"))
            .quiet_zone(true)
            .build(),
    )
}
