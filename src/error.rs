//! Error types returned by the SDK.

use serde::{Deserialize, Serialize};

/// Convenience alias for results returned by this crate.
pub type Result<T> = std::result::Result<T, Error>;

/// The error type for all SDK operations.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// Invalid configuration (e.g. missing credentials, malformed base URL).
    #[error("invalid configuration: {0}")]
    Config(String),

    /// The underlying HTTP transport produced an error.
    #[error("http transport error: {0}")]
    Http(#[source] reqwest::Error),

    /// Failed to serialize or deserialize JSON.
    #[error("serialization error: {0}")]
    Serde(#[from] serde_json::Error),

    /// Failed to build a multipart request from a local file.
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),

    /// Failed to construct a URL.
    #[error("url error: {0}")]
    Url(#[from] url::ParseError),

    /// The server returned a non-2xx response.
    #[error("api error: {0}")]
    Api(#[from] ApiError),

    /// The server returned an unexpected payload that could not be decoded.
    #[error("unexpected response: {0}")]
    UnexpectedResponse(String),

    /// A request was rejected locally because the API could never accept it.
    #[error("invalid request: {0}")]
    Validation(String),
}

impl From<reqwest::Error> for Error {
    fn from(error: reqwest::Error) -> Self {
        // Reqwest attaches the request URL to transport and body-read errors.
        // Access-token authentication is carried in that URL's query string,
        // so retaining it would expose credentials through Display/Debug logs.
        Error::Http(error.without_url())
    }
}

impl Error {
    /// Returns the HTTP status of an API error, if available.
    pub fn status(&self) -> Option<u16> {
        match self {
            Error::Api(e) => Some(e.status),
            Error::Http(e) => e.status().map(|s| s.as_u16()),
            _ => None,
        }
    }

    /// Returns the [`ApiError`] payload if this is an [`Error::Api`].
    pub fn api(&self) -> Option<&ApiError> {
        match self {
            Error::Api(e) => Some(e),
            _ => None,
        }
    }

    /// Returns `true` if this is an API error with HTTP status `429 Too Many
    /// Requests`. The Assinafy API rate-limits requests (see the
    /// `X-Rate-Limit-*` response headers); use [`retry_after`](Error::retry_after)
    /// to learn how long to wait before retrying.
    pub fn is_rate_limited(&self) -> bool {
        self.status() == Some(429)
    }

    /// Returns the number of seconds to wait before retrying: the
    /// `Retry-After` header of a failed response, or — for a `429` without
    /// it — `X-Rate-Limit-Reset`.
    pub fn retry_after(&self) -> Option<u64> {
        self.api().and_then(|e| e.retry_after)
    }

    /// Returns the RFC 6749 §5.2 error code when an OAuth endpoint rejected
    /// the request. See [`ApiError::oauth_error`].
    pub fn oauth_error(&self) -> Option<&str> {
        self.api().and_then(ApiError::oauth_error)
    }

    /// Returns the API's machine-readable refusal code, such as
    /// `PlanRestricted`, `InsufficientScope` or `CreditCeilingExceeded`.
    pub fn code(&self) -> Option<&str> {
        self.api().and_then(ApiError::code)
    }

    /// Returns the `X-Rate-Limit-*` window reported with an API error. See
    /// [`ApiError::rate_limit`].
    pub fn rate_limit(&self) -> Option<RateLimit> {
        self.api().and_then(|e| e.rate_limit)
    }

    /// Returns the scopes an OAuth token lacks, when the API refused it with
    /// `403` and an `insufficient_scope` challenge. See
    /// [`ApiError::insufficient_scope`].
    pub fn insufficient_scope(&self) -> Option<&str> {
        self.api().and_then(|e| e.insufficient_scope.as_deref())
    }
}

/// Structured payload returned by the Assinafy API for non-2xx responses.
///
/// Most error responses use the standard `{ status, message, data }`
/// envelope. A "route not found" response (as opposed to a missing
/// resource) instead returns a distinct `{ name, message, code, status }`
/// shape with no `data` field; the error mapping preserves that whole body
/// in `data`. Top-level refusal details (`code`, `errors`, credit ceilings)
/// are merged into `data` when it is an object or null; a non-object payload
/// is retained under the `data` key alongside those details.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
#[error("{message} (status {status})")]
#[non_exhaustive]
pub struct ApiError {
    /// HTTP status code from the response, independent of the body.
    pub status: u16,
    /// Human-readable error message from the server.
    pub message: String,
    /// Optional structured details (validation errors, hints, etc.). For a
    /// "route not found" response (as opposed to a missing resource) this
    /// preserves the server's raw `{ name, code, ... }` body so callers can
    /// distinguish the two.
    #[serde(default)]
    pub data: serde_json::Value,
    /// Seconds to wait before retrying, parsed from the `Retry-After` header
    /// the API sends with `429 Too Many Requests`. A `429` without that header
    /// falls back to `X-Rate-Limit-Reset`; other errors never do.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retry_after: Option<u64>,
    /// The `X-Rate-Limit-*` window reported with the response, when present.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rate_limit: Option<RateLimit>,
    /// Space-separated scopes an OAuth token lacks, parsed from a
    /// `WWW-Authenticate: Bearer error="insufficient_scope", scope="…"`
    /// challenge. Retrying cannot succeed: run the authorization flow again
    /// requesting these scopes too. Some actions check a scope without this
    /// challenge: [`code`](Self::code) is then `InsufficientScope` and the
    /// message names the scope. A `403` has other causes too, such as another
    /// workspace, the user's own role, a plan limit, or an area OAuth tokens
    /// never reach.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub insufficient_scope: Option<String>,
}

/// The request window the API reports in the `X-Rate-Limit-Limit`,
/// `X-Rate-Limit-Remaining` and `X-Rate-Limit-Reset` headers of every limited
/// response. Requests are limited per minute: per user when authenticated,
/// per IP address otherwise. A header missing from a response that carried
/// the others reads as `0`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct RateLimit {
    /// `X-Rate-Limit-Limit`: requests allowed in the current window.
    pub limit: u32,
    /// `X-Rate-Limit-Remaining`: requests left in the current window.
    pub remaining: u32,
    /// `X-Rate-Limit-Reset`: seconds until the current window resets.
    pub reset: u32,
}

impl ApiError {
    /// Machine-readable refusal code, when the API supplies one.
    pub fn code(&self) -> Option<&str> {
        self.data.get("code")?.as_str()
    }

    /// Field validation errors, including nullable `field`, `code` and
    /// `message` entries. Unknown future fields remain available as JSON.
    pub fn field_errors(&self) -> Option<&[serde_json::Value]> {
        self.data.get("errors")?.as_array().map(Vec::as_slice)
    }

    /// Returns the RFC 6749 §5.2 error code when the failure came from an
    /// OAuth endpoint.
    ///
    /// Those endpoints answer with a flat `{ error, error_description }`
    /// object rather than this API's envelope; the whole body is preserved in
    /// [`data`](Self::data) and [`message`](Self::message) carries the
    /// description. Branch on the code: `invalid_grant` on a refresh means the
    /// connection is over — mark it disconnected and send the user through
    /// the authorization flow again, never retry the refresh — while
    /// `invalid_client` and `unsupported_grant_type` are configuration
    /// errors.
    ///
    /// ```
    /// # use assinafy::ApiError;
    /// let error: ApiError = serde_json::from_value(serde_json::json!({
    ///     "status": 400,
    ///     "message": "The authorization code is invalid or expired.",
    ///     "data": { "error": "invalid_grant" }
    /// }))
    /// .unwrap();
    /// assert_eq!(error.oauth_error(), Some("invalid_grant"));
    /// ```
    pub fn oauth_error(&self) -> Option<&str> {
        self.data.get("error")?.as_str()
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[tokio::test]
    async fn reqwest_errors_do_not_expose_query_credentials() {
        const SECRET: &str = "sentinel-query-credential";
        let transport_error = reqwest::Client::builder()
            .no_proxy()
            .connect_timeout(Duration::from_millis(100))
            .build()
            .unwrap()
            .get(format!("http://127.0.0.1:0/path?access-token={SECRET}"))
            .send()
            .await
            .unwrap_err();
        assert!(
            transport_error
                .url()
                .is_some_and(|url| url.as_str().contains(SECRET))
        );

        let error = Error::from(transport_error);
        let rendered = format!("{error} {error:?}");
        assert!(!rendered.contains(SECRET));
    }
}
