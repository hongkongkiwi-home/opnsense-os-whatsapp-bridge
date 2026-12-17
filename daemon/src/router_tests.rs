//! Router-level integration tests for the auth surface: the MCP endpoint's
//! bearer/OAuth authentication and scope gating, the master-token boundary,
//! and the query-token restriction to the SSE endpoint. These boot the real
//! `api::router` and drive it with `tower::ServiceExt::oneshot`, so they fail
//! on exactly the class of wiring bug a UI poll exposes (see the 1.2.1
//! `api-base` fix).

use crate::{api, config::Config, mcp_auth::Caller, state::AppState};
use axum::body::Body;
use axum::extract::ConnectInfo;
use axum::http::{Method, Request, Response, StatusCode, header};
use serde_json::{Value, json};
use std::net::{IpAddr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tower::ServiceExt;

const MASTER: &str = "master-test-token-0123456789";
const HOST: &str = "127.0.0.1:9510";
const RESOURCE: &str = "http://127.0.0.1:9510/mcp";
const PEER: SocketAddr = SocketAddr::new(IpAddr::V4(std::net::Ipv4Addr::new(127, 0, 0, 1)), 51_000);

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "wab-router-test-{tag}-{}",
        uuid::Uuid::new_v4().simple()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn test_config(data_dir: &Path, mcp: bool) -> Config {
    Config {
        listen: "127.0.0.1:9510".parse().unwrap(),
        data_dir: data_dir.to_path_buf(),
        token: None,
        webhook_url: None,
        webhook_secret: None,
        log_level: "info".into(),
        device_name: "test".into(),
        skip_history_sync: true,
        message_retention: 100,
        allowed_cidrs: Vec::new(),
        mcp_enabled: mcp,
        mcp_base_url: None,
    }
}

type App = axum::Router;

fn build_app(cfg: &Config) -> (App, Arc<AppState>) {
    // reqwest is built with the *-no-provider TLS features: the process-level
    // rustls provider (installed by main.rs at runtime) must exist here too.
    static TLS: std::sync::Once = std::sync::Once::new();
    TLS.call_once(|| {
        #[allow(deprecated)]
        let _ = rustls::crypto::ring::default_provider().install_default();
    });
    let state = Arc::new(AppState::new(cfg.clone(), MASTER.to_string()));
    let app = api::router(state.clone());
    (app, state)
}

fn request(method: Method, uri: &str, token: Option<&str>, body: Option<String>) -> Request<Body> {
    let mut b = Request::builder()
        .method(method)
        .uri(uri)
        .header(header::HOST, HOST)
        .header(header::CONTENT_TYPE, "application/json");
    if let Some(tok) = token {
        b = b.header(header::AUTHORIZATION, format!("Bearer {tok}"));
    }
    let mut req = b.body(Body::from(body.unwrap_or_default())).unwrap();
    // The middleware reads the peer address via ConnectInfo; normally
    // provided by into_make_service_with_connect_info at serve time.
    req.extensions_mut().insert(ConnectInfo(PEER));
    req
}

async fn send(app: &App, req: Request<Body>) -> Response<Body> {
    app.clone().oneshot(req).await.unwrap()
}

async fn json_body(resp: &mut Response<Body>) -> Value {
    let bytes = axum::body::to_bytes(std::mem::take(resp.body_mut()), 1_048_576)
        .await
        .unwrap();
    serde_json::from_slice(&bytes).unwrap_or(Value::Null)
}

fn agent_token(state: &AppState, name: &str, scopes: &[&str]) -> String {
    state
        .mcp_store()
        .create_agent(
            name,
            &scopes.iter().map(|s| s.to_string()).collect::<Vec<_>>(),
        )
        .unwrap()
        .token
}

/// Parks an authorization request for `client_id` and approves it through the
/// admin API, returning the issued code. Each call replaces the client's
/// pending entry, which is fine for a test.
async fn issue_code(app: &App, client_id: &str, challenge: &str) -> String {
    let authorize = format!(
        "/oauth/authorize?response_type=code&client_id={client_id}&redirect_uri={}&scope={}&state=xyz&code_challenge={challenge}&code_challenge_method=S256&resource={}",
        urlencode("http://127.0.0.1:9911/cb"),
        urlencode("read send"),
        urlencode(RESOURCE),
    );
    let resp = send(app, request(Method::GET, &authorize, None, None)).await;
    assert_eq!(resp.status(), StatusCode::OK, "authorize page");
    let mut resp = send(
        app,
        request(Method::GET, "/api/v1/mcp/pending", Some(MASTER), None),
    )
    .await;
    let body = json_body(&mut resp).await;
    let request_id = body["pending"][0]["request_id"]
        .as_str()
        .expect("pending request")
        .to_string();
    let mut resp = send(
        app,
        request(
            Method::POST,
            "/api/v1/mcp/approve",
            Some(MASTER),
            Some(json!({"request_id": request_id, "decision": "approve"}).to_string()),
        ),
    )
    .await;
    assert_eq!(resp.status(), StatusCode::OK, "approval");
    let body = json_body(&mut resp).await;
    body["code"].as_str().expect("issued code").to_string()
}

#[tokio::test]
async fn mcp_disabled_routes_are_absent() {
    let dir = temp_dir("disabled");
    let (app, _state) = build_app(&test_config(&dir, false));
    for path in [
        "/mcp",
        "/oauth/register",
        "/.well-known/oauth-protected-resource",
    ] {
        let resp = send(&app, request(Method::POST, path, None, None)).await;
        assert_eq!(resp.status(), StatusCode::NOT_FOUND, "path {path}");
    }
}

#[tokio::test]
async fn mcp_requires_bearer_and_challenges() {
    let dir = temp_dir("noauth");
    let (app, _state) = build_app(&test_config(&dir, true));
    let resp = send(&app, request(Method::POST, "/mcp", None, None)).await;
    assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);
    let challenge = resp
        .headers()
        .get(header::WWW_AUTHENTICATE)
        .unwrap()
        .to_str()
        .unwrap();
    assert!(
        challenge.contains("resource_metadata"),
        "challenge: {challenge}"
    );
    // Garbage token also rejected.
    let resp = send(
        &app,
        request(Method::POST, "/mcp", Some("wabag_bogus"), None),
    )
    .await;
    assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn get_and_delete_rejected_on_mcp() {
    let dir = temp_dir("verbs");
    let (app, state) = build_app(&test_config(&dir, true));
    let tok = agent_token(&state, "verbs", &["read"]);
    for method in [Method::GET, Method::DELETE] {
        let resp = send(&app, request(method, "/mcp", Some(&tok), None)).await;
        assert_eq!(resp.status(), StatusCode::METHOD_NOT_ALLOWED);
    }
}

#[tokio::test]
async fn initialize_negotiates_and_tools_match_scopes() {
    let dir = temp_dir("scopes");
    let (app, state) = build_app(&test_config(&dir, true));
    let read_tok = agent_token(&state, "read-only", &["read"]);
    let send_tok = agent_token(&state, "read-send", &["read", "send"]);

    // Unsupported protocol version rejected before auth even matters.
    let mut bad = request(Method::POST, "/mcp", None, None);
    bad.headers_mut()
        .insert("mcp-protocol-version", "1999-01-01".parse().unwrap());
    let resp = send(&app, bad).await;
    assert_eq!(resp.status(), StatusCode::BAD_REQUEST);

    // Initialize echoes the negotiated version.
    let init = json!({
        "jsonrpc": "2.0", "id": 1, "method": "initialize",
        "params": {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "t", "version": "0"}}
    });
    let mut resp = send(
        &app,
        request(
            Method::POST,
            "/mcp",
            Some(&read_tok),
            Some(init.to_string()),
        ),
    )
    .await;
    assert_eq!(resp.status(), StatusCode::OK);
    let body = json_body(&mut resp).await;
    assert_eq!(body["result"]["protocolVersion"], "2025-06-18");

    // Read agent: exactly the three read tools, nothing else.
    let mut resp = send(
        &app,
        request(
            Method::POST,
            "/mcp",
            Some(&read_tok),
            Some(json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"}).to_string()),
        ),
    )
    .await;
    let body = json_body(&mut resp).await;
    let tools: Vec<&str> = body["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    assert_eq!(tools.len(), 4, "read tools: {tools:?}");
    assert!(tools.contains(&"whatsapp_status"));
    assert!(tools.contains(&"whatsapp_check_contact"));
    assert!(
        !tools
            .iter()
            .any(|t| t.contains("send") || t.contains("pair") || *t == "whatsapp_logout")
    );

    // Send tool with read scope: denied as a tool-level error.
    let call = json!({
        "jsonrpc": "2.0", "id": 3, "method": "tools/call",
        "params": {"name": "whatsapp_send_text", "arguments": {"to": "+64210000000", "text": "x"}}
    });
    let mut resp = send(
        &app,
        request(
            Method::POST,
            "/mcp",
            Some(&read_tok),
            Some(call.to_string()),
        ),
    )
    .await;
    let body = json_body(&mut resp).await;
    assert_eq!(body["result"]["isError"], true);
    assert!(
        body["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("insufficient scope")
    );

    // Read+send agent: the five send tools appear, still no admin tools.
    let mut resp = send(
        &app,
        request(
            Method::POST,
            "/mcp",
            Some(&send_tok),
            Some(json!({"jsonrpc": "2.0", "id": 4, "method": "tools/list"}).to_string()),
        ),
    )
    .await;
    let body = json_body(&mut resp).await;
    let tools: Vec<&str> = body["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    assert_eq!(tools.len(), 10, "read+send tools: {tools:?}");
    assert!(
        !tools.iter().any(|t| t.contains("pair")
            || *t == "whatsapp_logout"
            || *t == "whatsapp_revoke_message")
    );
}

#[tokio::test]
async fn master_token_boundary_and_query_token_scope() {
    let dir = temp_dir("boundary");
    let (app, _state) = build_app(&test_config(&dir, true));

    // Header master token works on REST.
    let resp = send(
        &app,
        request(Method::GET, "/api/v1/status", Some(MASTER), None),
    )
    .await;
    assert_eq!(resp.status(), StatusCode::OK);

    // Agent token must NOT open REST endpoints (separate trust boundary).
    let dir2 = temp_dir("boundary2");
    let (app2, state2) = build_app(&test_config(&dir2, true));
    let agent = agent_token(&state2, "x", &["read", "send", "admin"]);
    let resp = send(
        &app2,
        request(Method::GET, "/api/v1/status", Some(&agent), None),
    )
    .await;
    assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);

    // Query-string token: accepted on the SSE endpoint only.
    let sse = format!("/api/v1/events?token={MASTER}");
    let resp = send(&app, request(Method::GET, &sse, None, None)).await;
    assert_eq!(resp.status(), StatusCode::OK);
    let status_q = format!("/api/v1/status?token={MASTER}");
    let resp = send(&app, request(Method::GET, &status_q, None, None)).await;
    assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn oauth_flow_end_to_end_over_http() {
    let dir = temp_dir("oauth-http");
    let (app, state) = build_app(&test_config(&dir, true));

    // 1. Dynamic client registration.
    let mut resp = send(
        &app,
        request(
            Method::POST,
            "/oauth/register",
            None,
            Some(
                json!({"redirect_uris": ["http://127.0.0.1:9911/cb"], "client_name": "CI"})
                    .to_string(),
            ),
        ),
    )
    .await;
    assert_eq!(resp.status(), StatusCode::CREATED);
    let body = json_body(&mut resp).await;
    let client_id = body["client_id"].as_str().unwrap().to_string();

    // 2. Authorization request parks in the queue.
    let verifier = "ci-verifier-string-for-pkce-check-0123456789";
    let challenge = {
        use base64::Engine as _;
        use sha2::{Digest, Sha256};
        base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()))
    };
    let authorize = format!(
        "/oauth/authorize?response_type=code&client_id={client_id}&redirect_uri={}&scope={}&state=xyz&code_challenge={challenge}&code_challenge_method=S256&resource={}",
        urlencode("http://127.0.0.1:9911/cb"),
        urlencode("read send"),
        urlencode(RESOURCE),
    );
    let resp = send(&app, request(Method::GET, &authorize, None, None)).await;
    assert_eq!(resp.status(), StatusCode::OK); // waiting page

    // 3. Pending entry visible to the admin API; approve it.
    let mut resp = send(
        &app,
        request(Method::GET, "/api/v1/mcp/pending", Some(MASTER), None),
    )
    .await;
    let body = json_body(&mut resp).await;
    let pending = body["pending"].as_array().unwrap();
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0]["scope"], "read send");
    let request_id = pending[0]["request_id"].as_str().unwrap().to_string();
    let mut resp = send(
        &app,
        request(
            Method::POST,
            "/api/v1/mcp/approve",
            Some(MASTER),
            Some(json!({"request_id": request_id, "decision": "approve"}).to_string()),
        ),
    )
    .await;
    assert_eq!(resp.status(), StatusCode::OK);
    let body = json_body(&mut resp).await;
    let code = body["code"].as_str().unwrap().to_string();
    assert!(body["redirect_url"].as_str().unwrap().contains("code="));

    // 4. Wrong PKCE verifier fails (and burns the code).
    let form = format!(
        "grant_type=authorization_code&code={code}&client_id={client_id}&redirect_uri={}&code_verifier=WRONG&resource={}",
        urlencode("http://127.0.0.1:9911/cb"),
        urlencode(RESOURCE),
    );
    let mut bad = request(Method::POST, "/oauth/token", None, Some(form.clone()));
    *bad.headers_mut().get_mut(header::CONTENT_TYPE).unwrap() =
        "application/x-www-form-urlencoded".parse().unwrap();
    let resp = send(&app, bad).await;
    assert_eq!(resp.status(), StatusCode::BAD_REQUEST);

    // 5. A fresh code, correct verifier, yields tokens.
    let code = issue_code(&app, &client_id, &challenge).await;
    let form = format!(
        "grant_type=authorization_code&code={code}&client_id={client_id}&redirect_uri={}&code_verifier={verifier}&resource={}",
        urlencode("http://127.0.0.1:9911/cb"),
        urlencode(RESOURCE),
    );
    let mut tok_req = request(Method::POST, "/oauth/token", None, Some(form));
    *tok_req.headers_mut().get_mut(header::CONTENT_TYPE).unwrap() =
        "application/x-www-form-urlencoded".parse().unwrap();
    let mut resp = send(&app, tok_req).await;
    assert_eq!(resp.status(), StatusCode::OK);
    let body = json_body(&mut resp).await;
    let access = body["access_token"].as_str().unwrap().to_string();
    assert_eq!(body["scope"], "read send");

    // 6. The OAuth token drives /mcp with the approved scopes.
    let mut resp = send(
        &app,
        request(
            Method::POST,
            "/mcp",
            Some(&access),
            Some(json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"}).to_string()),
        ),
    )
    .await;
    assert_eq!(resp.status(), StatusCode::OK);
    let body = json_body(&mut resp).await;
    assert_eq!(body["result"]["tools"].as_array().unwrap().len(), 10);

    // 7. Audience binding: same token against another Host is rejected.
    let mut evil = request(
        Method::POST,
        "/mcp",
        Some(&access),
        Some(json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"}).to_string()),
    );
    evil.headers_mut()
        .insert(header::HOST, "evil.example:99".parse().unwrap());
    let resp = send(&app, evil).await;
    assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);

    // 8. Revoking the client kills its tokens immediately.
    let resp = send(
        &app,
        request(
            Method::POST,
            "/api/v1/mcp/clients/revoke",
            Some(MASTER),
            Some(json!({"client_id": client_id}).to_string()),
        ),
    )
    .await;
    assert_eq!(resp.status(), StatusCode::OK);
    let resp = send(
        &app,
        request(
            Method::POST,
            "/mcp",
            Some(&access),
            Some(json!({"jsonrpc": "2.0", "id": 3, "method": "tools/list"}).to_string()),
        ),
    )
    .await;
    assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);
    assert!(state.mcp_store().list_pending().is_empty());
}

fn urlencode(raw: &str) -> String {
    let mut out = String::new();
    for b in raw.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

#[tokio::test]
async fn mcp_rejects_cross_origin_browser_requests() {
    let dir = temp_dir("origin");
    let (app, state) = build_app(&test_config(&dir, true));
    let tok = agent_token(&state, "origin", &["read"]);
    let body = json!({"jsonrpc": "2.0", "id": 1, "method": "ping"}).to_string();

    let mut req = request(Method::POST, "/mcp", Some(&tok), Some(body.clone()));
    req.headers_mut()
        .insert(header::ORIGIN, "https://evil.example".parse().unwrap());
    let resp = send(&app, req).await;
    assert_eq!(resp.status(), StatusCode::FORBIDDEN);

    let mut req = request(Method::POST, "/mcp", Some(&tok), Some(body));
    req.headers_mut()
        .insert(header::ORIGIN, format!("http://{HOST}").parse().unwrap());
    let resp = send(&app, req).await;
    assert_eq!(resp.status(), StatusCode::OK);
}

#[tokio::test]
async fn mcp_batch_requests_are_capped() {
    let dir = temp_dir("batch");
    let (app, state) = build_app(&test_config(&dir, true));
    let tok = agent_token(&state, "batch", &["read"]);
    let batch: Vec<Value> = (0..33)
        .map(|i| json!({"jsonrpc": "2.0", "id": i, "method": "ping"}))
        .collect();
    let mut resp = send(
        &app,
        request(
            Method::POST,
            "/mcp",
            Some(&tok),
            Some(Value::Array(batch).to_string()),
        ),
    )
    .await;
    assert_eq!(resp.status(), StatusCode::OK);
    let body = json_body(&mut resp).await;
    assert_eq!(body["error"]["code"], -32600);
}

#[tokio::test]
async fn oauth_token_survives_malformed_percent_encoding() {
    let dir = temp_dir("urldecode");
    let (app, _state) = build_app(&test_config(&dir, true));
    // '%1' followed by a multi-byte UTF-8 character used to panic the decoder.
    let mut req = request(
        Method::POST,
        "/oauth/token",
        None,
        Some("client_id=%1é&grant_type=authorization_code".to_string()),
    );
    *req.headers_mut().get_mut(header::CONTENT_TYPE).unwrap() =
        "application/x-www-form-urlencoded".parse().unwrap();
    let resp = send(&app, req).await;
    assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn read_scope_status_redacts_the_pairing_code() {
    let dir = temp_dir("redact");
    let (app, state) = build_app(&test_config(&dir, true));
    state.set_pair_code("ABCD1234".into(), std::time::Duration::from_secs(60));
    let call = json!({
        "jsonrpc": "2.0", "id": 1, "method": "tools/call",
        "params": {"name": "whatsapp_status", "arguments": {}}
    });
    let read = agent_token(&state, "reader", &["read"]);
    let mut resp = send(
        &app,
        request(Method::POST, "/mcp", Some(&read), Some(call.to_string())),
    )
    .await;
    let body = json_body(&mut resp).await;
    let payload: Value =
        serde_json::from_str(body["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(payload["pairing"]["pair_code"], "");
    assert_eq!(payload["pairing"]["pair_code_redacted"], true);

    let admin = agent_token(&state, "admin", &["read", "admin"]);
    let mut resp = send(
        &app,
        request(Method::POST, "/mcp", Some(&admin), Some(call.to_string())),
    )
    .await;
    let body = json_body(&mut resp).await;
    let payload: Value =
        serde_json::from_str(body["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(payload["pairing"]["pair_code"], "ABCD1234");
}

#[tokio::test]
async fn json_body_limit_is_two_mib() {
    let dir = temp_dir("bodylimit");
    let (app, _state) = build_app(&test_config(&dir, false));
    let big = format!(
        "{{\"to\":\"+64210000000\",\"text\":\"{}\"}}",
        "x".repeat(3 * 1024 * 1024)
    );
    let resp = send(
        &app,
        request(Method::POST, "/api/v1/send/text", Some(MASTER), Some(big)),
    )
    .await;
    assert_eq!(resp.status(), StatusCode::PAYLOAD_TOO_LARGE);
}

#[tokio::test]
async fn messages_filter_accepts_a_bare_phone_number() {
    let dir = temp_dir("chatnorm");
    let (app, state) = build_app(&test_config(&dir, false));
    state.store_message(
        crate::state::StoredMessage {
            id: 0,
            ts: 1,
            chat: "64211234567@s.whatsapp.net".into(),
            sender: "64211234567@s.whatsapp.net".into(),
            from_me: false,
            msg_id: "abc".into(),
            kind: "text".into(),
            text: "hi".into(),
            mime: None,
            read: false,
            has_media: false,
        },
        None,
    );
    let mut resp = send(
        &app,
        request(
            Method::GET,
            "/api/v1/messages?chat=64211234567",
            Some(MASTER),
            None,
        ),
    )
    .await;
    let body = json_body(&mut resp).await;
    assert_eq!(body["messages"].as_array().unwrap().len(), 1);
    assert_eq!(body["messages"][0]["text"], "hi");
}

// Keep the unused-import warning away if Caller stops being referenced.
#[allow(unused)]
fn _caller_type_witness(_: &Caller) {}
