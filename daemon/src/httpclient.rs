//! reqwest-backed implementation of whatsapp-rust's `HttpClient` trait.
//!
//! Replaces the library's default ureq client so the whole daemon shares one
//! TLS stack (rustls + ring) and carries no aws-lc-rs dependency. Per the
//! trait contract, redirects are NOT followed — the core validates the initial
//! media origin itself. Async streaming is implemented so the media layer can
//! enforce bounded downloads (memory caps) on the router.

use std::io;
use std::pin::Pin;
use std::task::{Context, Poll};

use whatsapp_rust::futures;
use whatsapp_rust::wacore::net::{
    AsyncStreamingHttpResponse, HttpClient, HttpError, HttpRequest, HttpResponse,
};

pub struct ReqwestHttpClient {
    client: reqwest::Client,
}

impl ReqwestHttpClient {
    pub fn new() -> Result<Self, String> {
        Ok(Self {
            client: reqwest::Client::builder()
                .user_agent(concat!("whatsappbridge-daemon/", env!("CARGO_PKG_VERSION")))
                .redirect(reqwest::redirect::Policy::none())
                // A wedged upload/download socket must fail instead of
                // holding the daemon (and its bounded media buffers) forever.
                .connect_timeout(std::time::Duration::from_secs(15))
                .read_timeout(std::time::Duration::from_secs(60))
                .build()
                .map_err(|e| e.to_string())?,
        })
    }
}

/// Bridges a reqwest chunked body (tokio `Stream<Item = Result<Bytes>>`) into
/// the `futures::io::AsyncRead` the core's media layer consumes.
struct BytesStreamReader {
    inner: Pin<
        Box<dyn tokio_stream::Stream<Item = reqwest::Result<whatsapp_rust::bytes::Bytes>> + Send>,
    >,
    chunk: whatsapp_rust::bytes::Bytes,
    pos: usize,
}

impl futures::io::AsyncRead for BytesStreamReader {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut [u8],
    ) -> Poll<io::Result<usize>> {
        let this = &mut *self;
        loop {
            if this.pos < this.chunk.len() {
                let n = buf.len().min(this.chunk.len() - this.pos);
                buf[..n].copy_from_slice(&this.chunk[this.pos..this.pos + n]);
                this.pos += n;
                return Poll::Ready(Ok(n));
            }
            match this.inner.as_mut().poll_next(cx) {
                Poll::Ready(Some(Ok(chunk))) => {
                    this.chunk = chunk;
                    this.pos = 0;
                }
                Poll::Ready(Some(Err(e))) => {
                    return Poll::Ready(Err(io::Error::other(e)));
                }
                Poll::Ready(None) => return Poll::Ready(Ok(0)),
                Poll::Pending => return Poll::Pending,
            }
        }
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

    fn supports_async_streaming(&self) -> bool {
        true
    }

    fn execute_async_streaming(
        &self,
        request: HttpRequest,
    ) -> Option<
        whatsapp_rust::wacore::runtime::BoxFuture<
            '_,
            Result<AsyncStreamingHttpResponse, HttpError>,
        >,
    > {
        Some(Box::pin(async move {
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
            let stream = response.bytes_stream();
            Ok(AsyncStreamingHttpResponse::new(
                status_code,
                Box::pin(BytesStreamReader {
                    inner: Box::pin(stream),
                    chunk: whatsapp_rust::bytes::Bytes::new(),
                    pos: 0,
                }),
            ))
        }))
    }
}
