//! Document endpoints.

use std::path::Path;

use bytes::Bytes;
use reqwest::Method;

use crate::error::{Error, Result};
use crate::http::{DOCUMENT_TYPES, FilePart, HttpClient};
use crate::models::{
    ArtifactName, Document, DocumentRetention, DocumentSignerCapacity, DocumentStatusInfo,
    DocumentVerification, Signer, SignerNotificationHistory,
};
use crate::pagination::Page;

/// Builder for `GET /accounts/{account_id}/documents`.
#[derive(Debug, Default, Clone)]
pub struct ListDocumentsRequest {
    page: Option<u32>,
    per_page: Option<u32>,
    search: Option<String>,
    sort: Option<String>,
    status: Option<String>,
    envelope_id: Option<String>,
    tags: Vec<String>,
    method: Option<String>,
}

impl ListDocumentsRequest {
    /// 1-based page number.
    pub fn page(mut self, page: u32) -> Self {
        self.page = Some(page);
        self
    }

    /// Results per page: 20 by default, at most 50 (a larger value answers 50).
    pub fn per_page(mut self, per_page: u32) -> Self {
        self.per_page = Some(per_page);
        self
    }

    /// Free-text search term.
    pub fn search<S: Into<String>>(mut self, term: S) -> Self {
        self.search = Some(term.into());
        self
    }

    /// Sort by `name` or `updated_at`, ascending; prefix with `-` for
    /// descending (`-updated_at` is the default). Other values are ignored.
    pub fn sort<S: Into<String>>(mut self, sort: S) -> Self {
        self.sort = Some(sort.into());
        self
    }

    /// Restrict results to documents in an envelope.
    pub fn envelope_id(mut self, id: impl Into<String>) -> Self {
        self.envelope_id = Some(id.into());
        self
    }

    /// Filter by status code.
    pub fn status<S: Into<String>>(mut self, status: S) -> Self {
        self.status = Some(status.into());
        self
    }

    /// Filter by tag identifiers; only documents having all listed tags match.
    pub fn tags<I, S>(mut self, tags: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.tags = tags.into_iter().map(Into::into).collect();
        self
    }

    /// Filter by assignment method.
    pub fn method<S: Into<String>>(mut self, method: S) -> Self {
        self.method = Some(method.into());
        self
    }

    fn into_query(self) -> Vec<(&'static str, String)> {
        let mut q = Vec::new();
        crate::pagination::push_paging(&mut q, self.page, self.per_page);
        if let Some(v) = self.search {
            q.push(("search", v));
        }
        if let Some(v) = self.sort {
            q.push(("sort", v));
        }
        if let Some(v) = self.envelope_id {
            q.push(("envelope_id", v));
        }
        if let Some(v) = self.status {
            q.push(("status", v));
        }
        if !self.tags.is_empty() {
            q.push(("tags", self.tags.join(",")));
        }
        if let Some(v) = self.method {
            q.push(("method", v));
        }
        q
    }
}

/// Builder for `GET /accounts/{account_id}/documents/search` — the lightweight
/// document search endpoint.
#[derive(Debug, Clone)]
pub struct SearchDocumentsRequest {
    search: String,
    awaiting_certification: bool,
    status: Option<String>,
    method: Option<String>,
    tags: Vec<String>,
    envelope_id: Option<String>,
    sort: Option<String>,
    page: Option<u32>,
    per_page: Option<u32>,
}

impl SearchDocumentsRequest {
    /// Build a search request for the given free-text term. An empty term is
    /// not sent, so `new("")` filters by status, envelope or sort alone.
    pub fn new<S: Into<String>>(term: S) -> Self {
        Self {
            search: term.into(),
            awaiting_certification: false,
            status: None,
            method: None,
            tags: Vec::new(),
            envelope_id: None,
            sort: None,
            page: None,
            per_page: None,
        }
    }

    /// Restrict results to documents in an envelope.
    pub fn envelope_id(mut self, id: impl Into<String>) -> Self {
        self.envelope_id = Some(id.into());
        self
    }

    /// Filter by signature method: `virtual` or `collect`.
    pub fn method<S: Into<String>>(mut self, method: S) -> Self {
        self.method = Some(method.into());
        self
    }

    /// Only documents that have all these tag IDs.
    pub fn tags<I, S>(mut self, tags: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.tags = tags.into_iter().map(Into::into).collect();
        self
    }

    /// Include [Document::awaiting_certification] in each result.
    pub fn expand_awaiting_certification(mut self) -> Self {
        self.awaiting_certification = true;
        self
    }

    /// Filter by status code.
    pub fn status<S: Into<String>>(mut self, status: S) -> Self {
        self.status = Some(status.into());
        self
    }

    /// Sort by `name` or `updated_at`, ascending; prefix with `-` for
    /// descending (`-updated_at` is the default). Other values are ignored.
    pub fn sort<S: Into<String>>(mut self, sort: S) -> Self {
        self.sort = Some(sort.into());
        self
    }

    /// 1-based page number.
    pub fn page(mut self, page: u32) -> Self {
        self.page = Some(page);
        self
    }

    /// Results per page: 20 by default, at most 50 (a larger value answers 50).
    pub fn per_page(mut self, per_page: u32) -> Self {
        self.per_page = Some(per_page);
        self
    }

    fn into_query(self) -> Vec<(&'static str, String)> {
        let mut q = Vec::new();
        if self.awaiting_certification {
            q.push(("expand", "awaiting_certification".into()));
        }
        if !self.search.is_empty() {
            q.push(("search", self.search));
        }
        if let Some(v) = self.envelope_id {
            q.push(("envelope_id", v));
        }
        if let Some(v) = self.status {
            q.push(("status", v));
        }
        if let Some(v) = self.method {
            q.push(("method", v));
        }
        if !self.tags.is_empty() {
            q.push(("tags", self.tags.join(",")));
        }
        if let Some(v) = self.sort {
            q.push(("sort", v));
        }
        crate::pagination::push_paging(&mut q, self.page, self.per_page);
        q
    }
}

/// Body for `POST /accounts/{account_id}/documents` (multipart/form-data).
///
/// The API requires a `file` part holding a PDF, DOC, DOCX or ODT file
/// (≤ 25 MB, ≤ 2000 pages). The part's MIME type follows the file name's
/// extension (`.pdf`, `.doc`, `.docx`, `.odt`) and defaults to
/// `application/pdf`. An optional `team_id` text part files the document
/// under a team.
pub struct UploadDocumentRequest {
    file: FilePart,
    team_id: Option<String>,
    idempotency_key: Option<String>,
}

impl UploadDocumentRequest {
    /// Construct from in-memory bytes.
    pub fn from_bytes<S: Into<String>>(filename: S, bytes: impl Into<Bytes>) -> Self {
        Self::from_part(FilePart::new(filename.into(), bytes.into(), DOCUMENT_TYPES))
    }

    /// Construct by reading a local file.
    pub async fn from_path<P: AsRef<Path>>(path: P) -> Result<Self> {
        FilePart::read(path.as_ref(), DOCUMENT_TYPES)
            .await
            .map(Self::from_part)
    }

    fn from_part(file: FilePart) -> Self {
        Self {
            file,
            team_id: None,
            idempotency_key: None,
        }
    }

    /// Override the MIME type inferred from the file name.
    pub fn content_type<S: Into<String>>(mut self, mime: S) -> Self {
        self.file.mime = mime.into();
        self
    }

    /// File the document under a team the caller belongs to (owners: any
    /// team). Without it, the whole workspace sees the document.
    pub fn team_id<S: Into<String>>(mut self, team_id: S) -> Self {
        self.team_id = Some(team_id.into());
        self
    }

    /// Set the `Idempotency-Key` header. Retrying with the same key after a
    /// lost response returns the document the first request created. Use a new
    /// key for each document you mean to create. An empty key, or an OAuth
    /// token without `documents:read`, gives no such protection.
    pub fn idempotency_key(mut self, key: impl Into<String>) -> Self {
        self.idempotency_key = Some(key.into());
        self
    }
}

/// Document endpoints.
#[derive(Debug)]
pub struct DocumentsApi<'a> {
    http: &'a HttpClient,
}

impl<'a> DocumentsApi<'a> {
    pub(crate) fn new(http: &'a HttpClient) -> Self {
        Self { http }
    }

    /// Read signer capacities (`GET /documents/{documentId}/signer-capacities`).
    /// Requires a workspace credential and `documents:read` for OAuth.
    /// Returns an empty list before the document is assigned.
    ///
    /// # Request payload
    /// No body or query parameters.
    ///
    /// # Response payload
    /// ```json
    /// {"status":200,"message":"","data":[{"signer_id":"signer_123","sign_as":"Witness"}]}
    /// ```
    pub async fn signer_capacities(
        &self,
        document_id: &str,
    ) -> Result<Vec<DocumentSignerCapacity>> {
        let path = self
            .http
            .path(&["documents", document_id, "signer-capacities"])?;
        let req = self.http.request_workspace(Method::GET, &path)?;
        self.http.send_envelope(req).await
    }

    /// Read delivery/open times (`GET /documents/{documentId}/notification-history`).
    /// Requires a workspace credential and `documents:read` for OAuth.
    /// Link scanners can open mail before the recipient. A failed invitation
    /// or reminder may also trigger `signature_request_delivery_failed`.
    /// Check `error_code` before deciding how to contact the signer.
    ///
    /// # Request payload
    /// No body or query parameters.
    ///
    /// # Response payload
    /// ```json
    /// {"status":200,"message":"","data":[{"signer_id":"signer_123","notification_history":[{"event":"signature_request","status":"delivered","error_code":null,"error_message":null,"sent_at":"2026-11-24T12:00:00Z","failed_at":null,"delivered_at":"2026-11-24T12:00:05Z","opened_at":null}]}]}
    /// ```
    pub async fn notification_history(
        &self,
        document_id: &str,
    ) -> Result<Vec<SignerNotificationHistory>> {
        let path = self
            .http
            .path(&["documents", document_id, "notification-history"])?;
        let req = self.http.request_workspace(Method::GET, &path)?;
        self.http.send_envelope(req).await
    }

    /// Read watchers (`GET /documents/{documentId}/watchers`).
    /// Deleted contacts are omitted. OAuth application tokens cannot use this route.
    ///
    /// # Request payload
    /// No body or query parameters.
    ///
    /// # Response payload
    /// ```json
    /// {"status":200,"message":"","data":[{"id":"signer_123","full_name":"Maria Silva","email":"user@example.invalid","whatsapp_phone_number":null,"government_id":null,"has_accepted_terms":false}]}
    /// ```
    pub async fn watchers(&self, document_id: &str) -> Result<Vec<Signer>> {
        let path = self.http.path(&["documents", document_id, "watchers"])?;
        let req = self.http.request_workspace(Method::GET, &path)?;
        self.http.send_envelope(req).await
    }

    /// Replace watchers (`PUT /documents/{documentId}/watchers`).
    /// Up to ten workspace contacts with email addresses receive an outcome email
    /// without a link or attachment. An empty list clears them. Closed documents
    /// and OAuth application tokens are refused by the API.
    ///
    /// # Request payload
    /// ```json
    /// {"watcher_ids":["signer_123"]}
    /// ```
    ///
    /// # Response payload
    /// ```json
    /// {"status":200,"message":"","data":[{"id":"signer_123","full_name":"Maria Silva","email":"user@example.invalid","whatsapp_phone_number":null,"government_id":null,"has_accepted_terms":false}]}
    /// ```
    pub async fn set_watchers(
        &self,
        document_id: &str,
        watcher_ids: &[String],
    ) -> Result<Vec<Signer>> {
        if watcher_ids.len() > 10 || watcher_ids.iter().any(|id| id.trim().is_empty()) {
            return Err(Error::Validation(
                "watcher_ids requires at most ten non-empty contact IDs".into(),
            ));
        }
        let path = self.http.path(&["documents", document_id, "watchers"])?;
        let req = self
            .http
            .request_workspace(Method::PUT, &path)?
            .json(&serde_json::json!({"watcher_ids":watcher_ids}));
        self.http.send_envelope(req).await
    }

    /// List all known document statuses.
    ///
    /// `GET /documents/statuses`.
    ///
    /// # Request payload
    ///
    /// No request body. Resource identifiers are supplied in the route.
    ///
    /// # Response payload
    ///
    /// ```json
    /// { "status": 200, "message": "", "data": [
    ///   { "code": "metadata_ready", "deletable": true },
    ///   { "code": "uploaded", "deletable": false }
    /// ]}
    /// ```
    pub async fn statuses(&self) -> Result<Vec<DocumentStatusInfo>> {
        let req = self.http.request(Method::GET, "documents/statuses")?;
        self.http.send_envelope(req).await
    }

    /// List documents in an account.
    ///
    /// `GET /accounts/{account_id}/documents`. Paginated via `X-Pagination-*`
    /// response headers; `data` is a bare array of documents.
    ///
    /// # Request payload
    ///
    /// No request body. Resource identifiers are supplied in the route. Query
    /// parameters are URL-encoded; only configured filters are sent.
    ///
    /// ```json
    /// {"page": 1, "per-page": 20, "search": "contract", "sort": "-updated_at", "envelope_id": "103e4af8c99c19de9cabda1d22c4", "status": "metadata_ready", "tags": "tag_example_1,tag_example_2", "method": "virtual"}
    /// ```
    ///
    /// # Response payload
    ///
    /// ```json
    /// { "status": 200, "message": "", "data": [
    ///   { "id": "103acccd24234c07858ffddf6d84", "account_id": "102d25a4a1b2c3d4e5f60718", "template_id": null,
    ///     "name": "contract.pdf", "status": "metadata_ready",
    ///     "artifacts": {
    ///       "original": "https://api.example.invalid/v1/documents/103acccd24234c07858ffddf6d84/download/original",
    ///       "thumbnail": "https://api.example.invalid/v1/documents/103acccd24234c07858ffddf6d84/thumbnail" },
    ///     "is_closed": false, "signing_url": "https://app.example.invalid/sign/103acccd24234c07858ffddf6d84", "decline_reason": null,
    ///     "declined_by": null, "tags": [], "created_at": "2026-07-19T14:56:54Z",
    ///     "updated_at": "2026-07-19T14:56:56Z", "assignment": null,
    ///     "pages": [ { "id": "103acccd7080eeee6abb709dfa0e", "number": 1, "width": 1275, "height": 1651,
    ///       "download_url": "https://api.example.invalid/v1/documents/103acccd24234c07858ffddf6d84/pages/103acccd7080eeee6abb709dfa0e/download" } ] }
    /// ]}
    /// ```
    pub async fn list<S: AsRef<str>>(
        &self,
        account_id: S,
        req: ListDocumentsRequest,
    ) -> Result<Page<Document>> {
        let path = self
            .http
            .path(&["accounts", account_id.as_ref(), "documents"])?;
        let query = req.into_query();
        let mut request = self.http.request(Method::GET, &path)?;
        request = request.query(&query);
        self.http.send_paged(request).await
    }

    /// Upload a new document.
    ///
    /// `POST /accounts/{account_id}/documents`. Accepts either an enveloped or
    /// a direct response so the SDK keeps working if the API ever returns the
    /// document object without the `{ status, message, data }` wrapper.
    ///
    /// The request is `multipart/form-data` with a single `file` part (a PDF,
    /// DOC, DOCX or ODT file); there is no JSON request body. A freshly uploaded document is returned in
    /// status `"uploaded"` with only the `original` artifact and empty `pages`;
    /// the `thumbnail` artifact and `pages` appear once processing completes.
    ///
    /// # Request payload
    ///
    /// Multipart form (`multipart/form-data`) with a binary `file` part and,
    /// when [`UploadDocumentRequest::team_id`] is set, a `team_id` text part.
    /// [`UploadDocumentRequest::idempotency_key`] adds an `Idempotency-Key` header.
    ///
    /// ```text
    /// Content-Disposition: form-data; name="file"; filename="example.pdf"
    /// Content-Type: application/pdf
    ///
    /// <file bytes>
    ///
    /// Content-Disposition: form-data; name="team_id"
    ///
    /// 10a3f2c4e5d6b7a8c9d0e1f2a3b4
    /// ```
    ///
    /// # Response payload
    ///
    /// ```json
    /// { "status": 200, "message": "", "data": {
    ///   "resource": "document", "id": "103b03a4e5f14a2c9d7e0011a2b3", "account_id": "102d25a4a1b2c3d4e5f60718",
    ///   "template_id": null, "name": "contract.pdf", "status": "uploaded",
    ///   "artifacts": { "original": "https://api.example.invalid/v1/documents/103b03a4e5f14a2c9d7e0011a2b3/download/original" }, "is_closed": false,
    ///   "signing_url": "https://app.example.invalid/sign/103b03a4e5f14a2c9d7e0011a2b3", "decline_reason": null, "declined_by": null,
    ///   "tags": [], "created_at": "2026-07-20T16:30:21Z",
    ///   "updated_at": "2026-07-20T16:30:21Z", "pages": [] } }
    /// ```
    pub async fn upload<S: AsRef<str>>(
        &self,
        account_id: S,
        upload: UploadDocumentRequest,
    ) -> Result<Document> {
        let path = self
            .http
            .path(&["accounts", account_id.as_ref(), "documents"])?;
        let mut form = upload.file.into_form()?;
        if let Some(team_id) = upload.team_id {
            form = form.text("team_id", team_id);
        }
        let req = self.http.request(Method::POST, &path)?.multipart(form);
        let req = super::with_idempotency_key(req, upload.idempotency_key.as_deref());
        self.http.send_data(req).await
    }

    /// Search documents in an account (lightweight).
    ///
    /// `GET /accounts/{account_id}/documents/search`. Like [`list`](Self::list)
    /// this is paginated via `X-Pagination-*` headers, but it is optimised for
    /// free-text lookups and returns a trimmed document shape.
    ///
    /// # Request payload
    ///
    /// No request body. Resource identifiers are supplied in the route. Query
    /// parameters are URL-encoded; only configured filters are sent.
    ///
    /// ```json
    /// {"search": "contract", "expand": "awaiting_certification", "status": "metadata_ready", "sort": "-updated_at", "page": 1, "per-page": 20}
    /// ```
    ///
    /// # Response payload
    ///
    /// ```json
    /// { "status": 200, "message": "", "data": [
    ///   { "id": "103acccd24234c07858ffddf6d84", "name": "contract.pdf", "status": "metadata_ready",
    ///     "account_id": "102d25a4a1b2c3d4e5f60718", "awaiting_certification": false,
    ///     "artifacts": { "original": "https://api.example.invalid/v1/documents/103acccd24234c07858ffddf6d84/download/original" }, "tags": [] }
    /// ]}
    /// ```
    pub async fn search<S: AsRef<str>>(
        &self,
        account_id: S,
        req: SearchDocumentsRequest,
    ) -> Result<Page<Document>> {
        let path = self
            .http
            .path(&["accounts", account_id.as_ref(), "documents", "search"])?;
        let request = self
            .http
            .request(Method::GET, &path)?
            .query(&req.into_query());
        self.http.send_paged(request).await
    }

    /// Retrieve a document.
    ///
    /// `GET /documents/{document_id}`. With a signer access code the
    /// assignment carries only that signer's own items (no other signers,
    /// signing links, copy receivers or summary), and a closed code answers
    /// `410`.
    ///
    /// # Request payload
    ///
    /// No request body. Resource identifiers are supplied in the route.
    ///
    /// # Response payload
    ///
    /// ```json
    /// { "status": 200, "message": "", "data": {
    ///   "id": "103acccd24234c07858ffddf6d84", "account_id": "102d25a4a1b2c3d4e5f60718", "template_id": null,
    ///   "name": "contract.pdf", "status": "metadata_ready",
    ///   "artifacts": {
    ///     "original": "https://api.example.invalid/v1/documents/103acccd24234c07858ffddf6d84/download/original",
    ///     "thumbnail": "https://api.example.invalid/v1/documents/103acccd24234c07858ffddf6d84/thumbnail" },
    ///   "is_closed": false,
    ///   "verification_code": null, "verification_url": null,
    ///   "has_contract": true, "tags": [], "assignment": null,
    ///   "pages": [ { "id": "103acccd7080eeee6abb709dfa0e", "number": 1, "width": 1275, "height": 1651,
    ///     "download_url": "https://api.example.invalid/v1/documents/103acccd24234c07858ffddf6d84/pages/103acccd7080eeee6abb709dfa0e/download" } ] } }
    /// ```
    pub async fn get<S: AsRef<str>>(&self, document_id: S) -> Result<Document> {
        let path = self.http.path(&["documents", document_id.as_ref()])?;
        let req = self.http.request(Method::GET, &path)?;
        self.http.send_envelope(req).await
    }

    /// Retrieve a document with optional envelope expansions.
    ///
    /// `GET /documents/{document_id}?expand=envelope_id,envelope`.
    ///
    /// # Request payload
    ///
    /// No body. `expand` is a comma-separated list of `envelope_id` and `envelope`.
    ///
    /// # Response payload
    ///
    /// ```json
    /// {"status":200,"message":"","data":{"id":"103acccd24234c07858ffddf6d84","name":"Contract.pdf","status":"metadata_ready","envelope_id":"103e4af8c99c19de9cabda1d22c4","envelope":{"id":"103e4af8c99c19de9cabda1d22c4","name":"Contract"}}}
    /// ```
    pub async fn get_with_expand<S: AsRef<str>>(
        &self,
        document_id: S,
        expand: &str,
    ) -> Result<Document> {
        let path = self.http.path(&["documents", document_id.as_ref()])?;
        let req = self
            .http
            .request(Method::GET, &path)?
            .query(&[("expand", expand)]);
        self.http.send_envelope(req).await
    }

    /// Rename a document.
    ///
    /// `PATCH /documents/{document_id}` with body `{ "name": "New name.pdf" }`
    /// (`name` is required, max 255 chars). Returns the updated document.
    /// Allowed only while uploaded or metadata-ready, before an assignment
    /// exists. The server normalizes diacritics and unsupported characters.
    ///
    /// # Request payload
    ///
    /// ```json
    /// { "name": "Signed service agreement.pdf" }
    /// ```
    ///
    /// # Response payload
    ///
    /// ```json
    /// { "status": 200, "message": "", "data": {
    ///   "resource": "document", "id": "103e4af8c99c19de9cabda1d22c4",
    ///   "account_id": "acc_1234567890abcdef12345678", "template_id": null,
    ///   "name": "Signed service agreement.pdf", "status": "metadata_ready",
    ///   "artifacts": {
    ///     "original": "https://api.example.invalid/v1/documents/103e4af8c99c19de9cabda1d22c4/download/original",
    ///     "thumbnail": "https://api.example.invalid/v1/documents/103e4af8c99c19de9cabda1d22c4/thumbnail" },
    ///   "is_closed": false, "tags": [], "assignment": null, "pages": [] } }
    /// ```
    pub async fn rename<S: AsRef<str>, N: Into<String>>(
        &self,
        document_id: S,
        name: N,
    ) -> Result<Document> {
        let path = self.http.path(&["documents", document_id.as_ref()])?;
        let req = self
            .http
            .request(Method::PATCH, &path)?
            .json(&serde_json::json!({ "name": name.into() }));
        self.http.send_envelope(req).await
    }

    /// Delete a document.
    ///
    /// `DELETE /documents/{documentId}`. A document pending signature or
    /// identity review is cancelled first and its signers and owner are told.
    /// Certificated or processing documents answer `400`, and a document of an
    /// envelope with an open document answers `409 EnvelopeOpen`. Use
    /// [`delete_if_unassigned`](Self::delete_if_unassigned) to delete only a
    /// document without an assignment.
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
    pub async fn delete<S: AsRef<str>>(&self, document_id: S) -> Result<()> {
        let path = self.http.path(&["documents", document_id.as_ref()])?;
        let req = self.http.request(Method::DELETE, &path)?;
        self.http.send_no_content(req).await
    }

    /// Delete a document only when it has no assignment.
    ///
    /// `DELETE /documents/{documentId}?unassigned_only=true`. The assignment
    /// check and deletion are atomic. An assigned document is kept unchanged
    /// and returns `409 DocumentAssigned`; unlike [`delete`](Self::delete),
    /// this method never cancels an assignment before deleting the document.
    /// A pending scheduled send is not an assignment: deletion succeeds and
    /// that send fails when execution later finds the document missing.
    ///
    /// # Request payload
    ///
    /// Query: `unassigned_only=true`. The request has no body.
    ///
    /// # Response payload
    ///
    /// ```json
    /// { "status": 200, "message": "", "data": [] }
    /// ```
    pub async fn delete_if_unassigned<S: AsRef<str>>(&self, document_id: S) -> Result<()> {
        let path = self.http.path(&["documents", document_id.as_ref()])?;
        let req = self
            .http
            .request(Method::DELETE, &path)?
            .query(&[("unassigned_only", true)]);
        self.http.send_no_content(req).await
    }

    /// Cancel a document and keep it.
    ///
    /// `PUT /documents/{documentId}/cancel`. Accepts a document in
    /// `pending_signature` or `pending_identity_review`; it moves to
    /// `rejected_by_user`, its owner, the signers already invited, its copy
    /// receivers and its watchers are notified, the cancellation is recorded, and the document, files and history remain.
    /// [`delete`](Self::delete) runs this same cancel before deleting. A
    /// document every signer has signed answers `409` with code
    /// `DocumentClosed`; a document of an envelope that still has an open
    /// document answers `409` with `EnvelopeOpen` (cancel the envelope or
    /// remove the document from it instead). Any other status answers `400`.
    ///
    /// # Request payload
    ///
    /// No request body. Resource identifiers are supplied in the route.
    ///
    /// # Response payload
    ///
    /// ```json
    /// { "status": 200, "message": "", "data": {
    ///   "resource": "document", "id": "103e4af8c99c19de9cabda1d22c4",
    ///   "account_id": "acc_1234567890abcdef12345678", "template_id": null,
    ///   "name": "Service agreement.pdf", "status": "rejected_by_user",
    ///   "artifacts": {
    ///     "original": "https://api.example.invalid/v1/documents/103e4af8c99c19de9cabda1d22c4/download/original" },
    ///   "is_closed": true, "tags": [], "pages": [] } }
    /// ```
    pub async fn cancel<S: AsRef<str>>(&self, document_id: S) -> Result<Document> {
        let path = self
            .http
            .path(&["documents", document_id.as_ref(), "cancel"])?;
        let req = self.http.request(Method::PUT, &path)?;
        self.http.send_envelope(req).await
    }

    /// File a document under a team, or under none (`None` sends JSON `null`,
    /// owners only), where the whole workspace sees it. An owner moves any
    /// document; its sender moves it into a team they belong to. A document of
    /// an envelope moves with its envelope.
    ///
    /// `PUT /documents/{document_id}/team`.
    ///
    /// # Request payload
    ///
    /// ```json
    /// {"team_id": "10a3f2c4e5d6b7a8c9d0e1f2a3b4"}
    /// ```
    ///
    /// # Response payload
    ///
    /// ```json
    /// {"status": 200, "message": "", "data": {
    ///   "resource": "document", "id": "103b03a4e5f14a2c9d7e0011a2b3", "account_id": "acc_1234567890abcdef12345678",
    ///   "template_id": null, "team_id": "10a3f2c4e5d6b7a8c9d0e1f2a3b4", "name": "contract.pdf",
    ///   "status": "metadata_ready", "is_closed": false, "tags": [],
    ///   "created_at": "2026-12-01T12:00:00Z", "updated_at": "2026-12-02T09:30:00Z"
    /// }}
    /// ```
    pub async fn move_to_team<S: AsRef<str>>(
        &self,
        document_id: S,
        team_id: Option<&str>,
    ) -> Result<Document> {
        let path = self
            .http
            .path(&["documents", document_id.as_ref(), "team"])?;
        let req = self
            .http
            .request_workspace(Method::PUT, &path)?
            .json(&serde_json::json!({ "team_id": super::team_destination(team_id)? }));
        self.http.send_envelope(req).await
    }

    /// Download an artifact (raw bytes + content type).
    ///
    /// `GET /documents/{document_id}/download/{artifact_name}`. A signer access
    /// code may download only `original` (`403` otherwise).
    ///
    /// [`ArtifactName::Thumbnail`] is transparently redirected to
    /// [`download_thumbnail`](Self::download_thumbnail) — the
    /// `download/{artifact_name}` route accepts `original`, `certificated`,
    /// `certificate-page`, `pades`, and `bundle`; thumbnails use the dedicated
    /// `/thumbnail` route.
    ///
    /// # Response
    ///
    /// The response body is the raw artifact bytes (for `original`,
    /// `Content-Type: application/pdf`), not a JSON envelope. The returned tuple
    /// carries the bytes and the response `Content-Type` header.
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
    pub async fn download_artifact<S: AsRef<str>>(
        &self,
        document_id: S,
        artifact: impl Into<ArtifactName>,
    ) -> Result<(Bytes, String)> {
        let artifact: ArtifactName = artifact.into();
        if artifact == ArtifactName::Thumbnail {
            return self.download_thumbnail(document_id).await;
        }
        let path = self.http.path(&[
            "documents",
            document_id.as_ref(),
            "download",
            artifact.as_str(),
        ])?;
        let req = self.http.request(Method::GET, &path)?;
        self.http.send_download(req).await
    }

    /// Download the preview thumbnail (JPEG bytes).
    ///
    /// `GET /documents/{document_id}/thumbnail`.
    ///
    /// # Response
    ///
    /// The response body is the raw image bytes (`image/jpeg`),
    /// not a JSON envelope. The returned tuple carries the bytes and the
    /// response `Content-Type` header.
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
    /// Content-Type: image/jpeg
    ///
    /// <artifact bytes>
    /// ```
    pub async fn download_thumbnail<S: AsRef<str>>(
        &self,
        document_id: S,
    ) -> Result<(Bytes, String)> {
        let path = self
            .http
            .path(&["documents", document_id.as_ref(), "thumbnail"])?;
        let req = self.http.request(Method::GET, &path)?;
        self.http.send_download(req).await
    }

    /// Download the thumbnail as it is in the signed document.
    ///
    /// `GET /documents/{document_id}/thumbnail?artifact=certificated`. Returns
    /// the first page with its signatures and stamps. Only a certificated
    /// document has this render (`404` otherwise), and only a workspace
    /// credential may read it: a signer access code is refused locally.
    ///
    /// While the pages are being rendered the API waits up to 30 seconds and
    /// then answers `503` with `Retry-After`; read the delay with
    /// [`Error::retry_after`] and repeat the call.
    ///
    /// # Request payload
    ///
    /// No request body. The query is fixed:
    ///
    /// ```json
    /// {"artifact": "certificated"}
    /// ```
    ///
    /// # Response payload
    ///
    /// Raw binary bytes; the response is not a JSON envelope. The returned tuple
    /// contains the bytes and the server's `Content-Type` (or
    /// `application/octet-stream` when absent).
    ///
    /// ```text
    /// HTTP/1.1 200 OK
    /// Content-Type: image/jpeg
    /// Cache-Control: no-store
    ///
    /// <artifact bytes>
    /// ```
    pub async fn download_certificated_thumbnail<S: AsRef<str>>(
        &self,
        document_id: S,
    ) -> Result<(Bytes, String)> {
        let path = self
            .http
            .path(&["documents", document_id.as_ref(), "thumbnail"])?;
        let req = self
            .http
            .request_workspace(Method::GET, &path)?
            .query(&[("artifact", "certificated")]);
        self.http.send_download(req).await
    }

    /// Download a single document page as JPEG.
    ///
    /// `GET /documents/{document_id}/pages/{page_id}/download`.
    ///
    /// # Response
    ///
    /// The response body is the raw page image bytes (`image/jpeg`), not a JSON
    /// envelope. The returned tuple carries the bytes and the response
    /// `Content-Type` header.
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
    /// Content-Type: image/jpeg
    ///
    /// <artifact bytes>
    /// ```
    pub async fn download_page<D: AsRef<str>, P: AsRef<str>>(
        &self,
        document_id: D,
        page_id: P,
    ) -> Result<(Bytes, String)> {
        let path = self.http.path(&[
            "documents",
            document_id.as_ref(),
            "pages",
            page_id.as_ref(),
            "download",
        ])?;
        let req = self.http.request(Method::GET, &path)?;
        self.http.send_download(req).await
    }

    /// Download a page as it is in the signed document.
    ///
    /// `GET /documents/{document_id}/pages/{page_id}/download?artifact=certificated`.
    /// Returns the page with its signatures and stamps. Only a certificated
    /// document has this render (`404` otherwise), and only a workspace
    /// credential may read it: a signer access code is refused locally. The
    /// certificate pages appended to the signed file have no page ID, and the
    /// visible seal of a digital-certificate signature exists only in the
    /// `pades` artifact.
    ///
    /// The first request renders the page with its neighbours, so it is slower
    /// than later ones. While the pages are being rendered the API waits up to
    /// 30 seconds and then answers `503` with `Retry-After`; read the delay
    /// with [`Error::retry_after`] and repeat the call.
    ///
    /// # Request payload
    ///
    /// No request body. The query is fixed:
    ///
    /// ```json
    /// {"artifact": "certificated"}
    /// ```
    ///
    /// # Response payload
    ///
    /// Raw binary bytes; the response is not a JSON envelope. The returned tuple
    /// contains the bytes and the server's `Content-Type` (or
    /// `application/octet-stream` when absent).
    ///
    /// ```text
    /// HTTP/1.1 200 OK
    /// Content-Type: image/jpeg
    /// Cache-Control: no-store
    ///
    /// <artifact bytes>
    /// ```
    pub async fn download_certificated_page<D: AsRef<str>, P: AsRef<str>>(
        &self,
        document_id: D,
        page_id: P,
    ) -> Result<(Bytes, String)> {
        let path = self.http.path(&[
            "documents",
            document_id.as_ref(),
            "pages",
            page_id.as_ref(),
            "download",
        ])?;
        let req = self
            .http
            .request_workspace(Method::GET, &path)?
            .query(&[("artifact", "certificated")]);
        self.http.send_download(req).await
    }

    /// Read the announced hiding date and retention exemption.
    /// `GET /documents/{documentId}/retention`. Requires an owner on a plan
    /// with retention. OAuth applications receive 403.
    ///
    /// # Request payload
    /// No body or query parameters.
    ///
    /// # Response payload
    /// ```json
    /// {"status":200,"message":"","data":{"deletes_on":"2027-01-08","kept":false}}
    /// ```
    pub async fn retention(&self, document_id: &str) -> Result<DocumentRetention> {
        let path = self.http.path(&["documents", document_id, "retention"])?;
        let req = self.http.request_workspace(Method::GET, &path)?;
        self.http.send_envelope(req).await
    }

    /// Permanently exempt a document from retention and cancel any announced hiding.
    /// `PUT /documents/{documentId}/retention/keep`. Requires the same owner
    /// access as [reading retention](Self::retention). Repeating it has no effect.
    ///
    /// # Request payload
    /// No body or query parameters.
    ///
    /// # Response payload
    /// ```json
    /// {"status":200,"message":"","data":{"deletes_on":null,"kept":true}}
    /// ```
    pub async fn keep(&self, document_id: &str) -> Result<DocumentRetention> {
        let path = self
            .http
            .path(&["documents", document_id, "retention", "keep"])?;
        let req = self.http.request_workspace(Method::PUT, &path)?;
        self.http.send_envelope(req).await
    }

    /// Verify the authenticity of a document by its signature hash.
    ///
    /// `GET /documents/{signature_hash}/verify`. Requires no authentication.
    /// When the hash is unknown the call still succeeds with
    /// [`DocumentVerification::is_valid`] set to `false`. Note that
    /// `page_count` and `signer_count` are returned as strings. An erased
    /// document can still be valid. Check `erased_at` before requesting files.
    ///
    /// # Request payload
    ///
    /// No request body. Resource identifiers are supplied in the route.
    ///
    /// # Response payload
    ///
    /// ```json
    /// { "status": 200, "message": "", "data": {
    ///   "hash": "FE32EDDADE7CBDDCBB934E7402047450B0E59C02", "id": "103acccd24234c07858ffddf6d84",
    ///   "agreement_code": "550E8400-E29B-41D4-A716-446655440000",
    ///   "status": "certificated", "page_count": "1", "signer_count": "1",
    ///   "completed_count": 1, "completed_at": "2026-07-19T19:27:44Z",
    ///   "certificated_at": "2026-07-19T19:27:45Z",
    ///   "erased_at": null, "verified_at": "2026-07-19T19:27:46Z", "is_valid": true, "message": "" } }
    /// ```
    pub async fn verify<S: AsRef<str>>(&self, signature_hash: S) -> Result<DocumentVerification> {
        let path = self
            .http
            .path(&["documents", signature_hash.as_ref(), "verify"])?;
        let req = self.http.request_public(Method::GET, &path)?;
        self.http.send_envelope(req).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn document_search_omits_an_empty_term() {
        let query = SearchDocumentsRequest::new("")
            .status("pending_signature")
            .into_query();
        assert_eq!(query, [("status", "pending_signature".to_owned())]);
        let query = SearchDocumentsRequest::new("contract").into_query();
        assert_eq!(query, [("search", "contract".to_owned())]);
    }
}
