//! Bun-fingerprinted HTTP fetch client.
//!
//! Drop-in replacement for the `reqwest` call sites of this workspace. TLS is
//! terminated by BoringSSL — the same stack Bun uses — with ALPN limited to
//! `http/1.1`, mirroring Bun 1.4.x's ClientHello (JA4
//! `t13d17131_5b57614c22b0_8ead3c2f989e`) so endpoints that gate on TLS
//! fingerprints (e.g. Cloudflare in front of opencode.ai) accept us.

use futures_util::Stream;
use serde::Serialize;
use std::pin::Pin;
use std::task::{Context, Poll};
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::TcpStream;

/// Errors produced while building, sending or reading a request.
#[derive(Debug, thiserror::Error)]
#[error("{0}")]
pub struct Error(pub String);

impl From<std::io::Error> for Error {
    fn from(error: std::io::Error) -> Self {
        Error(error.to_string())
    }
}

impl From<url::ParseError> for Error {
    fn from(error: url::ParseError) -> Self {
        Error(error.to_string())
    }
}

impl From<serde_json::Error> for Error {
    fn from(error: serde_json::Error) -> Self {
        Error(error.to_string())
    }
}

pub mod header {
    /// Common header names, usable wherever `impl AsRef<str>` is accepted.
    pub const CONTENT_TYPE: &str = "content-type";
    pub const CONTENT_LENGTH: &str = "content-length";
    pub const AUTHORIZATION: &str = "authorization";
    pub const USER_AGENT: &str = "user-agent";
    pub const LOCATION: &str = "location";
    pub const TRANSFER_ENCODING: &str = "transfer-encoding";
    pub const HOST: &str = "host";

    /// Ordered multi-map of request headers.
    #[derive(Clone, Debug, Default)]
    pub struct HeaderMap(pub(crate) Vec<(String, String)>);

    impl HeaderMap {
        pub fn new() -> Self {
            Self(Vec::new())
        }

        pub fn insert(&mut self, name: impl AsRef<str>, value: HeaderValue) -> Option<HeaderValue> {
            let name = name.as_ref().to_ascii_lowercase();
            let previous = self.get(&name).map(|v| HeaderValue(v.to_owned()));
            if let Some(entry) = self.0.iter_mut().find(|(n, _)| *n == name) {
                entry.1 = value.0;
            } else {
                self.0.push((name, value.0));
            }
            previous
        }

        pub fn get(&self, name: &str) -> Option<&str> {
            let name = name.to_ascii_lowercase();
            self.0.iter().find(|(n, _)| *n == name).map(|(_, v)| v.as_str())
        }

        pub fn iter(&self) -> impl Iterator<Item = (&str, &str)> {
            self.0.iter().map(|(n, v)| (n.as_str(), v.as_str()))
        }
    }

    /// An HTTP header value; construction validates visible-ASCII.
    #[derive(Clone, Debug)]
    pub struct HeaderValue(pub(crate) String);

    impl HeaderValue {
        pub fn from_static(value: &'static str) -> Self {
            Self(value.to_owned())
        }

        pub fn from_str(value: &str) -> Result<Self, crate::Error> {
            if value.bytes().all(|b| (32..127).contains(&b) || b == b'\t') {
                Ok(Self(value.to_owned()))
            } else {
                Err(crate::Error("invalid header value".to_owned()))
            }
        }

        pub fn to_str(&self) -> &str {
            &self.0
        }
    }
}

/// HTTP method with reqwest-like `FromStr`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Method(pub(crate) String);

impl Method {
    pub const GET: Method = Method(String::new());
}

impl Method {
    fn as_str(&self) -> &str {
        if self.0.is_empty() { "GET" } else { &self.0 }
    }
}

impl AsRef<str> for Method {
    fn as_ref(&self) -> &str {
        self.as_str()
    }
}

impl std::str::FromStr for Method {
    type Err = ();

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let upper = s.to_ascii_uppercase();
        if upper.bytes().all(|b| b.is_ascii_uppercase()) && !upper.is_empty() {
            Ok(Method(upper))
        } else {
            Err(())
        }
    }
}

impl Default for Method {
    fn default() -> Self {
        Self::GET
    }
}

impl std::fmt::Display for StatusCode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// Response status code.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StatusCode(pub u16);

impl StatusCode {
    pub fn as_u16(self) -> u16 {
        self.0
    }

    pub fn is_success(self) -> bool {
        (200..300).contains(&self.0)
    }

    pub fn is_redirect(self) -> bool {
        matches!(self.0, 301 | 302 | 303 | 307 | 308)
    }
}

/// An HTTP client using BoringSSL TLS with a Bun-style hello.
#[derive(Clone, Debug)]
pub struct Client {
    connect_timeout: Option<Duration>,
}

impl Default for Client {
    fn default() -> Self {
        Self::new()
    }
}

impl Client {
    pub fn new() -> Self {
        Self { connect_timeout: None }
    }

    pub fn builder() -> ClientBuilder {
        ClientBuilder { connect_timeout: None }
    }

    pub fn get(&self, url: impl Into<String>) -> RequestBuilder {
        self.request("GET", url)
    }

    pub fn post(&self, url: impl Into<String>) -> RequestBuilder {
        self.request("POST", url)
    }

    pub fn put(&self, url: impl Into<String>) -> RequestBuilder {
        self.request("PUT", url)
    }

    pub fn patch(&self, url: impl Into<String>) -> RequestBuilder {
        self.request("PATCH", url)
    }

    pub fn delete(&self, url: impl Into<String>) -> RequestBuilder {
        self.request("DELETE", url)
    }

    pub fn head(&self, url: impl Into<String>) -> RequestBuilder {
        self.request("HEAD", url)
    }

    pub fn request(&self, method: impl AsRef<str>, url: impl Into<String>) -> RequestBuilder {
        RequestBuilder {
            client: self.clone(),
            method: method.as_ref().parse().unwrap_or(Method::GET),
            url: url.into(),
            headers: header::HeaderMap::new(),
            body: None,
            timeout: None,
            error: None,
        }
    }
}

#[derive(Debug, Default)]
pub struct ClientBuilder {
    connect_timeout: Option<Duration>,
}

impl ClientBuilder {
    pub fn timeout(mut self, timeout: Duration) -> Self {
        self.connect_timeout = Some(timeout);
        self
    }

    pub fn build(self) -> Client {
        Client { connect_timeout: self.connect_timeout }
    }
}

/// A request under construction. Invalid inputs are recorded and surfaced on `send`.
#[derive(Debug)]
pub struct RequestBuilder {
    client: Client,
    method: Method,
    url: String,
    headers: header::HeaderMap,
    body: Option<Vec<u8>>,
    timeout: Option<Duration>,
    error: Option<Error>,
}

impl RequestBuilder {
    pub fn header(mut self, name: &str, value: impl AsRef<str>) -> Self {
        match header::HeaderValue::from_str(value.as_ref()) {
            Ok(value) => {
                self.headers.insert(name, value);
            }
            Err(error) => self.error = Some(error),
        }
        self
    }

    pub fn headers(mut self, headers: header::HeaderMap) -> Self {
        for (name, value) in headers.iter() {
            self = self.header(name, value);
        }
        self
    }

    pub fn bearer_auth(self, token: impl AsRef<str>) -> Self {
        self.header("authorization", format!("Bearer {}", token.as_ref()))
    }

    pub fn basic_auth(self, username: impl AsRef<str>, password: Option<impl AsRef<str>>) -> Self {
        use std::fmt::Write;
        let mut raw = username.as_ref().to_owned();
        raw.push(':');
        if let Some(password) = &password {
            raw.push_str(password.as_ref());
        }
        // std has no base64; implement it inline (RFC 4648).
        const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut encoded = String::new();
        for chunk in raw.as_bytes().chunks(3) {
            let b = [chunk[0], *chunk.get(1).unwrap_or(&0), *chunk.get(2).unwrap_or(&0)];
            let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
            let _ = write!(encoded, "{}", TABLE[(n >> 18) as usize & 63] as char);
            let _ = write!(encoded, "{}", TABLE[(n >> 12) as usize & 63] as char);
            let _ = write!(encoded, "{}", if chunk.len() > 1 { TABLE[(n >> 6) as usize & 63] as char } else { '=' });
            let _ = write!(encoded, "{}", if chunk.len() > 2 { TABLE[n as usize & 63] as char } else { '=' });
        }
        self.header("authorization", format!("Basic {encoded}"))
    }

    pub fn json<T: Serialize + ?Sized>(mut self, value: &T) -> Self {
        match serde_json::to_vec(value) {
            Ok(body) => {
                self.body = Some(body);
                self.headers.insert(
                    header::CONTENT_TYPE,
                    header::HeaderValue::from_static("application/json"),
                );
            }
            Err(error) => self.error = Some(error.into()),
        }
        self
    }

    pub fn form<T: Serialize + ?Sized>(mut self, value: &T) -> Self {
        let mut encoded = String::new();
        let append = |encoded: &mut String, key: &str, value: &str| {
            if !encoded.is_empty() {
                encoded.push('&');
            }
            encoded.push_str(&urlencode(key));
            encoded.push('=');
            encoded.push_str(&urlencode(value));
        };
        match serde_json::to_value(value) {
            Ok(serde_json::Value::Object(map)) => {
                for (key, value) in map {
                    let value = match value {
                        serde_json::Value::String(s) => s,
                        other => other.to_string(),
                    };
                    append(&mut encoded, &key, &value);
                }
            }
            // reqwest's form also accepts sequences of (key, value) pairs.
            Ok(serde_json::Value::Array(items)) => {
                for item in items {
                    let pair = match item {
                        serde_json::Value::Array(pair) if pair.len() == 2 => pair,
                        _ => {
                            self.error = Some(Error("form pairs must be [key, value]".to_owned()));
                            return self;
                        }
                    };
                    let key = match &pair[0] {
                        serde_json::Value::String(s) => s.clone(),
                        other => other.to_string(),
                    };
                    let value = match &pair[1] {
                        serde_json::Value::String(s) => s.clone(),
                        other => other.to_string(),
                    };
                    append(&mut encoded, &key, &value);
                }
            }
            Ok(_) => {
                self.error = Some(Error("form body must be an object or pair sequence".to_owned()));
                return self;
            }
            Err(error) => {
                self.error = Some(error.into());
                return self;
            }
        }
        self.body = Some(encoded.into_bytes());
        self.headers.insert(
            header::CONTENT_TYPE,
            header::HeaderValue::from_static("application/x-www-form-urlencoded"),
        );
        self
    }

    pub fn body(mut self, body: impl Into<Vec<u8>>) -> Self {
        self.body = Some(body.into());
        self
    }

    pub fn timeout(mut self, timeout: Duration) -> Self {
        self.timeout = Some(timeout);
        self
    }

    /// Send the request, following up to 10 redirects like `reqwest`'s default policy.
    pub async fn send(self) -> Result<Response, Error> {
        if let Some(error) = self.error {
            return Err(error);
        }
        let timeout = self.timeout.or(self.client.connect_timeout);
        let mut method = self.method;
        let mut url = self.url;
        let mut headers = self.headers;
        let mut body = self.body;
        for _ in 0..10 {
            let response = send_once(&method, &url, &headers, body.as_deref(), timeout).await?;
            if response.status.is_redirect() {
                if let Some(location) = response.headers.get(header::LOCATION) {
                    let base = url::Url::parse(&url)?;
                    let next = base.join(location)?;
                    url = next.to_string();
                    if response.status.0 == 303
                        || ((response.status.0 == 301 || response.status.0 == 302) && method.0 != "GET" && method.0 != "HEAD")
                    {
                        method = Method("GET".to_owned());
                        body = None;
                        headers.0.retain(|(n, _)| n != "authorization" && n != "content-type" && n != "content-length");
                    }
                    continue;
                }
            }
            return Ok(response);
        }
        Err(Error("too many redirects".to_owned()))
    }
}

fn urlencode(value: &str) -> String {
    let mut out = String::new();
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(byte as char),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

/// Proxy configuration from the environment (`HTTP_PROXY`/`HTTPS_PROXY`/`ALL_PROXY`/`NO_PROXY`).
fn proxy_for(scheme: &str, host: &str) -> Option<String> {
    let no_proxy = std::env::var("NO_PROXY")
        .or_else(|_| std::env::var("no_proxy"))
        .unwrap_or_default();
    for suffix in no_proxy.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        if host == suffix || host.ends_with(suffix.trim_start_matches('*')) || suffix == "*" {
            return None;
        }
    }
    let name = match scheme {
        "https" => ["HTTPS_PROXY", "https_proxy", "ALL_PROXY", "all_proxy"],
        _ => ["HTTP_PROXY", "http_proxy", "ALL_PROXY", "all_proxy"],
    };
    name.iter()
        .find_map(|n| std::env::var(n).ok())
        .filter(|v| !v.is_empty())
}

enum Conn {
    Plain(TcpStream),
    Tls(Box<tokio_boring::SslStream<TcpStream>>),
}

impl AsyncRead for Conn {
    fn poll_read(self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &mut tokio::io::ReadBuf<'_>) -> Poll<std::io::Result<()>> {
        match self.get_mut() {
            Conn::Plain(stream) => Pin::new(stream).poll_read(cx, buf),
            Conn::Tls(stream) => Pin::new(stream.as_mut()).poll_read(cx, buf),
        }
    }
}

impl AsyncWrite for Conn {
    fn poll_write(self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &[u8]) -> Poll<std::io::Result<usize>> {
        match self.get_mut() {
            Conn::Plain(stream) => Pin::new(stream).poll_write(cx, buf),
            Conn::Tls(stream) => Pin::new(stream.as_mut()).poll_write(cx, buf),
        }
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        match self.get_mut() {
            Conn::Plain(stream) => Pin::new(stream).poll_flush(cx),
            Conn::Tls(stream) => Pin::new(stream.as_mut()).poll_flush(cx),
        }
    }

    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        match self.get_mut() {
            Conn::Plain(stream) => Pin::new(stream).poll_shutdown(cx),
            Conn::Tls(stream) => Pin::new(stream.as_mut()).poll_shutdown(cx),
        }
    }
}

fn tls_connector() -> Result<boring::ssl::SslConnectorBuilder, Error> {
    let mut builder = boring::ssl::SslConnector::builder(boring::ssl::SslMethod::tls())
        .map_err(|e| Error(format!("tls setup: {e}")))?;
    // Bun 1.4.x offers HTTP/1.1 only over ALPN; keep the hello Bun-shaped.
    builder
        .set_alpn_protos(b"\x08http/1.1")
        .map_err(|e| Error(format!("tls setup: {e}")))?;
    // Byte-match the rest of Bun's ClientHello (captured from the TS binary):
    // TLS 1.2 floor, ML-KEM hybrid first, Bun's signature-algorithm prefs, and
    // the status_request + scts extensions. opencode.ai's free-tier gate
    // (Cloudflare) 429s clients whose hello drifts from Bun's, so these are
    // load-bearing — keep them in sync when bumping BoringSSL.
    builder
        .set_min_proto_version(Some(boring::ssl::SslVersion::TLS1_2))
        .map_err(|e| Error(format!("tls setup: {e}")))?;
    builder
        .set_curves_list("X25519MLKEM768:X25519:P-256:P-384")
        .map_err(|e| Error(format!("tls setup: {e}")))?;
    use boring::ssl::SslSignatureAlgorithm as Sig;
    // Bun advertises ECDSA-SHA1 as 0x0201 (OpenSSL numbering); BoringSSL's
    // SSL_SIGN_ECDSA_SHA1 constant is 0x0203, which changes the hello bytes.
    builder
        .set_verify_algorithm_prefs(&[
            Sig::ECDSA_SECP256R1_SHA256,
            Sig::RSA_PSS_RSAE_SHA256,
            Sig::RSA_PKCS1_SHA256,
            Sig::ECDSA_SECP384R1_SHA384,
            Sig::RSA_PSS_RSAE_SHA384,
            Sig::RSA_PKCS1_SHA384,
            Sig::RSA_PSS_RSAE_SHA512,
            Sig::RSA_PKCS1_SHA512,
            Sig::ED25519,
            Sig::ECDSA_SECP521R1_SHA512,
            Sig::from(0x0201),
        ])
        .map_err(|e| Error(format!("tls setup: {e}")))?;
    builder.enable_ocsp_stapling();
    builder.enable_signed_cert_timestamps();
    let ca = std::env::var("SSL_CERT_FILE").unwrap_or_else(|_| "/etc/ssl/certs/ca-certificates.crt".to_owned());
    if std::path::Path::new(&ca).exists() {
        builder
            .set_ca_file(&ca)
            .map_err(|e| Error(format!("tls setup: cannot load CA bundle {ca}: {e}")))?;
    }
    Ok(builder)
}

async fn send_once(
    method: &Method,
    url: &str,
    headers: &header::HeaderMap,
    body: Option<&[u8]>,
    timeout: Option<Duration>,
) -> Result<Response, Error> {
    let parsed = url::Url::parse(url)?;
    let scheme = parsed.scheme().to_owned();
    let host = parsed
        .host_str()
        .ok_or_else(|| Error("url has no host".to_owned()))?
        .to_owned();
    let port = parsed.port_or_known_default().unwrap_or(if scheme == "https" { 443 } else { 80 });
    let path = match parsed.path() {
        "" => "/".to_owned(),
        p => p.to_owned(),
    };
    let path = if let Some(query) = parsed.query() {
        format!("{path}?{query}")
    } else {
        path
    };
    let secure = scheme == "https";
    if !secure && scheme != "http" {
        return Err(Error(format!("unsupported url scheme: {scheme}")));
    }

    let connect = async {
        let proxy = proxy_for(&scheme, &host);
        let target = match &proxy {
            Some(proxy) => {
                let parsed = url::Url::parse(proxy)
                    .map_err(|e| Error(format!("invalid proxy url: {e}")))?;
                let proxy_host = parsed.host_str().ok_or_else(|| Error("proxy has no host".to_owned()))?;
                format!("{}:{}", proxy_host, parsed.port_or_known_default().unwrap_or(if secure { 443 } else { 80 }))
            }
            None => format!("{}:{}", host, port),
        };
        let mut stream = TcpStream::connect(&target).await?;
        if proxy.is_some() {
            let authority = format!("{}:{}", host, port);
            let request = format!(
                "CONNECT {authority} HTTP/1.1\r\nHost: {authority}\r\n\r\n"
            );
            stream.write_all(request.as_bytes()).await?;
            let mut head = Vec::new();
                        read_head(&mut stream, &mut head).await?;
            let status = std::str::from_utf8(&head)
                .ok()
                .and_then(|head| head.split_whitespace().nth(1))
                .and_then(|code| code.parse::<u16>().ok())
                .unwrap_or(0);
            if status != 200 {
                return Err(Error(format!("proxy CONNECT failed: {status}")));
            }
        }
        Ok::<Conn, Error>(match secure {
            true => {
                let config = tls_connector()?
                    .build()
                    .configure()
                    .map_err(|e| Error(format!("tls setup: {e}")))?;
                let tls = tokio_boring::connect(config, &host, stream)
                    .await
                    .map_err(|e| Error(format!("tls handshake with {host}: {e:?}")))?;
                Conn::Tls(Box::new(tls))
            }
            false => Conn::Plain(stream),
        })
    };
    let mut conn = match timeout {
        Some(timeout) => tokio::time::timeout(timeout, connect)
            .await
            .map_err(|_| Error("connection timed out".to_owned()))??,
        None => connect.await?,
    };

    // Serialize the request head.
    let mut request = format!("{} {} HTTP/1.1\r\n", method.as_str(), path);
    let explicit_host = headers.get(header::HOST).is_some();
    if !explicit_host {
        match (&parsed.port(), secure) {
            (Some(p), false) if *p != 80 => request.push_str(&format!("Host: {host}:{p}\r\n")),
            (Some(p), true) if *p != 443 => request.push_str(&format!("Host: {host}:{p}\r\n")),
            _ => request.push_str(&format!("Host: {host}\r\n")),
        }
    }
    let mut saw_length = false;
    for (name, value) in headers.iter() {
        if name == header::CONTENT_LENGTH {
            saw_length = true;
        }
        request.push_str(&format!("{name}: {value}\r\n"));
    }
    if let Some(body) = body {
        if !saw_length {
            request.push_str(&format!("content-length: {}\r\n", body.len()));
        }
    }
    request.push_str("connection: close\r\n\r\n");

    let write = async {
        conn.write_all(request.as_bytes()).await?;
        if let Some(body) = body {
            conn.write_all(body).await?;
        }
        conn.flush().await
    };
    match timeout {
        Some(timeout) => tokio::time::timeout(timeout, write)
            .await
            .map_err(|_| Error("request write timed out".to_owned()))??,
        None => write.await?,
    }

    // Read the response head.
    let mut head = Vec::new();
    let read_head = read_head(&mut conn, &mut head);
    match timeout {
        Some(timeout) => tokio::time::timeout(timeout, read_head)
            .await
            .map_err(|_| Error("response head timed out".to_owned()))??,
        None => read_head.await?,
    }

    // Any bytes beyond the head belong to the body and must not be lost.
    let split = head
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .map(|index| index + 4)
        .ok_or_else(|| Error("malformed response head".to_owned()))?;
    let body_prefix = head[split..].to_vec();

    let head_text = String::from_utf8_lossy(&head);
    let mut lines = head_text.split("\r\n");
    let status_line = lines.next().unwrap_or_default();
    let status = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|code| code.parse::<u16>().ok())
        .ok_or_else(|| Error(format!("malformed response status line: {status_line}")))?;
    let mut response_headers = header::HeaderMap::new();
    for line in lines {
        if line.is_empty() {
            break;
        }
        if let Some((name, value)) = line.split_once(':') {
            response_headers.insert(name.trim(), header::HeaderValue::from_str(value.trim())?);
        }
    }

    let chunked = response_headers
        .get(header::TRANSFER_ENCODING)
        .map(|v| v.to_ascii_lowercase().contains("chunked"))
        .unwrap_or(false);
    let length = response_headers
        .get(header::CONTENT_LENGTH)
        .and_then(|v| v.parse::<u64>().ok());
    let kind = match (chunked, length, method.as_str() == "HEAD") {
        (true, ..) => BodyKind::Chunked,
        (false, Some(length), _) => BodyKind::Length(length),
        _ => BodyKind::Eof,
    };

    Ok(Response {
        status: StatusCode(status),
        headers: response_headers,
        body: BodyReader {
            source: RawSource { prefix: body_prefix, conn },
            kind,
            done: false,
            chunk_remaining: 0,
            chunk_state: ChunkState::Size(Vec::new()),
        },
    })
}

/// Read bytes from `conn` until the end of an HTTP head (`\r\n\r\n`).
async fn read_head<S: AsyncRead + Unpin>(conn: &mut S, head: &mut Vec<u8>) -> Result<(), Error> {
    let mut buffer = [0u8; 1024];
    loop {
        if head.windows(4).any(|w| w == b"\r\n\r\n") {
            return Ok(());
        }
        let read = conn.read(&mut buffer).await?;
        if read == 0 {
            return Err(Error("connection closed before response head".to_owned()));
        }
        head.extend_from_slice(&buffer[..read]);
    }
}

enum BodyKind {
    Length(u64),
    Chunked,
    Eof,
}

enum ChunkState {
    Size(Vec<u8>),
    Data,
    Trailer(Vec<u8>),
    CrLf,
}

/// Byte source: buffered prefix bytes first, then the connection.
struct RawSource {
    prefix: Vec<u8>,
    conn: Conn,
}

impl RawSource {
    fn poll_raw(&mut self, cx: &mut Context<'_>, buf: &mut tokio::io::ReadBuf<'_>) -> Poll<std::io::Result<()>> {
        if !self.prefix.is_empty() {
            let take = self.prefix.len().min(buf.remaining());
            let data: Vec<u8> = self.prefix.drain(..take).collect();
            buf.put_slice(&data);
            return Poll::Ready(Ok(()));
        }
        Pin::new(&mut self.conn).poll_read(cx, buf)
    }
}

/// Incremental poll-based response-body reader with chunked-transfer decoding.
struct BodyReader {
    source: RawSource,
    kind: BodyKind,
    done: bool,
    chunk_remaining: u64,
    chunk_state: ChunkState,
}

impl BodyReader {
    /// Poll the next decoded chunk; `None` marks end of body.
    fn poll_chunk(&mut self, cx: &mut Context<'_>) -> Poll<Result<Option<Vec<u8>>, Error>> {
        if self.done {
            return Poll::Ready(Ok(None));
        }
        match self.kind {
            BodyKind::Length(ref mut remaining) => {
                if *remaining == 0 {
                    self.done = true;
                    return Poll::Ready(Ok(None));
                }
                let mut buffer = vec![0u8; (*remaining).min(16 * 1024) as usize];
                let mut read_buf = tokio::io::ReadBuf::new(&mut buffer);
                match self.source.poll_raw(cx, &mut read_buf) {
                    Poll::Pending => return Poll::Pending,
                    Poll::Ready(Err(error)) => return Poll::Ready(Err(error.into())),
                    Poll::Ready(Ok(())) => {}
                }
                let read = read_buf.filled().len();
                if read == 0 {
                    self.done = true;
                    return Poll::Ready(Err(Error("connection closed mid-body".to_owned())));
                }
                *remaining -= read as u64;
                if *remaining == 0 {
                    self.done = true;
                }
                Poll::Ready(Ok(Some(buffer[..read].to_vec())))
            }
            BodyKind::Eof => {
                let mut buffer = vec![0u8; 16 * 1024];
                let mut read_buf = tokio::io::ReadBuf::new(&mut buffer);
                match self.source.poll_raw(cx, &mut read_buf) {
                    Poll::Pending => return Poll::Pending,
                    Poll::Ready(Err(error)) => return Poll::Ready(Err(error.into())),
                    Poll::Ready(Ok(())) => {}
                }
                let read = read_buf.filled().len();
                if read == 0 {
                    self.done = true;
                    return Poll::Ready(Ok(None));
                }
                Poll::Ready(Ok(Some(buffer[..read].to_vec())))
            }
            BodyKind::Chunked => loop {
                match &mut self.chunk_state {
                    ChunkState::Size(line) => {
                        let mut byte = [0u8; 1];
                        let mut read_buf = tokio::io::ReadBuf::new(&mut byte);
                        match self.source.poll_raw(cx, &mut read_buf) {
                            Poll::Pending => return Poll::Pending,
                            Poll::Ready(Err(error)) => return Poll::Ready(Err(error.into())),
                            Poll::Ready(Ok(())) => {}
                        }
                        let filled = read_buf.filled().to_vec();
                        if filled.is_empty() {
                            self.done = true;
                            return Poll::Ready(Err(Error("connection closed mid-chunked-body".to_owned())));
                        }
                        for b in filled {
                            if b == b'\n' {
                                let text = String::from_utf8_lossy(line);
                                let text = text.trim_end_matches('\r');
                                let size_text = text.split(';').next().unwrap_or("").trim();
                                let size = match u64::from_str_radix(size_text, 16) {
                                    Ok(size) => size,
                                    Err(_) => {
                                        self.done = true;
                                        return Poll::Ready(Err(Error(format!("malformed chunk size: {text}"))));
                                    }
                                };
                                if size == 0 {
                                    self.chunk_state = ChunkState::Trailer(Vec::new());
                                } else {
                                    self.chunk_remaining = size;
                                    self.chunk_state = ChunkState::Data;
                                }
                                break;
                            }
                            line.push(b);
                        }
                    }
                    ChunkState::Data => {
                        if self.chunk_remaining == 0 {
                            self.chunk_state = ChunkState::CrLf;
                            continue;
                        }
                        let mut buffer = vec![0u8; self.chunk_remaining.min(16 * 1024) as usize];
                        let mut read_buf = tokio::io::ReadBuf::new(&mut buffer);
                        match self.source.poll_raw(cx, &mut read_buf) {
                            Poll::Pending => return Poll::Pending,
                            Poll::Ready(Err(error)) => return Poll::Ready(Err(error.into())),
                            Poll::Ready(Ok(())) => {}
                        }
                        let read = read_buf.filled().len();
                        if read == 0 {
                            self.done = true;
                            return Poll::Ready(Err(Error("connection closed mid-chunk".to_owned())));
                        }
                        self.chunk_remaining -= read as u64;
                        return Poll::Ready(Ok(Some(buffer[..read].to_vec())));
                    }
                    ChunkState::CrLf => {
                        // Consume the CRLF that follows each chunk's data.
                        let mut byte = [0u8; 1];
                        let mut read_buf = tokio::io::ReadBuf::new(&mut byte);
                        match self.source.poll_raw(cx, &mut read_buf) {
                            Poll::Pending => return Poll::Pending,
                            Poll::Ready(Err(error)) => return Poll::Ready(Err(error.into())),
                            Poll::Ready(Ok(())) => {}
                        }
                        let filled = read_buf.filled().to_vec();
                        if filled.is_empty() {
                            self.done = true;
                            return Poll::Ready(Ok(None));
                        }
                        if filled.contains(&b'\n') {
                            self.chunk_state = ChunkState::Size(Vec::new());
                        }
                    }
                    ChunkState::Trailer(line) => {
                        let mut byte = [0u8; 1];
                        let mut read_buf = tokio::io::ReadBuf::new(&mut byte);
                        match self.source.poll_raw(cx, &mut read_buf) {
                            Poll::Pending => return Poll::Pending,
                            Poll::Ready(Err(error)) => return Poll::Ready(Err(error.into())),
                            Poll::Ready(Ok(())) => {}
                        }
                        let filled = read_buf.filled().to_vec();
                        if filled.is_empty() {
                            self.done = true;
                            return Poll::Ready(Ok(None));
                        }
                        for b in filled {
                            if b == b'\n' {
                                if line.is_empty() {
                                    self.done = true;
                                    return Poll::Ready(Ok(None));
                                }
                                line.clear();
                            } else {
                                line.push(b);
                            }
                        }
                    }
                }
            },
        }
    }

    async fn read_to_end(&mut self) -> Result<Vec<u8>, Error> {
        let mut out = Vec::new();
        while let Some(chunk) = futures_util::future::poll_fn(|cx| self.poll_chunk(cx)).await? {
            out.extend_from_slice(&chunk);
        }
        Ok(out)
    }
}

/// A completed HTTP response.
pub struct Response {
    status: StatusCode,
    headers: header::HeaderMap,
    body: BodyReader,
}

impl Response {
    pub fn status(&self) -> StatusCode {
        self.status
    }

    pub fn headers(&self) -> &header::HeaderMap {
        &self.headers
    }

    pub fn error_for_status(self) -> Result<Response, Error> {
        if self.status.is_success() {
            Ok(self)
        } else {
            Err(Error(format!("HTTP status {}", self.status.0)))
        }
    }

    pub async fn text(mut self) -> Result<String, Error> {
        let bytes = self.body.read_to_end().await?;
        String::from_utf8(bytes).map_err(|e| Error(format!("response is not utf-8: {e}")))
    }

    pub async fn bytes(mut self) -> Result<Vec<u8>, Error> {
        self.body.read_to_end().await
    }

    pub async fn json<T: serde::de::DeserializeOwned>(self) -> Result<T, Error> {
        let text = self.text().await?;
        serde_json::from_str(&text).map_err(|e| Error(format!("failed to decode json: {e}")))
    }

    pub fn bytes_stream(self) -> ByteStream {
        ByteStream { body: self.body }
    }
}

/// Streaming body implementing `Stream<Item = Result<Vec<u8>>>`.
pub struct ByteStream {
    body: BodyReader,
}

impl Stream for ByteStream {
    type Item = Result<Vec<u8>, Error>;

    fn poll_next(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        let this = self.get_mut();
        match this.body.poll_chunk(cx) {
            Poll::Pending => Poll::Pending,
            Poll::Ready(Ok(chunk)) => Poll::Ready(chunk.map(Ok)),
            Poll::Ready(Err(error)) => Poll::Ready(Some(Err(error))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn form_encoding() {
        let mut map = std::collections::BTreeMap::new();
        map.insert("client_id", "abc");
        map.insert("scope", "a b");
        let request = Client::new().post("http://127.0.0.1:1/x").form(&map);
        let body = request.body.expect("form body set");
        assert_eq!(body, b"client_id=abc&scope=a%20b".to_vec());
    }

    #[test]
    fn method_parse() {
        assert_eq!("delete".parse::<Method>().unwrap().as_str(), "DELETE");
        assert!("bad method".parse::<Method>().is_err());
    }
}
