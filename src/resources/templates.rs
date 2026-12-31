//! Template endpoints.
//!
//! Templates are reusable documents with predefined roles and field
//! placements. The core operations list templates, create documents, and
//! estimate cost. Template CRUD by id and page download are also wrapped;
//! the API serves them outside the published contract.

use std::collections::BTreeMap;
use std::path::Path;

use bytes::Bytes;
use reqwest::Method;
use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::http::{DOCUMENT_TYPES, FilePart, HttpClient};
use crate::models::{CostEstimate, Document, SignerCapacity, Template};
use crate::pagination::Page;

/// Multipart body for creating a template from a source file
/// (`POST /accounts/{account_id}/templates`).
///
/// The part's MIME type follows the file name's extension (`.pdf`, `.doc`,
/// `.docx`, `.odt`) and defaults to `application/pdf`.
pub struct CreateTemplateRequest(FilePart);

impl CreateTemplateRequest {
    /// Construct from in-memory bytes.
    pub fn from_bytes<S: Into<String>>(filename: S, bytes: impl Into<Bytes>) -> Self {
        Self(FilePart::new(filename.into(), bytes.into(), DOCUMENT_TYPES))
    }

    /// Construct by reading a local file.
    pub async fn from_path<P: AsRef<Path>>(path: P) -> Result<Self> {
        FilePart::read(path.as_ref(), DOCUMENT_TYPES)
            .await
            .map(Self)
    }

    /// Override the MIME type inferred from the file name.
    pub fn content_type<S: Into<String>>(mut self, mime: S) -> Self {
        self.0.mime = mime.into();
        self
    }
}

/// Builder for `GET /accounts/{account_id}/templates`.
#[derive(Debug)]
#[must_use = "a request builder does nothing until `.send()` is awaited"]
pub struct ListTemplatesRequest<'a> {
    http: &'a HttpClient,
    account_id: &'a str,
    page: Option<u32>,
    per_page: Option<u32>,
    search: Option<String>,
    sort: Option<String>,
    status: Option<String>,
    tags: Vec<String>,
    default_document_tags: bool,
}

impl<'a> ListTemplatesRequest<'a> {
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

    /// Free-text search.
    pub fn search<S: Into<String>>(mut self, term: S) -> Self {
        self.search = Some(term.into());
        self
    }

    /// Sort by `name` or `updated_at`. Prefix with `-` for descending (default `-updated_at`).
    pub fn sort<S: Into<String>>(mut self, sort: S) -> Self {
        self.sort = Some(sort.into());
        self
    }

    /// Filter by comma-separated statuses such as `Ready,Processing`.
    pub fn status<S: Into<String>>(mut self, status: S) -> Self {
        self.status = Some(status.into());
        self
    }

    /// Require every supplied tag ID.
    pub fn tags<I, S>(mut self, tags: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.tags = tags.into_iter().map(Into::into).collect();
        self
    }

    /// Include [`Template::default_document_tags`] in each template.
    pub fn expand_default_document_tags(mut self) -> Self {
        self.default_document_tags = true;
        self
    }

    /// Execute the request.
    ///
    /// `GET /accounts/{account_id}/templates`. Pagination is carried in
    /// `X-Pagination-*` response headers; the body is the enveloped array.
    /// List items omit `resource`, and `default_document_tags` unless
    /// [`expand_default_document_tags`](Self::expand_default_document_tags) is set.
    ///
    /// # Request payload
    ///
    /// No request body. Resource identifiers are supplied in the route. Query
    /// parameters are URL-encoded; only configured filters are sent.
    ///
    /// ```json
    /// {"page": 1, "per-page": 20, "search": "contract", "sort": "-updated_at", "status": "Ready", "tags": "tag_1,tag_2"}
    /// ```
    ///
    /// # Response payload
    ///
    /// ```json
    /// { "status": 200, "message": "", "data": [
    ///   {
    ///     "id": "103b03b8e5f14a2c9d7e0011a2b3",
    ///     "name": "service-agreement.pdf",
    ///     "document_name": "service-agreement.pdf",
    ///     "message": "Please review and sign.",
    ///     "status": "Ready", "team_id": null,
    ///     "pages": [
    ///       { "id": "103b03b8c1a0", "number": 1, "height": 1651, "width": 1275,
    ///         "download_url": "https://api.example.invalid/v1/accounts/102d25a4a1b2c3d4e5f60718/templates/103b03b8e5f14a2c9d7e0011a2b3/pages/103b03b8c1a0d2e3f4a5b6c7d8e9/download" }
    ///     ],
    ///     "roles": [
    ///       { "id": "fa8c14f32d732271e071998246e", "name": "Signer",
    ///         "assignment_type": "Signer",
    ///         "created_at": "2026-07-19T14:56:54Z", "updated_at": "2026-07-19T14:56:54Z" }
    ///     ],
    ///     "tags": [],
    ///     "created_at": "2026-07-19T14:56:54Z",
    ///     "updated_at": "2026-07-19T14:56:56Z"
    ///   }
    /// ] }
    /// ```
    pub async fn send(self) -> Result<Page<Template>> {
        let path = self
            .http
            .path(&["accounts", self.account_id, "templates"])?;
        let mut req = self.http.request(Method::GET, &path)?;
        let mut q: Vec<(&str, String)> = Vec::new();
        crate::pagination::push_paging(&mut q, self.page, self.per_page);
        if let Some(v) = self.search {
            q.push(("search", v));
        }
        if let Some(v) = self.sort {
            q.push(("sort", v));
        }
        if let Some(v) = self.status {
            q.push(("status", v));
        }
        if !self.tags.is_empty() {
            q.push(("tags", self.tags.join(",")));
        }
        if self.default_document_tags {
            q.push(("expand", "default_document_tags".into()));
        }
        req = req.query(&q);
        self.http.send_paged(req).await
    }
}

/// Per-role signer binding emitted when creating a document from a template.
///
/// # Request payload
///
/// One entry in the `signers[]` array of the create/estimate body. `role_id`
/// is always required. [`create_document`](TemplatesApi::create_document)
/// additionally requires `id` or `email`. Bind an existing signer with
/// [`TemplateDocumentSigner::existing`], or resolve/create one by email with
/// [`TemplateDocumentSigner::from_email`].
/// [`estimate_cost`](TemplatesApi::estimate_cost) needs only `role_id`, so
/// [`TemplateDocumentSigner::role`] is enough there.
///
/// ```json
/// {
///   "role_id": "fa8c14f32d732271e071998246e",
///   "id": "fa8c140cb49b79f940aab95fddd",
///   "verification_method": "Email",
///   "notification_methods": ["Email"],
///   "step": 1
/// }
/// ```
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TemplateDocumentSigner {
    /// Role identifier from the template.
    pub role_id: String,
    /// Existing signer identifier to bind to the role.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// Full name for a signer created by email; serialized as `name`.
    #[serde(
        rename = "name",
        alias = "full_name",
        skip_serializing_if = "Option::is_none"
    )]
    pub full_name: Option<String>,
    /// Contact information used when resolving or creating a signer by email.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub email: Option<String>,
    /// Contact information used when resolving or creating a signer by email.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub whatsapp_phone_number: Option<String>,
    /// Verification method override. `DigitalCertificate` is refused when the
    /// template has placed signer fields, because certificate signers sign
    /// only virtual assignments; the signer must be alone in its signing step
    /// and have a CPF or CNPJ in `government_id`. A CPF requires that person's
    /// certificate and a CNPJ that company's e-CNPJ.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub verification_method: Option<crate::models::VerificationMethod>,
    /// Notification method overrides.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notification_methods: Option<Vec<crate::models::NotificationMethod>>,
    /// Optional signing step for sequential signing.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub step: Option<u32>,
}

impl TemplateDocumentSigner {
    /// Reference only a template role.
    ///
    /// This is useful for cost-estimate requests where the API only requires
    /// `role_id` and optional verification or notification methods.
    pub fn role<R: Into<String>>(role_id: R) -> Self {
        Self {
            role_id: role_id.into(),
            id: None,
            full_name: None,
            email: None,
            whatsapp_phone_number: None,
            verification_method: None,
            notification_methods: None,
            step: None,
        }
    }

    /// Bind an existing signer to a template role.
    pub fn existing<R, S>(role_id: R, signer_id: S) -> Self
    where
        R: Into<String>,
        S: Into<String>,
    {
        Self {
            role_id: role_id.into(),
            id: Some(signer_id.into()),
            full_name: None,
            email: None,
            whatsapp_phone_number: None,
            verification_method: None,
            notification_methods: None,
            step: None,
        }
    }

    /// Start an inline signer; set an email before creating the document.
    pub fn inline<R, N>(role_id: R, full_name: N) -> Self
    where
        R: Into<String>,
        N: Into<String>,
    {
        Self {
            role_id: role_id.into(),
            id: None,
            full_name: Some(full_name.into()),
            email: None,
            whatsapp_phone_number: None,
            verification_method: None,
            notification_methods: None,
            step: None,
        }
    }

    /// Resolve an account signer by email, or create one with the given name.
    /// An existing `id`, when set, takes precedence over email.
    pub fn from_email(
        role_id: impl Into<String>,
        email: impl Into<String>,
        name: impl Into<String>,
    ) -> Self {
        Self::inline(role_id, name).email(email)
    }

    /// Set the email used to resolve or create the signer.
    pub fn email<S: Into<String>>(mut self, email: S) -> Self {
        self.email = Some(email.into());
        self
    }

    /// Set the WhatsApp phone number for a signer created by email.
    pub fn whatsapp<S: Into<String>>(mut self, phone: S) -> Self {
        self.whatsapp_phone_number = Some(phone.into());
        self
    }

    /// Set the verification method. `DigitalCertificate` is refused when the
    /// template has placed signer fields (certificate signers sign only
    /// virtual assignments); the signer must be alone in its signing step and
    /// have a CPF or CNPJ in `government_id`. A CPF requires that person's
    /// certificate and a CNPJ that company's e-CNPJ.
    pub fn verification_method(mut self, method: crate::models::VerificationMethod) -> Self {
        self.verification_method = Some(method);
        self
    }

    /// Set notification methods.
    pub fn notification_methods(mut self, methods: Vec<crate::models::NotificationMethod>) -> Self {
        self.notification_methods = Some(methods);
        self
    }

    /// Set the sequential signing step.
    pub fn step(mut self, step: u32) -> Self {
        self.step = Some(step);
        self
    }
}

/// Backward-compatible alias for older role-binding terminology.
pub type TemplateRoleBinding = TemplateDocumentSigner;

/// A single editor-filled field value supplied when creating a document from a
/// template (`editor_fields[]`).
///
/// # Request payload
///
/// One entry in the `editor_fields[]` array of the create body.
///
/// ```json
/// { "field_id": "fa8c14f3af99d2846d1789de4ba", "value": "Example Workspace" }
/// ```
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EditorField {
    /// Field identifier, matching the `field_id` of an editor field on the
    /// template.
    pub field_id: String,
    /// Value to assign to the field: non-empty text, a number or `true`.
    /// [`TemplatesApi::create_document`] refuses anything else before sending.
    pub value: serde_json::Value,
}

fn validate_create_document(body: &CreateDocumentFromTemplateBody) -> Result<()> {
    if body.signers.is_empty() {
        return Err(Error::Config(
            "template document creation requires at least one signer".into(),
        ));
    }
    if body.signers.iter().any(|signer| {
        signer.id.as_deref().is_none_or(str::is_empty)
            && signer.email.as_deref().is_none_or(str::is_empty)
    }) {
        return Err(Error::Config(
            "every template document signer must have an id or email".into(),
        ));
    }
    if let Some(field) = body.editor_fields.iter().find(|field| match &field.value {
        serde_json::Value::String(text) => text.is_empty(),
        value => !value.is_number() && value.as_bool() != Some(true),
    }) {
        return Err(Error::Config(format!(
            "template editor field `{}` value must be non-empty text, a number or true",
            field.field_id
        )));
    }
    Ok(())
}

impl EditorField {
    /// Build an editor field value.
    pub fn new<F: Into<String>>(field_id: F, value: impl Into<serde_json::Value>) -> Self {
        Self {
            field_id: field_id.into(),
            value: value.into(),
        }
    }
}

/// Optional controls for creating a document from a template.
#[derive(Debug, Clone, Default)]
#[non_exhaustive]
pub struct TemplateDocumentOptions {
    /// Maximum credits the request may spend.
    pub max_total_credits: Option<f64>,
    /// Case-sensitive key reused only for retries of the same intended document.
    pub idempotency_key: Option<String>,
    /// Require a signature image on the resulting assignment, except for certificate signers.
    pub require_signature_image: Option<bool>,
    /// Hide the signers from each other.
    pub hide_signers: Option<bool>,
    /// Also hide how many signers there are. Needs `hide_signers`.
    pub hide_signer_count: Option<bool>,
    /// Template role IDs whose signers should use embedded sessions.
    pub embedded_role_ids: Vec<String>,
    /// Certificate capacities keyed by signing role ID.
    pub role_capacities: BTreeMap<String, SignerCapacity>,
    /// Destination for a workspace-wide template. A team template always
    /// uses its own team. Omit this option or supply that same team.
    pub team_id: Option<String>,
}

impl TemplateDocumentOptions {
    /// Require a saved or newly uploaded signature image for virtual signing.
    /// This is accepted on estimates without changing the price.
    pub fn require_signature_image(mut self, required: bool) -> Self {
        self.require_signature_image = Some(required);
        self
    }

    /// Hide the signers from each other, as
    /// [`AssignmentCreateOptions::hide_signers`](super::AssignmentCreateOptions::hide_signers) does.
    pub fn hide_signers(mut self, hide: bool) -> Self {
        self.hide_signers = Some(hide);
        self
    }

    /// Also hide how many signers there are. The API answers `400` unless
    /// [`hide_signers`](Self::hide_signers) is on.
    pub fn hide_signer_count(mut self, hide: bool) -> Self {
        self.hide_signer_count = Some(hide);
        self
    }

    /// Set the certificate-page capacity of every signer in a signing role.
    pub fn sign_as(mut self, role_id: impl Into<String>, capacity: SignerCapacity) -> Self {
        self.role_capacities.insert(role_id.into(), capacity);
        self
    }

    fn apply(
        &self,
        body: &CreateDocumentFromTemplateBody,
        payload: &mut serde_json::Value,
    ) -> Result<()> {
        if let Some(required) = self.require_signature_image {
            payload["require_signature_image"] = required.into();
        }
        super::assignments::apply_hidden_signers(
            payload,
            self.hide_signers,
            self.hide_signer_count,
        );
        for signer in &body.signers {
            super::assignments::validate_notification(
                signer.verification_method.as_ref(),
                signer.notification_methods.as_deref().unwrap_or_default(),
            )?;
        }
        super::assignments::apply_signer_options(
            payload,
            body.signers.iter().map(|s| s.role_id.as_str()),
            &self.role_capacities,
            &self.embedded_role_ids,
        )
    }

    /// Set a finite, nonnegative spending ceiling.
    pub fn max_total_credits(mut self, credits: f64) -> Self {
        self.max_total_credits = Some(credits);
        self
    }

    /// Set a key that survives uncertain responses and remains tied to this document.
    pub fn idempotency_key(mut self, key: impl Into<String>) -> Self {
        self.idempotency_key = Some(key.into());
        self
    }

    /// Mark every signer assigned to a template role as embedded.
    pub fn embedded_role(mut self, role_id: impl Into<String>) -> Self {
        self.embedded_role_ids.push(role_id.into());
        self
    }

    /// File the created document under a team the caller belongs to.
    pub fn team_id(mut self, team_id: impl Into<String>) -> Self {
        self.team_id = Some(team_id.into());
        self
    }
}

/// Body for `POST /accounts/{account_id}/templates/{template_id}/documents`.
///
/// # Request payload
///
/// ```json
/// {
///   "name": "Service Agreement — Example Workspace",
///   "message": "Please review and sign.",
///   "expires_at": "2026-08-30T23:59:00Z",
///   "signers": [
///     { "role_id": "fa8c14f32d732271e071998246e", "id": "fa8c140cb49b79f940aab95fddd", "step": 1 }
///   ],
///   "editor_fields": [
///     { "field_id": "fa8c14f3af99d2846d1789de4ba", "value": "Example Workspace" }
///   ],
///   "tags": ["contracts"]
/// }
/// ```
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CreateDocumentFromTemplateBody {
    /// Optional document name (overrides the template default).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Optional invitation message.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    /// Optional expiration timestamp in ISO 8601 format. By default the
    /// document does not expire.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<String>,
    /// Role → contact bindings: at least one entry per signer role (several
    /// contacts can share one), and one per copy receiver who should get the
    /// certified document. The editor role takes none.
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub signers: Vec<TemplateDocumentSigner>,
    /// Editor-filled field values.
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub editor_fields: Vec<EditorField>,
    /// Up to 1,000 tag names to attach to the generated document, added to the
    /// template's default document tags. Missing names are created.
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub tags: Vec<String>,
}

impl CreateDocumentFromTemplateBody {
    /// Set the document name override.
    pub fn name<S: Into<String>>(mut self, name: S) -> Self {
        self.name = Some(name.into());
        self
    }

    /// Set the invitation message.
    pub fn message<S: Into<String>>(mut self, message: S) -> Self {
        self.message = Some(message.into());
        self
    }

    /// Set the expiration timestamp (ISO 8601, the documented `expires_at`
    /// field).
    pub fn expires_at<S: Into<String>>(mut self, expires_at: S) -> Self {
        self.expires_at = Some(expires_at.into());
        self
    }

    /// Set the role bindings.
    pub fn roles(mut self, bindings: Vec<TemplateRoleBinding>) -> Self {
        self.signers = bindings;
        self
    }

    /// Set signer bindings.
    pub fn signers<I>(mut self, signers: I) -> Self
    where
        I: IntoIterator<Item = TemplateDocumentSigner>,
    {
        self.signers = signers.into_iter().collect();
        self
    }

    /// Set editor-filled field values.
    pub fn editor_fields<I>(mut self, fields: I) -> Self
    where
        I: IntoIterator<Item = EditorField>,
    {
        self.editor_fields = fields.into_iter().collect();
        self
    }

    /// Set the tag names to apply to the generated document.
    pub fn tags<I, S>(mut self, tags: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.tags = tags.into_iter().map(Into::into).collect();
        self
    }
}

/// Body accepted by the estimate-cost endpoint.
///
/// Kept as an alias for source compatibility. Before sending, the SDK projects
/// it onto the documented pricing fields: each signer's `role_id`,
/// `verification_method`, `notification_methods` and `step`. Create-only document and
/// signer data are never emitted to the estimate endpoint.
pub type EstimateTemplateCostBody = CreateDocumentFromTemplateBody;

#[derive(Serialize)]
struct EstimateTemplateSignerPayload<'a> {
    role_id: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    verification_method: Option<&'a crate::models::VerificationMethod>,
    #[serde(skip_serializing_if = "Option::is_none")]
    notification_methods: Option<&'a Vec<crate::models::NotificationMethod>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    step: Option<u32>,
}

#[derive(Serialize)]
struct EstimateTemplatePayload<'a> {
    signers: Vec<EstimateTemplateSignerPayload<'a>>,
}

impl<'a> From<&'a EstimateTemplateCostBody> for EstimateTemplatePayload<'a> {
    fn from(body: &'a EstimateTemplateCostBody) -> Self {
        Self {
            signers: body
                .signers
                .iter()
                .map(|signer| EstimateTemplateSignerPayload {
                    role_id: &signer.role_id,
                    verification_method: signer.verification_method.as_ref(),
                    notification_methods: signer.notification_methods.as_ref(),
                    step: signer.step,
                })
                .collect(),
        }
    }
}

/// Template endpoints for a specific account.
#[derive(Debug)]
pub struct TemplatesApi<'a> {
    http: &'a HttpClient,
    account_id: String,
}

impl<'a> TemplatesApi<'a> {
    pub(crate) fn new(http: &'a HttpClient, account_id: String) -> Self {
        Self { http, account_id }
    }

    /// List templates.
    ///
    /// # Request payload
    ///
    /// See [`ListTemplatesRequest::send`] for the route and query fields.
    ///
    /// # Response payload
    ///
    /// See [`ListTemplatesRequest::send`] for the JSON response example.
    pub fn list(&self) -> ListTemplatesRequest<'_> {
        ListTemplatesRequest {
            http: self.http,
            account_id: &self.account_id,
            page: None,
            per_page: None,
            search: None,
            sort: None,
            status: None,
            tags: Vec::new(),
            default_document_tags: false,
        }
    }

    /// Retrieve a template by ID.
    ///
    /// `GET /accounts/{account_id}/templates/{template_id}`. This route is
    /// outside the published contract. Its response includes
    /// `default_document_tags` and per-page `fields`.
    ///
    /// # Request payload
    ///
    /// No request body. Resource identifiers are supplied in the route.
    ///
    /// # Response payload
    ///
    /// ```json
    /// { "status": 200, "message": "", "data": {
    ///   "resource": "template",
    ///   "id": "103b0716216a0a1d57f5a6ac63a4",
    ///   "name": "service-agreement.pdf",
    ///   "document_name": "service-agreement.pdf",
    ///   "message": null,
    ///   "status": "Ready", "team_id": null,
    ///   "pages": [
    ///     { "id": "103b07167080eeee6abb709dfa0e", "number": 1,
    ///       "height": 1651, "width": 1275,
    ///       "download_url": "https://api.example.invalid/v1/accounts/102d25a4a1b2c3d4e5f60718/templates/103b0716216a0a1d57f5a6ac63a4/pages/103b07167080eeee6abb709dfa0e/download",
    ///       "fields": [] }
    ///   ],
    ///   "roles": [
    ///     { "id": "103b0716357cccee66f6047f3577", "name": "TemplateEditor",
    ///       "assignment_type": "Editor",
    ///       "created_at": "2026-07-20T18:06:41Z",
    ///       "updated_at": "2026-07-20T18:06:41Z" }
    ///   ],
    ///   "tags": [],
    ///   "created_at": "2026-07-20T18:06:40Z",
    ///   "updated_at": "2026-07-20T18:06:43Z",
    ///   "default_document_tags": [] } }
    /// ```
    pub async fn get<S: AsRef<str>>(&self, template_id: S) -> Result<Template> {
        let path = self.http.path(&[
            "accounts",
            self.account_id.as_str(),
            "templates",
            template_id.as_ref(),
        ])?;
        let req = self.http.request(Method::GET, &path)?;
        self.http.send_envelope(req).await
    }

    /// Move a template and its future documents. Existing documents stay put.
    ///
    /// `PUT /accounts/{account_id}/templates/{template_id}/team` requires
    /// `templates:write` for OAuth. A creator may choose a team they belong
    /// to. Only an owner can pass `None` to make the template workspace-wide.
    ///
    /// # Request payload
    ///
    /// Send a team ID or JSON `null`.
    /// ```json
    /// {"team_id":"team_1"}
    /// ```
    ///
    /// # Response payload
    ///
    /// ```json
    /// {"status":200,"message":"","data":{"resource":"template","id":"template_1","name":"Agreement","document_name":"Agreement.pdf","message":null,"status":"Ready","team_id":"team_1","pages":[],"roles":[],"tags":[],"default_document_tags":[],"created_at":"2026-12-01T12:00:00Z","updated_at":"2026-12-02T12:00:00Z"}}
    /// ```
    pub async fn move_to_team(
        &self,
        template_id: impl AsRef<str>,
        team_id: Option<&str>,
    ) -> Result<Template> {
        let path = self.http.path(&[
            "accounts",
            &self.account_id,
            "templates",
            template_id.as_ref(),
            "team",
        ])?;
        let req = self
            .http
            .request_workspace(Method::PUT, &path)?
            .json(&serde_json::json!({"team_id":super::team_destination(team_id)?}));
        self.http.send_envelope(req).await
    }

    /// Create a template from a source file.
    ///
    /// `POST /accounts/{account_id}/templates` using `multipart/form-data` with
    /// one `file` part. This route is outside the published
    /// contract.
    ///
    /// ```no_run
    /// # use assinafy::{Client, resources::CreateTemplateRequest};
    /// # async fn run(client: Client) -> assinafy::Result<()> {
    /// let file = CreateTemplateRequest::from_path("agreement.pdf").await?;
    /// let template = client.templates("acc_123").create(file).await?;
    /// # Ok(()) }
    /// ```
    ///
    /// # Request payload
    ///
    /// Multipart form (`multipart/form-data`) with a binary `file` part.
    ///
    /// ```text
    /// Content-Disposition: form-data; name="file"; filename="example.pdf"
    /// Content-Type: application/pdf
    ///
    /// <file bytes>
    /// ```
    ///
    /// # Response payload
    ///
    /// ```json
    /// { "status": 200, "message": "", "data": {
    ///   "resource": "template", "id": "103b03b8e5f14a2c9d7e0011a2b3", "name": "agreement.pdf",
    ///   "document_name": "agreement.pdf", "message": null, "status": "Uploaded",
    ///   "pages": [],
    ///   "roles": [ { "id": "103b03b8f1e2d3c4b5a697887766", "name": "TemplateEditor",
    ///     "assignment_type": "Editor", "created_at": "2026-07-20T18:06:41Z",
    ///     "updated_at": "2026-07-20T18:06:41Z" } ],
    ///   "tags": [], "default_document_tags": [],
    ///   "created_at": "2026-07-20T18:06:40Z",
    ///   "updated_at": "2026-07-20T18:06:40Z" } }
    /// ```
    pub async fn create(&self, file: CreateTemplateRequest) -> Result<Template> {
        let path = self
            .http
            .path(&["accounts", self.account_id.as_str(), "templates"])?;
        let form = file.0.into_form()?;
        let req = self.http.request(Method::POST, &path)?.multipart(form);
        self.http.send_data(req).await
    }

    /// Rename/update a template's metadata.
    ///
    /// `PUT /accounts/{account_id}/templates/{template_id}`. This route is
    /// outside the published contract. It accepts a serializable JSON
    /// body such as `{ "name": "Updated template name" }`.
    ///
    /// # Request payload
    ///
    /// ```json
    /// { "name": "Updated template name" }
    /// ```
    ///
    /// # Response payload
    ///
    /// ```json
    /// { "status": 200, "message": "", "data": {
    ///   "resource": "template",
    ///   "id": "103b0716216a0a1d57f5a6ac63a4",
    ///   "name": "Updated template name",
    ///   "document_name": "service-agreement.pdf",
    ///   "message": null,
    ///   "status": "Ready", "team_id": null,
    ///   "pages": [],
    ///   "roles": [],
    ///   "tags": [],
    ///   "default_document_tags": [],
    ///   "created_at": "2026-07-20T18:06:40Z",
    ///   "updated_at": "2026-07-20T18:10:00Z"
    /// } }
    /// ```
    pub async fn update<S, B>(&self, template_id: S, body: &B) -> Result<Template>
    where
        S: AsRef<str>,
        B: Serialize + ?Sized,
    {
        let path = self.http.path(&[
            "accounts",
            self.account_id.as_str(),
            "templates",
            template_id.as_ref(),
        ])?;
        let req = self.http.request(Method::PUT, &path)?.json(body);
        self.http.send_data(req).await
    }

    /// Delete a template.
    ///
    /// `DELETE /accounts/{account_id}/templates/{template_id}`. This route
    /// is outside the published contract.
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
    pub async fn delete<S: AsRef<str>>(&self, template_id: S) -> Result<()> {
        let path = self.http.path(&[
            "accounts",
            self.account_id.as_str(),
            "templates",
            template_id.as_ref(),
        ])?;
        let req = self.http.request(Method::DELETE, &path)?;
        self.http.send_no_content(req).await
    }

    /// Download a rendered template page.
    ///
    /// `GET /accounts/{account_id}/templates/{template_id}/pages/{page_id}/download`.
    /// This route is outside the published contract.
    ///
    /// # Response
    ///
    /// The response body is the raw rendered page bytes, normally
    /// `image/jpeg`, rather than a JSON envelope. The returned tuple contains
    /// the bytes and the response `Content-Type` header.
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
    pub async fn download_page<T: AsRef<str>, P: AsRef<str>>(
        &self,
        template_id: T,
        page_id: P,
    ) -> Result<(Bytes, String)> {
        let path = self.http.path(&[
            "accounts",
            self.account_id.as_str(),
            "templates",
            template_id.as_ref(),
            "pages",
            page_id.as_ref(),
            "download",
        ])?;
        let req = self.http.request(Method::GET, &path)?;
        self.http.send_download(req).await
    }

    /// Create a document from a template.
    ///
    /// `POST /accounts/{account_id}/templates/{template_id}/documents`.
    ///
    /// # Request payload
    ///
    /// ```json
    /// {
    ///   "name": "Service Agreement — Example Workspace",
    ///   "message": "Please review and sign.",
    ///   "expires_at": "2026-08-30T23:59:00Z",
    ///   "signers": [
    ///     { "role_id": "fa8c14f32d732271e071998246e", "id": "fa8c140cb49b79f940aab95fddd", "step": 1 }
    ///   ],
    ///   "editor_fields": [
    ///     { "field_id": "fa8c14f3af99d2846d1789de4ba", "value": "Example Workspace" }
    ///   ],
    ///   "tags": ["contracts"]
    /// }
    /// ```
    ///
    /// # Response payload
    ///
    /// The create response carries a `resource` discriminator; a freshly
    /// generated document starts in `uploaded` with only the `original`
    /// artifact and no pages yet.
    ///
    /// ```json
    /// { "status": 200, "message": "", "data": {
    ///   "resource": "document",
    ///   "id": "103acccd24234c07858ffddf6d84",
    ///   "account_id": "acc_1234567890abcdef12345678",
    ///   "template_id": "103b03b8e5f14a2c9d7e0011a2b3",
    ///   "name": "Service Agreement — Example Workspace",
    ///   "status": "uploaded",
    ///   "artifacts": { "original": "https://api.example.invalid/v1/documents/103acccd24234c07858ffddf6d84/download/original" },
    ///   "is_closed": false,
    ///   "signing_url": "https://app.example.invalid/sign/103acccd24234c07858ffddf6d84",
    ///   "decline_reason": null,
    ///   "declined_by": null,
    ///   "tags": [],
    ///   "assignment": null,
    ///   "pages": [],
    ///   "created_at": "2026-07-19T14:56:54Z",
    ///   "updated_at": "2026-07-19T14:56:54Z"
    /// } }
    /// ```
    pub async fn create_document<S: AsRef<str>>(
        &self,
        template_id: S,
        body: &CreateDocumentFromTemplateBody,
    ) -> Result<Document> {
        self.create_document_with_options(template_id, body, &TemplateDocumentOptions::default())
            .await
    }

    /// Create a template document with spending, retry and embedded-signing controls.
    ///
    /// `POST /accounts/{account_id}/templates/{template_id}/documents`.
    /// Reusing `Idempotency-Key` returns the original document without another
    /// creation or charge. A key belongs to its template and does not expire.
    ///
    /// # Request payload
    ///
    /// Optional header: `Idempotency-Key: unique-document-key`.
    ///
    /// ```json
    /// {"signers":[{"role_id":"fa8c14f32d732271e071998246e","id":"fa8c140cb49b79f940aab95fddd","embedded":true,"sign_as":"Witness"}],"require_signature_image":true,"hide_signers":true,"max_total_credits":1.5,"team_id":"10a3f2c4e5d6b7a8c9d0e1f2a3b4"}
    /// ```
    ///
    /// # Response payload
    ///
    /// ```json
    /// {"status":200,"message":"","data":{"id":"103acccd24234c07858ffddf6d84","name":"Contract.pdf","status":"uploaded"}}
    /// ```
    pub async fn create_document_with_options<S: AsRef<str>>(
        &self,
        template_id: S,
        body: &CreateDocumentFromTemplateBody,
        options: &TemplateDocumentOptions,
    ) -> Result<Document> {
        validate_create_document(body)?;
        super::assignments::validate_credit_ceiling(options.max_total_credits)?;
        let mut payload = serde_json::to_value(body)?;
        if let Some(ceiling) = options.max_total_credits {
            payload["max_total_credits"] = serde_json::json!(ceiling);
        }
        if let Some(team_id) = &options.team_id {
            payload["team_id"] = serde_json::json!(team_id);
        }
        options.apply(body, &mut payload)?;
        let path = self.http.path(&[
            "accounts",
            self.account_id.as_str(),
            "templates",
            template_id.as_ref(),
            "documents",
        ])?;
        let req = self.http.request(Method::POST, &path)?.json(&payload);
        let req = super::with_idempotency_key(req, options.idempotency_key.as_deref());
        self.http.send_data(req).await
    }

    /// Estimate the cost of creating a document from a template.
    ///
    /// `POST /accounts/{account_id}/templates/{template_id}/documents/estimate-cost`.
    /// Only `role_id` is required per signer here (editor roles are ignored for
    /// the cost calculation).
    ///
    /// # Request payload
    ///
    /// ```json
    /// {
    ///   "signers": [
    ///     { "role_id": "fa8c14f32d732271e071998246e", "verification_method": "Whatsapp", "notification_methods": ["Whatsapp"] }
    ///   ]
    /// }
    /// ```
    ///
    /// # Response payload
    ///
    /// ```json
    /// { "status": 200, "message": "", "data": {
    ///   "documents": 1,
    ///   "credits": 0,
    ///   "needs_extra_document": false,
    ///   "extra_document_cost": 0,
    ///   "total_credits": 0,
    ///   "breakdown": [],
    ///   "document_balance": 80,
    ///   "credit_balance": 0,
    ///   "has_sufficient_resources": true,
    ///   "blocking_reason": null,
    ///   "message": null
    /// } }
    /// ```
    pub async fn estimate_cost<S: AsRef<str>>(
        &self,
        template_id: S,
        body: &EstimateTemplateCostBody,
    ) -> Result<CostEstimate> {
        self.estimate_cost_with_options(template_id, body, &TemplateDocumentOptions::default())
            .await
    }

    /// Check role capacities while estimating a template document.
    /// `POST /accounts/{account_id}/templates/{template_id}/documents/estimate-cost`.
    /// Contacts, team and spending controls are omitted.
    ///
    /// # Request payload
    /// ```json
    /// {"require_signature_image":true,"hide_signers":true,"signers":[{"role_id":"role_1","sign_as":"Witness","verification_method":"Email","notification_methods":["Email"]}]}
    /// ```
    /// # Response payload
    /// ```json
    /// {"status":200,"message":"","data":{"documents":1,"credits":0,"needs_extra_document":false,"extra_document_cost":0,"total_credits":0,"breakdown":[],"document_balance":80,"credit_balance":0,"has_sufficient_resources":true,"blocking_reason":null,"message":null}}
    /// ```
    pub async fn estimate_cost_with_options(
        &self,
        template_id: impl AsRef<str>,
        body: &EstimateTemplateCostBody,
        options: &TemplateDocumentOptions,
    ) -> Result<CostEstimate> {
        let path = self.http.path(&[
            "accounts",
            self.account_id.as_str(),
            "templates",
            template_id.as_ref(),
            "documents",
            "estimate-cost",
        ])?;
        let mut payload = serde_json::to_value(EstimateTemplatePayload::from(body))?;
        options.apply(body, &mut payload)?;
        let req = self.http.request(Method::POST, &path)?.json(&payload);
        self.http.send_envelope(req).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{NotificationMethod, VerificationMethod};

    #[test]
    fn estimate_payload_strips_create_only_document_and_signer_fields() {
        let body = CreateDocumentFromTemplateBody::default()
            .name("not part of pricing")
            .message("not part of pricing")
            .expires_at("2026-12-31T23:59:59Z")
            .signers(vec![
                TemplateDocumentSigner::existing("role-id", "signer-id")
                    .verification_method(VerificationMethod::Whatsapp)
                    .notification_methods(vec![NotificationMethod::Whatsapp])
                    .step(2),
            ])
            .editor_fields([EditorField::new("field-id", "value")])
            .tags(["tag"]);

        assert_eq!(
            serde_json::to_value(EstimateTemplatePayload::from(&body)).unwrap(),
            serde_json::json!({
                "signers": [{
                    "role_id": "role-id",
                    "verification_method": "Whatsapp",
                    "notification_methods": ["Whatsapp"],
                    "step": 2
                }]
            })
        );
    }

    #[test]
    fn create_document_accepts_only_the_editor_values_the_api_takes() {
        let body = |value: serde_json::Value| {
            CreateDocumentFromTemplateBody::default()
                .signers([TemplateDocumentSigner::existing("role-id", "signer-id")])
                .editor_fields([EditorField::new("field-id", value)])
        };
        for value in ["text".into(), 42.into(), 1.5.into(), true.into()] {
            assert!(validate_create_document(&body(value)).is_ok());
        }
        for value in [
            "".into(),
            false.into(),
            serde_json::Value::Null,
            serde_json::json!([]),
            serde_json::json!({}),
        ] {
            assert!(matches!(
                validate_create_document(&body(value)),
                Err(Error::Config(_))
            ));
        }
    }

    #[test]
    fn create_document_requires_signer_id_or_email() {
        assert!(matches!(
            validate_create_document(&CreateDocumentFromTemplateBody::default()),
            Err(Error::Config(_))
        ));

        let missing_id = CreateDocumentFromTemplateBody::default()
            .signers([TemplateDocumentSigner::role("role-id")]);
        assert!(matches!(
            validate_create_document(&missing_id),
            Err(Error::Config(_))
        ));

        let valid = CreateDocumentFromTemplateBody::default()
            .signers([TemplateDocumentSigner::existing("role-id", "signer-id")]);
        assert!(validate_create_document(&valid).is_ok());

        let inline_fields = CreateDocumentFromTemplateBody::default()
            .signers([TemplateDocumentSigner::existing("role-id", "signer-id")
                .email("user@example.invalid")]);
        assert!(validate_create_document(&inline_fields).is_ok());
    }
}
