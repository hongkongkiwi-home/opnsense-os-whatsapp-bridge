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
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub fn init(state: Arc<AppState>) {
    if let Some(url) = state.cfg.webhook_url.clone() {
        log::info!("webhook events will be posted to {url}");
        if state.cfg.webhook_secret.is_none() {
            log::warn!(
                "webhook_secret is unset: signatures default to the API token. \
                 Set a dedicated secret so webhook receivers do not hold full API credentials."
            );
        }
    }
}

pub fn dispatch(state: &std::sync::Arc<AppState>, payload: &serde_json::Value) {
    let Some(url) = state.cfg.webhook_url.clone() else {
        return;
    };
    let client = state.http.clone();
    let secret = state
        .cfg
        .webhook_secret
        .clone()
        .unwrap_or_else(|| state.token.clone());
    let state = state.clone();
    let body = payload.to_string();
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
        .to_string();
    let signature = sign(&secret, body.as_bytes());
    // v2 MAC covers "timestamp.body" so receivers can reject replays.
    let mut signed_v2 = Vec::with_capacity(ts.len() + 1 + body.len());
    signed_v2.extend_from_slice(ts.as_bytes());
    signed_v2.push(b'.');
    signed_v2.extend_from_slice(body.as_bytes());
    let signature_v2 = sign(&secret, &signed_v2);
    tokio::spawn(async move {
        // Bounded retry: three attempts with backoff, then give up (the event
        // is logged; receivers should treat the webhook as at-least-once per
        // delivery attempt, but this is not a durable queue).
        const ATTEMPTS: u32 = 3;
        let mut last_error: Option<String> = None;
        for attempt in 0..ATTEMPTS {
            if attempt > 0 {
                tokio::time::sleep(Duration::from_secs(2u64.pow(attempt))).await;
            }
            let result = client
                .post(&url)
                .timeout(Duration::from_secs(10))
                .header("Content-Type", "application/json")
                .header("User-Agent", "whatsappbridge-daemon")
                .header("X-WAB-Signature", format!("sha256={signature}"))
                .header("X-WAB-Timestamp", &ts)
                .header("X-WAB-Signature-V2", format!("sha256={signature_v2}"))
                .body(body.clone())
                .send()
                .await;
            match result {
                Ok(resp) if resp.status().is_success() => {
                    last_error = None;
                    break;
                }
                Ok(resp) => {
                    last_error = Some(format!("HTTP {}", resp.status()));
                    log::warn!("webhook delivery got HTTP {} (attempt {attempt})", resp.status());
                }
                Err(e) => {
                    last_error = Some(e.to_string());
                    log::warn!("webhook delivery failed (attempt {attempt}): {e}");
                }
            }
        }
        state.set_webhook_error(last_error);
    });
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

/// Fetches a remote media URL into memory (used by POST /api/v1/send/media
/// and the MCP whatsapp_send_media tool). Validates scheme and target at
/// every hop; follows up to 3 redirects manually with re-validation.
pub async fn fetch_media(
    state: &AppState,
    url: &str,
    max_bytes: usize,
) -> Result<(Vec<u8>, Option<String>), String> {
    let client = &state.http_media;
    let mut current = url.to_string();
    let resp = loop {
        validate_media_url(&current).await?;
        let hop_resp = client
            .get(&current)
            .timeout(Duration::from_secs(120))
            .send()
            .await
            .map_err(|e| format!("fetch {url}: {e}"))?;
        let status = hop_resp.status();
        if status.is_redirection() {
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
    let mime = resp
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .map(|v| v.split(';').next().unwrap_or(v).trim().to_string());
    let bytes = resp
        .bytes()
        .await
        .map_err(|e| format!("read {url}: {e}"))?;
    if bytes.len() > max_bytes {
        return Err(format!("media exceeds {} byte limit", max_bytes));
    }
    Ok((bytes.to_vec(), mime))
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
    let (host, port) = match authority.rsplit_once(':') {
        // IPv6 literal: single colon-pair inside brackets.
        Some((h, p)) if h.starts_with('[') && h.ends_with(']') => {
            (h.to_string(), p.parse().ok())
        }
        Some((h, p)) if h.contains(':') => (format!("[{h}]"), p.parse().ok()),
        Some((h, p)) => (h.to_string(), p.parse().ok()),
        None => (authority.to_string(), None),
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

/// Resolves a possibly-relative Location header against the current URL.
fn resolve_relative(base: &str, location: &str) -> Option<String> {
    if location.contains("://") {
        return Some(location.to_string());
    }
    let (scheme, host, port, path) = split_media_url(base)?;
    let _ = port;
    if location.starts_with('/') {
        Some(format!("{scheme}://{host}{location}"))
    } else {
        // Relative path without leading slash: replace the last segment.
        let up_to = path.rfind('/').map(|i| &path[..=i]).unwrap_or("/");
        Some(format!("{scheme}://{host}{up_to}{location}"))
    }
}

/// Rejects URLs targeting the firewall itself or link-local space: the
/// daemon runs as root, and media uploads would otherwise let an agent
/// exfiltrate internal GET responses via WhatsApp. Literal IPs are checked
/// without DNS; hostnames are resolved and every returned address checked.
async fn validate_media_url(url: &str) -> Result<(), String> {
    let (scheme, host, port, _) = split_media_url(url)
        .ok_or_else(|| format!("invalid media URL '{url}' (http/https only)"))?;
    let _ = scheme;
    if host == "localhost" || host.ends_with(".localhost") {
        return Err("media URLs may not target localhost".into());
    }
    if let Ok(ip) = host.parse::<std::net::IpAddr>() {
        check_media_ip(ip)?;
        return Ok(());
    }
    let addrs: Vec<std::net::SocketAddr> = tokio::net::lookup_host((host.as_str(), port))
        .await
        .map_err(|e| format!("cannot resolve media host '{host}': {e}"))?
        .collect();
    if addrs.is_empty() {
        return Err(format!("media host '{host}' resolves to no address"));
    }
    for addr in &addrs {
        check_media_ip(addr.ip())?;
    }
    Ok(())
}

fn check_media_ip(ip: std::net::IpAddr) -> Result<(), String> {
    // IpAddr::is_link_local is not stable; check per family (fe80::/10).
    let blocked = match ip {
        std::net::IpAddr::V4(v4) => {
            v4.is_loopback() || v4.is_link_local() || v4.is_unspecified()
        }
        std::net::IpAddr::V6(v6) => {
            v6.is_loopback()
                || v6.is_unspecified()
                || (v6.segments()[0] & 0xffc0) == 0xfe80
        }
    };
    if blocked {
        Err(format!(
            "media URLs may not target the firewall itself or link-local addresses ({ip})"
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
        assert!(split_media_url("ftp://example.com/x").is_none());
        assert!(split_media_url("https:///nohost").is_none());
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
    }

    #[tokio::test]
    async fn validate_rejects_internal_targets() {
        assert!(validate_media_url("http://127.0.0.1:9510/x").await.is_err());
        assert!(validate_media_url("http://localhost/x.jpg").await.is_err());
        assert!(validate_media_url("http://[::1]/x.jpg").await.is_err());
        assert!(validate_media_url("http://169.254.169.254/latest/meta-data")
            .await
            .is_err());
        assert!(validate_media_url("ftp://example.com/x").await.is_err());
        assert!(validate_media_url("file:///etc/passwd").await.is_err());
    }
}
