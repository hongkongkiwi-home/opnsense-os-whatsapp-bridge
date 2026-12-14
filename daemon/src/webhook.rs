//! Outbound webhook dispatch: POSTs every bridge event as JSON, signed with
//! an HMAC-SHA256 signature header (X-WAB-Signature: sha256=<hex>).

use crate::state::AppState;
use hmac::{Hmac, Mac};
use sha2::Sha256;
use std::sync::Arc;
use std::time::Duration;

pub fn init(state: Arc<AppState>) {
    if let Some(url) = state.cfg.webhook_url.clone() {
        log::info!("webhook events will be posted to {url}");
    }
}

pub fn dispatch(state: &AppState, payload: &serde_json::Value) {
    let Some(url) = state.cfg.webhook_url.clone() else {
        return;
    };
    let client = state.http.clone();
    let secret = state
        .cfg
        .webhook_secret
        .clone()
        .unwrap_or_else(|| state.token.clone());
    let body = payload.to_string();
    let signature = sign(&secret, body.as_bytes());
    tokio::spawn(async move {
        let result = client
            .post(&url)
            .timeout(Duration::from_secs(10))
            .header("Content-Type", "application/json")
            .header("User-Agent", "whatsappbridge-daemon")
            .header("X-WAB-Signature", format!("sha256={signature}"))
            .body(body)
            .send()
            .await;
        match result {
            Ok(resp) if !resp.status().is_success() => {
                log::warn!("webhook delivery got HTTP {}", resp.status());
            }
            Ok(_) => {}
            Err(e) => log::warn!("webhook delivery failed: {e}"),
        }
    });
}

fn sign(secret: &str, body: &[u8]) -> String {
    let mut mac = Hmac::<Sha256>::new_from_slice(secret.as_bytes()).expect("hmac accepts any key len");
    mac.update(body);
    let digest = mac.finalize().into_bytes();
    let mut hex = String::with_capacity(digest.len() * 2);
    for byte in digest {
        hex.push_str(&format!("{byte:02x}"));
    }
    hex
}

/// Fetches a remote media URL into memory (used by POST /api/v1/send/media).
pub async fn fetch_media(
    client: &reqwest::Client,
    url: &str,
    max_bytes: usize,
) -> Result<(Vec<u8>, Option<String>), String> {
    let resp = client
        .get(url)
        .timeout(Duration::from_secs(120))
        .send()
        .await
        .map_err(|e| format!("fetch {url}: {e}"))?;
    let status = resp.status();
    if !status.is_success() {
        return Err(format!("fetch {url}: HTTP {status}"));
    }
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
