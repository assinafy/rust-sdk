//! Endpoints that operate on the currently authenticated signer.
//!
//! Every route here requires a non-empty `Auth::AccessCode` credential
//! (`?signer-access-code={code}`), and that code is the only credential sent:
//! an API key or user token is refused before any request is made. The two
//! routes the API also opens to workspaces have explicit `*_as_workspace`
//! variants.

use bytes::Bytes;
use reqwest::Method;
use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::http::HttpClient;
use crate::models::{
    ArtifactName, Document, IdentityVerification, IdentityVerificationSession, SignDocumentItem,
    SignValue, Signer, SignerSelf, SignerTermsAcceptance, SignerType, SignerWorkflow,
};
use crate::pagination::Page;

/// A verified signer's one-time transfer to a new recipient.
#[derive(Clone, Serialize)]
pub struct HandoffBody {
    document_ids: Vec<String>,
    full_name: String,
    reason: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    email: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    whatsapp_phone_number: Option<String>,
}

impl HandoffBody {
    /// Supply the pending documents in workflow order and the recipient's name.
    pub fn new<I, S>(
        document_ids: I,
        full_name: impl Into<String>,
        reason: impl Into<String>,
    ) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        Self {
            document_ids: document_ids.into_iter().map(Into::into).collect(),
            full_name: full_name.into(),
            reason: reason.into(),
            email: None,
            whatsapp_phone_number: None,
        }
    }

    /// Set the new recipient's email address for email invitations.
    pub fn email(mut self, email: impl Into<String>) -> Self {
        self.email = Some(email.into());
        self
    }

    /// Set the new recipient's WhatsApp number for WhatsApp invitations.
    pub fn whatsapp(mut self, phone: impl Into<String>) -> Self {
        self.whatsapp_phone_number = Some(phone.into());
        self
    }
}

/// Body for `POST /verify`.
///
/// # Request payload
///
/// ```json
/// { "verification-code": "123456" }
/// ```
#[derive(Clone, Serialize, Deserialize)]
pub struct VerifyCodeBody {
    /// One-time code emailed or sent via WhatsApp to the signer.
    #[serde(rename = "verification-code")]
    pub code: String,
    /// Legacy body copy of the signer access code. Never sent: the access code
    /// travels only as [`crate::Auth::AccessCode`] in the query string.
    #[serde(rename = "signer-access-code", default, skip_serializing)]
    pub signer_access_code: Option<String>,
}

impl VerifyCodeBody {
    /// Build a verification request from the received code.
    pub fn new<S: Into<String>>(code: S) -> Self {
        Self {
            code: code.into(),
            signer_access_code: None,
        }
    }

    /// Include the signer access code in the JSON body (legacy request form).
    #[deprecated(
        since = "3.6.1",
        note = "not part of the API contract and no longer sent; the access code travels only as Auth::AccessCode"
    )]
    pub fn access_code<S: Into<String>>(mut self, code: S) -> Self {
        self.signer_access_code = Some(code.into());
        self
    }
}

/// Body for `PUT /documents/{document_id}/signers/confirm-data`.
///
/// # Request payload
///
/// Send the contact required by the signer's notification or verification method.
/// An existing contact must match; an absent contact is saved.
///
/// ```json
/// {
///   "email": "user@example.invalid",
///   "has_accepted_terms": true
/// }
/// ```
#[derive(Clone, Default, Serialize, Deserialize)]
pub struct ConfirmSignerDataBody {
    /// Legacy full-name extension; ignored by the current API.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub full_name: Option<String>,
    /// Confirmed/updated email.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub email: Option<String>,
    /// Legacy government-ID extension; ignored by the current API.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub government_id: Option<String>,
    /// Contact required for WhatsApp notification or verification.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub whatsapp_phone_number: Option<String>,
    /// Record terms acceptance during confirmation.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub has_accepted_terms: Option<bool>,
    /// Legacy extension for an inline verification code.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
}

impl ConfirmSignerDataBody {
    /// Create an empty confirmation body.
    pub fn new() -> Self {
        Self::default()
    }

    /// Set the signer email.
    pub fn email<S: Into<String>>(mut self, email: S) -> Self {
        self.email = Some(email.into());
        self
    }

    /// Set the legacy full-name extension (ignored by the current API).
    pub fn full_name<S: Into<String>>(mut self, full_name: S) -> Self {
        self.full_name = Some(full_name.into());
        self
    }

    /// Set the legacy government-ID extension (ignored by the current API).
    pub fn government_id<S: Into<String>>(mut self, government_id: S) -> Self {
        self.government_id = Some(government_id.into());
        self
    }

    /// Set the signer WhatsApp phone number.
    pub fn whatsapp<S: Into<String>>(mut self, phone: S) -> Self {
        self.whatsapp_phone_number = Some(phone.into());
        self
    }

    /// Record acceptance of the terms in this confirmation request.
    pub fn accepted_terms(mut self, accepted: bool) -> Self {
        self.has_accepted_terms = Some(accepted);
        self
    }

    /// Set an inline verification code (legacy request form).
    ///
    /// Outside the documented contract; sent only when set.
    pub fn verification_code<S: Into<String>>(mut self, code: S) -> Self {
        self.code = Some(code.into());
        self
    }
}

/// Body for signer-facing multiple-document signing.
///
/// # Request payload
///
/// ```json
/// {
///   "document_ids": [
///     "103acccd24234c07858ffddf6d84",
///     "103acccd9f0e1d2c3b4a5968778a"
///   ]
/// }
/// ```
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SignMultipleDocumentsBody {
    /// Document IDs to sign.
    pub document_ids: Vec<String>,
}

impl SignMultipleDocumentsBody {
    /// Build a multiple-document signing request.
    pub fn new<I, S>(document_ids: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        Self {
            document_ids: document_ids.into_iter().map(Into::into).collect(),
        }
    }
}

/// Body for signer-facing multiple-document decline.
///
/// # Request payload
///
/// ```json
/// {
///   "document_ids": [
///     "103acccd24234c07858ffddf6d84",
///     "103acccd9f0e1d2c3b4a5968778a"
///   ],
///   "decline_reason": "Incorrect signer information"
/// }
/// ```
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeclineMultipleDocumentsBody {
    /// Document IDs to decline.
    pub document_ids: Vec<String>,
    /// Decline reason applied to every document, at most 2000 characters.
    pub decline_reason: String,
}

impl DeclineMultipleDocumentsBody {
    /// Build a multiple-document decline request.
    pub fn new<I, S, R>(document_ids: I, reason: R) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
        R: Into<String>,
    {
        Self {
            document_ids: document_ids.into_iter().map(Into::into).collect(),
            decline_reason: reason.into(),
        }
    }
}

/// Builder for `GET /signers/{signer_id}/documents` and its `/search` form.
#[derive(Debug)]
#[must_use = "a request builder does nothing until `.send()` is awaited"]
pub struct ListSignerDocumentsRequest<'a> {
    http: &'a HttpClient,
    signer_id: String,
    page: Option<u32>,
    per_page: Option<u32>,
    status: Option<String>,
    method: Option<String>,
    search: Option<String>,
    sort: Option<String>,
    workspace: bool,
    envelope_id: Option<String>,
    tags: Vec<String>,
    compact: bool,
}

impl<'a> ListSignerDocumentsRequest<'a> {
    /// Restrict the list to documents belonging to this envelope.
    pub fn envelope_id(mut self, envelope_id: impl Into<String>) -> Self {
        self.envelope_id = Some(envelope_id.into());
        self
    }

    /// 1-based page number.
    pub fn page(mut self, page: u32) -> Self {
        self.page = Some(page);
        self
    }

    /// Results per page: 20 by default, at most 50.
    pub fn per_page(mut self, per_page: u32) -> Self {
        self.per_page = Some(per_page);
        self
    }

    /// Filter by document status. Separate several with commas to match any.
    pub fn status<S: Into<String>>(mut self, status: S) -> Self {
        self.status = Some(status.into());
        self
    }

    /// Filter by signature method: `virtual` or `collect`.
    pub fn method<S: Into<String>>(mut self, method: S) -> Self {
        self.method = Some(method.into());
        self
    }

    /// Match part of the document's name or of the signer's name or e-mail, or
    /// the signer's whole CPF or CNPJ.
    pub fn search<S: Into<String>>(mut self, search: S) -> Self {
        self.search = Some(search.into());
        self
    }

    /// Only documents that have all these tag IDs. The API ignores it with a
    /// signer access code.
    pub fn tags<I, S>(mut self, tags: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.tags = tags.into_iter().map(Into::into).collect();
        self
    }

    /// Sort by `name` or `updated_at`; prefix with `-` for descending
    /// (`-updated_at` is the default).
    pub fn sort<S: Into<String>>(mut self, sort: S) -> Self {
        self.sort = Some(sort.into());
        self
    }

    /// Read `GET /signers/{signer_id}/documents/search` instead: the same
    /// filters and paging, with a compact form of each document.
    pub fn compact(mut self) -> Self {
        self.compact = true;
        self
    }

    /// Execute `GET /signers/{signer_id}/documents`.
    ///
    /// # Request payload
    ///
    /// No request body. Resource identifiers are supplied in the route. Query
    /// parameters are URL-encoded; only configured filters are sent.
    ///
    /// ```json
    /// {"page": 1, "per-page": 20, "status": "pending_signature", "method": "virtual", "search": "contract", "tags": "tag_1,tag_2", "sort": "-updated_at"}
    /// ```
    ///
    /// # Response payload
    ///
    /// Paginated via `X-Pagination-*` headers; the body is an enveloped array
    /// of documents. With a signer code, `is_readable: false` means the signer
    /// must open the document from its own link to complete the required check.
    /// An identity review in progress permits reading without implying approval.
    /// Workspace responses omit this field.
    ///
    /// ```json
    /// {
    ///   "status": 200,
    ///   "message": "",
    ///   "data": [
    ///     {
    ///       "id": "103acccd24234c07858ffddf6d84",
    ///       "account_id": "acc_1234567890abcdef12345678",
    ///       "template_id": null,
    ///       "name": "contract.pdf",
    ///       "status": "metadata_ready",
    ///       "artifacts": { "original": "https://api.example.invalid/v1/documents/103acccd24234c07858ffddf6d84/download/original" },
    ///       "is_closed": false,
    ///       "is_readable": true,
    ///       "signing_url": "https://app.assinafy.com.br/sign/103acccd24234c07858ffddf6d84",
    ///       "decline_reason": null,
    ///       "declined_by": null,
    ///       "tags": [],
    ///       "created_at": "2026-07-19T14:56:54Z",
    ///       "updated_at": "2026-07-19T14:56:56Z"
    ///     }
    ///   ]
    /// }
    /// ```
    pub async fn send(self) -> Result<Page<Document>> {
        let mut segments = vec!["signers", self.signer_id.as_str(), "documents"];
        if self.compact {
            segments.push("search");
        }
        let path = self.http.path(&segments)?;
        let mut req = if self.workspace {
            self.http.request_workspace(Method::GET, &path)?
        } else {
            self.http.request_signer(Method::GET, &path)?
        };
        let mut q: Vec<(&str, String)> = Vec::new();
        if let Some(v) = self.envelope_id {
            q.push(("envelope_id", v));
        }
        crate::pagination::push_paging(&mut q, self.page, self.per_page);
        if let Some(v) = self.status {
            q.push(("status", v));
        }
        if let Some(v) = self.method {
            q.push(("method", v));
        }
        if let Some(v) = self.search {
            q.push(("search", v));
        }
        if !self.tags.is_empty() {
            q.push(("tags", self.tags.join(",")));
        }
        if let Some(v) = self.sort {
            q.push(("sort", v));
        }
        req = req.query(&q);
        self.http.send_paged(req).await
    }
}

/// Signer-facing endpoints.
///
/// Every method except the `*_as_workspace` variants requires a non-empty [`crate::Auth::AccessCode`]
/// and sends only that code; any other credential is refused with
/// [`crate::Error::Config`], an empty code with [`crate::Error::Validation`].
#[derive(Debug)]
pub struct SignerSelfApi<'a> {
    http: &'a HttpClient,
}

impl<'a> SignerSelfApi<'a> {
    pub(crate) fn new(http: &'a HttpClient) -> Self {
        Self { http }
    }

    /// Read the verified participant's role and handoff scope.
    /// `GET /signers/workflow`.
    ///
    /// # Request payload
    /// No body. Only the signer access code is sent in the query.
    ///
    /// # Response payload
    /// `handoff` is null when the participant cannot transfer the documents.
    /// Convert it with [`SignerReplacementPreview::try_from`](crate::models::SignerReplacementPreview).
    /// ```json
    /// {"status":200,"message":"","data":{"role":"signer","handoff":{"documents":[{"id":"doc_1","name":"contract.pdf"}],"channels":["Email"],"credits":0}}}
    /// ```
    pub async fn workflow(&self) -> Result<SignerWorkflow> {
        let req = self.http.request_signer(Method::GET, "signers/workflow")?;
        self.http.send_envelope(req).await
    }

    /// Transfer the pending documents once. `POST /signers/handoff`.
    /// Use the scope and channels from [`Self::workflow`]. A 409 means the
    /// document list changed. Refresh it and obtain confirmation again.
    ///
    /// # Request payload
    /// ```json
    /// {"document_ids":["doc_1"],"full_name":"Maria Silva","reason":"Authorized representative","email":"user@example.invalid"}
    /// ```
    /// # Response payload
    /// HTTP 200 expires the old pending links. `data` is an empty list.
    /// ```json
    /// {"status":200,"message":"","data":[]}
    /// ```
    pub async fn handoff(&self, body: &HandoffBody) -> Result<serde_json::Value> {
        super::assignments::validate_transfer(&body.document_ids, &body.reason)?;
        if body.full_name.trim().is_empty() {
            return Err(Error::Validation("a recipient name is required".into()));
        }
        let req = self
            .http
            .request_signer(Method::POST, "signers/handoff")?
            .json(body);
        self.http.send_envelope(req).await
    }

    /// Record a verified approver's decision without signing. `POST /signers/approve`.
    /// Pass `Some(true)` only after the approver has scrolled to the end.
    /// Use [`Self::decline`] to reject. A 409 means the review is no longer pending.
    ///
    /// # Request payload
    /// Pass `None` to omit the body.
    /// ```json
    /// {"scrolled_to_end":true}
    /// ```
    /// # Response payload
    /// HTTP 200 records approval. `data` is an empty list.
    /// ```json
    /// {"status":200,"message":"","data":[]}
    /// ```
    pub async fn approve(&self, scrolled_to_end: Option<bool>) -> Result<serde_json::Value> {
        let mut req = self.http.request_signer(Method::POST, "signers/approve")?;
        if let Some(scrolled) = scrolled_to_end {
            req = req.json(&serde_json::json!({"scrolled_to_end": scrolled}));
        }
        self.http.send_envelope(req).await
    }

    /// Retrieve the authenticated signer.
    ///
    /// `GET /signers/self`.
    ///
    /// # Request payload
    ///
    /// No request body. Resource identifiers are supplied in the route.
    ///
    /// # Response payload
    ///
    /// ```json
    /// {
    ///   "status": 200,
    ///   "message": "",
    ///   "data": {
    ///     "resource": "signer",
    ///     "id": "102d25a4a1b2c3d4e5f60718293a4b5c",
    ///     "full_name": "Maria Silva",
    ///     "email": "user@example.invalid",
    ///     "whatsapp_phone_number": "+5511998877665",
    ///     "government_id": null,
    ///     "has_accepted_terms": true,
    ///     "has_signature": true,
    ///     "has_initial": false,
    ///     "is_signature_reusable": true,
    ///     "verification_method": "Email"
    ///   }
    /// }
    /// ```
    pub async fn me(&self) -> Result<SignerSelf> {
        let req = self.http.request_signer(Method::GET, "signers/self")?;
        self.http.send_envelope(req).await
    }

    /// Read the current signer's identity document verification state.
    ///
    /// `GET /signers/identity-verification`. Requires [`Auth::AccessCode`](crate::Auth::AccessCode).
    /// `can_start` is true before any session exists or after `Expired`. A signer
    /// in `InReview` may continue signing; the account review holds certification.
    /// `Declined` and `Abandoned` require a new document and assignment.
    ///
    /// # Request payload
    ///
    /// No body. Query: `signer-access-code=example-redacted-access-code`.
    ///
    /// # Response payload
    ///
    /// ```json
    /// {
    ///   "status": 200, "message": "",
    ///   "data": {
    ///     "can_start": false, "status": "Pending",
    ///     "url": "https://verify.example.invalid/c/session-id#t=example-redacted-token",
    ///     "expires_at": "2026-10-16T12:00:00Z", "completed_at": null
    ///   }
    /// }
    /// ```
    pub async fn identity_verification(&self) -> Result<IdentityVerification> {
        let req = self
            .http
            .request_signer(Method::GET, "signers/identity-verification")?;
        self.http.send_envelope(req).await
    }

    /// Record explicit biometric-processing consent and open a hosted capture session.
    ///
    /// `POST /signers/identity-verification`. Requires [`Auth::AccessCode`](crate::Auth::AccessCode).
    /// Pass `true` only after the signer consents. Open the returned bearer URL
    /// unchanged, including its fragment; never log it or store it in the browser.
    /// Only absent or expired sessions can be started. Restarting an expired
    /// session is not billed again; a resend does not replace a live session.
    ///
    /// # Request payload
    ///
    /// Query: `signer-access-code=example-redacted-access-code`.
    ///
    /// ```json
    /// { "consent": true }
    /// ```
    ///
    /// # Response payload
    ///
    /// ```json
    /// {
    ///   "status": 200, "message": "",
    ///   "data": {
    ///     "id": "session-id",
    ///     "url": "https://verify.example.invalid/c/session-id#t=example-redacted-token",
    ///     "expires_at": "2026-10-16T12:00:00Z"
    ///   }
    /// }
    /// ```
    pub async fn start_identity_verification(
        &self,
        consent: bool,
    ) -> Result<IdentityVerificationSession> {
        if !consent {
            return Err(Error::Validation(
                "identity verification requires explicit biometric-processing consent".into(),
            ));
        }
        let req = self
            .http
            .request_signer(Method::POST, "signers/identity-verification")?
            .json(&serde_json::json!({ "consent": consent }));
        self.http.send_envelope(req).await
    }

    /// Accept the platform terms and discard the returned signer state.
    ///
    /// `PUT /signers/accept-terms`.
    ///
    /// # Request payload
    ///
    /// The request has no body. [`crate::Auth::AccessCode`] supplies the
    /// required `signer-access-code` query parameter.
    ///
    /// # Response payload
    ///
    /// ```json
    /// {
    ///   "status": 200,
    ///   "message": "",
    ///   "data": {"full_name":"Maria Silva","email":"user@example.invalid","has_accepted_terms":true}
    /// }
    /// ```
    pub async fn accept_terms(&self) -> Result<()> {
        let req = self
            .http
            .request_signer(Method::PUT, "signers/accept-terms")?;
        self.http.send_no_content(req).await
    }

    /// Accept the platform terms and return the updated signer state.
    ///
    /// `PUT /signers/accept-terms`. Same request and errors as
    /// [`accept_terms`](Self::accept_terms).
    ///
    /// # Request payload
    ///
    /// The request has no body. [`crate::Auth::AccessCode`] supplies the
    /// required `signer-access-code` query parameter.
    ///
    /// # Response payload
    ///
    /// ```json
    /// {
    ///   "status": 200,
    ///   "message": "",
    ///   "data": {"full_name":"Maria Silva","email":"user@example.invalid","has_accepted_terms":true}
    /// }
    /// ```
    pub async fn accept_terms_with_result(&self) -> Result<SignerTermsAcceptance> {
        let req = self
            .http
            .request_signer(Method::PUT, "signers/accept-terms")?;
        self.http.send_envelope(req).await
    }

    /// Stop automatic reminders for the signer's assignment or envelope.
    ///
    /// `PUT /signers/stop-reminders`. Calling it again changes nothing. Manual
    /// reminders and the notice before a deadline are unaffected.
    ///
    /// # Request payload
    ///
    /// The request has no body. [`crate::Auth::AccessCode`] supplies the
    /// required `signer-access-code` query parameter.
    ///
    /// # Response payload
    ///
    /// ```json
    /// {"status":200,"message":"","data":[]}
    /// ```
    pub async fn stop_reminders(&self) -> Result<()> {
        let req = self
            .http
            .request_signer(Method::PUT, "signers/stop-reminders")?;
        self.http.send_no_content(req).await
    }

    /// Save the language of the signing page and the signer's messages
    /// (`pt-BR` or `en`; regional variants such as `en-US` are saved as their
    /// language). It is kept for the signer's later requests in the workspace
    /// and works before verification. Returns the saved language.
    ///
    /// `PUT /signers/language`.
    ///
    /// # Request payload
    ///
    /// [`crate::Auth::AccessCode`] supplies the `signer-access-code` query
    /// parameter.
    ///
    /// ```json
    /// {"language": "en"}
    /// ```
    ///
    /// # Response payload
    ///
    /// ```json
    /// {"status": 200, "message": "", "data": {"language": "en"}}
    /// ```
    pub async fn set_language(&self, language: impl Into<String>) -> Result<String> {
        #[derive(Deserialize)]
        struct Saved {
            language: String,
        }
        let req = self
            .http
            .request_signer(Method::PUT, "signers/language")?
            .json(&serde_json::json!({ "language": language.into() }));
        let saved: Saved = self.http.send_envelope(req).await?;
        Ok(saved.language)
    }

    /// Verify the signer's identity using a one-time code.
    ///
    /// `POST /verify`.
    ///
    /// A `409` means the signer was replaced or their contact changed, so the
    /// code no longer counts: do not send it again. After too many wrong codes
    /// every attempt answers `429` for 15 minutes, the right code included.
    ///
    /// # Request payload
    ///
    /// [`crate::Auth::AccessCode`] supplies the signer access code as the
    /// documented query parameter.
    ///
    /// ```json
    /// { "verification-code": "123456" }
    /// ```
    ///
    /// # Response payload
    ///
    /// ```json
    /// {
    ///   "status": 200,
    ///   "message": "",
    ///   "data": []
    /// }
    /// ```
    pub async fn verify(&self, body: &VerifyCodeBody) -> Result<()> {
        let req = self
            .http
            .request_signer(Method::POST, "verify")?
            .json(&serde_json::json!({ "verification-code": body.code }));
        self.http.send_no_content(req).await
    }

    /// Confirm contact data, then retrieve the signer profile.
    ///
    /// Calls [`Self::confirm_data_only`] (`PUT /documents/{documentId}/signers/confirm-data`)
    /// followed by [`Self::me`] (`GET /signers/self`) to preserve the profile return value.
    /// A failed profile read does not undo the successful confirmation. Use
    /// `confirm_data_only` when the profile is not needed.
    ///
    /// # Request payload
    /// ```json
    /// {"email":"user@example.invalid","has_accepted_terms":true}
    /// ```
    /// The following profile read has no request body.
    ///
    /// # Response payload
    /// Confirmation returns:
    /// ```json
    /// {"status":200,"message":"","data":[]}
    /// ```
    /// The subsequent profile response supplies the returned signer:
    /// ```json
    /// {"status":200,"message":"","data":{"id":"signer_123","full_name":"Maria Silva","email":"user@example.invalid","has_accepted_terms":true}}
    /// ```
    pub async fn confirm_data<S: AsRef<str>>(
        &self,
        document_id: S,
        body: &ConfirmSignerDataBody,
    ) -> Result<Signer> {
        self.confirm_data_only(document_id, body).await?;
        let signer = self.me().await?;
        Ok(Signer {
            resource: signer.resource,
            id: signer.id,
            full_name: signer.full_name,
            email: signer.email,
            whatsapp_phone_number: signer.whatsapp_phone_number,
            government_id: signer.government_id,
            has_accepted_terms: signer.has_accepted_terms,
            language: signer.language,
        })
    }

    /// Confirm the contact required by the signer's methods, optionally accepting terms
    /// (`PUT /documents/{documentId}/signers/confirm-data`). An existing contact must match.
    /// Only email, WhatsApp phone number and terms acceptance are read by the API.
    ///
    /// # Request payload
    /// ```json
    /// {"email":"user@example.invalid","has_accepted_terms":true}
    /// ```
    ///
    /// # Response payload
    /// ```json
    /// {"status":200,"message":"","data":[]}
    /// ```
    pub async fn confirm_data_only<S: AsRef<str>>(
        &self,
        document_id: S,
        body: &ConfirmSignerDataBody,
    ) -> Result<()> {
        let path =
            self.http
                .path(&["documents", document_id.as_ref(), "signers", "confirm-data"])?;
        let req = self.http.request_signer(Method::PUT, &path)?.json(body);
        self.http.send_no_content(req).await
    }

    /// Retrieve the full signable document for the current signer.
    ///
    /// `GET /sign`.
    ///
    /// # Request payload
    ///
    /// No request body. Resource identifiers are supplied in the route.
    ///
    /// # Response payload
    ///
    /// ```json
    /// {
    ///   "status": 200,
    ///   "message": "",
    ///   "data": {
    ///     "id": "103acccd24234c07858ffddf6d84",
    ///     "account_id": "acc_1234567890abcdef12345678",
    ///     "template_id": null,
    ///     "name": "contract.pdf",
    ///     "status": "pending_signature",
    ///     "artifacts": {
    ///       "original": "https://api.example.invalid/v1/documents/103acccd24234c07858ffddf6d84/download/original",
    ///       "thumbnail": "https://api.example.invalid/v1/documents/103acccd24234c07858ffddf6d84/thumbnail"
    ///     },
    ///     "is_closed": false,
    ///     "signing_url": "https://app.assinafy.com.br/sign/103acccd24234c07858ffddf6d84",
    ///     "decline_reason": null,
    ///     "declined_by": null,
    ///     "tags": [],
    ///     "assignment": {
    ///       "resource": "assignment", "id": "103033c9d2cec233bf65eea04999",
    ///       "document_id": "103acccd24234c07858ffddf6d84", "created_at": "2026-07-19T14:57:00Z",
    ///       "method": "virtual", "expires_at": null, "message": null,
    ///       "items": []
    ///     },
    ///     "pages": [
    ///       { "id": "103acccd5c73af8009c3644af591", "number": 1, "height": 1651, "width": 1275 }
    ///     ],
    ///     "created_at": "2026-07-19T14:56:54Z",
    ///     "updated_at": "2026-07-19T14:56:56Z",
    ///     "current_signer": {
    ///       "id": "102d25a4a1b2c3d4e5f60718293a4b5c", "full_name": "Maria Silva",
    ///       "verification_method": "Email", "notification_methods": ["Email"],
    ///       "completed": false
    ///     },
    ///     "is_signer_access_closed": false,
    ///     "certified_copy": { "available": false, "notification_method": "Email", "resends_left": null }
    ///   }
    /// }
    /// ```
    pub async fn signable_document(&self) -> Result<Document> {
        self.signable_document_with_options(None, false, None).await
    }

    /// Retrieve the signable document and record the terms-acceptance flag.
    ///
    /// `GET /sign?has_accepted_terms={has_accepted_terms}`. The response is
    /// the same full [`Document`] payload shown by [`Self::signable_document`].
    /// For digital-certificate signers, confirm their data and accept the terms
    /// through [`Self::confirm_data`] before this request; the server checks
    /// that prerequisite before processing this query parameter.
    ///
    /// # Request payload
    ///
    /// No request body. Resource identifiers are supplied in the route. Query
    /// parameters are URL-encoded; only configured filters are sent.
    ///
    /// ```json
    /// { "has_accepted_terms": true }
    /// ```
    ///
    /// # Response payload
    ///
    /// The signable document; see [`signable_document`](Self::signable_document).
    ///
    /// ```json
    /// { "status": 200, "message": "", "data": {
    ///   "id": "document-id", "name": "example.pdf", "status": "pending_signature",
    ///   "pages": [], "artifacts": {}, "is_closed": false,
    ///   "current_signer": { "id": "102d25a4a1b2c3d4e5f60718293a4b5c", "full_name": "Maria Silva",
    ///     "verification_method": "Email", "notification_methods": ["Email"], "completed": false },
    ///   "is_signer_access_closed": false,
    ///   "certified_copy": { "available": false, "notification_method": "Email", "resends_left": null }
    /// } }
    /// ```
    pub async fn signable_document_with_accepted_terms(
        &self,
        has_accepted_terms: bool,
    ) -> Result<Document> {
        self.signable_document_with_options(Some(has_accepted_terms), false, None)
            .await
    }

    /// Sign one assignment with field values.
    ///
    /// `POST /documents/{document_id}/assignments/{assignment_id}`. Forwards to
    /// [`AssignmentsApi::sign`](crate::resources::AssignmentsApi::sign).
    ///
    /// For virtual signing send an empty array after confirming signer data.
    /// If the sender requires an image and [`SignerSelf::has_signature`] is false,
    /// use [`Self::upload_signature`] with [`SignerType::Signature`] first.
    /// A missing image returns `400 SignatureMissing`.
    /// For collect signing store both signature and initials first. Use
    /// [`Self::sign_with_values`] for checkboxes, JSON numbers and empty values.
    ///
    /// # Request payload
    ///
    /// ```json
    /// [
    ///   { "itemId": "103033c9d33326458deb74fc3052",
    ///     "fieldId": "102d25a48bc7357b93f9b8e01b24",
    ///     "pageId": "615213ed81b071f4293b2fc2", "value": "Signed by Maria Silva" }
    /// ]
    /// ```
    ///
    /// # Response payload
    ///
    /// The assignment as the signer reads it: no `signing_urls`, only the
    /// signer's own `items`, and the other parties' contact details and ID
    /// numbers null. Decode it as [`crate::models::Assignment`]
    /// when you need typed fields.
    ///
    /// ```json
    /// { "status": 200, "message": "", "data": {
    ///   "id": "103030ae6ce8df44ac1a5ba59781", "method": "collect",
    ///   "items": [ { "id": "103033c9d33326458deb74fc3052", "completed": true } ] } }
    /// ```
    pub async fn sign<D: AsRef<str>, A: AsRef<str>, I>(
        &self,
        document_id: D,
        assignment_id: A,
        items: I,
    ) -> Result<serde_json::Value>
    where
        I: IntoIterator<Item = SignDocumentItem>,
    {
        crate::resources::AssignmentsApi::new(self.http)
            .sign(document_id, assignment_id, items)
            .await
    }

    /// Submit mixed collect values with the signer's access code.
    ///
    /// `POST /documents/{document_id}/assignments/{assignment_id}`.
    /// Use the choices on the signer's item. Omit read-only items. The signer
    /// needs both a stored signature and initials before completing a collect request.
    ///
    /// # Request payload
    ///
    /// ```json
    /// [
    ///   {"itemId":"item_1","fieldId":"field_1","pageId":"page_1","value":true},
    ///   {"itemId":"item_2","fieldId":"field_2","pageId":"page_1","value":"Annual"},
    ///   {"itemId":"item_3","fieldId":"field_3","pageId":"page_1","value":0},
    ///   {"itemId":"item_4","fieldId":"field_4","pageId":"page_1","value":null}
    /// ]
    /// ```
    ///
    /// # Response payload
    ///
    /// The current assignment, limited to the signer's items.
    ///
    /// ```json
    /// {"status":200,"message":"","data":{"id":"assignment_1","method":"collect","items":[
    ///   {"id":"item_1","completed":true,"value":true},
    ///   {"id":"item_2","completed":true,"value":"Annual"},
    ///   {"id":"item_3","completed":true,"value":0},
    ///   {"id":"item_4","completed":true,"value":null}
    /// ]}}
    /// ```
    pub async fn sign_with_values(
        &self,
        document_id: impl AsRef<str>,
        assignment_id: impl AsRef<str>,
        items: impl IntoIterator<Item = SignDocumentItem<SignValue>>,
    ) -> Result<serde_json::Value> {
        crate::resources::AssignmentsApi::new(self.http)
            .sign_with_values(document_id, assignment_id, items)
            .await
    }

    /// Sign only after the signer has scrolled to the end of this document.
    /// The API records this declaration on documents requiring it. Pass `[]`
    /// for virtual signing or typed collect items as in [`Self::sign_with_values`].
    ///
    /// `POST /documents/{document_id}/assignments/{assignment_id}?scrolled_to_end=true`.
    ///
    /// # Request payload
    /// ```json
    /// [{"itemId":"item_1","fieldId":"field_1","pageId":"page_1","value":true}]
    /// ```
    /// # Response payload
    /// ```json
    /// {"status":200,"message":"","data":{"id":"assignment_1","method":"collect","items":[{"id":"item_1","completed":true,"value":true}]}}
    /// ```
    pub async fn sign_after_scroll(
        &self,
        document_id: impl AsRef<str>,
        assignment_id: impl AsRef<str>,
        items: impl IntoIterator<Item = SignDocumentItem<SignValue>>,
    ) -> Result<serde_json::Value> {
        super::AssignmentsApi::new(self.http)
            .send_items(document_id, assignment_id, items, true)
            .await
    }

    /// Decline one assignment.
    ///
    /// `PUT /documents/{document_id}/assignments/{assignment_id}/reject`. Forwards to
    /// [`AssignmentsApi::reject`](crate::resources::AssignmentsApi::reject).
    ///
    /// # Request payload
    ///
    /// `decline_reason` holds at most 2000 characters.
    ///
    /// ```json
    /// { "decline_reason": "I do not agree with clause 2." }
    /// ```
    ///
    /// # Response payload
    ///
    /// ```json
    /// { "status": 200, "message": "", "data": [] }
    /// ```
    pub async fn decline<D: AsRef<str>, A: AsRef<str>, R: AsRef<str>>(
        &self,
        document_id: D,
        assignment_id: A,
        reason: R,
    ) -> Result<()> {
        crate::resources::AssignmentsApi::new(self.http)
            .reject(document_id, assignment_id, reason)
            .await
    }

    /// Retrieve the document associated with a signer before verification.
    ///
    /// `GET /signers/{signer_id}/document`.
    ///
    /// # Request payload
    ///
    /// No request body. Resource identifiers are supplied in the route.
    ///
    /// # Response payload
    ///
    /// ```json
    /// {
    ///   "status": 200,
    ///   "message": "",
    ///   "data": {
    ///     "id": "103acccd24234c07858ffddf6d84",
    ///     "account_id": "acc_1234567890abcdef12345678",
    ///     "template_id": null,
    ///     "name": "contract.pdf",
    ///     "status": "pending_signature",
    ///     "artifacts": {
    ///       "original": "https://api.example.invalid/v1/documents/103acccd24234c07858ffddf6d84/download/original",
    ///       "thumbnail": "https://api.example.invalid/v1/documents/103acccd24234c07858ffddf6d84/thumbnail"
    ///     },
    ///     "is_closed": false,
    ///     "signing_url": "https://app.assinafy.com.br/sign/103acccd24234c07858ffddf6d84",
    ///     "decline_reason": null,
    ///     "declined_by": null,
    ///     "tags": [],
    ///     "assignment": {
    ///       "resource": "assignment", "id": "103033c9d2cec233bf65eea04999",
    ///       "document_id": "103acccd24234c07858ffddf6d84", "created_at": "2026-07-19T14:57:00Z",
    ///       "method": "virtual", "expires_at": null, "message": null,
    ///       "signers": [ { "id": "102d25a4a1b2c3d4e5f60718293a4b5c", "full_name": "Maria Silva",
    ///         "verification_method": "Email", "notification_methods": ["Email"],
    ///         "completed": false } ],
    ///       "copy_receivers": [], "items": [],
    ///       "summary": { "signer_count": 1, "completed_count": 0, "signers": [] }
    ///     },
    ///     "pages": [
    ///       { "id": "103acccd5c73af8009c3644af591", "number": 1, "height": 1651, "width": 1275 }
    ///     ],
    ///     "created_at": "2026-07-19T14:56:54Z",
    ///     "updated_at": "2026-07-19T14:56:56Z",
    ///     "current_signer": {
    ///       "id": "102d25a4a1b2c3d4e5f60718293a4b5c", "full_name": "Maria Silva",
    ///       "verification_method": "Email", "notification_methods": ["Email"],
    ///       "completed": false
    ///     },
    ///     "is_signer_access_closed": false,
    ///     "certified_copy": { "available": false, "notification_method": "Email", "resends_left": null }
    ///   }
    /// }
    /// ```
    pub async fn current_document<S: AsRef<str>>(&self, signer_id: S) -> Result<Document> {
        let path = self
            .http
            .path(&["signers", signer_id.as_ref(), "document"])?;
        let req = self.http.request_signer(Method::GET, &path)?;
        self.http.send_envelope(req).await
    }

    /// List documents visible to a signer, authenticated by the signer access
    /// code.
    ///
    /// `GET /signers/{signer_id}/documents`. Requires [`crate::Auth::AccessCode`];
    /// use [`list_documents_as_workspace`](Self::list_documents_as_workspace)
    /// to read the same list with an API key or user token.
    ///
    /// # Request payload
    ///
    /// See [`ListSignerDocumentsRequest::send`] for the route and query fields.
    ///
    /// # Response payload
    ///
    /// See [`ListSignerDocumentsRequest::send`] for the JSON response example.
    pub fn list_documents<S: Into<String>>(&self, signer_id: S) -> ListSignerDocumentsRequest<'_> {
        self.signer_documents(signer_id.into(), false)
    }

    /// List a signer's documents with the workspace credential (API key or
    /// user token) instead of a signer access code.
    ///
    /// `GET /signers/{signer_id}/documents`. Same query and response as
    /// [`list_documents`](Self::list_documents); refuses an
    /// [`crate::Auth::AccessCode`] client.
    ///
    /// # Request payload
    ///
    /// See [`ListSignerDocumentsRequest::send`] for the route and query fields.
    ///
    /// # Response payload
    ///
    /// See [`ListSignerDocumentsRequest::send`] for the JSON response example.
    pub fn list_documents_as_workspace<S: Into<String>>(
        &self,
        signer_id: S,
    ) -> ListSignerDocumentsRequest<'_> {
        self.signer_documents(signer_id.into(), true)
    }

    fn signer_documents(
        &self,
        signer_id: String,
        workspace: bool,
    ) -> ListSignerDocumentsRequest<'_> {
        ListSignerDocumentsRequest {
            http: self.http,
            signer_id,
            page: None,
            per_page: None,
            status: None,
            method: None,
            search: None,
            sort: None,
            workspace,
            envelope_id: None,
            tags: Vec::new(),
            compact: false,
        }
    }

    /// Search a signer's documents (lightweight).
    ///
    /// `GET /signers/{signer_id}/documents/search?search={term}`. Returns
    /// the first page of 20. For later pages or other filters use
    /// [`list_documents`](Self::list_documents) with
    /// [`compact`](ListSignerDocumentsRequest::compact).
    ///
    /// # Request payload
    ///
    /// No request body. Resource identifiers are supplied in the route. Query
    /// parameters are URL-encoded; only configured filters are sent.
    ///
    /// ```json
    /// {"search": "contract"}
    /// ```
    ///
    /// # Response payload
    ///
    /// ```json
    /// {
    ///   "status": 200,
    ///   "message": "",
    ///   "data": [
    ///     {
    ///       "id": "103acccd24234c07858ffddf6d84",
    ///       "account_id": "acc_1234567890abcdef12345678",
    ///       "template_id": null,
    ///       "name": "contract.pdf",
    ///       "status": "metadata_ready",
    ///       "artifacts": { "original": "https://api.example.invalid/v1/documents/103acccd24234c07858ffddf6d84/download/original" },
    ///       "is_closed": false,
    ///       "signing_url": "https://app.assinafy.com.br/sign/103acccd24234c07858ffddf6d84",
    ///       "decline_reason": null,
    ///       "declined_by": null,
    ///       "tags": [],
    ///       "created_at": "2026-07-19T14:56:54Z",
    ///       "updated_at": "2026-07-19T14:56:56Z"
    ///     }
    ///   ]
    /// }
    /// ```
    pub async fn search_documents<S: AsRef<str>, T: AsRef<str>>(
        &self,
        signer_id: S,
        term: T,
    ) -> Result<Page<Document>> {
        self.list_documents(signer_id.as_ref())
            .compact()
            .search(term.as_ref())
            .send()
            .await
    }

    /// Search a signer's documents with the workspace credential (API key or
    /// user token) instead of a signer access code.
    ///
    /// `GET /signers/{signer_id}/documents/search?search={term}`. Same query
    /// and response as [`search_documents`](Self::search_documents); refuses
    /// an [`crate::Auth::AccessCode`] client.
    ///
    /// # Request payload
    ///
    /// No request body. The search term is URL-encoded.
    /// ```json
    /// {"search":"contract"}
    /// ```
    ///
    /// # Response payload
    ///
    /// ```json
    /// {"status":200,"message":"","data":[{"id":"document_1","name":"contract.pdf","status":"pending_signature","artifacts":{"original":"https://api.example.invalid/v1/documents/document_1/download/original"},"is_closed":false,"signing_url":"https://app.example.invalid/sign/document_1","decline_reason":null,"declined_by":null,"tags":[],"created_at":"2026-12-23T12:00:00Z","updated_at":"2026-12-23T12:00:01Z"}]}
    /// ```
    pub async fn search_documents_as_workspace<S: AsRef<str>, T: AsRef<str>>(
        &self,
        signer_id: S,
        term: T,
    ) -> Result<Page<Document>> {
        self.list_documents_as_workspace(signer_id.as_ref())
            .compact()
            .search(term.as_ref())
            .send()
            .await
    }

    /// Sign multiple virtual documents at once.
    /// If any document requires an image, a signer without one receives
    /// `400 SignatureMissing`. See [`Self::upload_signature`].
    ///
    /// `PUT /signers/documents/sign-multiple`.
    ///
    /// # Request payload
    ///
    /// ```json
    /// {
    ///   "document_ids": [
    ///     "103acccd24234c07858ffddf6d84",
    ///     "103acccd9f0e1d2c3b4a5968778a"
    ///   ]
    /// }
    /// ```
    ///
    /// # Response payload
    ///
    /// ```json
    /// {
    ///   "status": 200,
    ///   "message": "",
    ///   "data": []
    /// }
    /// ```
    pub async fn sign_multiple(&self, body: &SignMultipleDocumentsBody) -> Result<()> {
        self.send_multiple(body, false).await
    }

    /// Sign virtual documents after the signer has scrolled to the end of
    /// every document requiring it. The declaration applies to the whole batch.
    /// `PUT /signers/documents/sign-multiple?scrolled_to_end=true`.
    ///
    /// # Request payload
    /// ```json
    /// {"document_ids":["document_1","document_2"]}
    /// ```
    /// # Response payload
    /// ```json
    /// {"status":200,"message":"","data":[]}
    /// ```
    pub async fn sign_multiple_after_scroll(&self, body: &SignMultipleDocumentsBody) -> Result<()> {
        self.send_multiple(body, true).await
    }

    async fn send_multiple(&self, body: &SignMultipleDocumentsBody, scrolled: bool) -> Result<()> {
        let mut req = self
            .http
            .request_signer(Method::PUT, "signers/documents/sign-multiple")?
            .json(body);
        if scrolled {
            req = req.query(&[("scrolled_to_end", true)]);
        }
        self.http.send_no_content(req).await
    }

    /// Decline multiple documents at once.
    ///
    /// `PUT /signers/documents/decline-multiple`.
    ///
    /// # Request payload
    ///
    /// ```json
    /// {
    ///   "document_ids": [
    ///     "103acccd24234c07858ffddf6d84",
    ///     "103acccd9f0e1d2c3b4a5968778a"
    ///   ],
    ///   "decline_reason": "Incorrect signer information"
    /// }
    /// ```
    ///
    /// # Response payload
    ///
    /// ```json
    /// {
    ///   "status": 200,
    ///   "message": "",
    ///   "data": []
    /// }
    /// ```
    pub async fn decline_multiple(&self, body: &DeclineMultipleDocumentsBody) -> Result<()> {
        super::assignments::validate_decline_reason(&body.decline_reason)?;
        let req = self
            .http
            .request_signer(Method::PUT, "signers/documents/decline-multiple")?
            .json(body);
        self.http.send_no_content(req).await
    }

    /// Download a signer-visible document artifact.
    ///
    /// `GET /signers/{signer_id}/documents/{document_id}/download/{artifact_name}`.
    ///
    /// Only `original` is available while the signer still has to sign;
    /// other artifacts return `403`. Certified copies are delivered to the
    /// original contact; use [`Self::resend_certified_copy`] to request one.
    /// The artifact argument remains for source compatibility.
    ///
    /// # Response
    ///
    /// The response body is the raw artifact bytes, not a JSON envelope. The
    /// returned tuple carries the bytes and the response `Content-Type`.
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
    /// Content-Type: application/pdf
    ///
    /// <artifact bytes>
    /// ```
    pub async fn download_document<S: AsRef<str>, D: AsRef<str>>(
        &self,
        signer_id: S,
        document_id: D,
        artifact: impl Into<ArtifactName>,
    ) -> Result<(Bytes, String)> {
        let artifact: ArtifactName = artifact.into();
        let path = self.http.path(&[
            "signers",
            signer_id.as_ref(),
            "documents",
            document_id.as_ref(),
            "download",
            artifact.as_str(),
        ])?;
        let req = self.http.request_signer(Method::GET, &path)?;
        self.http.send_download(req).await
    }

    /// Upload a signature or initial image.
    ///
    /// `POST /signature`. The body is a PNG or JPEG file; pass `image/png` or
    /// `image/jpeg` as `content_type` to match the bytes.
    ///
    /// The request body is the raw image bytes (not JSON); the image kind is
    /// selected via the `?type=signature|initial` query parameter.
    ///
    /// # Request payload
    ///
    /// Raw image bytes, with `Content-Type: image/png` or `image/jpeg`. Query
    /// parameter `type` selects the image. Use [`Self::upload_signature_with_reuse`]
    /// to set the reuse preference.
    ///
    /// ```text
    /// POST /signature?type=signature
    /// Content-Type: image/png
    ///
    /// <PNG bytes>
    /// ```
    ///
    /// # Response payload
    ///
    /// ```json
    /// {
    ///   "status": 200,
    ///   "message": "",
    ///   "data": []
    /// }
    /// ```
    pub async fn upload_signature(
        &self,
        kind: SignerType,
        content_type: &str,
        bytes: impl Into<Bytes>,
    ) -> Result<()> {
        self.upload_signature_with_reuse(kind, content_type, bytes, None)
            .await
    }

    /// Upload a signature or initial image, optionally setting the signer's
    /// `is_signature_reusable` flag.
    ///
    /// `POST /signature?type=signature|initial&reuse=true|false`.
    /// The body is a PNG or JPEG file; pass `image/png` or `image/jpeg` as
    /// `content_type` to match the bytes.
    ///
    /// `reuse = Some(v)` records whether the signer opted to reuse this
    /// signature in future processes; `None` omits the parameter and leaves
    /// the flag unchanged. This is the only endpoint that can set
    /// [`SignerSelf::is_signature_reusable`](crate::models::SignerSelf).
    ///
    /// # Request payload
    ///
    /// Raw image bytes, with `Content-Type: image/png` or `image/jpeg`. Query
    /// parameter `type` selects the image. Use [`Self::upload_signature_with_reuse`]
    /// to set the reuse preference.
    ///
    /// ```text
    /// POST /signature?type=signature&reuse=true
    /// Content-Type: image/png
    ///
    /// <PNG bytes>
    /// ```
    ///
    /// # Response payload
    ///
    /// ```json
    /// {
    ///   "status": 200,
    ///   "message": "",
    ///   "data": []
    /// }
    /// ```
    pub async fn upload_signature_with_reuse(
        &self,
        kind: SignerType,
        content_type: &str,
        bytes: impl Into<Bytes>,
        reuse: Option<bool>,
    ) -> Result<()> {
        let bytes = bytes.into();
        let mut req = self
            .http
            .request_signer(Method::POST, "signature")?
            .query(&[("type", kind.as_str())]);
        if let Some(v) = reuse {
            req = req.query(&[("reuse", v)]);
        }
        let req = req
            .header(reqwest::header::CONTENT_TYPE, content_type)
            .body(bytes);
        self.http.send_no_content(req).await
    }

    /// Download the previously uploaded signature or initial image.
    ///
    /// `GET /signature/{type}`.
    ///
    /// # Response
    ///
    /// The response body is the raw image bytes, not a JSON envelope. The
    /// returned tuple carries the bytes and the response `Content-Type`.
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
    pub async fn download_signature(&self, kind: SignerType) -> Result<(Bytes, String)> {
        let path = self.http.path(&["signature", kind.as_str()])?;
        let req = self.http.request_signer(Method::GET, &path)?;
        self.http.send_download(req).await
    }
}

impl SignerSelfApi<'_> {
    /// Read the sending workspace's branding, including before verification or after deletion.
    /// `GET /sign/theme`.
    /// # Request payload
    /// No body or query parameters other than the signer access code.
    /// # Response payload
    /// ```json
    /// {"status":200,"message":"","data":{"account_name":"Example Workspace","primary_color":"2072b9","secondary_color":"ffffff","logo":null}}
    /// ```
    pub async fn theme(&self) -> Result<crate::models::AccountTheme> {
        let req = self.http.request_signer(Method::GET, "sign/theme")?;
        self.http.send_envelope(req).await
    }
    /// Download the sending workspace's logo. Returns `404` when none is set.
    /// `GET /sign/logo`.
    /// # Request payload
    /// No body or query parameters other than the signer access code.
    /// # Response payload
    /// ```text
    /// HTTP/1.1 200 OK
    /// Content-Type: image/png
    ///
    /// <image bytes>
    /// ```
    pub async fn download_logo(&self) -> Result<(Bytes, String)> {
        let req = self.http.request_signer(Method::GET, "sign/logo")?;
        self.http.send_download(req).await
    }
    /// Read the signing document with optional envelope context or another envelope document.
    /// `GET /sign`. A closed code returns a reduced document; a preparing document returns `409`.
    /// # Request payload
    /// ```json
    /// {"has_accepted_terms":true,"expand":"envelope","document_id":"document-id"}
    /// ```
    /// # Response payload
    /// ```json
    /// {"status":200,"message":"","data":{"id":"document-id","name":"example.pdf","status":"certificated","current_signer":{"id":"signer-id","completed":true},"is_signer_access_closed":true,"certified_copy":{"available":true,"notification_method":"Email","resends_left":null}}}
    /// ```
    pub async fn signable_document_with_options(
        &self,
        has_accepted_terms: Option<bool>,
        expand_envelope: bool,
        document_id: Option<&str>,
    ) -> Result<Document> {
        self.signable_document_with_expand(
            has_accepted_terms,
            expand_envelope.then_some("envelope"),
            document_id,
        )
        .await
    }

    /// Read signing requirements with `GET /sign`. Expand `require_scroll_to_end`,
    /// `envelope` or both. Closed codes omit the scrolling requirement.
    /// Only pass `Some(true)` for terms the signer actually accepted.
    ///
    /// # Request payload
    /// Optional query parameters, no request body.
    /// ```json
    /// {"expand":"envelope,require_scroll_to_end","document_id":"document_1"}
    /// ```
    /// # Response payload
    /// ```json
    /// {"status":200,"message":"","data":{"id":"document_1","name":"Agreement.pdf","status":"pending_signature","envelope":{"id":"envelope_1","name":"Agreement"},"is_signer_access_closed":false,"current_signer":{"id":"signer_1","completed":false},"require_scroll_to_end":true,"certified_copy":{"available":false,"notification_method":"Email","resends_left":null}}}
    /// ```
    pub async fn signable_document_with_expand(
        &self,
        has_accepted_terms: Option<bool>,
        expand: Option<&str>,
        document_id: Option<&str>,
    ) -> Result<Document> {
        let mut req = self.http.request_signer(Method::GET, "sign")?;
        if let Some(accepted) = has_accepted_terms {
            req = req.query(&[("has_accepted_terms", accepted)]);
        }
        if let Some(expand) = expand {
            req = req.query(&[("expand", expand)]);
        }
        if let Some(id) = document_id {
            if id.trim().is_empty() {
                return Err(Error::Validation("document_id must not be empty".into()));
            }
            req = req.query(&[("document_id", id)]);
        }
        self.http.send_data(req).await
    }
    /// Resend the certified copy to the original contact, including after access-code closure.
    /// `POST /sign/certified-copy`. E-mail allows one request per two minutes and ten per day;
    /// WhatsApp allows one resend. The new download link lasts 30 minutes.
    /// # Request payload
    /// Omit `document_id` for the current document, or select another document in its envelope.
    /// ```json
    /// {"document_id":"document-id"}
    /// ```
    /// # Response payload
    /// ```json
    /// {"status":200,"message":"","data":{"available":true,"notification_method":"Email","resends_left":null,"sent_to":"u***@example.invalid"}}
    /// ```
    pub async fn resend_certified_copy(
        &self,
        document_id: Option<&str>,
    ) -> Result<crate::models::signer::CertifiedCopyResult> {
        let mut req = self
            .http
            .request_signer(Method::POST, "sign/certified-copy")?;
        if let Some(id) = document_id {
            if id.trim().is_empty() {
                return Err(Error::Validation("document_id must not be empty".into()));
            }
            req = req.json(&serde_json::json!({"document_id":id}));
        }
        self.http.send_envelope(req).await
    }
}

impl SignerSelfApi<'_> {
    /// Read the current document and its envelope before verification.
    /// `GET /signers/{signer_id}/document?expand=envelope`.
    /// # Request payload
    /// ```json
    /// {"expand":"envelope"}
    /// ```
    /// # Response payload
    /// ```json
    /// {"status":200,"message":"","data":{"id":"document-id","name":"example.pdf","status":"pending_signature","current_signer":{"id":"signer-id","verification_method":"Email","notification_methods":["Email"],"completed":false},"is_signer_access_closed":false,"certified_copy":{"available":false,"notification_method":"Email","resends_left":null},"envelope":{"id":"envelope-id","name":"Example envelope"}}}
    /// ```
    pub async fn current_document_with_envelope(
        &self,
        signer_id: impl AsRef<str>,
    ) -> Result<Document> {
        let path = self
            .http
            .path(&["signers", signer_id.as_ref(), "document"])?;
        let req = self
            .http
            .request_signer(Method::GET, &path)?
            .query(&[("expand", "envelope")]);
        self.http.send_envelope(req).await
    }
    /// Search a signer's documents within an envelope using their access code.
    /// `GET /signers/{signer_id}/documents/search`.
    /// # Request payload
    /// ```json
    /// {"search":"contract","envelope_id":"envelope-id"}
    /// ```
    /// # Response payload
    /// ```json
    /// {"status":200,"message":"","data":[{"id":"document-id","name":"contract.pdf","status":"pending_signature"}]}
    /// ```
    pub async fn search_documents_in_envelope(
        &self,
        signer_id: impl AsRef<str>,
        term: impl AsRef<str>,
        envelope_id: impl AsRef<str>,
    ) -> Result<Page<Document>> {
        self.list_documents(signer_id.as_ref())
            .compact()
            .search(term.as_ref())
            .envelope_id(envelope_id.as_ref())
            .send()
            .await
    }
    /// Search a signer's envelope documents with a workspace API key or user token.
    /// `GET /signers/{signer_id}/documents/search`.
    /// # Request payload
    /// ```json
    /// {"search":"contract","envelope_id":"envelope-id"}
    /// ```
    /// # Response payload
    /// ```json
    /// {"status":200,"message":"","data":[{"id":"document-id","name":"contract.pdf","status":"pending_signature"}]}
    /// ```
    pub async fn search_documents_in_envelope_as_workspace(
        &self,
        signer_id: impl AsRef<str>,
        term: impl AsRef<str>,
        envelope_id: impl AsRef<str>,
    ) -> Result<Page<Document>> {
        self.list_documents_as_workspace(signer_id.as_ref())
            .compact()
            .search(term.as_ref())
            .envelope_id(envelope_id.as_ref())
            .send()
            .await
    }
}
