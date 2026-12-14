//! reqwest-backed implementation of whatsapp-rust's `HttpClient` trait.
//!
//! Replaces the library's default ureq client so the whole daemon shares one
//! TLS stack (rustls + ring) and carries no aws-lc-rs dependency. Per the
//! trait contract, redirects are NOT followed — the core validates the initial
//! media origin itself.

use whatsapp_rust::wacore::net::{HttpRequest, HttpResponse, HttpError, HttpClient};

pub struct ReqwestHttpClient {
    client: reqwest::Client,
}

impl ReqwestHttpClient {
    pub fn new() -> Result<Self, String> {
        Ok(Self {
            client: reqwest::Client::builder()
                .user_agent(concat!("whatsappbridge-daemon/", env!("CARGO_PKG_VERSION")))
                .redirect(reqwest::redirect::Policy::none())
                .build()
                .map_err(|e| e.to_string())?,
        })
    }
}

#[whatsapp_rust::async_trait]
impl HttpClient for ReqwestHttpClient {
    async fn execute(&self, request: HttpRequest) -> Result<HttpResponse, HttpError> {
        let method = reqwest::Method::from_bytes(request.method.as_bytes())
            .map_err(|e| HttpError::Adapter(Box::new(e)))?;
        let mut req = self.client.request(method, &request.url);
        for (name, value) in &request.headers {
            req = req.header(name, value);
        }
        if let Some(body) = request.body {
            req = req.body(body.to_vec());
        }
        let response = req.send().await.map_err(|e| {
            if e.is_timeout() {
                HttpError::timeout(e)
            } else {
                HttpError::Adapter(Box::new(e))
            }
        })?;
        let status_code = response.status().as_u16();
        let body = response
            .bytes()
            .await
            .map_err(|e| HttpError::Adapter(Box::new(e)))?;
        Ok(HttpResponse::new(status_code, body.to_vec()))
    }
}
