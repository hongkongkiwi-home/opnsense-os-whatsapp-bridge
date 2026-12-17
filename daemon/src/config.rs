//! Daemon configuration from environment variables rendered by the
//! OPNsense plugin into /etc/rc.conf.d/whatsappbridge.

use std::net::{IpAddr, SocketAddr};
use std::path::PathBuf;

#[derive(Debug, Clone)]
pub struct Config {
    /// Socket the HTTP API binds to (WHATSAPP_LISTEN, e.g. 0.0.0.0:9510).
    pub listen: SocketAddr,
    /// Persistent data directory (WHATSAPP_DATA_DIR): session store + token file.
    pub data_dir: PathBuf,
    /// API bearer token (WHATSAPP_TOKEN); generated and stored in data_dir/api-token when absent.
    pub token: Option<String>,
    /// Optional webhook endpoint receiving every bridge event as JSON (WHATSAPP_WEBHOOK_URL).
    pub webhook_url: Option<String>,
    /// HMAC secret for webhook signing (WHATSAPP_WEBHOOK_SECRET); defaults to the API token.
    pub webhook_secret: Option<String>,
    /// Log verbosity (WHATSAPP_LOG_LEVEL): error|warn|info|debug|trace.
    pub log_level: String,
    /// Device/push name shown in WhatsApp Linked Devices (WHATSAPP_DEVICE_NAME).
    pub device_name: String,
    /// Skip WhatsApp history backfill on pairing (WHATSAPP_SKIP_HISTORY_SYNC, default 1).
    pub skip_history_sync: bool,
    /// Retained received messages for /api/v1/messages (WHATSAPP_MESSAGE_RETENTION, default 500).
    pub message_retention: usize,
    /// Optional CIDR allow-list for API access (WHATSAPP_ALLOWED_CIDR, comma separated).
    pub allowed_cidrs: Vec<(IpAddr, u8)>,
    /// Expose the MCP endpoint for AI agents (WHATSAPP_MCP_ENABLED, default off).
    pub mcp_enabled: bool,
    /// External base URL for MCP/OAuth metadata when behind a proxy or
    /// accessed under a stable hostname (WHATSAPP_MCP_BASE_URL, e.g. http://fw.lan:9510).
    pub mcp_base_url: Option<String>,
}

fn env_or(key: &str, default: &str) -> String {
    std::env::var(key)
        .ok()
        .filter(|v| !v.trim().is_empty())
        .unwrap_or_else(|| default.to_string())
}

fn parse_cidrs(raw: &str) -> Result<Vec<(IpAddr, u8)>, String> {
    let mut out = Vec::new();
    for part in raw.split(',') {
        let part = part.trim();
        if part.is_empty() {
            continue;
        }
        let (addr, bits) = match part.split_once('/') {
            Some((a, b)) => (a, b),
            None => (part, if part.contains(':') { "128" } else { "32" }),
        };
        let ip: IpAddr = addr
            .parse()
            .map_err(|_| format!("invalid CIDR address '{addr}'"))?;
        let bits: u8 = bits
            .parse()
            .map_err(|_| format!("invalid CIDR prefix length in '{part}'"))?;
        let max = match ip {
            IpAddr::V4(_) => 32,
            IpAddr::V6(_) => 128,
        };
        if bits > max {
            return Err(format!("CIDR prefix {bits} too large for {ip}"));
        }
        out.push((ip, bits));
    }
    Ok(out)
}

impl Config {
    pub fn from_env() -> Result<Self, String> {
        let data_dir = PathBuf::from(env_or("WHATSAPP_DATA_DIR", "/var/db/whatsapp-bridge"));
        let listen_raw = env_or("WHATSAPP_LISTEN", "0.0.0.0:9510");
        let listen: SocketAddr = listen_raw
            .parse()
            .map_err(|_| format!("invalid WHATSAPP_LISTEN '{listen_raw}' (want host:port)"))?;
        let retention_raw = env_or("WHATSAPP_MESSAGE_RETENTION", "500");
        let message_retention: usize = retention_raw
            .parse()
            .map_err(|_| format!("invalid WHATSAPP_MESSAGE_RETENTION '{retention_raw}'"))?;
        let cidrs = parse_cidrs(&env_or("WHATSAPP_ALLOWED_CIDR", ""))?;
        let mcp_base_url = std::env::var("WHATSAPP_MCP_BASE_URL")
            .ok()
            .filter(|v| !v.trim().is_empty());
        Ok(Self {
            listen,
            token: std::env::var("WHATSAPP_TOKEN")
                .ok()
                .filter(|v| !v.trim().is_empty()),
            webhook_url: std::env::var("WHATSAPP_WEBHOOK_URL")
                .ok()
                .filter(|v| !v.trim().is_empty()),
            webhook_secret: std::env::var("WHATSAPP_WEBHOOK_SECRET")
                .ok()
                .filter(|v| !v.trim().is_empty()),
            log_level: env_or("WHATSAPP_LOG_LEVEL", "info"),
            device_name: env_or("WHATSAPP_DEVICE_NAME", "OPNsense Bridge"),
            skip_history_sync: env_or("WHATSAPP_SKIP_HISTORY_SYNC", "1") == "1",
            message_retention: message_retention.clamp(10, 100_000),
            allowed_cidrs: cidrs,
            mcp_enabled: env_or("WHATSAPP_MCP_ENABLED", "0").trim() == "1",
            mcp_base_url,
            data_dir,
        })
    }

    pub fn db_path(&self) -> PathBuf {
        self.data_dir.join("whatsapp.db")
    }

    /// Loads the API token from the explicit env, the token file, or generates one.
    pub fn resolve_token(&self) -> Result<String, String> {
        const MIN_TOKEN_LEN: usize = 16;
        if let Some(t) = self.token.as_deref().filter(|t| t.len() >= MIN_TOKEN_LEN) {
            return Ok(t.to_string());
        }
        let token_file = self.data_dir.join("api-token");
        if let Ok(existing) = std::fs::read_to_string(&token_file) {
            let trimmed = existing.trim().to_string();
            if trimmed.len() >= MIN_TOKEN_LEN {
                // Heal installs created before the 0600 hardening (or restored
                // from a backup with looser modes): the token is a bearer
                // credential for the whole API.
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    let _ = std::fs::set_permissions(
                        &token_file,
                        std::fs::Permissions::from_mode(0o600),
                    );
                }
                return Ok(trimmed);
            }
        }
        let token = uuid::Uuid::new_v4().simple().to_string();
        std::fs::create_dir_all(&self.data_dir)
            .map_err(|e| format!("cannot create {}: {e}", self.data_dir.display()))?;
        // Create with 0600 from the first byte: a world-readable window
        // between write and chmod would leak the token.
        #[cfg(unix)]
        let write_result = {
            use std::os::unix::fs::OpenOptionsExt;
            std::fs::OpenOptions::new()
                .create(true)
                .write(true)
                .truncate(true)
                .mode(0o600)
                .open(&token_file)
                .and_then(|mut f| {
                    std::io::Write::write_all(&mut f, format!("{token}\n").as_bytes())
                })
        };
        #[cfg(not(unix))]
        let write_result = std::fs::write(&token_file, format!("{token}\n"));
        write_result.map_err(|e| format!("cannot write {}: {e}", token_file.display()))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&token_file, std::fs::Permissions::from_mode(0o600));
        }
        log::info!("generated new API token in {}", token_file.display());
        Ok(token)
    }

    /// True when the remote IP is allowed to call the API.
    pub fn ip_allowed(&self, ip: IpAddr) -> bool {
        self.allowed_cidrs.is_empty() || cidr_match(&self.allowed_cidrs, ip)
    }
}

/// True when `ip` falls inside any of the (address, prefix) networks.
/// IPv4-mapped IPv6 peers (`::ffff:a.b.c.d`, the normal shape for IPv4
/// clients on a dual-stack listener) are compared in their IPv4 form.
pub fn cidr_match(cidrs: &[(IpAddr, u8)], ip: IpAddr) -> bool {
    let ip = ip.to_canonical();
    cidrs
        .iter()
        .any(|(base, bits)| match (base.to_canonical(), ip) {
            (IpAddr::V4(b), IpAddr::V4(i)) => {
                let mask = if *bits == 0 {
                    0
                } else {
                    u32::MAX << (32 - *bits)
                };
                u32::from(b) & mask == u32::from(i) & mask
            }
            (IpAddr::V6(b), IpAddr::V6(i)) => {
                let mask = if *bits == 0 {
                    0
                } else {
                    u128::MAX << (128 - *bits)
                };
                u128::from(b) & mask == u128::from(i) & mask
            }
            _ => false,
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::Ipv4Addr;

    #[test]
    fn cidr_matching() {
        let cfg_parse = parse_cidrs("192.168.1.0/24, 10.0.0.5").unwrap();
        assert_eq!(cfg_parse.len(), 2);
        let ip = IpAddr::V4(Ipv4Addr::new(192, 168, 1, 77));
        let cfg = Config {
            listen: "127.0.0.1:9510".parse().unwrap(),
            data_dir: PathBuf::from("/tmp/wab-test"),
            token: None,
            webhook_url: None,
            webhook_secret: None,
            log_level: "info".into(),
            device_name: "test".into(),
            skip_history_sync: true,
            message_retention: 100,
            allowed_cidrs: cfg_parse,
            mcp_enabled: false,
            mcp_base_url: None,
        };
        assert!(cfg.ip_allowed(ip));
        assert!(cfg.ip_allowed(IpAddr::V4(Ipv4Addr::new(10, 0, 0, 5))));
        assert!(!cfg.ip_allowed(IpAddr::V4(Ipv4Addr::new(10, 0, 0, 6))));
        assert!(!cfg.ip_allowed(IpAddr::V4(Ipv4Addr::new(8, 8, 8, 8))));
    }

    #[test]
    fn cidr_matching_handles_v4_mapped_peers() {
        let cidrs = parse_cidrs("192.168.30.0/24,2001:db8::/32").unwrap();
        // Dual-stack listeners report IPv4 peers as ::ffff:a.b.c.d.
        assert!(cidr_match(&cidrs, "::ffff:192.168.30.7".parse().unwrap()));
        assert!(cidr_match(&cidrs, "192.168.30.7".parse().unwrap()));
        assert!(cidr_match(&cidrs, "2001:db8::5".parse().unwrap()));
        assert!(!cidr_match(&cidrs, "192.168.31.7".parse().unwrap()));
        assert!(!cidr_match(&cidrs, "::ffff:192.168.31.7".parse().unwrap()));
        // Cross-family addresses never match.
        assert!(!cidr_match(&cidrs, "::1".parse().unwrap()));
    }
}
