//! Sending, tracking and maintaining document envelopes.

use std::collections::{BTreeMap, HashSet};

use reqwest::Method;
use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::http::HttpClient;
use crate::models::{
    ArtifactName, AssignmentMethod, CostEstimate, DocumentEnvelope, EnvelopeActivity,
    EnvelopeCancellation, EnvelopeReminderResult, NotificationMethod, SignerCapacity,
    VerificationMethod,
};
use crate::pagination::Page;

use super::assignments::validate_credit_ceiling;
use super::{AssignmentEntry, PlacedFieldOverride, ReminderFrequency};

/// A signer shared by the documents of an envelope; envelopes have no signing steps.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EnvelopeSignerConfig {
    /// Existing signer ID.
    pub id: String,
    /// Identity verification method; omitted defaults to Email.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub verification_method: Option<VerificationMethod>,
    /// Exactly one compatible notification method, or omit for inference.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notification_methods: Option<Vec<NotificationMethod>>,
    /// Sign inside an iframe on each envelope document, including later additions.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub embedded: Option<bool>,
}

impl EnvelopeSignerConfig {
    /// Use an existing signer with default verification and notification.
    pub fn new(id: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            verification_method: None,
            notification_methods: None,
            embedded: None,
        }
    }

    /// Set the identity verification method.
    pub fn verification_method(mut self, method: VerificationMethod) -> Self {
        self.verification_method = Some(method);
        self
    }

    /// Set the single notification channel.
    pub fn notification_methods(mut self, methods: Vec<NotificationMethod>) -> Self {
        self.notification_methods = Some(methods);
        self
    }

    /// Enable or disable embedded signing (Email, Whatsapp or Bypass only).
    pub fn embedded(mut self, embedded: bool) -> Self {
        self.embedded = Some(embedded);
        self
    }
}

/// One processed, unassigned document to include in an envelope.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EnvelopeDocumentBody {
    /// Existing document ID, in `metadata_ready` state with no assignment.
    pub id: String,
    /// Signers of this document, each listed once.
    pub signer_ids: Vec<String>,
    /// Signing method; omitted defaults to virtual.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub method: Option<AssignmentMethod>,
    /// Page field placements, required for collect documents. A page with no
    /// fields adds nothing.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub entries: Option<Vec<AssignmentEntry>>,
    /// ISO 8601 date, Unix seconds or null for no expiration.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<serde_json::Value>,
    /// Existing signer IDs receiving only a completed copy.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub copy_receiver_ids: Option<Vec<String>>,
}

impl EnvelopeDocumentBody {
    /// Include a document for these signers.
    pub fn new<I, S>(id: impl Into<String>, signer_ids: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        Self {
            id: id.into(),
            signer_ids: signer_ids.into_iter().map(Into::into).collect(),
            method: None,
            entries: None,
            expires_at: None,
            copy_receiver_ids: None,
        }
    }

    /// Set the signing method.
    pub fn method(mut self, method: AssignmentMethod) -> Self {
        self.method = Some(method);
        self
    }

    /// Set field placements for a collect document.
    pub fn entries(mut self, entries: Vec<AssignmentEntry>) -> Self {
        self.entries = Some(entries);
        self
    }

    /// Set an ISO 8601 string, Unix-second number, or null expiration.
    pub fn expires_at(mut self, expiration: impl Into<serde_json::Value>) -> Self {
        self.expires_at = Some(expiration.into());
        self
    }

    /// Set copy-only recipients.
    pub fn copy_receivers<I, S>(mut self, ids: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.copy_receiver_ids = Some(ids.into_iter().map(Into::into).collect());
        self
    }

    fn validate(&self) -> Result<()> {
        if self.id.trim().is_empty()
            || self.signer_ids.is_empty()
            || self.signer_ids.iter().any(|id| id.trim().is_empty())
            || self.signer_ids.iter().collect::<HashSet<_>>().len() != self.signer_ids.len()
        {
            return Err(Error::Validation(
                "an envelope document requires an ID and distinct non-empty signer IDs".into(),
            ));
        }
        if self
            .expires_at
            .as_ref()
            .is_some_and(|v| !(v.is_string() || v.is_number() || v.is_null()))
        {
            return Err(Error::Validation(
                "expires_at must be text, a number or null".into(),
            ));
        }
        if self.method == Some(AssignmentMethod::Collect) {
            let entries = self.entries.as_deref().unwrap_or_default();
            if entries.is_empty()
                || entries.iter().any(|entry| {
                    entry.page_id.trim().is_empty()
                        || entry.fields.iter().any(|field| {
                            field.field_id.trim().is_empty()
                                || !field
                                    .display_settings
                                    .as_ref()
                                    .is_some_and(|v| v.is_object() || v.is_string())
                        })
                })
            {
                return Err(Error::Validation(
                    "collect documents require pages whose fields carry display_settings objects"
                        .into(),
                ));
            }
            let placed: HashSet<_> = entries
                .iter()
                .flat_map(|entry| entry.fields.iter().map(|field| &field.signer_id))
                .collect();
            if placed != self.signer_ids.iter().collect() {
                return Err(Error::Validation(
                    "collect field signers must exactly match signer_ids".into(),
                ));
            }
        }
        Ok(())
    }
}

/// Body for creating an envelope and estimating its cost.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateEnvelopeBody {
    /// Invitation name, 1–255 characters and no `<`.
    pub name: String,
    /// All signers, once each; 1–20 entries, each used by a document.
    pub signers: Vec<EnvelopeSignerConfig>,
    /// Documents in presentation order; 1–20 entries.
    pub documents: Vec<EnvelopeDocumentBody>,
    /// Optional invitation message.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    /// Maximum credits creation may spend; ignored when estimating.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_total_credits: Option<f64>,
}

impl CreateEnvelopeBody {
    /// Create an envelope body using existing signers and processed documents.
    pub fn new(
        name: impl Into<String>,
        signers: Vec<EnvelopeSignerConfig>,
        documents: Vec<EnvelopeDocumentBody>,
    ) -> Self {
        Self {
            name: name.into(),
            signers,
            documents,
            message: None,
            max_total_credits: None,
        }
    }

    /// Set the invitation message.
    pub fn message(mut self, message: impl Into<String>) -> Self {
        self.message = Some(message.into());
        self
    }

    /// Refuse creation when its current total credit cost exceeds this ceiling.
    pub fn max_total_credits(mut self, credits: f64) -> Self {
        self.max_total_credits = Some(credits);
        self
    }

    fn validate(&self) -> Result<()> {
        validate_name(&self.name)?;
        if !(1..=20).contains(&self.signers.len()) || !(1..=20).contains(&self.documents.len()) {
            return Err(Error::Validation(
                "envelopes require 1–20 signers and 1–20 documents".into(),
            ));
        }
        let signer_ids: HashSet<_> = self.signers.iter().map(|s| &s.id).collect();
        if signer_ids.len() != self.signers.len()
            || signer_ids.iter().any(|id| id.trim().is_empty())
        {
            return Err(Error::Validation(
                "envelope signer IDs must be distinct and non-empty".into(),
            ));
        }
        if self
            .documents
            .iter()
            .map(|d| &d.id)
            .collect::<HashSet<_>>()
            .len()
            != self.documents.len()
        {
            return Err(Error::Validation(
                "envelope document IDs must be distinct".into(),
            ));
        }
        let used: HashSet<_> = self.documents.iter().flat_map(|d| &d.signer_ids).collect();
        if used != signer_ids {
            return Err(Error::Validation("every envelope signer must appear on a document and every document signer must be listed".into()));
        }
        for document in &self.documents {
            document.validate()?;
            let certificate = self.signers.iter().any(|s| {
                document.signer_ids.contains(&s.id)
                    && s.verification_method
                        .as_ref()
                        .is_some_and(|m| m.as_str() == "DigitalCertificate")
            });
            if certificate
                && (document.method == Some(AssignmentMethod::Collect)
                    || document.signer_ids.len() != 1)
            {
                return Err(Error::Validation(
                    "digital-certificate signers must sign virtual documents alone".into(),
                ));
            }
        }
        let fields: usize = self
            .documents
            .iter()
            .map(|d| {
                if d.method == Some(AssignmentMethod::Collect) {
                    d.entries.iter().flatten().map(|e| e.fields.len()).sum()
                } else {
                    d.signer_ids.len()
                }
            })
            .sum();
        let copies: usize = self
            .documents
            .iter()
            .map(|d| d.copy_receiver_ids.as_ref().map_or(0, Vec::len))
            .sum();
        if fields > 2000 || copies > 100 {
            return Err(Error::Validation(
                "an envelope accepts at most 2,000 fields and 100 copy receivers".into(),
            ));
        }
        for signer in &self.signers {
            if let Some(notifications) = &signer.notification_methods {
                if notifications.is_empty() {
                    return Err(Error::Validation(
                        "omit notification_methods to infer the channel".into(),
                    ));
                }
                super::assignments::validate_notification(
                    signer.verification_method.as_ref(),
                    notifications,
                )?;
            }
            if signer.embedded == Some(true) {
                super::assignments::validate_embedded(
                    signer
                        .verification_method
                        .as_ref()
                        .map(VerificationMethod::as_str),
                )?;
            }
        }
        Ok(())
    }
}

fn validate_name(name: &str) -> Result<()> {
    if name.is_empty() || name.chars().count() > 255 || name.contains('<') {
        return Err(Error::Validation(
            "envelope name must contain 1–255 characters and no '<'".into(),
        ));
    }
    Ok(())
}

#[derive(Debug, Default)]
struct EnvelopeOptions {
    reminder: Option<ReminderFrequency>,
    capacities: BTreeMap<String, SignerCapacity>,
    allow_handoff: Option<bool>,
    require_signature_image: Option<bool>,
    hide_signers: Option<bool>,
    hide_signer_count: Option<bool>,
    field_overrides: Vec<(usize, usize, usize, PlacedFieldOverride)>,
}

fn envelope_payload(
    body: &CreateEnvelopeBody,
    options: &EnvelopeOptions,
) -> Result<serde_json::Value> {
    body.validate()?;
    let mut payload = serde_json::to_value(body)?;
    super::assignments::apply_signer_options(
        &mut payload,
        body.signers.iter().map(|s| s.id.as_str()),
        &options.capacities,
        &[],
    )?;
    if let Some(allow) = options.allow_handoff {
        payload["allow_handoff"] = allow.into();
    }
    if let Some(required) = options.require_signature_image {
        payload["require_signature_image"] = required.into();
    }
    super::assignments::apply_hidden_signers(
        &mut payload,
        options.hide_signers,
        options.hide_signer_count,
    );
    for (document, entry, field, placed) in &options.field_overrides {
        placed.apply(
            &mut payload,
            &format!("/documents/{document}"),
            *entry,
            *field,
        )?;
    }
    if let Some(reminder) = options.reminder {
        payload["reminder"] = serde_json::to_value(reminder)?;
    }
    Ok(payload)
}

/// Build `/accounts/{account_id}/envelopes/{suffix…}`.
fn envelopes_path(http: &HttpClient, account_id: &str, suffix: &[&str]) -> Result<String> {
    let mut segments = vec!["accounts", account_id, "envelopes"];
    segments.extend_from_slice(suffix);
    http.path(&segments)
}

/// Body for adding a document to an existing envelope.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AddEnvelopeDocumentBody {
    /// The document and existing envelope signers that should sign it.
    #[serde(flatten)]
    pub document: EnvelopeDocumentBody,
    /// Maximum credits this additional document may spend.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_total_credits: Option<f64>,
}

impl AddEnvelopeDocumentBody {
    /// Add a prepared document for existing envelope signers.
    pub fn new(document: EnvelopeDocumentBody) -> Self {
        Self {
            document,
            max_total_credits: None,
        }
    }

    /// Set the ceiling for this addition's digital-certificate charges.
    pub fn max_total_credits(mut self, credits: f64) -> Self {
        self.max_total_credits = Some(credits);
        self
    }
}

/// Partial envelope changes; omitted fields remain unchanged.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct UpdateEnvelopeBody {
    /// Replacement invitation name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Omitted: unchanged; null: clear; string: replace the message.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "super::deserialize_nullable"
    )]
    pub message: Option<Option<String>>,
    /// Every current document ID, exactly once, in its new order.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub document_ids: Option<Vec<String>>,
}

impl UpdateEnvelopeBody {
    /// Rename the envelope.
    pub fn name(mut self, name: impl Into<String>) -> Self {
        self.name = Some(name.into());
        self
    }

    /// Replace the invitation message.
    pub fn message(mut self, message: impl Into<String>) -> Self {
        self.message = Some(Some(message.into()));
        self
    }

    /// Clear the invitation message by sending JSON null.
    pub fn clear_message(mut self) -> Self {
        self.message = Some(None);
        self
    }

    /// Reorder every current document.
    pub fn document_ids<I, S>(mut self, ids: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.document_ids = Some(ids.into_iter().map(Into::into).collect());
        self
    }
}

/// Envelope operations within one workspace.
#[derive(Debug)]
pub struct EnvelopesApi<'a> {
    http: &'a HttpClient,
    account_id: String,
}

impl<'a> EnvelopesApi<'a> {
    /// Schedule an envelope (`POST /accounts/{accountId}/scheduled-sends`).
    /// Reuses creation validation without creating, charging or inviting now.
    /// `send_at` must be one hour to 90 days ahead, with document expirations at
    /// least two hours after it. No idempotency key is supported here: each call
    /// creates one scheduled send. Requires `documents:write` for OAuth.
    ///
    /// # Request payload
    /// ```json
    /// {"name":"Contract","signers":[{"id":"signer_123"}],"documents":[{"id":"document_123","signer_ids":["signer_123"]}],"send_at":"2026-12-01T12:00:00Z"}
    /// ```
    ///
    /// # Response payload
    /// ```json
    /// {"status":200,"message":"","data":{"resource":"scheduled_send","id":"scheduled_123","type":"envelope","document_ids":["document_123"],"status":"pending","send_at":"2026-12-01T12:00:00Z","next_attempt_at":null,"assignment_id":null,"envelope_id":null,"failure_reason":null,"created_at":"2026-11-24T12:00:00Z","processed_at":null}}
    /// ```
    pub async fn schedule(
        &self,
        body: &CreateEnvelopeBody,
        send_at: impl Into<super::ScheduledSendTime>,
    ) -> Result<crate::models::ScheduledSend> {
        self.schedule_inner(body, send_at.into(), &EnvelopeOptions::default())
            .await
    }

    /// Schedule an envelope with automatic email reminders
    /// (`POST /accounts/{accountId}/scheduled-sends`).
    ///
    /// # Request payload
    /// ```json
    /// {"name":"Contract","signers":[{"id":"signer_123"}],"documents":[{"id":"document_123","signer_ids":["signer_123"]}],"reminder":"weekly","send_at":"2026-12-01T12:00:00Z"}
    /// ```
    ///
    /// # Response payload
    /// ```json
    /// {"status":200,"message":"","data":{"resource":"scheduled_send","id":"scheduled_123","type":"envelope","document_ids":["document_123"],"status":"pending","send_at":"2026-12-01T12:00:00Z","next_attempt_at":null,"assignment_id":null,"envelope_id":null,"failure_reason":null,"created_at":"2026-11-24T12:00:00Z","processed_at":null}}
    /// ```
    pub async fn schedule_with_reminder(
        &self,
        body: &CreateEnvelopeBody,
        send_at: impl Into<super::ScheduledSendTime>,
        reminder: ReminderFrequency,
    ) -> Result<crate::models::ScheduledSend> {
        self.schedule_inner(
            body,
            send_at.into(),
            &EnvelopeOptions {
                reminder: Some(reminder),
                ..Default::default()
            },
        )
        .await
    }

    async fn schedule_inner(
        &self,
        body: &CreateEnvelopeBody,
        send_at: super::ScheduledSendTime,
        options: &EnvelopeOptions,
    ) -> Result<crate::models::ScheduledSend> {
        validate_credit_ceiling(body.max_total_credits)?;
        let mut payload = envelope_payload(body, options)?;
        payload["send_at"] = serde_json::to_value(send_at)?;
        let path = self
            .http
            .path(&["accounts", &self.account_id, "scheduled-sends"])?;
        let req = self
            .http
            .request_workspace(Method::POST, &path)?
            .json(&payload);
        self.http.send_envelope(req).await
    }

    /// Estimate a reminder without sending or charging
    /// (`POST /accounts/{accountId}/envelopes/{envelopeId}/signers/{signerId}/estimate-resend-cost`).
    /// Costs one message per notification method, regardless of document count.
    /// The estimate does not check the reminder cooldown or document state.
    ///
    /// # Request payload
    /// No body or query parameters.
    ///
    /// # Response payload
    /// ```json
    /// {"status":200,"message":"","data":{"total":0,"breakdown":[],"credit_balance":10,"has_sufficient_credits":true}}
    /// ```
    pub async fn estimate_resend_cost(
        &self,
        envelope_id: &str,
        signer_id: &str,
    ) -> Result<CostEstimate> {
        let req = self.http.request_workspace(
            Method::POST,
            &self.path(&[envelope_id, "signers", signer_id, "estimate-resend-cost"])?,
        )?;
        self.http.send_envelope(req).await
    }

    pub(crate) fn new(http: &'a HttpClient, account_id: String) -> Self {
        Self { http, account_id }
    }

    fn path(&self, suffix: &[&str]) -> Result<String> {
        envelopes_path(self.http, &self.account_id, suffix)
    }

    /// List envelopes: `GET /accounts/{accountId}/envelopes`.
    ///
    /// # Request payload
    /// See [`ListEnvelopesRequest::send`] for query fields.
    ///
    /// # Response payload
    /// See [`ListEnvelopesRequest::send`] for the response example.
    pub fn list(&self) -> ListEnvelopesRequest<'_> {
        ListEnvelopesRequest {
            http: self.http,
            account_id: self.account_id.clone(),
            search: None,
            status: None,
            page: None,
            per_page: None,
        }
    }

    /// Create an envelope: `POST /accounts/{accountId}/envelopes`.
    ///
    /// Configure an idempotency key before sending to safely recover a lost response.
    ///
    /// # Request payload
    /// See [`CreateEnvelopeRequest::send`] for the JSON body and header.
    ///
    /// # Response payload
    /// See [`CreateEnvelopeRequest::send`] for the response example.
    pub fn create(&self, body: CreateEnvelopeBody) -> CreateEnvelopeRequest<'_> {
        CreateEnvelopeRequest {
            api: self,
            body,
            idempotency_key: None,
            options: EnvelopeOptions::default(),
        }
    }

    /// Estimate creation cost: `POST /accounts/{accountId}/envelopes/estimate-cost`.
    ///
    /// Charges nothing and ignores the ceiling. The envelope consumes one
    /// document; notifications and biometric identity checks count once per signer,
    /// while digital-certificate signatures count on each document.
    ///
    /// # Request payload
    /// ```json
    /// {"name":"Contract","signers":[{"id":"signer_1"}],"documents":[{"id":"document_1","signer_ids":["signer_1"]}]}
    /// ```
    /// # Response payload
    /// ```json
    /// {"status":200,"message":"","data":{"documents":1,"credits":0,"needs_extra_document":false,"extra_document_cost":1,"total_credits":0,"breakdown":[],"document_balance":10,"credit_balance":10,"has_sufficient_resources":true,"blocking_reason":null,"message":null}}
    /// ```
    pub async fn estimate_cost(&self, body: &CreateEnvelopeBody) -> Result<CostEstimate> {
        self.estimate_cost_inner(body, &EnvelopeOptions::default())
            .await
    }

    /// Estimate envelope creation with automatic reminders
    /// (`POST /accounts/{accountId}/envelopes/estimate-cost`).
    ///
    /// The estimate validates the reminder setting but reminders add no cost.
    ///
    /// # Request payload
    /// ```json
    /// {"name":"Contract","signers":[{"id":"signer_1"}],"documents":[{"id":"document_1","signer_ids":["signer_1"]}],"reminder":"daily"}
    /// ```
    /// # Response payload
    /// ```json
    /// {"status":200,"message":"","data":{"documents":1,"credits":0,"needs_extra_document":false,"extra_document_cost":1,"total_credits":0,"breakdown":[],"document_balance":10,"credit_balance":10,"has_sufficient_resources":true,"blocking_reason":null,"message":null}}
    /// ```
    pub async fn estimate_cost_with_reminder(
        &self,
        body: &CreateEnvelopeBody,
        reminder: ReminderFrequency,
    ) -> Result<CostEstimate> {
        self.estimate_cost_inner(
            body,
            &EnvelopeOptions {
                reminder: Some(reminder),
                ..Default::default()
            },
        )
        .await
    }

    async fn estimate_cost_inner(
        &self,
        body: &CreateEnvelopeBody,
        options: &EnvelopeOptions,
    ) -> Result<CostEstimate> {
        let mut payload = envelope_payload(body, options)?;
        if let Some(fields) = payload.as_object_mut() {
            fields.remove("max_total_credits");
        }
        let req = self
            .http
            .request_workspace(Method::POST, &self.path(&["estimate-cost"])?)?
            .json(&payload);
        self.http.send_envelope(req).await
    }

    /// Read an envelope: `GET /accounts/{accountId}/envelopes/{envelopeId}`.
    ///
    /// # Request payload
    /// No body or query parameters.
    ///
    /// # Response payload
    /// ```json
    /// {"status":200,"message":"","data":{"resource":"envelope","id":"envelope_1","name":"Contract","team_id":null,"message":null,"documents":[{"id":"document_1","position":1,"name":"Contract 1.pdf","status":"pending_signature","artifacts":{"original":"https://api.example.invalid/v1/documents/document_1/download/original"},"signers":[{"id":"signer_1","full_name":"Maria Silva","email":"user@example.invalid","whatsapp_phone_number":null,"completed":false,"signed_at":null}]}],"counts":{"pending_signature":1},"signing_urls":[{"signer_id":"signer_1","url":"https://app.example.invalid/sign/103033c950d865a248a11c5cf96c","embedded":false}],"created_at":"2026-11-04T12:00:00Z"}}
    /// ```
    pub async fn get(&self, envelope_id: &str) -> Result<DocumentEnvelope> {
        let req = self
            .http
            .request_workspace(Method::GET, &self.path(&[envelope_id])?)?;
        self.http.send_envelope(req).await
    }

    /// Update name, message or order: `PATCH /accounts/{accountId}/envelopes/{envelopeId}`.
    ///
    /// Sends no notifications. Future notices use the new values.
    ///
    /// # Request payload
    /// ```json
    /// {"name":"Updated contract","message":null,"document_ids":["document_2","document_1"]}
    /// ```
    /// # Response payload
    /// ```json
    /// {"status":200,"message":"","data":{"resource":"envelope","id":"envelope_1","name":"Updated contract","team_id":null,"message":null,"documents":[{"id":"document_2","position":1,"name":"Contract 2.pdf","status":"pending_signature","artifacts":{"original":"https://api.example.invalid/v1/documents/document_2/download/original"},"signers":[{"id":"signer_1","full_name":"Maria Silva","email":"user@example.invalid","whatsapp_phone_number":null,"completed":false,"signed_at":null}]},{"id":"document_1","position":2,"name":"Contract 1.pdf","status":"pending_signature","artifacts":{"original":"https://api.example.invalid/v1/documents/document_1/download/original"},"signers":[{"id":"signer_1","full_name":"Maria Silva","email":"user@example.invalid","whatsapp_phone_number":null,"completed":false,"signed_at":null}]}],"counts":{"pending_signature":2},"signing_urls":[{"signer_id":"signer_1","url":"https://app.example.invalid/sign/103033c950d865a248a11c5cf96c","embedded":false}],"created_at":"2026-11-04T12:00:00Z"}}
    /// ```
    pub async fn update(
        &self,
        envelope_id: &str,
        body: &UpdateEnvelopeBody,
    ) -> Result<DocumentEnvelope> {
        if let Some(name) = &body.name {
            validate_name(name)?;
        }
        if let Some(ids) = &body.document_ids {
            if ids.is_empty()
                || ids.iter().any(|id| id.trim().is_empty())
                || ids.iter().collect::<HashSet<_>>().len() != ids.len()
            {
                return Err(Error::Validation(
                    "document_ids must contain distinct non-empty IDs".into(),
                ));
            }
        }
        let req = self
            .http
            .request_workspace(Method::PATCH, &self.path(&[envelope_id])?)?
            .json(body);
        self.http.send_envelope(req).await
    }

    /// Delete a closed envelope: `DELETE /accounts/{accountId}/envelopes/{envelopeId}`.
    ///
    /// Its documents and certificates remain. Open envelopes return `409`;
    /// cancel them first. Deletion also removes the creation key's association.
    ///
    /// # Request payload
    /// No body or query parameters.
    ///
    /// # Response payload
    /// ```json
    /// {"status":200,"message":"","data":[]}
    /// ```
    pub async fn delete(&self, envelope_id: &str) -> Result<()> {
        let req = self
            .http
            .request_workspace(Method::DELETE, &self.path(&[envelope_id])?)?;
        self.http.send_no_content(req).await
    }

    /// List the combined trail: `GET /accounts/{accountId}/envelopes/{envelopeId}/activities`.
    ///
    /// # Request payload
    /// See [`ListEnvelopeActivitiesRequest::send`] for query fields.
    ///
    /// # Response payload
    /// See [`ListEnvelopeActivitiesRequest::send`] for the response example.
    pub fn activities(&self, envelope_id: impl Into<String>) -> ListEnvelopeActivitiesRequest<'_> {
        ListEnvelopeActivitiesRequest {
            http: self.http,
            account_id: self.account_id.clone(),
            envelope_id: envelope_id.into(),
            sort: None,
            page: None,
            per_page: None,
        }
    }

    /// Download a ZIP: `GET /accounts/{accountId}/envelopes/{envelopeId}/download/{artifactName}`.
    ///
    /// Includes only documents that have the chosen artifact. Thumbnail is
    /// not available on this route. Returns bytes and response content type.
    ///
    /// # Request payload
    /// No body. Artifact is `original`, `certificated`, `certificate-page`, `pades` or `bundle`.
    ///
    /// # Response payload
    /// ```text
    /// Content-Type: application/zip
    /// <binary ZIP bytes>
    /// ```
    pub async fn download_artifact(
        &self,
        envelope_id: &str,
        artifact: ArtifactName,
    ) -> Result<(bytes::Bytes, String)> {
        if artifact == ArtifactName::Thumbnail {
            return Err(Error::Validation(
                "envelope downloads do not support thumbnails".into(),
            ));
        }
        let req = self.http.request_workspace(
            Method::GET,
            &self.path(&[envelope_id, "download", artifact.as_str()])?,
        )?;
        self.http.send_download(req).await
    }

    /// Cancel eligible documents: `PUT /accounts/{accountId}/envelopes/{envelopeId}/cancel`.
    ///
    /// Notifies the owner, signers, copy receivers and watchers. Closed documents and
    /// documents whose certification is queued or running remain unchanged.
    /// Safe to repeat; the response reports what this call changed.
    ///
    /// # Request payload
    /// No body or query parameters.
    ///
    /// # Response payload
    /// ```json
    /// {"status":200,"message":"","data":[{"id":"document_1","status":"rejected_by_user","cancelled":true}]}
    /// ```
    pub async fn cancel(&self, envelope_id: &str) -> Result<Vec<EnvelopeCancellation>> {
        let req = self
            .http
            .request_workspace(Method::PUT, &self.path(&[envelope_id, "cancel"])?)?;
        self.http.send_envelope(req).await
    }

    /// File an envelope and its documents under a team, or under none (`None`
    /// sends JSON `null`, owners only). An owner moves any envelope; its sender
    /// moves it into a team they belong to when every document it has held is
    /// theirs (`403` otherwise).
    ///
    /// `PUT /accounts/{accountId}/envelopes/{envelopeId}/team`.
    ///
    /// # Request payload
    ///
    /// ```json
    /// {"team_id": null}
    /// ```
    ///
    /// # Response payload
    ///
    /// ```json
    /// {"status":200,"message":"","data":{"resource":"envelope","id":"envelope_1","name":"Contracts","team_id":null,"message":null,"documents":[{"id":"document_1","position":1,"name":"contract.pdf","status":"pending_signature","artifacts":{"original":"https://api.example.invalid/v1/documents/document_1/download/original"},"signers":[{"id":"signer_1","full_name":"Maria Silva","email":"user@example.invalid","whatsapp_phone_number":null,"completed":false,"signed_at":null}]}],"counts":{"pending_signature":1},"signing_urls":[{"signer_id":"signer_1","url":"https://app.example.invalid/sign/document_1?code=example-redacted-code","embedded":false}],"created_at":"2026-12-01T12:00:00Z"}}
    /// ```
    pub async fn move_to_team(
        &self,
        envelope_id: &str,
        team_id: Option<&str>,
    ) -> Result<DocumentEnvelope> {
        let req = self
            .http
            .request_workspace(Method::PUT, &self.path(&[envelope_id, "team"])?)?
            .json(&serde_json::json!({ "team_id": super::team_destination(team_id)? }));
        self.http.send_envelope(req).await
    }

    /// Remind a signer: `PUT /accounts/{accountId}/envelopes/{envelopeId}/signers/{signerId}/resend`.
    ///
    /// Sends one envelope reminder; paid notification channels are charged.
    /// Answers `409` on a closed envelope, and `400` when the signer has nothing
    /// left to sign, when their identity check was declined or abandoned, or
    /// when they were reminded less than 2 minutes ago or 10 times in 24 hours.
    ///
    /// # Request payload
    /// No body or query parameters.
    ///
    /// # Response payload
    /// ```json
    /// {"status":200,"message":"","data":{"is_sent":true,"envelope_id":"envelope_1","signer_id":"signer_1"}}
    /// ```
    pub async fn resend(
        &self,
        envelope_id: &str,
        signer_id: &str,
    ) -> Result<EnvelopeReminderResult> {
        let req = self.http.request_workspace(
            Method::PUT,
            &self.path(&[envelope_id, "signers", signer_id, "resend"])?,
        )?;
        self.http.send_envelope(req).await
    }

    /// Add a document: `POST /accounts/{accountId}/envelopes/{envelopeId}/documents`.
    ///
    /// Only existing envelope signers may join it. Its digital-certificate
    /// signatures are charged; selected signers receive an updated invitation.
    /// An envelope holds up to 20 documents, and 60 over its life counting
    /// those removed. A closed envelope answers `409`.
    ///
    /// # Request payload
    /// ```json
    /// {"id":"document_2","signer_ids":["signer_1"],"max_total_credits":0}
    /// ```
    /// # Response payload
    /// ```json
    /// {"status":200,"message":"","data":{"resource":"envelope","id":"envelope_1","name":"Contract","team_id":null,"message":null,"documents":[{"id":"document_1","position":1,"name":"Contract 1.pdf","status":"pending_signature","artifacts":{"original":"https://api.example.invalid/v1/documents/document_1/download/original"},"signers":[{"id":"signer_1","full_name":"Maria Silva","email":"user@example.invalid","whatsapp_phone_number":null,"completed":false,"signed_at":null}]},{"id":"document_2","position":2,"name":"Contract 2.pdf","status":"pending_signature","artifacts":{"original":"https://api.example.invalid/v1/documents/document_2/download/original"},"signers":[{"id":"signer_1","full_name":"Maria Silva","email":"user@example.invalid","whatsapp_phone_number":null,"completed":false,"signed_at":null}]}],"counts":{"pending_signature":2},"signing_urls":[{"signer_id":"signer_1","url":"https://app.example.invalid/sign/103033c950d865a248a11c5cf96c","embedded":false}],"created_at":"2026-11-04T12:00:00Z"}}
    /// ```
    pub async fn add_document(
        &self,
        envelope_id: &str,
        body: &AddEnvelopeDocumentBody,
    ) -> Result<DocumentEnvelope> {
        self.add_document_with_overrides(envelope_id, body, &[])
            .await
    }

    /// Add a collect document whose placed fields take their own name or
    /// required flag: `POST /accounts/{accountId}/envelopes/{envelopeId}/documents`.
    ///
    /// Each override gives the zero-based position of the entry in `entries`
    /// and of the field in that entry.
    ///
    /// # Request payload
    /// ```json
    /// {"id":"document_2","signer_ids":["signer_1"],"method":"collect","entries":[{"page_id":"page_1","fields":[{"signer_id":"signer_1","field_id":"field_1","display_settings":{"left":100,"top":100,"width":300,"height":40,"fontSize":18},"field_name":"Job title","field_required":false}]}]}
    /// ```
    /// # Response payload
    /// The updated envelope, as [`add_document`](Self::add_document) returns it.
    /// ```json
    /// {"status":200,"message":"","data":{"resource":"envelope","id":"envelope_1","name":"Contract","team_id":null,"message":null,"documents":[{"id":"document_1","position":1,"name":"One.pdf","status":"pending_signature","artifacts":{"original":"https://api.example.invalid/v1/documents/document_1/download/original"},"signers":[{"id":"signer_1","full_name":"Maria Silva","email":"user@example.invalid","whatsapp_phone_number":null,"completed":false,"signed_at":null}]},{"id":"document_2","position":2,"name":"Two.pdf","status":"pending_signature","artifacts":{"original":"https://api.example.invalid/v1/documents/document_2/download/original"},"signers":[{"id":"signer_1","full_name":"Maria Silva","email":"user@example.invalid","whatsapp_phone_number":null,"completed":false,"signed_at":null}]}],"counts":{"pending_signature":2},"signing_urls":[],"created_at":"2026-11-04T12:00:00Z"}}
    /// ```
    pub async fn add_document_with_overrides(
        &self,
        envelope_id: &str,
        body: &AddEnvelopeDocumentBody,
        overrides: &[(usize, usize, PlacedFieldOverride)],
    ) -> Result<DocumentEnvelope> {
        body.document.validate()?;
        validate_credit_ceiling(body.max_total_credits)?;
        let mut payload = serde_json::to_value(body)?;
        for (entry, field, placed) in overrides {
            placed.apply(&mut payload, "", *entry, *field)?;
        }
        let req = self
            .http
            .request_workspace(Method::POST, &self.path(&[envelope_id, "documents"])?)?
            .json(&payload);
        self.http.send_envelope(req).await
    }

    /// Cancel and detach an open document: `DELETE /accounts/{accountId}/envelopes/{envelopeId}/documents/{documentId}`.
    ///
    /// Notifies its owner, signers and copy receivers. Closed documents return `409`.
    ///
    /// # Request payload
    /// No body or query parameters.
    ///
    /// # Response payload
    /// ```json
    /// {"status":200,"message":"","data":{"resource":"envelope","id":"envelope_1","name":"Contract","team_id":null,"message":null,"documents":[{"id":"document_1","position":1,"name":"Contract 1.pdf","status":"pending_signature","artifacts":{"original":"https://api.example.invalid/v1/documents/document_1/download/original"},"signers":[{"id":"signer_1","full_name":"Maria Silva","email":"user@example.invalid","whatsapp_phone_number":null,"completed":false,"signed_at":null}]}],"counts":{"pending_signature":1},"signing_urls":[{"signer_id":"signer_1","url":"https://app.example.invalid/sign/103033c950d865a248a11c5cf96c","embedded":false}],"created_at":"2026-11-04T12:00:00Z"}}
    /// ```
    pub async fn remove_document(
        &self,
        envelope_id: &str,
        document_id: &str,
    ) -> Result<DocumentEnvelope> {
        let req = self.http.request_workspace(
            Method::DELETE,
            &self.path(&[envelope_id, "documents", document_id])?,
        )?;
        self.http.send_envelope(req).await
    }
}

/// Creation request with an optional workspace-scoped idempotency key.
#[derive(Debug)]
#[must_use = "a request builder does nothing until `.send()` is awaited"]
pub struct CreateEnvelopeRequest<'a> {
    api: &'a EnvelopesApi<'a>,
    body: CreateEnvelopeBody,
    idempotency_key: Option<String>,
    options: EnvelopeOptions,
}

impl CreateEnvelopeRequest<'_> {
    /// Allow a verified Email or Whatsapp signer to transfer all remaining
    /// eligible documents once. One invitation is charged at the original
    /// channel price. Off by default. Requires a paid plan.
    pub fn allow_handoff(mut self, allow: bool) -> Self {
        self.options.allow_handoff = Some(allow);
        self
    }

    /// Require a saved or newly uploaded signature image on all documents,
    /// including later additions. Certificate signers are exempt. The setting
    /// applies to estimates, immediate sends and schedules.
    pub fn require_signature_image(mut self, required: bool) -> Self {
        self.options.require_signature_image = Some(required);
        self
    }

    /// Hide the signers from each other on all documents, including later
    /// additions. See
    /// [`AssignmentCreateOptions::hide_signers`](super::AssignmentCreateOptions::hide_signers).
    pub fn hide_signers(mut self, hide: bool) -> Self {
        self.options.hide_signers = Some(hide);
        self
    }

    /// Also hide how many signers there are. The API answers `400` unless
    /// [`hide_signers`](Self::hide_signers) is on.
    pub fn hide_signer_count(mut self, hide: bool) -> Self {
        self.options.hide_signer_count = Some(hide);
        self
    }

    /// Rename a placed field, or change whether it is required, on one
    /// document. Positions are zero-based: `document` in `documents`, `entry`
    /// in its `entries` and `field` in that entry's `fields`.
    pub fn override_field(
        mut self,
        document: usize,
        entry: usize,
        field: usize,
        placed: PlacedFieldOverride,
    ) -> Self {
        self.options
            .field_overrides
            .push((document, entry, field, placed));
        self
    }

    /// Set a signer's capacity on every document, including later additions.
    pub fn sign_as(mut self, id: impl Into<String>, capacity: SignerCapacity) -> Self {
        self.options.capacities.insert(id.into(), capacity);
        self
    }

    /// Price this request before sending. Ignores the ceiling and idempotency key.
    /// `POST /accounts/{account_id}/envelopes/estimate-cost`.
    ///
    /// # Request payload
    /// ```json
    /// {"name":"Contract","allow_handoff":true,"require_signature_image":true,"hide_signers":true,"signers":[{"id":"signer_1","sign_as":"Witness"}],"documents":[{"id":"document_1","signer_ids":["signer_1"]}]}
    /// ```
    /// # Response payload
    /// ```json
    /// {"status":200,"message":"","data":{"documents":1,"credits":0,"needs_extra_document":false,"extra_document_cost":0,"total_credits":0,"breakdown":[],"document_balance":10,"credit_balance":10,"has_sufficient_resources":true,"blocking_reason":null,"message":null}}
    /// ```
    pub async fn estimate_cost(&self) -> Result<CostEstimate> {
        self.api
            .estimate_cost_inner(&self.body, &self.options)
            .await
    }

    /// Schedule this request without sending invitations now. Idempotency keys
    /// are unsupported. `POST /accounts/{account_id}/scheduled-sends`.
    ///
    /// # Request payload
    /// ```json
    /// {"name":"Contract","allow_handoff":true,"require_signature_image":true,"hide_signers":true,"signers":[{"id":"signer_1","sign_as":"Witness"}],"documents":[{"id":"document_1","signer_ids":["signer_1"]}],"send_at":"2027-01-02T12:00:00Z"}
    /// ```
    /// # Response payload
    /// ```json
    /// {"status":200,"message":"","data":{"resource":"scheduled_send","id":"scheduled_1","type":"envelope","document_ids":["document_1"],"status":"pending","send_at":"2027-01-02T12:00:00Z","next_attempt_at":null,"assignment_id":null,"envelope_id":null,"failure_reason":null,"created_at":"2026-12-17T12:00:00Z","processed_at":null}}
    /// ```
    pub async fn schedule(
        self,
        send_at: impl Into<super::ScheduledSendTime>,
    ) -> Result<crate::models::ScheduledSend> {
        if self.idempotency_key.is_some() {
            return Err(Error::Validation(
                "scheduling does not support idempotency keys".into(),
            ));
        }
        self.api
            .schedule_inner(&self.body, send_at.into(), &self.options)
            .await
    }

    /// Set a case-sensitive key, unique for each intended envelope.
    ///
    /// Reusing it returns the original envelope without creating or charging
    /// again, regardless of the new body. Keys do not expire while associated.
    /// While the first request with a key is still running, a repeat answers
    /// `409` with code `IdempotencyKeyInUse`: try again.
    pub fn idempotency_key(mut self, key: impl Into<String>) -> Self {
        self.idempotency_key = Some(key.into());
        self
    }

    /// Send automatic email reminders to signers who have not signed.
    pub fn reminder(mut self, reminder: ReminderFrequency) -> Self {
        self.options.reminder = Some(reminder);
        self
    }

    /// Execute `POST /accounts/{accountId}/envelopes`.
    ///
    /// A successful response confirms creation, not delivery of every invitation.
    /// Inspect signer notification histories for delivery failures.
    ///
    /// # Request payload
    /// Optional `Idempotency-Key` header, plus:
    /// ```json
    /// {"name":"Contract","allow_handoff":true,"require_signature_image":true,"hide_signers":true,"signers":[{"id":"signer_1","sign_as":"Witness","verification_method":"Email","notification_methods":["Email"]}],"documents":[{"id":"document_1","signer_ids":["signer_1"]}],"reminder":"weekly","max_total_credits":0}
    /// ```
    /// # Response payload
    /// ```json
    /// {"status":200,"message":"","data":{"resource":"envelope","id":"envelope_1","name":"Contract","team_id":null,"message":null,"documents":[{"id":"document_1","position":1,"name":"Contract 1.pdf","status":"pending_signature","artifacts":{"original":"https://api.example.invalid/v1/documents/document_1/download/original"},"signers":[{"id":"signer_1","full_name":"Maria Silva","email":"user@example.invalid","whatsapp_phone_number":null,"completed":false,"signed_at":null}]}],"counts":{"pending_signature":1},"signing_urls":[{"signer_id":"signer_1","url":"https://app.example.invalid/sign/103033c950d865a248a11c5cf96c","embedded":false}],"created_at":"2026-11-04T12:00:00Z"}}
    /// ```
    pub async fn send(self) -> Result<DocumentEnvelope> {
        validate_credit_ceiling(self.body.max_total_credits)?;
        let path = self.api.path(&[])?;
        let payload = envelope_payload(&self.body, &self.options)?;
        let req = self
            .api
            .http
            .request_workspace(Method::POST, &path)?
            .json(&payload);
        let req = super::with_idempotency_key(req, self.idempotency_key.as_deref());
        self.api.http.send_envelope(req).await
    }
}

/// Envelope list filters and pagination.
#[derive(Debug)]
#[must_use = "a request builder does nothing until `.send()` is awaited"]
pub struct ListEnvelopesRequest<'a> {
    http: &'a HttpClient,
    account_id: String,
    search: Option<String>,
    status: Option<String>,
    page: Option<u32>,
    per_page: Option<u32>,
}

impl ListEnvelopesRequest<'_> {
    /// Match part of the envelope name.
    pub fn search(mut self, search: impl Into<String>) -> Self {
        self.search = Some(search.into());
        self
    }
    /// Filter by `open` or `closed`.
    pub fn status(mut self, status: impl Into<String>) -> Self {
        self.status = Some(status.into());
        self
    }
    /// Set the one-based page.
    pub fn page(mut self, page: u32) -> Self {
        self.page = Some(page);
        self
    }
    /// Set results per page: 20 by default, at most 50 (a larger value answers 50).
    pub fn per_page(mut self, count: u32) -> Self {
        self.per_page = Some(count);
        self
    }

    /// Execute `GET /accounts/{accountId}/envelopes`, most recent first.
    ///
    /// # Request payload
    /// No body. Optional query fields:
    /// ```json
    /// {"search":"Contract","status":"open","page":1,"per-page":20}
    /// ```
    /// # Response payload
    /// ```json
    /// {"status":200,"message":"","data":[{"id":"envelope_1","name":"Contract","team_id":null,"message":null,"documents":[{"id":"document_1","position":1,"name":"Contract 1.pdf","status":"pending_signature","artifacts":{"thumbnail":"https://api.example.invalid/v1/documents/document_1/thumbnail"},"signers":[{"id":"signer_1","full_name":"Maria Silva","email":"user@example.invalid","whatsapp_phone_number":null,"completed":false,"signed_at":null}]}],"counts":{"pending_signature":1},"signing_urls":[{"signer_id":"signer_1","url":"https://app.example.invalid/sign/103033c950d865a248a11c5cf96c","embedded":false}],"created_at":"2026-11-04T12:00:00Z"}]}
    /// ```
    pub async fn send(self) -> Result<Page<DocumentEnvelope>> {
        if self
            .status
            .as_deref()
            .is_some_and(|status| !matches!(status, "open" | "closed"))
        {
            return Err(Error::Validation(
                "envelope status must be open or closed".into(),
            ));
        }
        let path = envelopes_path(self.http, &self.account_id, &[])?;
        let mut query = Vec::new();
        if let Some(v) = self.search {
            query.push(("search", v));
        }
        if let Some(v) = self.status {
            query.push(("status", v));
        }
        crate::pagination::push_paging(&mut query, self.page, self.per_page);
        let req = self
            .http
            .request_workspace(Method::GET, &path)?
            .query(&query);
        self.http.send_paged(req).await
    }
}

/// Envelope activity ordering and pagination.
#[derive(Debug)]
#[must_use = "a request builder does nothing until `.send()` is awaited"]
pub struct ListEnvelopeActivitiesRequest<'a> {
    http: &'a HttpClient,
    account_id: String,
    envelope_id: String,
    sort: Option<String>,
    page: Option<u32>,
    per_page: Option<u32>,
}

impl ListEnvelopeActivitiesRequest<'_> {
    /// Use `-id` (newest first) or `id` (oldest first); `event` or `-event`
    /// orders by event name.
    pub fn sort(mut self, sort: impl Into<String>) -> Self {
        self.sort = Some(sort.into());
        self
    }
    /// Set the one-based page.
    pub fn page(mut self, page: u32) -> Self {
        self.page = Some(page);
        self
    }
    /// Set results per page: 20 by default, at most 50 (a larger value answers 50).
    pub fn per_page(mut self, count: u32) -> Self {
        self.per_page = Some(count);
        self
    }

    /// Execute `GET /accounts/{accountId}/envelopes/{envelopeId}/activities`.
    ///
    /// Includes activities of detached documents while those documents exist.
    ///
    /// # Request payload
    /// No body. Optional query fields:
    /// ```json
    /// {"sort":"-id","page":1,"per-page":20}
    /// ```
    /// # Response payload
    /// ```json
    /// {"status":200,"message":"","data":[{"id":1,"event":"document_uploaded","message":"Document uploaded","payload":[],"origin":null,"created_at":"2026-11-04T12:00:00Z","document_id":"document_1","document_name":"Contract.pdf"}]}
    /// ```
    pub async fn send(self) -> Result<Page<EnvelopeActivity>> {
        let path = envelopes_path(
            self.http,
            &self.account_id,
            &[&self.envelope_id, "activities"],
        )?;
        let mut query = Vec::new();
        if let Some(v) = self.sort {
            query.push(("sort", v));
        }
        crate::pagination::push_paging(&mut query, self.page, self.per_page);
        let req = self
            .http
            .request_workspace(Method::GET, &path)?
            .query(&query);
        self.http.send_paged(req).await
    }
}
