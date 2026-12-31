//! Signer management endpoints.

use reqwest::Method;
use serde::{Deserialize, Serialize};

use crate::error::Result;
use crate::http::HttpClient;
use crate::models::Signer;
use crate::pagination::Page;

/// Body for `POST /accounts/{account_id}/signers`.
///
/// Only `full_name` is required by the API. `email`, `whatsapp_phone_number`
/// and `government_id` are optional, but a signer needs an email or WhatsApp
/// number to be notified or verified through that channel, and a
/// `government_id` before any verification method that identifies the signer
/// by CPF/CNPJ (digital certificate and identity-document verification).
///
/// # Request payload
///
/// ```json
/// {
///   "full_name": "Maria Silva",
///   "email": "user@example.invalid",
///   "whatsapp_phone_number": "+5548999990000",
///   "government_id": "123.456.789-09"
/// }
/// ```
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct CreateSignerBody {
    /// Full legal name.
    pub full_name: String,
    /// Email address.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub email: Option<String>,
    /// WhatsApp phone number in E.164 format.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub whatsapp_phone_number: Option<String>,
    /// Government ID (CPF/CNPJ).
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub government_id: Option<String>,
}

impl CreateSignerBody {
    /// Create a body with only the required `full_name` field.
    pub fn new<S: Into<String>>(full_name: S) -> Self {
        CreateSignerBody {
            full_name: full_name.into(),
            email: None,
            whatsapp_phone_number: None,
            government_id: None,
        }
    }

    /// Set the email.
    pub fn email<S: Into<String>>(mut self, email: S) -> Self {
        self.email = Some(email.into());
        self
    }

    /// Set the WhatsApp phone number.
    pub fn whatsapp<S: Into<String>>(mut self, phone: S) -> Self {
        self.whatsapp_phone_number = Some(phone.into());
        self
    }

    /// Set the government ID (CPF/CNPJ).
    pub fn government_id<S: Into<String>>(mut self, government_id: S) -> Self {
        self.government_id = Some(government_id.into());
        self
    }
}

/// Body for `PUT /accounts/{account_id}/signers/{signer_id}`. Any omitted
/// field is left unchanged server-side.
///
/// `full_name` can always be updated but not cleared. This body omits `None`
/// fields, so send an empty string to clear `email`, `whatsapp_phone_number`
/// or `government_id`: the API stores a cleared WhatsApp number as `null`,
/// while a cleared `email` or `government_id` keeps the empty string.
///
/// `email` and `whatsapp_phone_number` cannot be changed or cleared while the
/// signer has *verified* that channel on an in-flight (not yet certificated)
/// document: the API answers `400 Bad Request` naming the offending
/// document(s). Unverified in-flight requests do not block the change; their
/// access and verification codes are rotated, invalidating links and codes
/// already sent, and the resend endpoint delivers the new ones. Links that need
/// no code keep working: see [`SignersApi::update_cancelling_previous_links`].
///
/// # Request payload
///
/// ```json
/// {
///   "full_name": "Maria Silva",
///   "email": "user@example.invalid",
///   "whatsapp_phone_number": "+5548999990000",
///   "government_id": "39053344705"
/// }
/// ```
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct UpdateSignerBody {
    /// New full name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub full_name: Option<String>,
    /// New email address; an empty string clears it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub email: Option<String>,
    /// New WhatsApp phone number; an empty string clears it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub whatsapp_phone_number: Option<String>,
    /// New CPF (11 digits) or CNPJ (14 characters, possibly alphanumeric);
    /// an empty string clears it. Formatting is accepted and normalized on
    /// save.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub government_id: Option<String>,
}

impl UpdateSignerBody {
    /// New empty update body.
    pub fn new() -> Self {
        Self::default()
    }

    /// Set the full name.
    pub fn full_name<S: Into<String>>(mut self, name: S) -> Self {
        self.full_name = Some(name.into());
        self
    }

    /// Set the email address.
    pub fn email<S: Into<String>>(mut self, email: S) -> Self {
        self.email = Some(email.into());
        self
    }

    /// Set the WhatsApp phone number.
    pub fn whatsapp<S: Into<String>>(mut self, phone: S) -> Self {
        self.whatsapp_phone_number = Some(phone.into());
        self
    }

    /// Set the CPF/CNPJ.
    pub fn government_id<S: Into<String>>(mut self, government_id: S) -> Self {
        self.government_id = Some(government_id.into());
        self
    }
}

/// Builder for `GET /accounts/{account_id}/signers`.
#[derive(Debug)]
#[must_use = "a request builder does nothing until `.send()` is awaited"]
pub struct ListSignersRequest<'a> {
    http: &'a HttpClient,
    account_id: &'a str,
    page: Option<u32>,
    per_page: Option<u32>,
    search: Option<String>,
    sort: Option<String>,
}

impl<'a> ListSignersRequest<'a> {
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

    /// Free-text search term.
    pub fn search<S: Into<String>>(mut self, search: S) -> Self {
        self.search = Some(search.into());
        self
    }

    /// Sort by `full_name` (the default) or `updated_at`; prefix with `-` for
    /// descending.
    pub fn sort<S: Into<String>>(mut self, sort: S) -> Self {
        self.sort = Some(sort.into());
        self
    }

    /// Execute the request.
    ///
    /// `GET /accounts/{account_id}/signers`.
    ///
    /// # Request payload
    ///
    /// No request body. Resource identifiers are supplied in the route. Query
    /// parameters are URL-encoded; only configured filters are sent.
    ///
    /// ```json
    /// {"page": 1, "per-page": 20, "search": "Maria", "sort": "-updated_at"}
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
    ///       "id": "19e6b92e7895332ed9708535d8c",
    ///       "full_name": "Maria Silva",
    ///       "email": "user@example.invalid",
    ///       "whatsapp_phone_number": null,
    ///       "government_id": null,
    ///       "has_accepted_terms": false
    ///     }
    ///   ]
    /// }
    /// ```
    pub async fn send(self) -> Result<Page<Signer>> {
        let path = self.http.path(&["accounts", self.account_id, "signers"])?;
        let mut req = self.http.request(Method::GET, &path)?;
        let mut query: Vec<(&str, String)> = Vec::with_capacity(4);
        crate::pagination::push_paging(&mut query, self.page, self.per_page);
        if let Some(s) = self.search {
            query.push(("search", s));
        }
        if let Some(s) = self.sort {
            query.push(("sort", s));
        }
        req = req.query(&query);
        self.http.send_paged(req).await
    }
}

/// Signer endpoints for a specific account.
#[derive(Debug)]
pub struct SignersApi<'a> {
    http: &'a HttpClient,
    account_id: String,
}

impl<'a> SignersApi<'a> {
    pub(crate) fn new(http: &'a HttpClient, account_id: String) -> Self {
        Self { http, account_id }
    }

    /// Create a signer.
    ///
    /// `POST /accounts/{account_id}/signers`.
    ///
    /// # Request payload
    ///
    /// ```json
    /// {
    ///   "full_name": "Maria Silva",
    ///   "email": "user@example.invalid",
    ///   "whatsapp_phone_number": "+5548999990000"
    /// }
    /// ```
    ///
    /// # Response payload
    ///
    /// ```json
    /// {
    ///   "status": 200,
    ///   "message": "",
    ///   "data": {
    ///     "resource": "signer",
    ///     "id": "19f805d5a8319e0a753d92a9f4f",
    ///     "full_name": "Maria Silva",
    ///     "email": "user@example.invalid",
    ///     "whatsapp_phone_number": "+5548999990000",
    ///     "government_id": null,
    ///     "has_accepted_terms": false
    ///   }
    /// }
    /// ```
    pub async fn create(&self, body: &CreateSignerBody) -> Result<Signer> {
        self.create_inner(body, None).await
    }

    /// Create a signer with an idempotency key.
    ///
    /// `POST /accounts/{account_id}/signers`.
    ///
    /// Retrying with the same `Idempotency-Key` after a lost response returns
    /// what the first request created and creates nothing, whatever the body
    /// says. Use a new key for each signer you mean to create. While the first
    /// request is still running the API answers `409 IdempotencyKeyInUse`. An
    /// empty key, or an OAuth token without the resource's `read` scope, gives
    /// no such protection.
    ///
    /// # Request payload
    ///
    /// Header: `Idempotency-Key: unique-signer-key`.
    ///
    /// ```json
    /// {"full_name":"Maria Silva","email":"user@example.invalid"}
    /// ```
    ///
    /// # Response payload
    ///
    /// ```json
    /// {"status":200,"message":"","data":{"resource":"signer","id":"signer_1","full_name":"Maria Silva","email":"user@example.invalid","whatsapp_phone_number":null,"government_id":null,"has_accepted_terms":false}}
    /// ```
    pub async fn create_with_idempotency_key(
        &self,
        body: &CreateSignerBody,
        idempotency_key: &str,
    ) -> Result<Signer> {
        self.create_inner(body, Some(idempotency_key)).await
    }

    async fn create_inner(&self, body: &CreateSignerBody, key: Option<&str>) -> Result<Signer> {
        let path = self
            .http
            .path(&["accounts", self.account_id.as_str(), "signers"])?;
        let req = self.http.request(Method::POST, &path)?.json(body);
        let req = super::with_idempotency_key(req, key);
        self.http.send_envelope(req).await
    }

    /// List signers. Returns a builder to apply pagination/search/sort.
    ///
    /// `GET /accounts/{account_id}/signers`.
    ///
    /// # Request payload
    ///
    /// See [`ListSignersRequest::send`] for the route and query fields.
    ///
    /// # Response payload
    ///
    /// See [`ListSignersRequest::send`] for the JSON response example.
    pub fn list(&self) -> ListSignersRequest<'_> {
        ListSignersRequest {
            http: self.http,
            account_id: &self.account_id,
            page: None,
            per_page: None,
            search: None,
            sort: None,
        }
    }

    /// Retrieve a single signer.
    ///
    /// `GET /accounts/{account_id}/signers/{signer_id}`.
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
    ///     "id": "19f805d5a8319e0a753d92a9f4f",
    ///     "full_name": "Example Signer",
    ///     "email": "user@example.invalid",
    ///     "whatsapp_phone_number": null,
    ///     "government_id": null,
    ///     "has_accepted_terms": false
    ///   }
    /// }
    /// ```
    pub async fn get<S: AsRef<str>>(&self, signer_id: S) -> Result<Signer> {
        let path = self.http.path(&[
            "accounts",
            self.account_id.as_str(),
            "signers",
            signer_id.as_ref(),
        ])?;
        let req = self.http.request(Method::GET, &path)?;
        self.http.send_envelope(req).await
    }

    /// Update a signer.
    ///
    /// `PUT /accounts/{account_id}/signers/{signer_id}`.
    ///
    /// Answers `400` when the contact was verified on an active document. The
    /// message `Error create or update signer. Please try again.` means another
    /// save of the same contact was running or the signer verified the old one
    /// meanwhile: read the signer again before repeating the update.
    ///
    /// # Request payload
    ///
    /// ```json
    /// {
    ///   "full_name": "Maria Silva Atualizada"
    /// }
    /// ```
    ///
    /// # Response payload
    ///
    /// ```json
    /// {
    ///   "status": 200,
    ///   "message": "",
    ///   "data": {
    ///     "resource": "signer",
    ///     "id": "19f805d5a8319e0a753d92a9f4f",
    ///     "full_name": "Maria Silva Atualizada",
    ///     "email": "user@example.invalid",
    ///     "whatsapp_phone_number": null,
    ///     "government_id": null,
    ///     "has_accepted_terms": false
    ///   }
    /// }
    /// ```
    pub async fn update<S: AsRef<str>>(
        &self,
        signer_id: S,
        body: &UpdateSignerBody,
    ) -> Result<Signer> {
        let path = self.http.path(&[
            "accounts",
            self.account_id.as_str(),
            "signers",
            signer_id.as_ref(),
        ])?;
        let req = self.http.request(Method::PUT, &path)?.json(body);
        self.http.send_envelope(req).await
    }

    /// Update a signer and stop the signing links already sent through a
    /// changed channel.
    ///
    /// `PUT /accounts/{account_id}/signers/{signer_id}` with
    /// `cancel_previous_links: true`. [`update`](Self::update) leaves working
    /// the links that open a document without a code to type (digital
    /// certificate and identity document verification). This replaces them when
    /// `email` or `whatsapp_phone_number` changes. Nothing is sent: resend the
    /// request to deliver the new link. A signer who has signed keeps theirs.
    /// The API answers `400` when the body clears the address or number.
    ///
    /// # Request payload
    ///
    /// ```json
    /// { "email": "user@example.invalid", "cancel_previous_links": true }
    /// ```
    ///
    /// # Response payload
    ///
    /// ```json
    /// { "status": 200, "message": "", "data": {
    ///   "resource": "signer", "id": "19f805d5a8319e0a753d92a9f4f",
    ///   "full_name": "Maria Silva", "email": "user@example.invalid",
    ///   "whatsapp_phone_number": null, "government_id": null, "has_accepted_terms": false } }
    /// ```
    pub async fn update_cancelling_previous_links(
        &self,
        signer_id: impl AsRef<str>,
        body: &UpdateSignerBody,
    ) -> Result<Signer> {
        #[derive(Serialize)]
        struct Payload<'a> {
            #[serde(flatten)]
            body: &'a UpdateSignerBody,
            cancel_previous_links: bool,
        }
        let path = self.http.path(&[
            "accounts",
            self.account_id.as_str(),
            "signers",
            signer_id.as_ref(),
        ])?;
        let req = self.http.request(Method::PUT, &path)?.json(&Payload {
            body,
            cancel_previous_links: true,
        });
        self.http.send_envelope(req).await
    }

    /// Delete a signer.
    ///
    /// `DELETE /accounts/{account_id}/signers/{signer_id}`.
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
    ///   "data": []
    /// }
    /// ```
    pub async fn delete<S: AsRef<str>>(&self, signer_id: S) -> Result<()> {
        let path = self.http.path(&[
            "accounts",
            self.account_id.as_str(),
            "signers",
            signer_id.as_ref(),
        ])?;
        let req = self.http.request(Method::DELETE, &path)?;
        self.http.send_no_content(req).await
    }
}
