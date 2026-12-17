//! Authentication and authorization backing the MCP endpoint.
//!
//! Two credential kinds are accepted on `/mcp`:
//! * static per-agent API tokens stored in `<data_dir>/mcp-agents.json`
//! * OAuth 2.1 access tokens issued by the daemon's built-in authorization
//!   server (endpoints served by `mcp.rs`), persisted in `<data_dir>/mcp-oauth.json`
//!
//! Both grant a set of scopes (`read`, `send`, `admin`) that gate which MCP
//! tools the caller may invoke. Files are reloaded whenever their mtime
//! changes, so adding or revoking an agent takes effect immediately without a
//! daemon restart. All writes are atomic (tmp file + rename) with 0600 perms.

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

/// Scopes in least-to-most privilege order. `admin` covers pairing, logout
/// and message revocation and is never granted by default.
pub const SCOPES: [&str; 3] = ["read", "send", "admin"];

/// Hard ceiling on registered OAuth clients. Dynamic client registration is
/// unauthenticated by design (RFC 7591 + the human approval step), so without
/// a cap any host on the network could grow `mcp-oauth.json` without bound.
const MAX_OAUTH_CLIENTS: usize = 64;

pub const ACCESS_TOKEN_TTL_SECS: u64 = 3600;
pub const REFRESH_TOKEN_TTL_SECS: u64 = 30 * 24 * 3600;
pub const AUTH_CODE_TTL_SECS: u64 = 600;
pub const PENDING_TTL_SECS: u64 = 600;

pub fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub fn new_id(prefix: &str) -> String {
    format!("{prefix}{}", uuid::Uuid::new_v4().simple())
}

/// Validates a requested scope string ("read send") against `SCOPES`.
pub fn parse_scopes(raw: &str) -> Result<Vec<String>, String> {
    let mut out: Vec<String> = Vec::new();
    for part in raw.split([' ', '+', ',']) {
        let s = part.trim();
        if s.is_empty() {
            continue;
        }
        if !SCOPES.contains(&s) {
            return Err(format!(
                "unsupported scope '{s}' (supported: {})",
                SCOPES.join(" ")
            ));
        }
        if !out.iter().any(|v| v == s) {
            out.push(s.to_string());
        }
    }
    if out.is_empty() {
        out.push("read".into());
    }
    Ok(out)
}

pub fn has_scope(scopes: &[String], required: &str) -> bool {
    scopes.iter().any(|s| s == required)
}

/// PKCE S256: challenge must equal BASE64URL(SHA256(verifier)).
pub fn pkce_s256_verify(verifier: &str, challenge: &str) -> bool {
    if verifier.is_empty() || verifier.len() > 128 || challenge.is_empty() {
        return false;
    }
    let digest = Sha256::digest(verifier.as_bytes());
    URL_SAFE_NO_PAD.encode(digest) == challenge
}

// ----------------------------------------------------------------- agent store

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Agent {
    pub name: String,
    pub token: String,
    pub scopes: Vec<String>,
    pub enabled: bool,
    pub created_unix: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AgentsFile {
    #[serde(default)]
    pub agents: Vec<Agent>,
}

/// Who is calling /mcp, resolved from a bearer token.
#[derive(Debug, Clone)]
pub struct Caller {
    pub name: String,
    pub scopes: Vec<String>,
    pub is_oauth: bool,
    pub client_id: Option<String>,
}

// ------------------------------------------------------------------ oauth store

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OAuthClient {
    pub client_id: String,
    pub client_name: String,
    pub redirect_uris: Vec<String>,
    pub created_unix: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PendingAuth {
    pub request_id: String,
    pub client_id: String,
    pub client_name: String,
    pub redirect_uri: String,
    pub scope: String,
    pub resource: String,
    pub code_challenge: String,
    pub state: String,
    pub created_unix: u64,
    pub expires_unix: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuthCode {
    pub code: String,
    /// Ties the code back to the queued authorize request so the waiting
    /// browser page can pick up the redirect after admin approval.
    pub request_id: String,
    pub client_id: String,
    pub redirect_uri: String,
    pub scope: String,
    pub resource: String,
    pub code_challenge: String,
    /// Client's OAuth `state` echoed back on the redirect.
    pub state: String,
    pub expires_unix: u64,
}

/// Remembered denials so a waiting authorize page can show "denied" instead
/// of spinning until expiry.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Denial {
    pub request_id: String,
    pub expires_unix: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OAuthToken {
    pub access_token: String,
    pub refresh_token: String,
    pub client_id: String,
    pub scope: String,
    pub resource: String,
    pub access_expires_unix: u64,
    pub refresh_expires_unix: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct OAuthFile {
    #[serde(default)]
    pub clients: Vec<OAuthClient>,
    #[serde(default)]
    pub pending: Vec<PendingAuth>,
    #[serde(default)]
    pub codes: Vec<AuthCode>,
    #[serde(default)]
    pub tokens: Vec<OAuthToken>,
    #[serde(default)]
    pub denied: Vec<Denial>,
}

// ----------------------------------------------------------------- cached file

/// JSON file behind an mtime-checked cache so per-request auth does not hit
/// disk in the common case while still picking up edits immediately.
struct CachedFile<T> {
    path: PathBuf,
    cache: Mutex<Option<(SystemTime, u64, Arc<T>)>>,
}

impl<T: for<'de> Deserialize<'de> + Default + Serialize> CachedFile<T> {
    fn new(path: PathBuf) -> Self {
        Self {
            path,
            cache: Mutex::new(None),
        }
    }

    fn load(&self) -> Arc<T> {
        let meta = std::fs::metadata(&self.path).ok();
        let mtime = meta.as_ref().and_then(|m| m.modified().ok());
        let len = meta.as_ref().map(|m| m.len()).unwrap_or(0);
        let mut cache = self
            .cache
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        // mtime alone can miss an external rewrite inside the same timestamp
        // tick; the length disambiguates the common case.
        if let (Some(mt), Some((cached_mt, cached_len, cached))) = (mtime, cache.as_ref())
            && mt == *cached_mt
            && len == *cached_len
        {
            return cached.clone();
        }
        let parsed: T = std::fs::read_to_string(&self.path)
            .ok()
            .and_then(|raw| serde_json::from_str(&raw).ok())
            .unwrap_or_default();
        let arc = Arc::new(parsed);
        *cache = mtime.map(|mt| (mt, len, arc.clone()));
        arc
    }

    fn save(&self, value: &T) -> Result<(), String> {
        if let Some(parent) = self.path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("create {}: {e}", parent.display()))?;
        }
        let raw = serde_json::to_string_pretty(value).map_err(|e| e.to_string())?;
        // Created 0600 from the first byte: the file holds agent tokens and
        // OAuth credentials.
        crate::fsutil::write_private_atomic(&self.path, raw.as_bytes())
            .map_err(|e| format!("write {}: {e}", self.path.display()))?;
        let meta = std::fs::metadata(&self.path).ok();
        let mtime = meta.as_ref().and_then(|m| m.modified().ok());
        let len = meta.as_ref().map(|m| m.len()).unwrap_or(0);
        *self
            .cache
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = mtime.map(|mt| {
            (
                mt,
                len,
                Arc::new(serde_json::from_str::<T>(&raw).unwrap_or_default()),
            )
        });
        Ok(())
    }
}

// -------------------------------------------------------------------- mcp store

/// All MCP credentials, rooted in the daemon data dir.
pub struct McpStore {
    agents: CachedFile<AgentsFile>,
    oauth: CachedFile<OAuthFile>,
    /// Serializes read-modify-write mutations: tokio runs handlers on
    /// multiple threads, and two overlapping admin calls would otherwise
    /// write the credential files from stale snapshots (lost updates).
    write_lock: Mutex<()>,
}

impl McpStore {
    pub fn new(data_dir: &Path) -> Self {
        Self {
            agents: CachedFile::new(data_dir.join("mcp-agents.json")),
            oauth: CachedFile::new(data_dir.join("mcp-oauth.json")),
            write_lock: Mutex::new(()),
        }
    }

    /// Held across every mutating file operation.
    fn write_guard(&self) -> std::sync::MutexGuard<'_, ()> {
        self.write_lock
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Where agent credentials are persisted (for docs/log messages).
    pub fn agents_path(&self) -> &Path {
        &self.agents.path
    }

    /// Where OAuth credentials are persisted (for docs/log messages).
    #[allow(dead_code)]
    pub fn oauth_path(&self) -> &Path {
        &self.oauth.path
    }

    // -- agents -------------------------------------------------------------

    pub fn list_agents(&self) -> Vec<Agent> {
        let mut agents = self.agents.load().agents.clone();
        agents.sort_by(|a, b| a.name.cmp(&b.name));
        agents
    }

    /// Resolves a static agent token. Constant-time comparison per entry.
    pub fn agent_for_token(&self, token: &str) -> Option<Caller> {
        for agent in &self.agents.load().agents {
            if agent.enabled && constant_time_eq(token.as_bytes(), agent.token.as_bytes()) {
                return Some(Caller {
                    name: agent.name.clone(),
                    scopes: agent.scopes.clone(),
                    is_oauth: false,
                    client_id: None,
                });
            }
        }
        None
    }

    /// Stable, non-reversible label for an agent token, safe to show in the
    /// admin UI (the token itself is returned exactly once at creation).
    pub fn token_hint(token: &str) -> String {
        Sha256::digest(token.as_bytes())
            .iter()
            .take(4)
            .map(|b| format!("{b:02x}"))
            .collect()
    }

    pub fn create_agent(&self, name: &str, scopes: &[String]) -> Result<Agent, String> {
        let _guard = self.write_guard();
        let name = name.trim();
        if name.is_empty() || name.len() > 64 {
            return Err("agent name must be 1-64 characters".into());
        }
        if !name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        {
            return Err("agent name may contain letters, digits, '-', '_' and '.' only".into());
        }
        for s in scopes {
            if !SCOPES.contains(&s.as_str()) {
                return Err(format!("unsupported scope '{s}'"));
            }
        }
        let mut file = (*self.agents.load()).clone();
        if file.agents.iter().any(|a| a.name == name) {
            return Err(format!("agent '{name}' already exists"));
        }
        let agent = Agent {
            name: name.to_string(),
            token: new_id("wabag_"),
            scopes: scopes.to_vec(),
            enabled: true,
            created_unix: now_unix(),
        };
        file.agents.push(agent.clone());
        self.agents.save(&file)?;
        Ok(agent)
    }

    pub fn revoke_agent(&self, name: &str) -> Result<bool, String> {
        let _guard = self.write_guard();
        let mut file = (*self.agents.load()).clone();
        let before = file.agents.len();
        file.agents.retain(|a| a.name != name);
        let removed = file.agents.len() != before;
        if removed {
            self.agents.save(&file)?;
        }
        Ok(removed)
    }

    // -- oauth ----------------------------------------------------------------

    pub fn list_clients(&self) -> Vec<OAuthClient> {
        self.oauth.load().clients.clone()
    }

    /// Unexpired access tokens alive for a client (shown in the admin UI).
    pub fn client_token_count(&self, client_id: &str, now: u64) -> usize {
        self.oauth
            .load()
            .tokens
            .iter()
            .filter(|t| t.client_id == client_id && t.access_expires_unix > now)
            .count()
    }

    pub fn client(&self, client_id: &str) -> Option<OAuthClient> {
        self.oauth
            .load()
            .clients
            .iter()
            .find(|c| c.client_id == client_id)
            .cloned()
    }

    /// Dynamic client registration (RFC 7591). Any client on the network may
    /// register; tokens are only issued after the human approval step.
    pub fn register_client(
        &self,
        client_name: &str,
        redirect_uris: &[String],
    ) -> Result<OAuthClient, String> {
        let _guard = self.write_guard();
        if redirect_uris.is_empty() {
            return Err("redirect_uris must contain at least one URI".into());
        }
        if redirect_uris.len() > 10 {
            return Err("too many redirect_uris (max 10)".into());
        }
        for uri in redirect_uris {
            validate_redirect_uri(uri)?;
        }
        let client = OAuthClient {
            client_id: new_id("wabc_"),
            client_name: client_name
                .trim()
                .chars()
                .filter(|c| !c.is_control())
                .take(64)
                .collect::<String>()
                .chars()
                .collect(),
            redirect_uris: redirect_uris.to_vec(),
            created_unix: now_unix(),
        };
        let mut file = (*self.oauth.load()).clone();
        if file.clients.len() >= MAX_OAUTH_CLIENTS {
            // Evict the oldest registration that never got as far as a pending
            // request or a token, so registration spam cannot lock out a real
            // client.
            let live: std::collections::HashSet<String> = file
                .tokens
                .iter()
                .map(|t| t.client_id.clone())
                .chain(file.pending.iter().map(|p| p.client_id.clone()))
                .chain(file.codes.iter().map(|c| c.client_id.clone()))
                .collect();
            let idle = file
                .clients
                .iter()
                .enumerate()
                .filter(|(_, c)| !live.contains(&c.client_id))
                .min_by_key(|(_, c)| c.created_unix)
                .map(|(idx, _)| idx);
            match idle {
                Some(idx) => {
                    file.clients.remove(idx);
                }
                None => {
                    return Err(format!(
                        "too many registered clients (max {MAX_OAUTH_CLIENTS}); revoke unused clients first"
                    ));
                }
            }
        }
        file.clients.push(client.clone());
        self.oauth.save(&file)?;
        Ok(client)
    }

    pub fn revoke_client(&self, client_id: &str) -> Result<bool, String> {
        let _guard = self.write_guard();
        let mut file = (*self.oauth.load()).clone();
        let before = file.clients.len();
        file.clients.retain(|c| c.client_id != client_id);
        file.pending.retain(|p| p.client_id != client_id);
        file.codes.retain(|c| c.client_id != client_id);
        file.tokens.retain(|t| t.client_id != client_id);
        let removed = file.clients.len() != before;
        if removed {
            self.oauth.save(&file)?;
        }
        Ok(removed)
    }

    /// Parks an authorization request in the admin approval queue.
    pub fn add_pending(&self, p: PendingAuth) -> Result<(), String> {
        let _guard = self.write_guard();
        let mut file = (*self.oauth.load()).clone();
        let now = now_unix();
        file.pending.retain(|p| p.expires_unix > now);
        file.pending.retain(|old| old.client_id != p.client_id);
        file.pending.push(p);
        self.oauth.save(&file)
    }

    pub fn list_pending(&self) -> Vec<PendingAuth> {
        let now = now_unix();
        self.oauth
            .load()
            .pending
            .iter()
            .filter(|p| p.expires_unix > now)
            .cloned()
            .collect()
    }

    pub fn get_pending(&self, request_id: &str) -> Option<PendingAuth> {
        let now = now_unix();
        self.oauth
            .load()
            .pending
            .iter()
            .find(|p| p.request_id == request_id && p.expires_unix > now)
            .cloned()
    }

    /// Approves a queued request: narrows scopes if an override is given,
    /// mints a single-use authorization code and removes the pending entry.
    /// Returns (code, redirect_uri, state).
    pub fn approve_pending(
        &self,
        request_id: &str,
        scopes_override: Option<&[String]>,
    ) -> Result<(AuthCode, String, String), String> {
        let _guard = self.write_guard();
        let mut file = (*self.oauth.load()).clone();
        let now = now_unix();
        file.pending.retain(|p| p.expires_unix > now);
        let idx = file
            .pending
            .iter()
            .position(|p| p.request_id == request_id)
            .ok_or_else(|| "no such pending request".to_string())?;
        let pending = file.pending.remove(idx);
        let scope = match scopes_override {
            Some(over) => {
                for s in over {
                    if !SCOPES.contains(&s.as_str()) {
                        return Err(format!("unsupported scope '{s}'"));
                    }
                }
                over.join(" ")
            }
            None => pending.scope.clone(),
        };
        let code = AuthCode {
            code: new_id("wabcode_"),
            request_id: pending.request_id.clone(),
            client_id: pending.client_id.clone(),
            redirect_uri: pending.redirect_uri.clone(),
            scope: scope.clone(),
            resource: pending.resource.clone(),
            code_challenge: pending.code_challenge.clone(),
            state: pending.state.clone(),
            expires_unix: now + AUTH_CODE_TTL_SECS,
        };
        file.codes.retain(|c| c.expires_unix > now);
        file.codes.push(code.clone());
        self.oauth.save(&file)?;
        Ok((code, pending.redirect_uri, pending.state))
    }

    pub fn deny_pending(&self, request_id: &str) -> Result<bool, String> {
        let _guard = self.write_guard();
        let mut file = (*self.oauth.load()).clone();
        let before = file.pending.len();
        file.pending.retain(|p| p.request_id != request_id);
        let removed = file.pending.len() != before;
        if removed {
            let now = now_unix();
            file.denied.retain(|d| d.expires_unix > now);
            file.denied.push(Denial {
                request_id: request_id.to_string(),
                expires_unix: now + PENDING_TTL_SECS,
            });
            self.oauth.save(&file)?;
        }
        Ok(removed)
    }

    /// True when the request id was denied and the marker has not expired.
    pub fn is_denied(&self, request_id: &str) -> bool {
        let now = now_unix();
        self.oauth
            .load()
            .denied
            .iter()
            .any(|d| d.request_id == request_id && d.expires_unix > now)
    }

    /// Finds the not-yet-redeemed, unexpired code issued for an approved
    /// authorize request, so the waiting page can redirect the browser.
    pub fn code_for_request(&self, request_id: &str) -> Option<AuthCode> {
        let file = self.oauth.load();
        let now = now_unix();
        file.codes
            .iter()
            .find(|c| c.request_id == request_id && c.expires_unix > now)
            .cloned()
    }

    /// Exchanges an authorization code for tokens (authorization_code grant).
    /// Enforces: code validity + single use, exact redirect URI match, PKCE
    /// S256, and resource binding. Rotates refresh tokens by replacing any
    /// previous token set for the client.
    #[allow(clippy::too_many_arguments)]
    pub fn redeem_code(
        &self,
        code: &str,
        client_id: &str,
        redirect_uri: &str,
        code_verifier: &str,
        resource: Option<&str>,
    ) -> Result<OAuthToken, String> {
        let _guard = self.write_guard();
        let mut file = (*self.oauth.load()).clone();
        let now = now_unix();
        file.codes.retain(|c| c.expires_unix > now);
        let idx = file
            .codes
            .iter()
            .position(|c| {
                constant_time_eq(code.as_bytes(), c.code.as_bytes()) && c.client_id == client_id
            })
            .ok_or_else(|| "invalid_grant: unknown authorization code".to_string())?;
        // A presented code is burned before the remaining checks: a failed
        // PKCE/redirect attempt must not leave the code replayable (RFC 6749
        // treats the code as single-use).
        let issued = file.codes.remove(idx);
        let burn = |file: &OAuthFile, error: &str| -> Result<OAuthToken, String> {
            self.oauth.save(file)?;
            Err(error.to_string())
        };
        if issued.expires_unix <= now {
            return burn(&file, "invalid_grant: authorization code expired");
        }
        if redirect_uri != issued.redirect_uri {
            return burn(&file, "invalid_grant: redirect_uri mismatch");
        }
        if !pkce_s256_verify(code_verifier, &issued.code_challenge) {
            return burn(&file, "invalid_grant: PKCE verification failed");
        }
        if let Some(res) = resource
            && res != issued.resource
        {
            return burn(&file, "invalid_grant: resource mismatch");
        }
        let token = Self::mint(&mut file, client_id, &issued.scope, &issued.resource);
        self.oauth.save(&file)?;
        Ok(token)
    }

    /// Refresh grant with mandatory rotation (OAuth 2.1 public clients).
    pub fn refresh(
        &self,
        refresh_token: &str,
        client_id: &str,
        resource: Option<&str>,
    ) -> Result<OAuthToken, String> {
        let _guard = self.write_guard();
        let mut file = (*self.oauth.load()).clone();
        let now = now_unix();
        let idx = file
            .tokens
            .iter()
            .position(|t| {
                t.client_id == client_id
                    && constant_time_eq(refresh_token.as_bytes(), t.refresh_token.as_bytes())
            })
            .ok_or_else(|| "invalid_grant: unknown refresh token".to_string())?;
        let old = file.tokens[idx].clone();
        if old.refresh_expires_unix <= now {
            file.tokens.remove(idx);
            self.oauth.save(&file)?;
            return Err("invalid_grant: refresh token expired".into());
        }
        if let Some(res) = resource
            && res != old.resource
        {
            return Err("invalid_grant: resource mismatch".into());
        }
        let token = Self::mint(&mut file, client_id, &old.scope, &old.resource);
        self.oauth.save(&file)?;
        Ok(token)
    }

    fn mint(file: &mut OAuthFile, client_id: &str, scope: &str, resource: &str) -> OAuthToken {
        let now = now_unix();
        // One live token set per client: issuing replaces the previous set,
        // which doubles as revocation of stale refresh tokens.
        file.tokens.retain(|t| t.client_id != client_id);
        // Housekeeping: drop tokens whose refresh window closed so the file
        // cannot grow with dead entries.
        file.tokens.retain(|t| t.refresh_expires_unix > now);
        file.codes.retain(|c| c.expires_unix > now);
        let token = OAuthToken {
            access_token: new_id("wabat_"),
            refresh_token: new_id("wabrt_"),
            client_id: client_id.to_string(),
            scope: scope.to_string(),
            resource: resource.to_string(),
            access_expires_unix: now + ACCESS_TOKEN_TTL_SECS,
            refresh_expires_unix: now + REFRESH_TOKEN_TTL_SECS,
        };
        file.tokens.push(token.clone());
        token
    }

    /// Resolves an OAuth access token (must be unexpired). Enforces audience
    /// binding: the token must have been issued for the resource URI the
    /// caller is contacting now.
    pub fn oauth_token_for(&self, token: &str, resource: &str) -> Option<Caller> {
        let file = self.oauth.load();
        let now = now_unix();
        for t in &file.tokens {
            if t.access_expires_unix <= now {
                continue;
            }
            if constant_time_eq(token.as_bytes(), t.access_token.as_bytes()) {
                if t.resource != resource {
                    return None;
                }
                let scopes: Vec<String> = t.scope.split(' ').map(|s| s.to_string()).collect();
                let name = file
                    .clients
                    .iter()
                    .find(|c| c.client_id == t.client_id)
                    .map(|c| c.client_name.clone())
                    .unwrap_or_else(|| t.client_id.clone());
                return Some(Caller {
                    name,
                    scopes,
                    is_oauth: true,
                    client_id: Some(t.client_id.clone()),
                });
            }
        }
        None
    }
}

pub fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

/// Redirect URIs must be absolute ASCII URIs. `https` and private-use app
/// schemes are allowed; plain `http` only for loopback (RFC 8252 §7.3), and
/// script/file-capable schemes are refused outright.
fn validate_redirect_uri(uri: &str) -> Result<(), String> {
    if uri.is_empty() || uri.len() > 2048 || !uri.is_ascii() {
        return Err(format!(
            "invalid redirect_uri '{uri}' (absolute ASCII URI required)"
        ));
    }
    if uri.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err(format!("invalid redirect_uri '{uri}'"));
    }
    if uri.contains('#') {
        return Err(format!("redirect_uri '{uri}' must not contain a fragment"));
    }
    let (scheme, rest) = uri
        .split_once("://")
        .ok_or_else(|| format!("redirect_uri '{uri}' must be absolute (scheme://...)"))?;
    let scheme = scheme.to_ascii_lowercase();
    if scheme.is_empty()
        || !scheme
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '+' || c == '-' || c == '.')
    {
        return Err(format!("invalid scheme in redirect_uri '{uri}'"));
    }
    if matches!(
        scheme.as_str(),
        "javascript"
            | "data"
            | "vbscript"
            | "file"
            | "blob"
            | "about"
            | "view-source"
            | "chrome"
            | "chrome-extension"
            | "moz-extension"
    ) {
        return Err(format!("unsupported redirect scheme '{scheme}'"));
    }
    if rest.is_empty() {
        return Err(format!("redirect_uri '{uri}' has no host/path"));
    }
    if scheme == "http" {
        let authority = rest.split(['/', '?']).next().unwrap_or("");
        let host = authority
            .rsplit_once('@')
            .map(|(_, h)| h)
            .unwrap_or(authority);
        let host = if let Some(inner) = host.strip_prefix('[') {
            inner.split_once(']').map(|(h, _)| h).unwrap_or(inner)
        } else {
            host.rsplit_once(':').map(|(h, _)| h).unwrap_or(host)
        }
        .to_ascii_lowercase();
        let loopback = host == "localhost"
            || host == "127.0.0.1"
            || host == "::1"
            || host.ends_with(".localhost");
        if !loopback {
            return Err(format!(
                "http redirect_uri must target loopback ('{host}' needs https)"
            ));
        }
    }
    Ok(())
}

/// Builds the canonical RFC 8707 resource URI for this daemon's MCP endpoint:
/// `<scheme>://<host>[:port]/mcp`. `base_url` (WHATSAPP_MCP_BASE_URL) wins
/// when set so the resource stays stable behind a reverse proxy.
pub fn canonical_resource(base_url: Option<&str>, host_header: Option<&str>) -> String {
    if let Some(base) = base_url {
        let base = base.trim_end_matches('/');
        return format!("{base}/mcp");
    }
    let authority = host_header
        .map(|h| h.trim().to_string())
        .filter(|h| !h.is_empty())
        .unwrap_or_else(|| "127.0.0.1".to_string());
    format!("http://{authority}/mcp")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmpdir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "wab-mcp-test-{tag}-{}",
            uuid::Uuid::new_v4().simple()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn scopes_parse_and_gate() {
        assert_eq!(parse_scopes("read send").unwrap(), vec!["read", "send"]);
        assert_eq!(parse_scopes("").unwrap(), vec!["read"]);
        assert!(
            parse_scopes("read,admin")
                .unwrap()
                .contains(&"admin".to_string())
        );
        assert!(parse_scopes("root").is_err());
        assert!(has_scope(&["read".into(), "send".into()], "send"));
        assert!(!has_scope(&["read".into()], "admin"));
    }

    #[test]
    fn pkce_vectors() {
        // RFC 7636 appendix B vector.
        let verifier = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
        let challenge = "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM";
        assert!(pkce_s256_verify(verifier, challenge));
        assert!(!pkce_s256_verify("wrong", challenge));
        assert!(!pkce_s256_verify(verifier, "nope"));
    }

    #[test]
    fn agent_store_roundtrip_and_revoke() {
        let dir = tmpdir("agents");
        let store = McpStore::new(&dir);
        let agent = store
            .create_agent("claude", &["read".into(), "send".into()])
            .unwrap();
        assert!(agent.token.starts_with("wabag_"));
        let caller = store.agent_for_token(&agent.token).unwrap();
        assert_eq!(caller.name, "claude");
        assert!(has_scope(&caller.scopes, "send"));
        assert!(!caller.is_oauth);
        assert!(store.agent_for_token("nope").is_none());
        assert!(store.create_agent("claude", &["read".into()]).is_err());
        assert!(store.create_agent("bad name!", &["read".into()]).is_err());
        assert!(store.revoke_agent("claude").unwrap());
        assert!(store.agent_for_token(&agent.token).is_none());
        assert!(!store.revoke_agent("claude").unwrap());
    }

    #[test]
    fn oauth_flow_end_to_end() {
        let dir = tmpdir("oauth");
        let store = McpStore::new(&dir);
        let client = store
            .register_client(
                "Claude Code",
                &["http://127.0.0.1:0/callback".into(), "myapp://oauth".into()],
            )
            .unwrap();
        assert!(store.register_client("x", &[]).is_err());
        assert!(
            store
                .register_client("x", &["not-absolute".into()])
                .is_err()
        );

        let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(b"test-verifier-123"));
        let resource = canonical_resource(Some("http://fw.lan:9510"), None);
        let pending = PendingAuth {
            request_id: new_id("req_"),
            client_id: client.client_id.clone(),
            client_name: client.client_name.clone(),
            redirect_uri: "http://127.0.0.1:0/callback".into(),
            scope: "read send".into(),
            resource: resource.clone(),
            code_challenge: challenge,
            state: "st4te".into(),
            created_unix: now_unix(),
            expires_unix: now_unix() + PENDING_TTL_SECS,
        };
        store.add_pending(pending.clone()).unwrap();
        assert_eq!(store.list_pending().len(), 1);

        let (_, redirect_uri, state) = store.approve_pending(&pending.request_id, None).unwrap();
        assert_eq!(redirect_uri, pending.redirect_uri);
        assert_eq!(state, "st4te");
        assert!(store.get_pending(&pending.request_id).is_none());
        assert!(store.code_for_request(&pending.request_id).is_some());

        // Deny flow on a fresh request (same client replaces the old queue entry).
        let pending2 = PendingAuth {
            request_id: new_id("req_"),
            ..pending.clone()
        };
        store.add_pending(pending2.clone()).unwrap();
        assert!(store.deny_pending(&pending2.request_id).unwrap());
        assert!(store.get_pending(&pending2.request_id).is_none());
        assert!(store.is_denied(&pending2.request_id));

        // Wrong verifier / redirect / resource must fail, and each presented
        // code is burned (single use) — so every case gets a fresh code.
        let fresh_code = |scope: &str| -> String {
            let p = PendingAuth {
                request_id: new_id("req_"),
                scope: scope.to_string(),
                ..pending.clone()
            };
            store.add_pending(p.clone()).unwrap();
            store.approve_pending(&p.request_id, None).unwrap().0.code
        };
        let c1 = fresh_code("read send");
        assert!(
            store
                .redeem_code(&c1, &client.client_id, &pending.redirect_uri, "wrong", None)
                .is_err()
        );
        // ... and the burned code cannot be retried with the right verifier.
        assert!(
            store
                .redeem_code(
                    &c1,
                    &client.client_id,
                    &pending.redirect_uri,
                    "test-verifier-123",
                    None
                )
                .is_err()
        );
        let c2 = fresh_code("read send");
        assert!(
            store
                .redeem_code(
                    &c2,
                    &client.client_id,
                    "http://evil/cb",
                    "test-verifier-123",
                    None
                )
                .is_err()
        );
        let c3 = fresh_code("read send");
        assert!(
            store
                .redeem_code(
                    &c3,
                    &client.client_id,
                    &pending.redirect_uri,
                    "test-verifier-123",
                    Some("http://other/mcp")
                )
                .is_err()
        );

        let c4 = fresh_code("read send");
        let token = store
            .redeem_code(
                &c4,
                &client.client_id,
                &pending.redirect_uri,
                "test-verifier-123",
                None,
            )
            .unwrap();
        // Single use.
        assert!(
            store
                .redeem_code(
                    &c4,
                    &client.client_id,
                    &pending.redirect_uri,
                    "test-verifier-123",
                    None
                )
                .is_err()
        );

        let caller = store
            .oauth_token_for(&token.access_token, &resource)
            .unwrap();
        assert_eq!(caller.name, "Claude Code");
        assert!(caller.is_oauth);
        assert!(has_scope(&caller.scopes, "send"));
        // Audience binding.
        assert!(
            store
                .oauth_token_for(&token.access_token, "http://other/mcp")
                .is_none()
        );

        // Rotation: refresh invalidates the old refresh token.
        let rotated = store
            .refresh(&token.refresh_token, &client.client_id, None)
            .unwrap();
        assert_ne!(rotated.refresh_token, token.refresh_token);
        assert!(
            store
                .refresh(&token.refresh_token, &client.client_id, None)
                .is_err()
        );
        assert!(
            store
                .oauth_token_for(&token.access_token, &resource)
                .is_none()
        );
        let caller2 = store
            .oauth_token_for(&rotated.access_token, &resource)
            .unwrap();
        assert_eq!(caller2.scopes, caller.scopes);

        assert!(store.revoke_client(&client.client_id).unwrap());
        assert!(
            store
                .oauth_token_for(&rotated.access_token, &resource)
                .is_none()
        );
    }

    #[test]
    fn approve_can_narrow_but_not_validate_widen() {
        let dir = tmpdir("narrow");
        let store = McpStore::new(&dir);
        let client = store.register_client("c", &["app://cb".into()]).unwrap();
        let pending = PendingAuth {
            request_id: new_id("req_"),
            client_id: client.client_id.clone(),
            client_name: "c".into(),
            redirect_uri: "app://cb".into(),
            scope: "admin".into(),
            resource: "http://x/mcp".into(),
            code_challenge: URL_SAFE_NO_PAD.encode(Sha256::digest(b"v2")),
            state: String::new(),
            created_unix: now_unix(),
            expires_unix: now_unix() + PENDING_TTL_SECS,
        };
        store.add_pending(pending.clone()).unwrap();
        assert!(
            store
                .approve_pending(&pending.request_id, Some(&["totally".into()]))
                .is_err()
        );
        let (code, _, _) = store
            .approve_pending(&pending.request_id, Some(&["read".into()]))
            .unwrap();
        let token = store
            .redeem_code(&code.code, &client.client_id, "app://cb", "v2", None)
            .unwrap();
        assert_eq!(token.scope, "read");
    }

    #[test]
    fn constant_time_eq_works() {
        assert!(constant_time_eq(b"abc", b"abc"));
        assert!(!constant_time_eq(b"abc", b"abd"));
        assert!(!constant_time_eq(b"abc", b"ab"));
    }

    #[test]
    fn redirect_uri_policy() {
        for ok in [
            "http://127.0.0.1:8080/cb",
            "http://localhost:1234/callback",
            "http://[::1]:9/cb",
            "https://claude.ai/api/mcp/auth_callback",
            "cursor://anysphere.cursor-deeplink/mcp/auth/callback",
            "myapp://oauth",
        ] {
            assert!(validate_redirect_uri(ok).is_ok(), "{ok} should be accepted");
        }
        for bad in [
            "not-absolute",
            "javascript://alert(1)",
            "data://text/html,hi",
            "file:///etc/passwd",
            "http://example.com/cb",
            "http://192.168.1.5:8080/cb",
            "https://example.com/cb#frag",
            "https://exa mple.com/cb",
            "https://exämple.com/cb",
        ] {
            assert!(
                validate_redirect_uri(bad).is_err(),
                "{bad} should be rejected"
            );
        }
    }

    #[test]
    fn failed_redemption_burns_the_code() {
        let dir = tmpdir("burn");
        let store = McpStore::new(&dir);
        let client = store.register_client("c", &["app://cb".into()]).unwrap();
        let pending = PendingAuth {
            request_id: new_id("req_"),
            client_id: client.client_id.clone(),
            client_name: "c".into(),
            redirect_uri: "app://cb".into(),
            scope: "read".into(),
            resource: "http://x/mcp".into(),
            code_challenge: URL_SAFE_NO_PAD.encode(Sha256::digest(b"verifier-xyz")),
            state: String::new(),
            created_unix: now_unix(),
            expires_unix: now_unix() + PENDING_TTL_SECS,
        };
        store.add_pending(pending.clone()).unwrap();
        let (code, _, _) = store.approve_pending(&pending.request_id, None).unwrap();
        // A failed PKCE attempt consumes the code, so it cannot be replayed.
        assert!(
            store
                .redeem_code(&code.code, &client.client_id, "app://cb", "wrong", None)
                .is_err()
        );
        assert!(
            store
                .redeem_code(
                    &code.code,
                    &client.client_id,
                    "app://cb",
                    "verifier-xyz",
                    None
                )
                .is_err()
        );
    }

    #[test]
    fn token_hint_is_stable_and_short() {
        let hint = McpStore::token_hint("wabag_secret");
        assert_eq!(hint.len(), 8);
        assert_eq!(hint, McpStore::token_hint("wabag_secret"));
        assert_ne!(hint, McpStore::token_hint("wabag_secret2"));
        assert!(!hint.contains("wabag"));
    }

    #[test]
    fn client_registration_is_capped_but_reclaims_idle_slots() {
        let dir = tmpdir("cap");
        let store = McpStore::new(&dir);
        for i in 0..MAX_OAUTH_CLIENTS {
            store
                .register_client(&format!("c{i}"), &["app://cb".into()])
                .unwrap();
        }
        // The table is full but every entry is idle, so an idle one is
        // reclaimed rather than refusing the new client outright.
        let fresh = store
            .register_client("fresh", &["app://cb".into()])
            .unwrap();
        assert_eq!(store.list_clients().len(), MAX_OAUTH_CLIENTS);
        assert!(store.client(&fresh.client_id).is_some());
    }
}
