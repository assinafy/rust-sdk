//! Account / workspace endpoints.
//!
//! Two handles cover this surface:
//!
//! * [`AccountsApi`] — account-level operations (`client.accounts_api()`):
//!   list the accounts the credential can see and create new accounts.
//! * [`AccountApi`] — operations scoped to a single account
//!   (`client.account(account_id)`): fetch, update, delete, theme, and the
//!   account logo, and document statistics.

use bytes::Bytes;
use reqwest::Method;
use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::http::{FilePart, HttpClient, IMAGE_TYPES};
use crate::models::{
    Account, AccountAddress, AccountIdentity, AccountTheme, DocumentRetention,
    DocumentRetentionSetting, DocumentStatsRow, HiddenDocument, LogoMetadata,
};
use crate::pagination::Page;

pub use crate::models::NotificationSenderType;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
enum DocumentStatsGranularity {
    Monthly,
    Daily,
}

/// Query for an account or authenticated-user document statistics series.
///
/// Use [`monthly`](Self::monthly) for the last 12 zero-filled months, most
/// recent first, or [`daily`](Self::daily) for every zero-filled day in one
/// month. The daily constructor validates the API's required `YYYY-MM` value
/// before any request is sent.
///
/// # Monthly request parameters
///
/// ```json
/// { "granularity": "monthly" }
/// ```
///
/// # Daily request parameters
///
/// ```json
/// { "granularity": "daily", "month": "2026-06" }
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DocumentStatsQuery {
    granularity: DocumentStatsGranularity,
    #[serde(skip_serializing_if = "Option::is_none")]
    month: Option<String>,
}

impl DocumentStatsQuery {
    /// Request the last 12 monthly rows, most recent first.
    pub fn monthly() -> Self {
        Self {
            granularity: DocumentStatsGranularity::Monthly,
            month: None,
        }
    }

    /// Request all daily rows in `month`.
    ///
    /// Returns [`Error::Config`] unless `month` is exactly `YYYY-MM` with a
    /// numeric year and a month between `01` and `12`.
    pub fn daily(month: impl Into<String>) -> Result<Self> {
        let month = month.into();
        if !valid_stats_month(&month) {
            return Err(Error::Config(
                "document statistics month must use YYYY-MM with a month from 01 to 12".to_owned(),
            ));
        }

        Ok(Self {
            granularity: DocumentStatsGranularity::Daily,
            month: Some(month),
        })
    }
}

impl Default for DocumentStatsQuery {
    fn default() -> Self {
        Self::monthly()
    }
}

fn valid_stats_month(value: &str) -> bool {
    let bytes = value.as_bytes();
    bytes.len() == 7
        && bytes[4] == b'-'
        && bytes[..4].iter().all(u8::is_ascii_digit)
        && bytes[5..].iter().all(u8::is_ascii_digit)
        && (1..=12).contains(&((bytes[5] - b'0') * 10 + bytes[6] - b'0'))
}

/// Body for `POST /accounts` (create account).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateAccountBody {
    /// Display name for the new workspace account.
    pub name: String,
    /// Who appears as the notification sender. Defaults to `User` server-side
    /// when omitted.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notification_sender_type: Option<NotificationSenderType>,
}

impl CreateAccountBody {
    /// Build a create-account request with just the required name.
    pub fn new<S: Into<String>>(name: S) -> Self {
        Self {
            name: name.into(),
            notification_sender_type: None,
        }
    }

    /// Set the notification sender type.
    pub fn notification_sender_type(mut self, kind: NotificationSenderType) -> Self {
        self.notification_sender_type = Some(kind);
        self
    }
}

/// Workspace brand colors, as six hex digits without `#`.
///
/// A color left out is not sent. `None` sends `null`, which clears it.
#[derive(Debug, Clone, Default, Serialize)]
pub struct AccountColors {
    #[serde(skip_serializing_if = "Option::is_none")]
    primary_color: Option<Option<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    secondary_color: Option<Option<String>>,
}

impl AccountColors {
    /// Set the primary color, or clear it with `None`.
    pub fn primary(mut self, color: Option<&str>) -> Self {
        self.primary_color = Some(color.map(Into::into));
        self
    }

    /// Set the secondary color, or clear it with `None`.
    pub fn secondary(mut self, color: Option<&str>) -> Self {
        self.secondary_color = Some(color.map(Into::into));
        self
    }
}

#[derive(Serialize)]
struct AccountPayload<'a, B> {
    #[serde(flatten)]
    body: &'a B,
    #[serde(flatten)]
    colors: &'a AccountColors,
}

/// Body for `PUT /accounts/{account_id}` (update account). Omitted fields are
/// left unchanged server-side.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct UpdateAccountBody {
    /// New display name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// New notification sender type.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notification_sender_type: Option<NotificationSenderType>,
}

impl UpdateAccountBody {
    /// New empty update body.
    pub fn new() -> Self {
        Self::default()
    }

    /// Set the display name.
    pub fn name<S: Into<String>>(mut self, name: S) -> Self {
        self.name = Some(name.into());
        self
    }

    /// Set the notification sender type.
    pub fn notification_sender_type(mut self, kind: NotificationSenderType) -> Self {
        self.notification_sender_type = Some(kind);
        self
    }
}

/// Multipart body for uploading an account logo (`POST /accounts/{id}/logo`).
///
/// The part's MIME type follows the file name's extension (`.png`, `.jpg`,
/// `.jpeg`, `.webp`) and defaults to `image/png`. The upload form takes up to
/// 25 MB.
pub struct UploadLogoRequest(FilePart);

impl UploadLogoRequest {
    /// Construct from in-memory image bytes (PNG, JPEG or WebP).
    pub fn from_bytes<S: Into<String>>(filename: S, bytes: impl Into<Bytes>) -> Self {
        Self(FilePart::new(filename.into(), bytes.into(), IMAGE_TYPES))
    }

    /// Construct by reading a local image file.
    pub async fn from_path<P: AsRef<std::path::Path>>(path: P) -> Result<Self> {
        FilePart::read(path.as_ref(), IMAGE_TYPES).await.map(Self)
    }

    /// Override the MIME type inferred from the file name.
    pub fn content_type<S: Into<String>>(mut self, mime: S) -> Self {
        self.0.mime = mime.into();
        self
    }
}

/// Account-level endpoints (not scoped to a single account).
///
/// Obtain one with [`Client::accounts_api`](crate::Client::accounts_api).
#[derive(Debug)]
pub struct AccountsApi<'a> {
    http: &'a HttpClient,
}

impl<'a> AccountsApi<'a> {
    pub(crate) fn new(http: &'a HttpClient) -> Self {
        Self { http }
    }

    /// List the accounts the authenticated user belongs to.
    ///
    /// `GET /accounts`. Returns a flat array (this endpoint is not paginated).
    ///
    /// # Request payload
    ///
    /// No request body or query parameters. The credential determines which
    /// accounts are visible.
    ///
    /// # Response payload
    ///
    /// ```json
    /// { "status": 200, "message": "", "data": [
    ///   {
    ///     "id": "102d25a4a1b2c3d4e5f60718",
    ///     "name": "Example Workspace",
    ///     "roles": ["owner"],
    ///     "is_delete_allowed": true,
    ///     "created_at": "2026-05-12T18:05:11Z"
    ///   }
    /// ]}
    /// ```
    pub async fn list(&self) -> Result<Vec<Account>> {
        let req = self.http.request(Method::GET, "accounts")?;
        self.http.send_envelope(req).await
    }

    /// Create a new workspace account owned by the authenticated user.
    ///
    /// `POST /accounts`.
    ///
    /// # Request payload
    ///
    /// ```json
    /// { "name": "Example Workspace", "notification_sender_type": "Account" }
    /// ```
    ///
    /// # Response payload
    ///
    /// ```json
    /// { "status": 200, "message": "", "data": {
    ///   "resource": "account",
    ///   "id": "102d25a4a1b2c3d4e5f60718",
    ///   "name": "Example Workspace",
    ///   "primary_color": null,
    ///   "secondary_color": null,
    ///   "notification_sender_type": "Account",
    ///   "roles": ["owner"],
    ///   "is_delete_allowed": true,
    ///   "created_at": "2026-05-12T18:05:11Z"
    /// } }
    /// ```
    pub async fn create(&self, body: &CreateAccountBody) -> Result<Account> {
        self.create_with_options(body, &AccountColors::default(), None)
            .await
    }

    /// Create a workspace account with brand colors and an optional
    /// idempotency key.
    ///
    /// `POST /accounts`.
    ///
    /// Retrying with the same `Idempotency-Key` after a lost response returns
    /// what the first request created and creates nothing, whatever the body
    /// says. Use a new key for each workspace you mean to create. While the first
    /// request is still running the API answers `409 IdempotencyKeyInUse`. An
    /// empty key, or an OAuth token without the resource's `read` scope, gives
    /// no such protection.
    ///
    /// # Request payload
    ///
    /// Optional header: `Idempotency-Key: unique-workspace-key`.
    ///
    /// ```json
    /// { "name": "Example Workspace", "primary_color": "ff8800", "secondary_color": "00aa55" }
    /// ```
    ///
    /// # Response payload
    ///
    /// ```json
    /// { "status": 200, "message": "", "data": {
    ///   "resource": "account", "id": "102d25a4a1b2c3d4e5f60718", "name": "Example Workspace",
    ///   "primary_color": "ff8800", "secondary_color": "00aa55",
    ///   "notification_sender_type": "User", "roles": ["owner"], "is_delete_allowed": true,
    ///   "created_at": "2026-05-12T18:05:11Z" } }
    /// ```
    pub async fn create_with_options(
        &self,
        body: &CreateAccountBody,
        colors: &AccountColors,
        idempotency_key: Option<&str>,
    ) -> Result<Account> {
        let req = self
            .http
            .request(Method::POST, "accounts")?
            .json(&AccountPayload { body, colors });
        let req = super::with_idempotency_key(req, idempotency_key);
        self.http.send_envelope(req).await
    }
}

/// Endpoints scoped to a single account.
///
/// Obtain one with [`Client::account`](crate::Client::account).
#[derive(Debug)]
pub struct AccountApi<'a> {
    http: &'a HttpClient,
    account_id: String,
}

impl<'a> AccountApi<'a> {
    pub(crate) fn new(http: &'a HttpClient, account_id: String) -> Self {
        Self { http, account_id }
    }

    /// Retrieve this account.
    ///
    /// `GET /accounts/{account_id}`.
    ///
    /// # Request payload
    ///
    /// No request body. Resource identifiers are supplied in the route.
    ///
    /// # Response payload
    ///
    /// ```json
    /// { "status": 200, "message": "", "data": {
    ///   "resource": "account",
    ///   "id": "102d25a4a1b2c3d4e5f60718", "name": "Example Workspace",
    ///   "primary_color": null, "secondary_color": null,
    ///   "notification_sender_type": "User",
    ///   "limits": { "webhook_endpoints": 1 },
    ///   "created_at": "2026-05-12T18:05:11Z" } }
    /// ```
    pub async fn get(&self) -> Result<Account> {
        let path = self.http.path(&["accounts", self.account_id.as_str()])?;
        let req = self.http.request(Method::GET, &path)?;
        self.http.send_envelope(req).await
    }

    /// Update this account's profile.
    ///
    /// `PUT /accounts/{account_id}`.
    ///
    /// # Request payload
    ///
    /// ```json
    /// { "name": "New name", "notification_sender_type": "User" }
    /// ```
    ///
    /// # Response payload
    ///
    /// ```json
    /// { "status": 200, "message": "", "data": {
    ///   "resource": "account",
    ///   "id": "102d25a4a1b2c3d4e5f60718", "name": "New name",
    ///   "primary_color": null, "secondary_color": null,
    ///   "notification_sender_type": "User",
    ///   "limits": { "webhook_endpoints": 1 },
    ///   "created_at": "2026-05-12T18:05:11Z" } }
    /// ```
    pub async fn update(&self, body: &UpdateAccountBody) -> Result<Account> {
        self.update_with_colors(body, &AccountColors::default())
            .await
    }

    /// Update this account's profile and brand colors.
    ///
    /// `PUT /accounts/{account_id}`. Pass [`UpdateAccountBody::new()`] to
    /// change only the colors.
    ///
    /// # Request payload
    ///
    /// ```json
    /// { "primary_color": "ff8800", "secondary_color": null }
    /// ```
    ///
    /// # Response payload
    ///
    /// ```json
    /// { "status": 200, "message": "", "data": {
    ///   "resource": "account", "id": "102d25a4a1b2c3d4e5f60718", "name": "Example Workspace",
    ///   "primary_color": "ff8800", "secondary_color": null,
    ///   "notification_sender_type": "User",
    ///   "created_at": "2026-05-12T18:05:11Z" } }
    /// ```
    pub async fn update_with_colors(
        &self,
        body: &UpdateAccountBody,
        colors: &AccountColors,
    ) -> Result<Account> {
        let path = self.http.path(&["accounts", self.account_id.as_str()])?;
        let req = self
            .http
            .request(Method::PUT, &path)?
            .json(&AccountPayload { body, colors });
        self.http.send_envelope(req).await
    }

    /// Update the workspace login policy and any supplied profile fields.
    /// `PUT /accounts/{account_id}`. Only owners can change this policy.
    /// Enabling it requires the owner to have two-factor authentication
    /// enabled already (`409 OwnerMfaRequired`). Members without it lose
    /// dashboard access until they enable it. API keys and third-party OAuth
    /// tokens are unaffected. Use [`Self::update`] to leave the policy alone.
    ///
    /// # Request payload
    /// Pass [`UpdateAccountBody::new()`] to change only the policy.
    /// ```json
    /// {"require_mfa":true}
    /// ```
    /// # Response payload
    /// ```json
    /// {"status":200,"message":"","data":{"resource":"account","id":"acc_1234567890abcdef12345678","name":"Example Workspace","require_mfa":true,"primary_color":null,"secondary_color":null,"notification_sender_type":"User","limits":{"webhook_endpoints":1},"created_at":"2026-05-12T18:05:11Z"}}
    /// ```
    pub async fn update_with_mfa(
        &self,
        body: &UpdateAccountBody,
        require_mfa: bool,
    ) -> Result<Account> {
        let path = self.http.path(&["accounts", &self.account_id])?;
        let mut payload = serde_json::to_value(body)?;
        payload["require_mfa"] = serde_json::json!(require_mfa);
        let req = self
            .http
            .request_workspace(Method::PUT, &path)?
            .json(&payload);
        self.http.send_envelope(req).await
    }

    /// Delete this account.
    ///
    /// `DELETE /accounts/{account_id}`. By default this fails with `400` when
    /// the workspace still has an active paid subscription. Read its blockers
    /// with `err.api().and_then(|api| api.data["restrictions"].as_array())`.
    /// Each has a `code` such as `ActivePaidSubscription` or
    /// `PendingDocuments`, a `message` and the affected `account_ids`.
    /// Use [`delete_forcing`](Self::delete_forcing) to cancel any active
    /// subscription and delete immediately. Deletion cancels the workspace's
    /// pending documents, including documents in envelopes.
    ///
    /// # Request payload
    ///
    /// No request body. Resource identifiers are supplied in the route.
    ///
    /// # Response payload
    ///
    /// ```json
    /// { "status": 200, "message": "", "data": [] }
    /// ```
    pub async fn delete(&self) -> Result<()> {
        self.delete_inner(false).await
    }

    /// Delete this account, cancelling any active paid subscription first.
    ///
    /// `DELETE /accounts/{account_id}` with body `{ "force": true }`.
    /// Deletion cancels the workspace's pending documents, including documents
    /// in envelopes.
    ///
    /// # Request payload
    ///
    /// ```json
    /// { "force": true }
    /// ```
    ///
    /// # Response payload
    ///
    /// ```json
    /// { "status": 200, "message": "", "data": [] }
    /// ```
    pub async fn delete_forcing(&self) -> Result<()> {
        self.delete_inner(true).await
    }

    async fn delete_inner(&self, force: bool) -> Result<()> {
        let path = self.http.path(&["accounts", self.account_id.as_str()])?;
        let mut req = self.http.request(Method::DELETE, &path)?;
        if force {
            req = req.json(&serde_json::json!({ "force": true }));
        }
        self.http.send_no_content(req).await
    }

    /// Retrieve the account theme (branding name, colors, and logo URL).
    ///
    /// `GET /accounts/{account_id}/theme`.
    ///
    /// # Request payload
    ///
    /// No request body. Resource identifiers are supplied in the route.
    ///
    /// # Response payload
    ///
    /// ```json
    /// { "status": 200, "message": "", "data": {
    ///   "account_name": "Example Workspace", "primary_color": "2072b9",
    ///   "secondary_color": "ffffff", "logo": null } }
    /// ```
    pub async fn theme(&self) -> Result<AccountTheme> {
        let path = self
            .http
            .path(&["accounts", self.account_id.as_str(), "theme"])?;
        let req = self.http.request(Method::GET, &path)?;
        self.http.send_envelope(req).await
    }

    /// Retrieve this account's precomputed document-funnel statistics.
    ///
    /// `GET /accounts/{account_id}/stats`. Monthly queries return the last 12
    /// months, most recent first. Daily queries return every day in the
    /// requested month. The API zero-fills both series. OAuth access tokens
    /// require the `account:read` scope. In a workspace with teams, a member who
    /// does not see every team receives `403`.
    ///
    /// # Request payload
    ///
    /// No request body. Logical query fields:
    ///
    /// ```json
    /// { "granularity": "daily", "month": "2026-06" }
    /// ```
    ///
    /// # Response payload
    ///
    /// ```json
    /// { "status": 200, "message": "", "data": [{
    ///   "period": "2026-06-01",
    ///   "documents_uploaded": 4,
    ///   "documents_sent": 3,
    ///   "signature_requests": 6,
    ///   "signature_requests_notification_email": 5,
    ///   "signature_requests_notification_whatsapp": 1,
    ///   "signature_requests_verification_email": 5,
    ///   "signature_requests_verification_whatsapp": 1,
    ///   "signature_requests_verification_digital_certificate": 0,
    ///   "signature_requests_viewed": 4,
    ///   "signature_requests_completed": 5,
    ///   "documents_certified": 3
    /// }] }
    /// ```
    pub async fn stats(&self, query: &DocumentStatsQuery) -> Result<Vec<DocumentStatsRow>> {
        let path = self
            .http
            .path(&["accounts", self.account_id.as_str(), "stats"])?;
        let req = self.http.request(Method::GET, &path)?.query(query);
        self.http.send_envelope(req).await
    }

    /// Download the account logo image bytes and its content type.
    ///
    /// `GET /accounts/{account_id}/logo`. Returns an [`Error::Api`] with status
    /// `404` when no logo has been uploaded.
    ///
    /// # Request payload
    ///
    /// No request body. Resource identifiers are supplied in the route.
    ///
    /// # Response payload
    ///
    /// Raw binary bytes; the response is not a JSON envelope. The returned tuple
    /// contains the bytes and the server's `Content-Type` (or
    /// `application/octet-stream` when absent).
    ///
    /// ```text
    /// HTTP/1.1 200 OK
    /// Content-Type: image/png
    ///
    /// <artifact bytes>
    /// ```
    pub async fn download_logo(&self) -> Result<(Bytes, String)> {
        let path = self
            .http
            .path(&["accounts", self.account_id.as_str(), "logo"])?;
        let req = self.http.request(Method::GET, &path)?;
        self.http.send_download(req).await
    }

    /// Upload or replace the account logo image. This discards the metadata.
    /// Use [`Self::upload_logo_with_result`] for the stored file version.
    ///
    /// `POST /accounts/{account_id}/logo` (multipart/form-data, `file` part).
    ///
    /// ```no_run
    /// # use assinafy::{Client, resources::UploadLogoRequest};
    /// # async fn run(client: Client) -> assinafy::Result<()> {
    /// let logo = UploadLogoRequest::from_path("logo.png").await?;
    /// client.account("acc_123").upload_logo(logo).await?;
    /// # Ok(()) }
    /// ```
    ///
    /// # Request payload
    ///
    /// Multipart form (`multipart/form-data`) with a binary `file` part.
    ///
    /// ```text
    /// Content-Disposition: form-data; name="file"; filename="example.png"
    /// Content-Type: image/png
    ///
    /// <file bytes>
    /// ```
    ///
    /// # Response payload
    ///
    /// ```json
    /// {"status":200,"message":"","data":{"mime_type":"image/png","version":1797361154,"updated_at":"2026-12-15T18:59:14Z"}}
    /// ```
    pub async fn upload_logo(&self, logo: UploadLogoRequest) -> Result<()> {
        let req = self.logo_request(logo)?;
        self.http.send_no_content(req).await
    }

    /// Upload a logo and return its stored version from `POST /accounts/{account_id}/logo`.
    ///
    /// # Request payload
    /// Multipart form with one binary `file` part.
    /// ```text
    /// Content-Disposition: form-data; name="file"; filename="example.png"
    /// Content-Type: image/png
    ///
    /// <file bytes>
    /// ```
    ///
    /// # Response payload
    /// ```json
    /// {"status":200,"message":"","data":{"mime_type":"image/png","version":1797361154,"updated_at":"2026-12-15T18:59:14Z"}}
    /// ```
    pub async fn upload_logo_with_result(&self, logo: UploadLogoRequest) -> Result<LogoMetadata> {
        let req = self.logo_request(logo)?;
        self.http.send_envelope(req).await
    }

    fn logo_request(&self, logo: UploadLogoRequest) -> Result<reqwest::RequestBuilder> {
        let path = self
            .http
            .path(&["accounts", self.account_id.as_str(), "logo"])?;
        let form = logo.0.into_form()?;
        Ok(self.http.request(Method::POST, &path)?.multipart(form))
    }

    /// Delete the account logo image.
    ///
    /// `DELETE /accounts/{account_id}/logo`. After a `500` the logo is still
    /// there; try again later.
    ///
    /// # Request payload
    ///
    /// No request body. Resource identifiers are supplied in the route.
    ///
    /// # Response payload
    ///
    /// ```json
    /// { "status": 200, "message": "", "data": [] }
    /// ```
    pub async fn delete_logo(&self) -> Result<()> {
        let path = self
            .http
            .path(&["accounts", self.account_id.as_str(), "logo"])?;
        let req = self.http.request(Method::DELETE, &path)?;
        self.http.send_no_content(req).await
    }
}

partial_bool_update! {
    /// Partial workspace event policy. Omitted keys remain unchanged.
    pub struct UpdateNotificationPolicyEvents {
        document_completed => "Enable or disable DocumentCompleted.",
        signer_declined => "Enable or disable SignerDeclined.",
        document_cancelled => "Enable or disable DocumentCancelled.",
        document_about_to_expire => "Enable or disable DocumentAboutToExpire.",
        document_expired => "Enable or disable DocumentExpired.",
        document_expiration_reset => "Enable or disable DocumentExpirationReset.",
        document_processing_failed => "Enable or disable DocumentProcessingFailed.",
        template_processing_failed => "Enable or disable TemplateProcessingFailed.",
        signer_email_failed => "Notify the workspace when a signature request email cannot be delivered.",
        signer_whatsapp_failed => "Enable or disable SignerWhatsappFailed.",
        contract_renewal_notice => "Enable or disable ContractRenewalNotice.",
        contract_expiring => "Enable or disable ContractExpiring.",
        contract_expired => "Enable or disable ContractExpired.",
        contract_renewed => "Enable or disable ContractRenewed.",
        signer_viewed => "Enable or disable SignerViewed.",
        signer_signed => "Enable or disable SignerSigned.",
        signer_identity_review_required => "Enable or disable SignerIdentityReviewRequired.",
    }
}

/// Partial workspace notification policy; set events and/or the owner switch.
#[derive(Debug, Clone, Default, Serialize)]
pub struct UpdateNotificationPolicyBody {
    #[serde(skip_serializing_if = "Option::is_none")]
    events: Option<UpdateNotificationPolicyEvents>,
    #[serde(skip_serializing_if = "Option::is_none")]
    owners_receive_all: Option<bool>,
}
impl UpdateNotificationPolicyBody {
    /// Start an empty partial update.
    pub fn new() -> Self {
        Self::default()
    }
    /// Change selected event rules.
    pub fn events(mut self, events: UpdateNotificationPolicyEvents) -> Self {
        self.events = Some(events);
        self
    }
    /// Set whether owners receive all members' push alerts.
    pub fn owners_receive_all(mut self, enabled: bool) -> Self {
        self.owners_receive_all = Some(enabled);
        self
    }
    /// Whether this update contains no effective changes.
    pub fn is_empty(&self) -> bool {
        self.owners_receive_all.is_none()
            && self
                .events
                .as_ref()
                .is_none_or(UpdateNotificationPolicyEvents::is_empty)
    }
}

impl AccountApi<'_> {
    /// Read the owner's retention period for finished documents.
    /// `GET /accounts/{accountId}/document-retention`. Requires a plan with
    /// retention and owner credentials. OAuth applications receive 403.
    ///
    /// # Request payload
    /// No body or query parameters.
    ///
    /// # Response payload
    /// ```json
    /// {"status":200,"message":"","data":{"period":"P12M"}}
    /// ```
    pub async fn document_retention(&self) -> Result<DocumentRetentionSetting> {
        let path = self
            .http
            .path(&["accounts", &self.account_id, "document-retention"])?;
        let req = self.http.request_workspace(Method::GET, &path)?;
        self.http.send_envelope(req).await
    }

    /// Set the owner's retention period, including for previously finished documents.
    /// `PUT /accounts/{accountId}/document-retention`. Requires the same access as
    /// [reading the period](Self::document_retention).
    ///
    /// Use `P3M`, `P6M`, `P12M`, `P24M` or `P60M` for the number of months.
    /// Owners receive seven days' notice before hiding. Erasure follows 30 days
    /// after hiding. Passing `None` sends null and stops future hidings. It does
    /// **not** prevent erasure of hidden documents. Restore those separately.
    ///
    /// # Request payload
    /// ```json
    /// {"period":"P12M"}
    /// ```
    ///
    /// # Response payload
    /// ```json
    /// {"status":200,"message":"","data":{"period":"P12M"}}
    /// ```
    pub async fn set_document_retention(
        &self,
        period: Option<&str>,
    ) -> Result<DocumentRetentionSetting> {
        if !matches!(
            period,
            None | Some("P3M" | "P6M" | "P12M" | "P24M" | "P60M")
        ) {
            return Err(Error::Validation(
                "retention period must be P3M, P6M, P12M, P24M, P60M or null".into(),
            ));
        }
        let path = self
            .http
            .path(&["accounts", &self.account_id, "document-retention"])?;
        let req = self
            .http
            .request_workspace(Method::PUT, &path)?
            .json(&serde_json::json!({"period": period}));
        self.http.send_envelope(req).await
    }

    /// List documents hidden by retention, most recently hidden first.
    /// `GET /accounts/{accountId}/document-retention/hidden`. Owners on any
    /// plan can list these until erasure starts. OAuth applications receive 403.
    ///
    /// # Request payload
    /// Optional query parameters. The first page is 1; the size is 20 by default
    /// and at most 100.
    /// ```json
    /// {"page":1,"per-page":20}
    /// ```
    ///
    /// # Response payload
    /// ```json
    /// {"status":200,"message":"","data":[{"id":"doc_1","name":null,"hidden_on":"2027-01-08","erases_on":"2027-02-07"}]}
    /// ```
    pub async fn hidden_documents(
        &self,
        page: Option<u32>,
        per_page: Option<u32>,
    ) -> Result<Page<HiddenDocument>> {
        let path =
            self.http
                .path(&["accounts", &self.account_id, "document-retention", "hidden"])?;
        let mut query = Vec::new();
        crate::pagination::push_paging(&mut query, page, per_page);
        let req = self
            .http
            .request_workspace(Method::GET, &path)?
            .query(&query);
        self.http.send_paged(req).await
    }

    /// Restore a retention-hidden document to its team and exempt it from future hiding.
    /// `PUT /accounts/{accountId}/document-retention/hidden/{documentId}/restore`.
    /// Owners on any plan can restore it before erasure begins (410 afterwards).
    /// Member-deleted documents return 404. OAuth applications receive 403.
    ///
    /// # Request payload
    /// No body or query parameters.
    ///
    /// # Response payload
    /// ```json
    /// {"status":200,"message":"","data":{"deletes_on":null,"kept":true}}
    /// ```
    pub async fn restore_hidden_document(&self, document_id: &str) -> Result<DocumentRetention> {
        let path = self.http.path(&[
            "accounts",
            &self.account_id,
            "document-retention",
            "hidden",
            document_id,
            "restore",
        ])?;
        let req = self.http.request_workspace(Method::PUT, &path)?;
        self.http.send_envelope(req).await
    }

    /// Read account capabilities. Requires `account:read` for OAuth apps.
    /// `GET /accounts/{account_id}?expand=signing_features`.
    /// # Request payload
    /// ```json
    /// {"expand":"signing_features"}
    /// ```
    /// # Response payload
    /// ```json
    /// {"status":200,"message":"","data":{"id":"acc_1234567890abcdef12345678","name":"Example Workspace","signing_features":{"DigitalCertificate":true,"VerificationIdDocumentFaceMatchBasic":false,"WhatsappNotification":true,"Teams":true,"Embed":false}}}
    /// ```
    pub async fn get_with_signing_features(&self) -> Result<Account> {
        let path = self.http.path(&["accounts", &self.account_id])?;
        let req = self
            .http
            .request(Method::GET, &path)?
            .query(&[("expand", "signing_features")]);
        self.http.send_envelope(req).await
    }
    /// Read workspace notification rules. Third-party OAuth apps receive `403`.
    /// `GET /accounts/{account_id}/notification-policy`.
    /// # Request payload
    /// No request body or query parameters.
    /// # Response payload
    /// ```json
    /// {"status":200,"message":"","data":{"editable":true,"owners_receive_all":false,"events":{"SignerViewed":false,"SignerEmailFailed":true}}}
    /// ```
    pub async fn notification_policy(&self) -> Result<crate::models::account::NotificationPolicy> {
        let path = self
            .http
            .path(&["accounts", &self.account_id, "notification-policy"])?;
        let req = self.http.request(Method::GET, &path)?;
        self.http.send_envelope(req).await
    }
    /// Update workspace notification rules. Only owners may write; third-party OAuth apps receive `403`.
    /// `PUT /accounts/{account_id}/notification-policy`.
    /// # Request payload
    /// ```json
    /// {"events":{"SignerViewed":false,"SignerEmailFailed":true},"owners_receive_all":true}
    /// ```
    /// # Response payload
    /// ```json
    /// {"status":200,"message":"","data":{"editable":true,"owners_receive_all":true,"events":{"SignerViewed":false,"SignerEmailFailed":true}}}
    /// ```
    pub async fn update_notification_policy(
        &self,
        body: &UpdateNotificationPolicyBody,
    ) -> Result<crate::models::account::NotificationPolicy> {
        if body.is_empty() {
            return Err(Error::Validation(
                "notification policy update must not be empty".into(),
            ));
        }
        let path = self
            .http
            .path(&["accounts", &self.account_id, "notification-policy"])?;
        let req = self.http.request(Method::PUT, &path)?.json(body);
        self.http.send_envelope(req).await
    }
}

impl AccountApi<'_> {
    /// Read plan usage without prices or payment information.
    /// `GET /accounts/{account_id}/usage`. Third-party OAuth apps receive `403`.
    /// # Request payload
    /// No body or query parameters; the account identifier is supplied in the route.
    /// # Response payload
    /// ```json
    /// {"status":200,"message":"","data":{"plan":"Pro","type":"plan","documents_renewal_date":"2026-12-01","balances":{"documents":{"balance":100,"limit":100,"spent":0},"credits":{"balance":12.5,"limit":null,"spent":0.5}},"features":[{"id":"10a3f2c4e5d6b7a8c9d0e1f2a3b8","code":"Teams","name":"Teams"}]}}
    /// ```
    pub async fn usage(&self) -> Result<crate::models::account::AccountUsage> {
        let path = self.http.path(&["accounts", &self.account_id, "usage"])?;
        let req = self.http.request(Method::GET, &path)?;
        self.http.send_envelope(req).await
    }

    /// Read the workspace identity: the person or company behind it. Every
    /// field is `None` before one is saved. Owner only; OAuth applications
    /// receive `403` whatever their scopes.
    ///
    /// `GET /accounts/{account_id}/customer`.
    ///
    /// # Request payload
    ///
    /// No request body or query parameters.
    ///
    /// # Response payload
    ///
    /// ```json
    /// {"status": 200, "message": "", "data": {
    ///   "id": "10a3f2c4e5d6b7a8c9d0e1f2a3b9", "taxpayer_id": "12345678909", "name": "Maria Silva",
    ///   "phone_number": "+5511999999999", "email": "user@example.invalid",
    ///   "municipal_inscription": null, "state_inscription": null, "company": null,
    ///   "address": {"line1": "Rua Exemplo", "line2": null, "house_number": "100",
    ///               "neighborhood": "Centro", "city": "São Paulo", "state": "SP", "postal_code": "01000-000"},
    ///   "created_at": "2026-12-01T12:00:00Z", "updated_at": "2026-12-01T12:00:00Z"
    /// }}
    /// ```
    pub async fn identity(&self) -> Result<AccountIdentity> {
        let path = self
            .http
            .path(&["accounts", &self.account_id, "customer"])?;
        let req = self.http.request(Method::GET, &path)?;
        self.http.send_envelope(req).await
    }

    /// Save the workspace identity. The first call must send `name`,
    /// `taxpayer_id`, `phone_number`, `email` and an address with `line1`,
    /// `house_number`, `neighborhood` and `postal_code`; later calls send only
    /// what changes. Owner only; OAuth applications receive `403`.
    ///
    /// `PUT /accounts/{account_id}/customer`.
    ///
    /// # Request payload
    ///
    /// ```json
    /// {"name": "Maria Silva", "taxpayer_id": "12345678909", "phone_number": "+5511999999999",
    ///  "email": "user@example.invalid",
    ///  "address": {"line1": "Rua Exemplo", "house_number": "100", "neighborhood": "Centro", "postal_code": "01000-000"}}
    /// ```
    ///
    /// # Response payload
    ///
    /// The saved identity, shaped as in [`AccountApi::identity`].
    ///
    /// ```json
    /// {"status": 200, "message": "", "data": {
    ///   "id": "10a3f2c4e5d6b7a8c9d0e1f2a3b9", "taxpayer_id": "12345678909", "name": "Maria Silva",
    ///   "phone_number": "+5511999999999", "email": "user@example.invalid",
    ///   "municipal_inscription": null, "state_inscription": null, "company": null,
    ///   "address": {"line1": "Rua Exemplo", "line2": null, "house_number": "100",
    ///               "neighborhood": "Centro", "city": null, "state": null, "postal_code": "01000-000"},
    ///   "created_at": "2026-12-01T12:00:00Z", "updated_at": "2026-12-01T12:00:00Z"
    /// }}
    /// ```
    pub async fn update_identity(
        &self,
        body: &UpdateAccountIdentityBody,
    ) -> Result<AccountIdentity> {
        let path = self
            .http
            .path(&["accounts", &self.account_id, "customer"])?;
        let req = self.http.request(Method::PUT, &path)?.json(body);
        self.http.send_envelope(req).await
    }
}

/// Partial body for `PUT /accounts/{account_id}/customer`; unset fields are
/// not sent.
#[derive(Debug, Clone, Default, Serialize)]
pub struct UpdateAccountIdentityBody {
    #[serde(skip_serializing_if = "Option::is_none")]
    name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    taxpayer_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    phone_number: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    email: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    municipal_inscription: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    state_inscription: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    company: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    address: Option<AccountAddress>,
}

impl UpdateAccountIdentityBody {
    /// Start an empty partial update.
    pub fn new() -> Self {
        Self::default()
    }

    /// Full name of the person, or trading name of the company.
    pub fn name(mut self, name: impl Into<String>) -> Self {
        self.name = Some(name.into());
        self
    }

    /// CPF (11 digits) or CNPJ (14 characters, may be alphanumeric).
    pub fn taxpayer_id(mut self, taxpayer_id: impl Into<String>) -> Self {
        self.taxpayer_id = Some(taxpayer_id.into());
        self
    }

    /// Contact phone number.
    pub fn phone_number(mut self, phone_number: impl Into<String>) -> Self {
        self.phone_number = Some(phone_number.into());
        self
    }

    /// Contact e-mail address.
    pub fn email(mut self, email: impl Into<String>) -> Self {
        self.email = Some(email.into());
        self
    }

    /// Municipal registration.
    pub fn municipal_inscription(mut self, value: impl Into<String>) -> Self {
        self.municipal_inscription = Some(value.into());
        self
    }

    /// State registration.
    pub fn state_inscription(mut self, value: impl Into<String>) -> Self {
        self.state_inscription = Some(value.into());
        self
    }

    /// Legal name of the company.
    pub fn company(mut self, company: impl Into<String>) -> Self {
        self.company = Some(company.into());
        self
    }

    /// Postal address; only its set fields are sent.
    pub fn address(mut self, address: AccountAddress) -> Self {
        self.address = Some(address);
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn document_stats_query_serializes_valid_monthly_and_daily_requests() {
        assert_eq!(
            serde_json::to_value(DocumentStatsQuery::monthly()).unwrap(),
            serde_json::json!({ "granularity": "monthly" })
        );
        assert_eq!(
            serde_json::to_value(DocumentStatsQuery::daily("2026-06").unwrap()).unwrap(),
            serde_json::json!({ "granularity": "daily", "month": "2026-06" })
        );
    }

    #[test]
    fn document_stats_query_rejects_invalid_daily_months() {
        for invalid in ["2026-00", "2026-13", "2026-6", "26-06", "202A-06"] {
            assert!(
                matches!(DocumentStatsQuery::daily(invalid), Err(Error::Config(_))),
                "accepted invalid month {invalid}"
            );
        }
    }

    #[test]
    fn document_stats_row_decodes_the_complete_api_shape() {
        let row: DocumentStatsRow = serde_json::from_value(serde_json::json!({
            "period": "2026-06",
            "documents_uploaded": 42,
            "documents_sent": 37,
            "signature_requests": 61,
            "signature_requests_notification_email": 55,
            "signature_requests_notification_whatsapp": 18,
            "signature_requests_notification_bypass": 3,
            "signature_requests_verification_email": 48,
            "signature_requests_verification_whatsapp": 6,
            "signature_requests_verification_bypass": 3,
            "signature_requests_verification_digital_certificate": 4,
            "signature_requests_viewed": 44,
            "signature_requests_completed": 52,
            "documents_certified": 30
        }))
        .unwrap();

        assert_eq!(row.period, "2026-06");
        assert_eq!(row.signature_requests, 61);
        assert_eq!(row.signature_requests_notification_email, 55);
        assert_eq!(row.signature_requests_verification_digital_certificate, 4);
        assert_eq!(row.documents_certified, 30);
    }

    #[test]
    #[allow(deprecated)]
    fn document_stats_row_accepts_legacy_notification_counter_names() {
        let row: DocumentStatsRow = serde_json::from_value(serde_json::json!({
            "period": "2026-06",
            "signature_requests_email": 5,
            "signature_requests_whatsapp": 1
        }))
        .unwrap();

        assert_eq!(row.signature_requests_notification_email, 5);
        assert_eq!(row.signature_requests_notification_whatsapp, 1);
        assert_eq!(row.signature_requests_email, 5);
        assert_eq!(row.signature_requests_whatsapp, 1);
    }
}
