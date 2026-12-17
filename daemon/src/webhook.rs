//! Outbound webhook dispatch: POSTs every bridge event as JSON, signed with
//! HMAC-SHA256 signature headers:
//! * `X-WAB-Signature: sha256=<hex(body)>`        (v1, body only — legacy)
//! * `X-WAB-Timestamp` + `X-WAB-Signature-V2: sha256=<hex(ts.body)>` (v2)
//!
//! Receivers should prefer v2 and reject timestamps older than a few
//! minutes; v1 exists so existing consumers keep working.
//!
//! Also hosts `fetch_media`, the outbound media fetch used by
//! `POST /api/v1/send/media` and the MCP `whatsapp_send_media` tool. The
//! daemon runs as root on the firewall, so fetches are validated against
//! loopback/link-local targets (the daemon's own internal services) at every
//! redirect hop.

use crate::state::AppState;
use hmac::{Hmac, Mac};
use sha2::Sha256;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::sync::mpsc;

/// Bounded queue + worker pool: a burst of events cannot spawn unbounded
/// tasks, and a slow/unreachable receiver cannot grow daemon memory without
/// limit. Events past the capacity are dropped and counted.
const QUEUE_CAPACITY: usize = 512;
const WORKERS: usize = 4;
const MAX_ATTEMPTS: u32 = 3;
const ATTEMPT_TIMEOUT: Duration = Duration::from_secs(10);

struct Job {
    seq: u64,
    body: String,
}

static QUEUE: OnceLock<mpsc::Sender<Job>> = OnceLock::new();

pub fn init(state: Arc<AppState>) {
    let Some(url) = state.cfg.webhook_url.clone() else {
        return;
    };
    log::info!("webhook events will be posted to {}", redact_url(&url));
    if state.cfg.webhook_secret.is_none() {
        log::warn!(
            "webhook_secret is unset: signatures default to the API token. \
             Set a dedicated secret so webhook receivers do not hold full API credentials."
        );
    }
    let (tx, rx) = mpsc::channel::<Job>(QUEUE_CAPACITY);
    let rx = Arc::new(tokio::sync::Mutex::new(rx));
    for _ in 0..WORKERS {
        let st = state.clone();
        let rx = rx.clone();
        tokio::spawn(async move {
            loop {
                // Hold the receiver lock only for the receive itself.
                let job = { rx.lock().await.recv().await };
                let Some(job) = job else { break };
                deliver_with_retry(&st, job).await;
            }
        });
    }
    let _ = QUEUE.set(tx);
}

/// Queues one event for delivery. Non-blocking: when the queue is full the
/// event is dropped (and counted in `/api/v1/status`) instead of stalling the
/// caller or growing memory.
pub fn dispatch(state: &Arc<AppState>, payload: &serde_json::Value) {
    if state.cfg.webhook_url.is_none() {
        return;
    }
    let Some(tx) = QUEUE.get() else {
        // init() was never called (unit tests construct AppState directly).
        return;
    };
    let seq = state.next_webhook_seq();
    let job = Job {
        seq,
        body: payload.to_string(),
    };
    if let Err(e) = tx.try_send(job) {
        state.note_webhook_dropped();
        log::warn!("webhook queue full; event dropped: {e}");
    }
}

/// One synchronous delivery attempt, used by `POST /api/v1/webhook/test` so
/// the UI can report the receiver's actual response instead of "queued".
pub async fn deliver_now(state: &AppState, payload: &serde_json::Value) -> Result<u16, String> {
    deliver(state, &payload.to_string()).await
}

async fn deliver_with_retry(state: &Arc<AppState>, job: Job) {
    let mut last_error: Option<String> = None;
    for attempt in 0..MAX_ATTEMPTS {
        if attempt > 0 {
            tokio::time::sleep(Duration::from_secs(2u64.pow(attempt))).await;
        }
        match deliver(state, &job.body).await {
            Ok(_) => {
                state.set_webhook_result(job.seq, None);
                return;
            }
            Err(e) => {
                log::warn!("webhook delivery failed (attempt {attempt}): {e}");
                let permanent = permanent_failure(&e);
                last_error = Some(e);
                if permanent {
                    break;
                }
            }
        }
    }
    state.set_webhook_result(job.seq, last_error);
}

/// One HTTP attempt with a fresh timestamp so receivers never reject a retry
/// for being outside their replay window.
async fn deliver(state: &AppState, body: &str) -> Result<u16, String> {
    let Some(url) = state.cfg.webhook_url.as_deref() else {
        return Err("no webhook url configured".into());
    };
    let secret = state.cfg.webhook_secret.as_deref().unwrap_or(&state.token);
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
        .to_string();
    let signature = sign(secret, body.as_bytes());
    // v2 MAC covers "timestamp.body" so receivers can reject replays.
    let mut signed_v2 = Vec::with_capacity(ts.len() + 1 + body.len());
    signed_v2.extend_from_slice(ts.as_bytes());
    signed_v2.push(b'.');
    signed_v2.extend_from_slice(body.as_bytes());
    let signature_v2 = sign(secret, &signed_v2);
    let resp = state
        .http
        .post(url)
        .timeout(ATTEMPT_TIMEOUT)
        .header("Content-Type", "application/json")
        .header("User-Agent", "whatsappbridge-daemon")
        .header("X-WAB-Signature", format!("sha256={signature}"))
        .header("X-WAB-Timestamp", &ts)
        .header("X-WAB-Signature-V2", format!("sha256={signature_v2}"))
        .body(body.to_string())
        .send()
        .await
        .map_err(describe_reqwest_error)?;
    let status = resp.status();
    if status.is_success() {
        Ok(status.as_u16())
    } else {
        Err(format!("HTTP {status}"))
    }
}

/// A 4xx (other than 408/429) will not become a success by retrying: the
/// receiver rejected the request itself.
fn permanent_failure(error: &str) -> bool {
    match error
        .strip_prefix("HTTP ")
        .and_then(|s| s.split_whitespace().next())
        .and_then(|s| s.parse::<u16>().ok())
    {
        Some(code) => !(code == 408 || code == 429 || code >= 500),
        None => false,
    }
}

/// reqwest's Display embeds the request URL (which may carry credentials);
/// only the classification and the source chain are logged.
fn describe_reqwest_error(e: reqwest::Error) -> String {
    let mut msg = if e.is_timeout() {
        "timeout"
    } else if e.is_connect() {
        "connect error"
    } else if e.is_request() {
        "request error"
    } else {
        "error"
    }
    .to_string();
    let mut source = std::error::Error::source(&e);
    while let Some(s) = source {
        msg.push_str(": ");
        msg.push_str(&s.to_string());
        source = s.source();
    }
    msg
}

/// `scheme://host[:port]` only, for logs: webhook URLs may embed credentials.
fn redact_url(url: &str) -> String {
    match split_media_url(url) {
        Some((scheme, host, port, _)) => {
            format!("{scheme}://{}", url_authority(&scheme, &host, port))
        }
        None => "<invalid url>".to_string(),
    }
}

fn sign(secret: &str, body: &[u8]) -> String {
    let mut mac =
        Hmac::<Sha256>::new_from_slice(secret.as_bytes()).expect("hmac accepts any key len");
    mac.update(body);
    let digest = mac.finalize().into_bytes();
    let mut hex = String::with_capacity(digest.len() * 2);
    for byte in digest {
        hex.push_str(&format!("{byte:02x}"));
    }
    hex
}

/// Maximum redirect hops followed by `fetch_media`.
const MAX_REDIRECTS: usize = 3;
/// Total wall-clock budget for one media fetch (all hops and body reads).
const FETCH_DEADLINE: Duration = Duration::from_secs(300);

/// Fetches a remote media URL into memory (used by POST /api/v1/send/media
/// and the MCP whatsapp_send_media tool). Validates scheme and target at
/// every hop; follows at most `MAX_REDIRECTS` redirects manually with
/// re-validation, and streams the body under a hard byte cap so an
/// oversized (or chunked, length-lying) response cannot exhaust memory.
///
/// The validated addresses are pinned for the request (reqwest
/// `resolve_to_addrs`), so a DNS answer that changes after validation cannot
/// redirect the connection to a blocked target. `allow_private` is true for
/// the admin REST path (LAN media servers are a supported use case) and false
/// for MCP agents, which must not be able to read internal HTTP responses out
/// through WhatsApp.
pub async fn fetch_media(
    url: &str,
    max_bytes: usize,
    allow_private: bool,
) -> Result<(Vec<u8>, Option<String>), String> {
    let mut current = url.to_string();
    let mut hops = 0usize;
    let deadline = tokio::time::Instant::now() + FETCH_DEADLINE;
    let resp = loop {
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        if remaining.is_zero() {
            return Err(format!("fetch {url}: timed out"));
        }
        let (scheme, host, port, _) = split_media_url(&current)
            .ok_or_else(|| format!("invalid media URL '{current}' (http/https only)"))?;
        let _ = scheme;
        let addrs = resolve_media_host(&host, port, allow_private).await?;
        let client = reqwest::Client::builder()
            .user_agent(concat!("whatsappbridge-daemon/", env!("CARGO_PKG_VERSION")))
            .redirect(reqwest::redirect::Policy::none())
            .no_proxy()
            .connect_timeout(Duration::from_secs(15))
            .read_timeout(Duration::from_secs(60))
            .resolve_to_addrs(&host, &addrs)
            .build()
            .map_err(|e| format!("http client: {e}"))?;
        let hop_resp = client
            .get(&current)
            .timeout(remaining)
            .send()
            .await
            .map_err(|e| format!("fetch {url}: {}", describe_reqwest_error(e)))?;
        let status = hop_resp.status();
        if status.is_redirection() {
            hops += 1;
            if hops > MAX_REDIRECTS {
                return Err(format!("fetch {url}: more than {MAX_REDIRECTS} redirects"));
            }
            let loc = hop_resp
                .headers()
                .get(reqwest::header::LOCATION)
                .and_then(|v| v.to_str().ok())
                .map(|v| v.to_string());
            let Some(loc) = loc else {
                return Err(format!("fetch {url}: redirect without Location header"));
            };
            // Location may be relative; resolve against the current URL.
            current = match resolve_relative(&current, &loc) {
                Some(u) => u,
                None => return Err(format!("fetch {url}: unresolvable redirect to {loc}")),
            };
            continue;
        }
        if !status.is_success() {
            return Err(format!("fetch {url}: HTTP {status}"));
        }
        break hop_resp;
    };
    // Cheap rejection before transferring a body the server already declared
    // as oversized.
    if let Some(len) = resp.content_length()
        && len > max_bytes as u64
    {
        return Err(format!("media exceeds {max_bytes} byte limit"));
    }
    let mime = resp
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .map(|v| v.split(';').next().unwrap_or(v).trim().to_string());
    let mut stream = resp.bytes_stream();
    let mut bytes = Vec::new();
    while let Some(chunk) = tokio_stream::StreamExt::next(&mut stream).await {
        let chunk = chunk.map_err(|e| format!("read {url}: {}", describe_reqwest_error(e)))?;
        if bytes.len() + chunk.len() > max_bytes {
            return Err(format!("media exceeds {max_bytes} byte limit"));
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok((bytes, mime))
}

/// Splits an absolute http(s) URL into (scheme, host, port, path-and-rest).
/// Returns None for anything that is not a plain http/https URL with a host.
fn split_media_url(url: &str) -> Option<(String, String, u16, String)> {
    let (scheme, rest) = url.split_once("://")?;
    let scheme = scheme.to_ascii_lowercase();
    if scheme != "http" && scheme != "https" {
        return None;
    }
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = match rest[..end].rsplit_once('@') {
        Some((_, host_part)) => host_part,
        None => &rest[..end],
    };
    if authority.is_empty() {
        return None;
    }
    let (host, port) = if let Some(after_bracket) = authority.strip_prefix('[') {
        // IPv6 literal: "[addr]" or "[addr]:port".
        let (inside, tail) = after_bracket.split_once(']')?;
        let port = match tail {
            "" => None,
            t => Some(t.strip_prefix(':')?.parse::<u16>().ok()?),
        };
        (inside.to_string(), port)
    } else {
        match authority.rsplit_once(':') {
            Some((h, p)) => (h.to_string(), Some(p.parse::<u16>().ok()?)),
            None => (authority.to_string(), None),
        }
    };
    let host_clean = host.trim_matches(['[', ']']).to_ascii_lowercase();
    if host_clean.is_empty() {
        return None;
    }
    let port = port.or(match scheme.as_str() {
        "https" => Some(443),
        _ => Some(80),
    })?;
    Some((scheme, host_clean, port, rest[end..].to_string()))
}

/// Rebuilds a URL authority, bracketing IPv6 literals and keeping the port
/// only when it is not the scheme default.
fn url_authority(scheme: &str, host: &str, port: u16) -> String {
    let host = if host.contains(':') {
        format!("[{host}]")
    } else {
        host.to_string()
    };
    let default = (scheme == "https" && port == 443) || (scheme == "http" && port == 80);
    if default {
        host
    } else {
        format!("{host}:{port}")
    }
}

/// Resolves a possibly-relative Location header against the current URL.
fn resolve_relative(base: &str, location: &str) -> Option<String> {
    if location.contains("://") {
        return Some(location.to_string());
    }
    let (scheme, host, port, path) = split_media_url(base)?;
    let authority = url_authority(&scheme, &host, port);
    if location.starts_with('/') {
        Some(format!("{scheme}://{authority}{location}"))
    } else {
        // Relative path without leading slash: replace the last segment.
        let up_to = path.rfind('/').map(|i| &path[..=i]).unwrap_or("/");
        Some(format!("{scheme}://{authority}{up_to}{location}"))
    }
}

/// Rejects URLs targeting the firewall itself or link-local space, and (for
/// the agent policy) any non-public network. Literal IPs are checked without
/// DNS; hostnames are resolved and every returned address checked. The
/// resolved addresses are returned so the caller can pin them.
async fn resolve_media_host(
    host: &str,
    port: u16,
    allow_private: bool,
) -> Result<Vec<std::net::SocketAddr>, String> {
    if host == "localhost" || host.ends_with(".localhost") {
        return Err("media URLs may not target localhost".into());
    }
    if let Ok(ip) = host.parse::<std::net::IpAddr>() {
        check_media_ip(ip, allow_private)?;
        return Ok(vec![std::net::SocketAddr::new(ip, port)]);
    }
    let addrs: Vec<std::net::SocketAddr> = tokio::net::lookup_host((host, port))
        .await
        .map_err(|e| format!("cannot resolve media host '{host}': {e}"))?
        .collect();
    if addrs.is_empty() {
        return Err(format!("media host '{host}' resolves to no address"));
    }
    for addr in &addrs {
        check_media_ip(addr.ip(), allow_private)?;
    }
    Ok(addrs)
}

/// Test-only helper: validates a URL without pinning anything.
#[cfg(test)]
async fn validate_media_url(url: &str) -> Result<(), String> {
    let (_, host, port, _) = split_media_url(url)
        .ok_or_else(|| format!("invalid media URL '{url}' (http/https only)"))?;
    resolve_media_host(&host, port, true).await.map(|_| ())
}

fn check_media_ip(ip: std::net::IpAddr, allow_private: bool) -> Result<(), String> {
    // Anything that can reach the firewall itself, its own services or a
    // cloud metadata endpoint is always refused. Private ranges are refused
    // for agents (`allow_private == false`) but allowed for the admin REST
    // path, where media servers on the internal network are a supported use
    // case.
    let ip = match ip {
        // Judge IPv4-mapped (::ffff:a.b.c.d) forms as IPv4; otherwise
        // ::ffff:127.0.0.1 would pass the IPv6 loopback check.
        std::net::IpAddr::V6(v6) => match v6.to_ipv4_mapped() {
            Some(v4) => std::net::IpAddr::V4(v4),
            None => std::net::IpAddr::V6(v6),
        },
        v4 => v4,
    };
    let blocked = match ip {
        std::net::IpAddr::V4(v4) => {
            let first = v4.octets()[0];
            let private = v4.is_private()
                // 100.64.0.0/10 carrier-grade NAT
                || (first == 100 && (v4.octets()[1] & 0xc0) == 64)
                // 192.0.0.0/24 IETF protocol assignments
                || (first == 192 && v4.octets()[1] == 0 && v4.octets()[2] == 0)
                // 198.18.0.0/15 benchmarking
                || (first == 198 && (v4.octets()[1] & 0xfe) == 18)
                || v4.is_documentation();
            v4.is_loopback()
                || v4.is_link_local()
                || v4.is_unspecified()
                || v4.is_broadcast()
                || v4.is_multicast()
                || first == 0
                || (!allow_private && private)
        }
        std::net::IpAddr::V6(v6) => {
            let segments = v6.segments();
            // fc00::/7 unique local
            let unique_local = (segments[0] & 0xfe00) == 0xfc00;
            // 2001:db8::/32 documentation
            let documentation = segments[0] == 0x2001 && segments[1] == 0xdb8;
            v6.is_loopback()
                || v6.is_unspecified()
                || v6.is_multicast()
                || (segments[0] & 0xffc0) == 0xfe80
                || (!allow_private && (unique_local || documentation))
        }
    };
    if blocked {
        Err(format!(
            "media URLs may not target the firewall or a non-public address ({ip})"
        ))
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_media_url_parses() {
        let (scheme, host, port, path) =
            split_media_url("https://Example.COM:8443/a/b.jpg").unwrap();
        assert_eq!(
            (scheme.as_str(), host.as_str(), port, path.as_str()),
            ("https", "example.com", 8443, "/a/b.jpg")
        );
        let (_, host, port, _) = split_media_url("http://user:pw@[::1]:8080/x").unwrap();
        assert_eq!((host.as_str(), port), ("::1", 8080));
        // Bracketed IPv6 literal without an explicit port.
        let (_, host, port, _) = split_media_url("http://[::1]/x.jpg").unwrap();
        assert_eq!((host.as_str(), port), ("::1", 80));
        let (_, host, port, _) = split_media_url("https://[2001:db8::5]/m").unwrap();
        assert_eq!((host.as_str(), port), ("2001:db8::5", 443));
        assert!(split_media_url("ftp://example.com/x").is_none());
        assert!(split_media_url("https:///nohost").is_none());
        assert!(split_media_url("http://example.com:notaport/x").is_none());
    }

    #[test]
    fn resolve_relative_handles_forms() {
        assert_eq!(
            resolve_relative("https://cdn.example.com/a/b.jpg", "/img/c.jpg").unwrap(),
            "https://cdn.example.com/img/c.jpg"
        );
        assert_eq!(
            resolve_relative("https://cdn.example.com/a/b.jpg", "https://other/x.jpg").unwrap(),
            "https://other/x.jpg"
        );
        assert_eq!(
            resolve_relative("https://cdn.example.com/a/", "c.jpg").unwrap(),
            "https://cdn.example.com/a/c.jpg"
        );
        // A non-default port must survive relative redirects.
        assert_eq!(
            resolve_relative("http://cdn.example.com:8080/a/b.jpg", "/c.jpg").unwrap(),
            "http://cdn.example.com:8080/c.jpg"
        );
        // ... and an IPv6 literal must stay bracketed.
        assert_eq!(
            resolve_relative("http://[::1]:9000/a/b.jpg", "c.jpg").unwrap(),
            "http://[::1]:9000/a/c.jpg"
        );
    }

    #[tokio::test]
    async fn validate_rejects_internal_targets() {
        assert!(validate_media_url("http://127.0.0.1:9510/x").await.is_err());
        assert!(validate_media_url("http://localhost/x.jpg").await.is_err());
        assert!(validate_media_url("http://[::1]/x.jpg").await.is_err());
        assert!(
            validate_media_url("http://169.254.169.254/latest/meta-data")
                .await
                .is_err()
        );
        // IPv4-mapped loopback must not slip past the v6 checks.
        assert!(
            validate_media_url("http://[::ffff:127.0.0.1]/x.jpg")
                .await
                .is_err()
        );
        assert!(validate_media_url("http://0.0.0.0/x.jpg").await.is_err());
        assert!(validate_media_url("ftp://example.com/x").await.is_err());
        assert!(validate_media_url("file:///etc/passwd").await.is_err());
    }

    #[test]
    fn check_media_ip_blocks_firewall_targets_for_everyone() {
        for blocked in [
            "127.0.0.1",
            "127.1.2.3",
            "0.0.0.0",
            "0.1.2.3",
            "169.254.169.254",
            "255.255.255.255",
            "224.0.0.1",
            "::1",
            "::ffff:127.0.0.1",
            "fe80::1",
            "ff02::1",
        ] {
            for allow_private in [true, false] {
                assert!(
                    check_media_ip(blocked.parse().unwrap(), allow_private).is_err(),
                    "{blocked} should be blocked (allow_private={allow_private})"
                );
            }
        }
    }

    #[test]
    fn agent_policy_blocks_private_networks_but_admin_policy_allows_lan() {
        // RFC1918 / ULA / CGNAT: fine for the admin REST path (LAN media
        // server), refused for MCP agents.
        for lan in [
            "192.168.1.10",
            "10.0.0.5",
            "172.16.4.4",
            "100.64.0.1",
            "fd00::1",
        ] {
            assert!(
                check_media_ip(lan.parse().unwrap(), true).is_ok(),
                "{lan} should be allowed for admins"
            );
            assert!(
                check_media_ip(lan.parse().unwrap(), false).is_err(),
                "{lan} should be blocked for agents"
            );
        }
        // Public addresses stay reachable for both policies.
        for public in ["1.1.1.1", "2606:4700:4700::1111"] {
            assert!(check_media_ip(public.parse().unwrap(), true).is_ok());
            assert!(check_media_ip(public.parse().unwrap(), false).is_ok());
        }
    }

    #[test]
    fn webhook_urls_are_redacted_in_logs() {
        assert_eq!(
            redact_url("https://user:secret@hooks.example.com:8443/a?token=1"),
            "https://hooks.example.com:8443"
        );
        assert_eq!(redact_url("nonsense"), "<invalid url>");
    }

    #[test]
    fn retry_policy_stops_on_client_errors() {
        assert!(permanent_failure("HTTP 404 Not Found"));
        assert!(!permanent_failure("HTTP 429 Too Many Requests"));
        assert!(!permanent_failure("HTTP 503 Service Unavailable"));
        assert!(!permanent_failure("connect error: connection refused"));
    }
}
