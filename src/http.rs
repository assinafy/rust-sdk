//! Internal HTTP helpers: envelope decoding, error mapping, and the shared
//! [`HttpClient`] used by every resource module.

use std::sync::{Arc, OnceLock};
use std::time::Duration;

use bytes::Bytes;
use reqwest::header::{ACCEPT, HeaderMap, LOCATION};
use reqwest::multipart::{Form, Part};
use reqwest::{Method, RequestBuilder, Response, StatusCode};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use url::Url;

use crate::auth::Auth;
use crate::config::BaseUrl;
use crate::error::{ApiError, Error, RateLimit, Result};
use crate::pagination::{Page, PaginationMeta, header_number};

/// Generic Assinafy response envelope: `{ status, message, data }`.
///
/// Most endpoints wrap their payload in this envelope. A handful (notably
/// document upload) return the data directly; for those we deserialize the
/// raw JSON body instead.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Envelope<T> {
    /// Echo of the HTTP status code (`0` when the body omits it).
    #[serde(default)]
    pub status: u16,
    /// Optional message (often empty on success).
    #[serde(default)]
    pub message: String,
    /// Payload — present on success; an empty array on errors with no detail.
    pub data: T,
}

/// The SDK-owned transport: TLS 1.2 or later, no redirects, no `Referer`.
pub(crate) fn transport(
    user_agent: &str,
    timeout: Duration,
    connect_timeout: Duration,
) -> reqwest::ClientBuilder {
    let builder = reqwest::Client::builder()
        .user_agent(user_agent)
        .referer(false)
        .redirect(reqwest::redirect::Policy::none())
        .timeout(timeout)
        .connect_timeout(connect_timeout);
    // The API rejects TLS 1.0 and 1.1; never offer them.
    #[cfg(any(feature = "rustls-tls", feature = "native-tls"))]
    let builder = builder.tls_version_min(reqwest::tls::Version::TLS_1_2);
    builder
}

/// The transport for OAuth token and revocation requests, whatever
/// [`ClientBuilder::http_client`](crate::ClientBuilder::http_client)
/// supplied. They carry single-use secrets, so on top of never following a
/// redirect it never resends a request — not even the HTTP/2 refusals reqwest
/// otherwise retries by default.
fn single_send_client(
    user_agent: &str,
    timeout: Duration,
    connect_timeout: Duration,
) -> reqwest::ClientBuilder {
    transport(user_agent, timeout, connect_timeout).retry(reqwest::retry::never())
}

#[derive(Clone)]
pub(crate) struct HttpClient {
    inner: reqwest::Client,
    /// Credential-free single-send transport, built on first isolated request
    /// and shared by clones.
    single_send: Arc<OnceLock<reqwest::Client>>,
    timeout: Duration,
    connect_timeout: Duration,
    base: Arc<Url>,
    auth: Arc<Auth>,
    user_agent: Arc<String>,
    restrict_custom_transport_auth: bool,
}

impl std::fmt::Debug for HttpClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HttpClient")
            .field("base_url", &self.base)
            .field("auth", &self.auth)
            .finish_non_exhaustive()
    }
}

impl HttpClient {
    pub(crate) fn new(
        client: reqwest::Client,
        base: BaseUrl,
        auth: Auth,
        user_agent: String,
        timeout: Duration,
        connect_timeout: Duration,
        restrict_custom_transport_auth: bool,
    ) -> Self {
        HttpClient {
            inner: client,
            single_send: Arc::default(),
            timeout,
            connect_timeout,
            base: Arc::new(base.as_url()),
            auth: Arc::new(auth),
            user_agent: Arc::new(user_agent),
            restrict_custom_transport_auth,
        }
    }

    pub(crate) fn base_url(&self) -> &Url {
        &self.base
    }

    pub(crate) fn auth(&self) -> &Auth {
        &self.auth
    }

    pub(crate) fn with_auth(&self, auth: Auth) -> Self {
        HttpClient {
            auth: Arc::new(auth),
            ..self.clone()
        }
    }

    /// Build a relative URL by joining `path` to the base URL.
    ///
    /// Reject URL syntax and dot segments so caller-supplied resource IDs
    /// cannot replace the intended endpoint path, query, or fragment.
    pub(crate) fn url(&self, path: &str) -> Result<Url> {
        let has_unsafe_byte = path.bytes().any(|byte| {
            !byte.is_ascii_alphanumeric() && !matches!(byte, b'/' | b'-' | b'_' | b'.' | b'~')
        });
        let has_dot_segment = path.split('/').any(|segment| matches!(segment, "." | ".."));
        if path.is_empty()
            || path.starts_with('/')
            || path.contains("//")
            || has_unsafe_byte
            || has_dot_segment
        {
            return Err(Error::Config(
                "request path contains unsafe URL syntax or path segments".into(),
            ));
        }
        let url = self.base.join(path)?;
        if !same_origin(&url, &self.base) || !url.path().starts_with(self.base.path()) {
            return Err(Error::Config(
                "request path escaped the configured API base URL".into(),
            ));
        }
        Ok(url)
    }

    /// Build a route from validated static and opaque-ID path segments.
    pub(crate) fn path(&self, segments: &[&str]) -> Result<String> {
        let valid = !segments.is_empty()
            && segments.iter().all(|segment| {
                !segment.is_empty()
                    && segment.bytes().all(|byte| {
                        byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~')
                    })
                    && !matches!(*segment, "." | "..")
            });
        if !valid {
            return Err(Error::Config(
                "request path segment is empty, unsafe, or contains reserved URL syntax".into(),
            ));
        }
        Ok(segments.join("/"))
    }

    /// Build the URL of an RFC 8615 `.well-known` document at the API
    /// origin's root.
    ///
    /// These documents are defined at the origin, not under the versioned API
    /// base path, so [`url`](Self::url) — which joins relative to the base and
    /// refuses to leave it — cannot reach them.
    pub(crate) fn well_known_url(&self, name: &str) -> Result<Url> {
        let valid = !name.is_empty()
            && name
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
            && !matches!(name, "." | "..");
        if !valid {
            return Err(Error::Config(
                "`.well-known` document name is empty or contains unsafe URL syntax".into(),
            ));
        }
        let url = self.base.join(&format!("/.well-known/{name}"))?;
        if !same_origin(&url, &self.base) {
            return Err(Error::Config(
                "`.well-known` document escaped the configured API origin".into(),
            ));
        }
        Ok(url)
    }

    /// Build an unauthenticated request against an absolute URL.
    ///
    /// OAuth discovery spans two hosts — this API and the authorization
    /// server that issues tokens for it — so the target is not always
    /// relative to the configured base URL. No credential is ever applied:
    /// the authorization server is a separate origin and must not receive
    /// this client's API key.
    pub(crate) fn request_absolute_public(
        &self,
        method: Method,
        url: Url,
    ) -> Result<RequestBuilder> {
        self.validate_target(&url)?;
        Ok(self.unauthenticated(self.single_send_transport()?, method, url))
    }

    /// Validate a URL outside the configured routes. Loopback HTTP is only
    /// acceptable when the client itself talks to loopback HTTP: an HTTPS
    /// client never downgrades.
    fn validate_target(&self, url: &Url) -> Result<()> {
        crate::config::validate_https_url(url)?;
        if url.scheme() == "http" && self.base.scheme() == "https" {
            return Err(Error::Config(
                "an HTTPS client must not follow a URL to plain HTTP".into(),
            ));
        }
        Ok(())
    }

    pub(crate) fn request(&self, method: Method, path: &str) -> Result<RequestBuilder> {
        if self.restrict_custom_transport_auth && !self.auth.is_none() {
            return Err(Error::Config(
                "custom HTTP clients cannot be used with credentials because their redirect policy cannot be verified"
                    .into(),
            ));
        }
        Ok(self.auth.apply(self.request_public(method, path)?))
    }

    /// Build a request for a signer-facing route (OpenAPI `signerAccessCode`
    /// security).
    ///
    /// Only a non-empty [`Auth::AccessCode`] is accepted, and it is the only
    /// credential sent: an API key or user token never reaches these routes.
    pub(crate) fn request_signer(&self, method: Method, path: &str) -> Result<RequestBuilder> {
        match self.auth.as_ref() {
            Auth::AccessCode(code) if !code.trim().is_empty() => self.request(method, path),
            Auth::AccessCode(_) => Err(Error::Validation(
                "the signer access code must not be empty".into(),
            )),
            _ => Err(Error::Config(
                "signer endpoints require a signer access code (Auth::AccessCode)".into(),
            )),
        }
    }

    /// Build a request that must carry a workspace credential (API key or user
    /// token), for routes the API also opens to signer access codes.
    pub(crate) fn request_workspace(&self, method: Method, path: &str) -> Result<RequestBuilder> {
        match self.auth.as_ref() {
            Auth::AccessCode(_) | Auth::None => Err(Error::Config(
                "this method requires a workspace credential (API key or access token)".into(),
            )),
            _ => self.request(method, path),
        }
    }

    /// Build a request without applying the client's configured credential.
    ///
    /// This is reserved for operations whose OpenAPI definition explicitly
    /// declares `security: []`.
    pub(crate) fn request_public(&self, method: Method, path: &str) -> Result<RequestBuilder> {
        Ok(self.unauthenticated(&self.inner, method, self.url(path)?))
    }

    /// Send single-use secrets without credentials, redirects or retries,
    /// independently of any caller-supplied transport.
    pub(crate) fn request_single_send_public(
        &self,
        method: Method,
        path: &str,
    ) -> Result<RequestBuilder> {
        let url = self.url(path)?;
        Ok(self.unauthenticated(self.single_send_transport()?, method, url))
    }

    fn single_send_transport(&self) -> Result<&reqwest::Client> {
        let client = match self.single_send.get() {
            Some(client) => client,
            None => {
                let built =
                    single_send_client(&self.user_agent, self.timeout, self.connect_timeout)
                        .build()
                        .map_err(|e| Error::Config(format!("failed to build http client: {e}")))?;
                self.single_send.get_or_init(|| built)
            }
        };
        Ok(client)
    }

    fn unauthenticated(
        &self,
        client: &reqwest::Client,
        method: Method,
        url: Url,
    ) -> RequestBuilder {
        client
            .request(method, url)
            .header(ACCEPT, "application/json")
            .header(reqwest::header::USER_AGENT, self.user_agent.as_str())
    }

    /// Perform a request, decode the JSON envelope, and return the `data`.
    pub(crate) async fn send_envelope<T: DeserializeOwned>(
        &self,
        req: RequestBuilder,
    ) -> Result<T> {
        let res = req.send().await?;
        let (status, headers, body) = take_response(res).await?;
        decode_envelope::<T>(status, &headers, &body)
    }

    /// Perform a request and decode either the standard Assinafy envelope or a
    /// direct JSON payload. A few endpoints, including document upload and some
    /// signer-facing routes, have historically returned the resource directly.
    pub(crate) async fn send_data<T: DeserializeOwned>(&self, req: RequestBuilder) -> Result<T> {
        let res = req.send().await?;
        let (status, headers, body) = take_response(res).await?;
        decode_data::<T>(status, &headers, &body)
    }

    /// Perform a request that returns an envelope wrapping a list, and combine
    /// the decoded items with paging metadata pulled from response headers.
    pub(crate) async fn send_paged<T: DeserializeOwned>(
        &self,
        req: RequestBuilder,
    ) -> Result<Page<T>> {
        let res = req.send().await?;
        let (status, headers, body) = take_response(res).await?;
        let data = decode_envelope::<Vec<T>>(status, &headers, &body)?;
        let meta = PaginationMeta::from_headers(&headers);
        Ok(Page { data, meta })
    }

    /// Perform a request and return the raw response body bytes plus the
    /// response headers (e.g. for downloading PDF artifacts). Errors are still
    /// decoded from any JSON envelope the server returns on failure.
    async fn send_bytes(
        &self,
        req: RequestBuilder,
        authenticate_same_origin_redirects: bool,
    ) -> Result<(bytes::Bytes, HeaderMap)> {
        let mut res = req.send().await?;
        for _ in 0..10 {
            if !res.status().is_redirection() {
                break;
            }
            let Some(location) = res.headers().get(LOCATION).and_then(|v| v.to_str().ok()) else {
                break;
            };
            let target = res.url().join(location)?;
            // Signed artifact URLs may carry a query, but must still use a
            // safe transport and must not contain embedded credentials.
            let mut destination = target.clone();
            destination.set_query(None);
            self.validate_target(&destination)?;
            // A caller's transport may add default credentials or cookies.
            // A different origin must use a clean SDK-owned transport.
            let transport =
                if authenticate_same_origin_redirects && same_origin(&target, &self.base) {
                    &self.inner
                } else {
                    self.single_send_transport()?
                };
            let mut redirect = transport
                .get(target.clone())
                .header(ACCEPT, "application/octet-stream")
                .header(reqwest::header::USER_AGENT, self.user_agent.as_str());
            if authenticate_same_origin_redirects && same_origin(&target, &self.base) {
                redirect = self.auth.apply(redirect);
            }
            res = redirect.send().await?;
        }
        if res.status().is_redirection() {
            return Err(Error::UnexpectedResponse(
                "download exceeded 10 redirects or returned an invalid redirect".into(),
            ));
        }
        let (status, headers, body) = take_response(res).await?;
        ensure_success(status, Some(&headers), &body)?;
        Ok((body, headers))
    }

    /// Perform a request that returns a binary artifact, and return its bytes
    /// alongside the response `Content-Type` (defaulting to
    /// `application/octet-stream` when the header is absent).
    pub(crate) async fn send_download(
        &self,
        req: RequestBuilder,
    ) -> Result<(bytes::Bytes, String)> {
        let (bytes, headers) = self.send_bytes(req, true).await?;
        Ok((bytes, content_type_of(&headers)))
    }

    /// Perform an unauthenticated binary request without adding credentials on
    /// redirects, including redirects back to the configured API origin.
    pub(crate) async fn send_public_download(
        &self,
        req: RequestBuilder,
    ) -> Result<(bytes::Bytes, String)> {
        let (bytes, headers) = self.send_bytes(req, false).await?;
        Ok((bytes, content_type_of(&headers)))
    }

    /// Perform a request expected to return no meaningful body. Tolerates both
    /// an empty `204` response and a `200` envelope (`{ status, message, data }`)
    /// whose payload is discarded.
    pub(crate) async fn send_no_content(&self, req: RequestBuilder) -> Result<()> {
        let res = req.send().await?;
        let (status, headers, body) = take_response(res).await?;
        ensure_success(status, Some(&headers), &body)
    }
}

fn same_origin(left: &Url, right: &Url) -> bool {
    left.scheme() == right.scheme()
        && left.host_str() == right.host_str()
        && left.port_or_known_default() == right.port_or_known_default()
}

/// Returns `Ok(())` for 2xx responses, otherwise maps the body into an
/// [`Error::Api`]. Centralises the success check shared by every send path.
fn ensure_success(status: StatusCode, headers: Option<&HeaderMap>, body: &[u8]) -> Result<()> {
    if status.is_success() {
        Ok(())
    } else {
        Err(map_error(status, headers, body))
    }
}

/// Seconds to wait before retrying: `Retry-After`, which the API sends with
/// `429 Too Many Requests`, or for a 429 without it `X-Rate-Limit-Reset`
/// (which otherwise only says when the window restarts).
fn retry_after_from(status: StatusCode, headers: &HeaderMap) -> Option<u64> {
    header_number(headers, "retry-after").or_else(|| {
        (status == StatusCode::TOO_MANY_REQUESTS)
            .then(|| header_number(headers, "x-rate-limit-reset"))
            .flatten()
    })
}

/// The `X-Rate-Limit-*` window, when the response reported one.
fn rate_limit_from(headers: &HeaderMap) -> Option<RateLimit> {
    let limit = header_number(headers, "x-rate-limit-limit");
    let remaining = header_number(headers, "x-rate-limit-remaining");
    let reset = header_number(headers, "x-rate-limit-reset");
    (limit.is_some() || remaining.is_some() || reset.is_some()).then(|| RateLimit {
        limit: limit.unwrap_or_default(),
        remaining: remaining.unwrap_or_default(),
        reset: reset.unwrap_or_default(),
    })
}

/// Reads the scopes named by a `WWW-Authenticate: Bearer
/// error="insufficient_scope", scope="…"` challenge (RFC 6750 §3), which the
/// API sends when an OAuth token lacks the scope an endpoint requires.
fn insufficient_scope_from(headers: Option<&HeaderMap>) -> Option<String> {
    let challenge = headers?
        .get(reqwest::header::WWW_AUTHENTICATE)?
        .to_str()
        .ok()?;
    let (mut error, mut scope) = (None, None);
    // Split on the commas between parameters, not those inside quoted values.
    let mut quoted = false;
    let params = challenge.split(|c| {
        quoted ^= c == '"';
        c == ',' && !quoted
    });
    for param in params {
        let Some((name, value)) = param.split_once('=') else {
            continue;
        };
        // The first parameter follows the `Bearer` scheme name.
        let name = name.trim().rsplit(' ').next().unwrap_or_default();
        let value = value.trim().trim_matches('"');
        match name {
            "error" => error = Some(value),
            "scope" => scope = Some(value),
            _ => {}
        }
    }
    (error == Some("insufficient_scope")).then(|| scope.unwrap_or_default().to_owned())
}

/// Extracts the response `Content-Type`, falling back to
/// `application/octet-stream` when absent or non-UTF-8.
fn content_type_of(headers: &HeaderMap) -> String {
    headers
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("application/octet-stream")
        .to_owned()
}

async fn take_response(res: Response) -> Result<(StatusCode, HeaderMap, bytes::Bytes)> {
    let status = res.status();
    let headers = res.headers().clone();
    let body = res.bytes().await?;
    Ok((status, headers, body))
}

fn decode_envelope<T: DeserializeOwned>(
    status: StatusCode,
    headers: &HeaderMap,
    body: &[u8],
) -> Result<T> {
    ensure_success(status, Some(headers), body)?;
    if body.is_empty() {
        // Some PUT endpoints respond 200 with no body; only types that
        // accept `()` survive this branch.
        return serde_json::from_str("null").map_err(Error::from);
    }
    let envelope: Envelope<T> = serde_json::from_slice(body)
        .map_err(|e| unexpected_decode_error("envelope", e, body.len()))?;
    Ok(envelope.data)
}

fn decode_data<T: DeserializeOwned>(
    status: StatusCode,
    headers: &HeaderMap,
    body: &[u8],
) -> Result<T> {
    match decode_envelope(status, headers, body) {
        Ok(data) => Ok(data),
        Err(Error::UnexpectedResponse(_)) if status.is_success() => serde_json::from_slice(body)
            .map_err(|e| unexpected_decode_error("response body", e, body.len())),
        Err(err) => Err(err),
    }
}

fn unexpected_decode_error(context: &str, error: serde_json::Error, body_len: usize) -> Error {
    Error::UnexpectedResponse(format!(
        "failed to decode {context}: {:?} at line {}, column {}; body length: {body_len} bytes",
        error.classify(),
        error.line(),
        error.column(),
    ))
}

fn map_error(status: StatusCode, headers: Option<&HeaderMap>, body: &[u8]) -> Error {
    let insufficient_scope = insufficient_scope_from(headers);
    let (message, data) = match serde_json::from_slice::<serde_json::Value>(body) {
        Ok(serde_json::Value::Object(mut map)) => {
            // The OAuth endpoints answer with RFC 6749 §5.2's flat
            // `{error, error_description}` instead of this API's envelope, so
            // there is no `message` to read; use the description, falling
            // back to the bare error code.
            let message = map
                .get("message")
                .or_else(|| map.get("error_description"))
                .or_else(|| map.get("error"))
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_owned();
            let data = match map.remove("data") {
                Some(mut data) => {
                    map.remove("status");
                    map.remove("message");
                    if !map.is_empty() {
                        // Refusal codes, field errors and credit ceilings live
                        // beside data, including when data is null.
                        let mut details = match data {
                            serde_json::Value::Object(details) => details,
                            serde_json::Value::Null => serde_json::Map::new(),
                            value => serde_json::Map::from_iter([("data".into(), value)]),
                        };
                        details.extend(map);
                        data = serde_json::Value::Object(details);
                    }
                    data
                }
                None => serde_json::Value::Object(map),
            };
            (message, data)
        }
        _ => (
            format!("non-JSON error response; body length: {} bytes", body.len()),
            serde_json::Value::Null,
        ),
    };
    Error::Api(ApiError {
        status: status.as_u16(),
        message,
        data,
        retry_after: headers.and_then(|h| retry_after_from(status, h)),
        rate_limit: headers.and_then(rate_limit_from),
        insufficient_scope,
    })
}

/// Document and template source files: PDF (the default), DOC, DOCX, ODT.
pub(crate) const DOCUMENT_TYPES: &[(&str, &str)] = &[
    ("pdf", "application/pdf"),
    ("doc", "application/msword"),
    (
        "docx",
        "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
    ),
    ("odt", "application/vnd.oasis.opendocument.text"),
];

/// Logo images: PNG (the default), JPEG or WebP.
pub(crate) const IMAGE_TYPES: &[(&str, &str)] = &[
    ("png", "image/png"),
    ("jpg", "image/jpeg"),
    ("jpeg", "image/jpeg"),
    ("webp", "image/webp"),
];

/// The single multipart `file` part shared by the upload request types.
///
/// The MIME type comes from the file name's extension when it belongs to the
/// upload's family (`types`), and otherwise from the family's first entry;
/// `content_type` on the public types overrides it.
pub(crate) struct FilePart {
    filename: String,
    pub(crate) mime: String,
    bytes: Bytes,
}

impl FilePart {
    pub(crate) fn new(filename: String, bytes: Bytes, types: &[(&str, &str)]) -> Self {
        let extension = filename
            .rsplit_once('.')
            .map(|(_, ext)| ext.to_ascii_lowercase());
        let mime = types
            .iter()
            .find(|(ext, _)| extension.as_deref() == Some(*ext))
            .unwrap_or(&types[0])
            .1;
        FilePart {
            filename,
            mime: mime.to_owned(),
            bytes,
        }
    }

    pub(crate) async fn read(path: &std::path::Path, types: &[(&str, &str)]) -> Result<Self> {
        let filename = path
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or_else(|| Error::Config(format!("invalid filename: {}", path.display())))?
            .to_owned();
        let bytes = tokio::fs::read(path).await?;
        Ok(FilePart::new(filename, bytes.into(), types))
    }

    pub(crate) fn into_form(self) -> Result<Form> {
        let part = Part::stream(self.bytes)
            .file_name(self.filename)
            .mime_str(&self.mime)
            .map_err(|e| Error::Config(format!("invalid mime `{}`: {e}", self.mime)))?;
        Ok(Form::new().part("file", part))
    }
}

#[cfg(test)]
mod tests {

    use super::*;

    #[test]
    fn file_part_mime_follows_the_extension_within_its_family() {
        let mime = |name: &str, types| FilePart::new(name.into(), Default::default(), types).mime;
        assert_eq!(mime("contract.PDF", DOCUMENT_TYPES), "application/pdf");
        assert_eq!(mime("contract.doc", DOCUMENT_TYPES), "application/msword");
        assert!(mime("contract.docx", DOCUMENT_TYPES).ends_with("wordprocessingml.document"));
        assert_eq!(
            mime("contract.odt", DOCUMENT_TYPES),
            "application/vnd.oasis.opendocument.text"
        );
        assert_eq!(mime("contract.jpg", DOCUMENT_TYPES), "application/pdf");
        assert_eq!(mime("contract", DOCUMENT_TYPES), "application/pdf");
        assert_eq!(mime("logo.jpeg", IMAGE_TYPES), "image/jpeg");
        assert_eq!(mime("logo.JPG", IMAGE_TYPES), "image/jpeg");
        assert_eq!(mime("logo.webp", IMAGE_TYPES), "image/webp");
        assert_eq!(mime("logo.pdf", IMAGE_TYPES), "image/png");
        assert_eq!(mime("archive.tar.gz", IMAGE_TYPES), "image/png");
    }

    // `map_error` is private, so its route-miss vs resource-miss merge logic
    // (the behavior `ApiError::data`'s doc comment promises) can only be
    // exercised from an inline test, not from tests/unit.rs.

    #[test]
    fn map_error_keeps_whole_body_for_route_miss_shape() {
        let body = "{\"name\":\"Not Found\",\"message\":\"P\u{e1}gina n\u{e3}o encontrada.\",\"code\":0,\"status\":404}"
            .as_bytes();
        let Error::Api(err) = map_error(StatusCode::NOT_FOUND, None, body) else {
            panic!("expected Error::Api");
        };
        assert_eq!(err.status, 404);
        assert_eq!(err.data["name"], "Not Found");
        assert_eq!(err.data["code"], 0);
    }

    #[test]
    fn map_error_extracts_data_for_resource_miss_shape() {
        let body = br#"{"status":404,"message":"Signer not found","data":{"field":"id"}}"#;
        let Error::Api(err) = map_error(StatusCode::NOT_FOUND, None, body) else {
            panic!("expected Error::Api");
        };
        assert_eq!(err.status, 404);
        assert_eq!(err.message, "Signer not found");
        assert_eq!(err.data, serde_json::json!({"field": "id"}));
    }

    #[test]
    fn error_details_survive_null_object_and_legacy_data() {
        for data in [
            serde_json::Value::Null,
            serde_json::json!({"hint": "read again"}),
            serde_json::json!(["legacy"]),
        ] {
            let body = serde_json::json!({
                "status": 200, "message": "Credit ceiling exceeded", "data": data,
                "code": "CreditCeilingExceeded", "total_credits": 2.0,
                "max_total_credits": 1.0,
                "errors": [{"field": null, "code": "Invalid", "message": "Invalid request"}]
            });
            let error = map_error(
                StatusCode::CONFLICT,
                None,
                &serde_json::to_vec(&body).unwrap(),
            );
            assert_eq!(error.status(), Some(409));
            assert_eq!(error.code(), Some("CreditCeilingExceeded"));
            let api = error.api().unwrap();
            assert_eq!(
                api.field_errors().unwrap()[0]["field"],
                serde_json::Value::Null
            );
            assert_eq!(api.data["total_credits"], 2.0);
            assert_eq!(api.data["max_total_credits"], 1.0);
            if data.is_object() {
                assert_eq!(api.data["hint"], data["hint"]);
            } else if data.is_array() {
                assert_eq!(api.data["data"], data);
            }
        }
    }

    #[test]
    fn non_json_errors_do_not_echo_secrets() {
        let error = map_error(StatusCode::BAD_GATEWAY, None, b"sentinel-proxy-secret");
        assert_eq!(error.status(), Some(502));
        assert!(!format!("{error} {error:?}").contains("sentinel-proxy-secret"));
        assert!(error.to_string().contains("body length: 21 bytes"));
    }

    #[test]
    fn map_error_exposes_rate_limit_headers_and_retry_after() {
        let headers = |pairs: &[(&'static str, &'static str)]| {
            let mut headers = HeaderMap::new();
            for (name, value) in pairs {
                headers.insert(*name, value.parse().unwrap());
            }
            headers
        };
        let limited = headers(&[
            ("x-rate-limit-limit", "120"),
            ("x-rate-limit-remaining", "0"),
            ("x-rate-limit-reset", "37"),
            ("retry-after", "30"),
        ]);
        let body = br#"{"status":429,"message":"Too Many Requests","data":null}"#;
        let error = map_error(StatusCode::TOO_MANY_REQUESTS, Some(&limited), body);
        assert!(error.is_rate_limited());
        assert_eq!(error.retry_after(), Some(30));
        assert_eq!(
            error.rate_limit(),
            Some(RateLimit {
                limit: 120,
                remaining: 0,
                reset: 37
            })
        );

        // A 429 without Retry-After waits for the window to reset.
        let reset_only = headers(&[("x-rate-limit-reset", "12")]);
        let error = map_error(StatusCode::TOO_MANY_REQUESTS, Some(&reset_only), body);
        assert_eq!(error.retry_after(), Some(12));

        // Every limited response carries the window headers; they are not a
        // retry hint for other failures.
        let error = map_error(StatusCode::BAD_REQUEST, Some(&reset_only), b"{}");
        assert_eq!(error.retry_after(), None);
        assert_eq!(error.rate_limit().map(|window| window.reset), Some(12));
        assert_eq!(
            map_error(StatusCode::BAD_REQUEST, None, b"{}").rate_limit(),
            None
        );
    }

    #[test]
    fn map_error_reads_the_scopes_an_insufficient_scope_challenge_names() {
        let body = br#"{"status":403,"message":"You are not allowed to perform this action.","data":null}"#;
        let with = |challenge: &str| {
            let mut headers = HeaderMap::new();
            headers.insert(
                reqwest::header::WWW_AUTHENTICATE,
                challenge.parse().unwrap(),
            );
            map_error(StatusCode::FORBIDDEN, Some(&headers), body)
        };

        let error = with(
            r#"Bearer error="insufficient_scope", scope="documents:write", resource_metadata="https://api.assinafy.com.br/.well-known/oauth-protected-resource""#,
        );
        assert_eq!(error.status(), Some(403));
        assert_eq!(error.insufficient_scope(), Some("documents:write"));
        // A comma inside a quoted value does not split the parameters.
        let error = with(
            r#"Bearer error="insufficient_scope", error_description="needs a, b", scope="documents:write templates:read""#,
        );
        assert_eq!(
            error.insufficient_scope(),
            Some("documents:write templates:read")
        );
        // Any other 403 carries no scope to reconnect with.
        assert_eq!(
            with(r#"Bearer error="invalid_token""#).insufficient_scope(),
            None
        );
        assert_eq!(
            map_error(StatusCode::FORBIDDEN, None, body).insufficient_scope(),
            None
        );
    }

    #[test]
    fn public_request_omits_every_configured_credential() {
        let base = BaseUrl::custom("https://api.example.invalid/v1").unwrap();
        let credentials = [
            Auth::ApiKey("placeholder-api-key".into()),
            Auth::Bearer("placeholder-bearer".into()),
            Auth::AccessToken("placeholder-access-token".into()),
            Auth::AccessCode("placeholder-access-code".into()),
        ];

        for auth in credentials {
            let http = HttpClient::new(
                reqwest::Client::new(),
                base.clone(),
                auth,
                "assinafy-test".into(),
                Duration::ZERO,
                Duration::ZERO,
                false,
            );
            let request = http
                .request_public(Method::GET, "public/documents/document-id")
                .unwrap()
                .build()
                .unwrap();

            assert!(!request.headers().contains_key("x-api-key"));
            assert!(
                !request
                    .headers()
                    .contains_key(reqwest::header::AUTHORIZATION)
            );
            assert!(request.url().query().is_none());
        }
    }

    #[test]
    fn https_clients_never_follow_loopback_http_targets() {
        let client = |base: &str| {
            HttpClient::new(
                reqwest::Client::new(),
                BaseUrl::custom(base).unwrap(),
                Auth::None,
                "assinafy-test".into(),
                Duration::ZERO,
                Duration::ZERO,
                false,
            )
        };
        let loopback = Url::parse("http://127.0.0.1:9/artifact").unwrap();
        let https = client("https://api.example.invalid/v1");
        assert!(matches!(
            https.validate_target(&loopback),
            Err(Error::Config(_))
        ));
        assert!(
            https
                .validate_target(&Url::parse("https://cdn.example.invalid/a").unwrap())
                .is_ok()
        );
        assert!(
            client("http://127.0.0.1:8/v1")
                .validate_target(&loopback)
                .is_ok()
        );
    }

    #[test]
    fn request_paths_cannot_retarget_the_api_url() {
        let http = HttpClient::new(
            reqwest::Client::new(),
            BaseUrl::custom("https://api.example.invalid/v1").unwrap(),
            Auth::None,
            "assinafy-test".into(),
            Duration::ZERO,
            Duration::ZERO,
            false,
        );

        for path in [
            "documents/../users/self",
            "documents/%2e%2e/users/self",
            "documents/id?access-token=secret",
            "documents/id#fragment",
            "documents\\..\\users\\self",
            "documents/\t../users/self",
            "documents/\n../users/self",
            "/users/self",
            "documents//users/self",
        ] {
            assert!(
                matches!(http.url(path), Err(Error::Config(_))),
                "accepted unsafe path {path:?}"
            );
        }
        assert_eq!(
            http.url("accounts/account-id/documents/document-id")
                .unwrap()
                .as_str(),
            "https://api.example.invalid/v1/accounts/account-id/documents/document-id"
        );
    }

    #[test]
    fn resource_path_segments_cannot_change_route_shape() {
        let http = HttpClient::new(
            reqwest::Client::new(),
            BaseUrl::custom("https://api.example.invalid/v1").unwrap(),
            Auth::None,
            "assinafy-test".into(),
            Duration::ZERO,
            Duration::ZERO,
            false,
        );

        assert_eq!(
            http.path(&["accounts", "account-id.v2~draft", "logo"])
                .unwrap(),
            "accounts/account-id.v2~draft/logo"
        );
        for account_id in [
            "",
            "victim/logo",
            "..",
            "victim?force=true",
            "victim#fragment",
            "victim%2flogo",
            "victim account",
        ] {
            assert!(
                matches!(http.path(&["accounts", account_id]), Err(Error::Config(_))),
                "accepted unsafe account id {account_id:?}"
            );
        }
    }

    #[test]
    fn malformed_success_responses_do_not_expose_response_bodies() {
        const SECRET: &str = "sentinel-response-secret";
        let headers = HeaderMap::new();
        let envelope = format!(
            r#"{{"status":200,"message":"","data":{{"access_token":"{SECRET}","expires_in":"soon"}}}}"#
        );
        let direct = format!(r#"{{"access_token":"{SECRET}","expires_in":"soon"}}"#);

        let errors = [
            decode_envelope::<crate::models::TokenResponse>(
                StatusCode::OK,
                &headers,
                envelope.as_bytes(),
            )
            .unwrap_err(),
            decode_data::<crate::models::TokenResponse>(
                StatusCode::OK,
                &headers,
                direct.as_bytes(),
            )
            .unwrap_err(),
        ];

        for error in errors {
            let rendered = format!("{error} {error:?}");
            assert!(!rendered.contains(SECRET));
            assert!(rendered.contains("body length:"));
        }

        let invalid_value = format!(r#"{{"status":200,"message":"","data":"{SECRET}"}}"#);
        let error = decode_envelope::<bool>(StatusCode::OK, &headers, invalid_value.as_bytes())
            .unwrap_err();
        assert!(!format!("{error} {error:?}").contains(SECRET));
    }

    #[tokio::test]
    async fn a_refused_http2_token_request_is_not_resent() {
        use std::io::{Read, Write};
        use std::sync::atomic::{AtomicUsize, Ordering};

        // A bare HTTP/2 server that answers every request stream with
        // RST_STREAM(REFUSED_STREAM), a refusal reqwest retries by default.
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let requests = Arc::new(AtomicUsize::new(0));
        let seen = requests.clone();
        std::thread::spawn(move || -> std::io::Result<()> {
            let (mut stream, _) = listener.accept()?;
            stream.read_exact(&mut [0; 24])?; // client connection preface
            stream.write_all(&[0, 0, 0, 4, 0, 0, 0, 0, 0])?; // empty SETTINGS
            let mut header = [0; 9];
            loop {
                stream.read_exact(&mut header)?;
                let length = u32::from_be_bytes([0, header[0], header[1], header[2]]);
                std::io::copy(&mut (&mut stream).take(length.into()), &mut std::io::sink())?;
                match header[3] {
                    // SETTINGS: acknowledge the client's.
                    4 if header[4] & 1 == 0 => stream.write_all(&[0, 0, 0, 4, 1, 0, 0, 0, 0])?,
                    // HEADERS: a request. Refuse its stream.
                    1 => {
                        seen.fetch_add(1, Ordering::SeqCst);
                        stream
                            .write_all(&[&[0, 0, 4, 3, 0], &header[5..], &[0, 0, 0, 7]].concat())?;
                    }
                    _ => {}
                }
            }
        });

        let timeout = Duration::from_secs(5);
        let http = HttpClient::new(
            reqwest::Client::new(),
            BaseUrl::custom(format!("http://{address}/v1")).unwrap(),
            Auth::None,
            "assinafy-test".into(),
            timeout,
            timeout,
            false,
        );
        // The single-send OAuth transport, speaking HTTP/2 without TLS.
        let single_send = single_send_client("assinafy-test", timeout, timeout)
            .http2_prior_knowledge()
            .build()
            .unwrap();
        http.single_send.set(single_send).unwrap();
        let refresh =
            crate::resources::TokenRequest::refresh_token("client-id", "sentinel-refresh");
        assert!(matches!(
            crate::resources::OAuthApi::new(&http).token(&refresh).await,
            Err(Error::Http(_))
        ));
        // Each refusal was sent before `token` could return: the count is final.
        assert_eq!(requests.load(Ordering::SeqCst), 1);
    }
}
