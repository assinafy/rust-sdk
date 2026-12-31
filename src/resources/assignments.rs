//! Assignment (signature-request) endpoints.

use std::collections::{BTreeMap, HashSet};

use reqwest::Method;
use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::http::HttpClient;
use crate::models::{
    Assignment, AssignmentMethod, CostEstimate, NotificationMethod, ResendNotificationResult,
    ScheduledSend, SignDocumentItem, SignValue, SignerCapacity, SignerIdentityReview,
    VerificationMethod, WhatsAppNotification,
};
use crate::pagination::Page;

/// Stable [`Error::Validation`] code returned when a digital-certificate
/// signer is configured for a collect assignment.
pub const DIGITAL_CERTIFICATE_REQUIRES_VIRTUAL_CODE: &str = "digital_certificate_requires_virtual";

fn reset_expiration_payload(new_expires_at: Option<&str>) -> serde_json::Value {
    serde_json::json!({ "expires_at": new_expires_at })
}

/// Account review decision for a signer whose identity verification is `InReview`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum IdentityReviewDecision {
    /// Approve the identity so certification can proceed after every signer finishes.
    Approved,
    /// Cancel the document and notify every signer and copy receiver.
    Rejected,
}

/// Body for `POST /documents/{id}/assignments/{id}/signers/{id}/identity-verification/review`.
#[derive(Clone, Serialize, Deserialize)]
pub struct IdentityReviewBody {
    /// Approval or rejection decision.
    pub decision: IdentityReviewDecision,
    /// Private reviewer note, at most 2000 characters, never shown to signers
    /// or copy receivers.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

impl std::fmt::Debug for IdentityReviewBody {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("IdentityReviewBody")
            .field("decision", &self.decision)
            .field("note", &self.note.as_ref().map(|_| "**redacted**"))
            .finish()
    }
}

impl IdentityReviewBody {
    /// Make an explicit approval or rejection decision.
    pub fn new(decision: IdentityReviewDecision) -> Self {
        Self {
            decision,
            note: None,
        }
    }

    /// Attach a private reviewer note.
    pub fn note(mut self, note: impl Into<String>) -> Self {
        self.note = Some(note.into());
        self
    }
}

/// Per-signer override used when creating an assignment.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CreateAssignmentSigner {
    /// Signer identifier.
    #[serde(skip_serializing_if = "String::is_empty", default)]
    pub id: String,
    /// Optional 1-based sequential step.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub step: Option<u32>,
    /// Override verification method for this signer.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub verification_method: Option<VerificationMethod>,
    /// One notification channel. `Email` and `Whatsapp` verification take the
    /// same channel; certificate and biometric verification take either. Omit
    /// or send an empty array to infer the channel.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notification_methods: Option<Vec<NotificationMethod>>,
}

impl CreateAssignmentSigner {
    /// Convenience constructor with just the signer id.
    pub fn new<S: Into<String>>(signer_id: S) -> Self {
        Self {
            id: signer_id.into(),
            ..Default::default()
        }
    }

    /// Set or replace the signer id.
    pub fn id<S: Into<String>>(mut self, signer_id: S) -> Self {
        self.id = signer_id.into();
        self
    }

    /// Set the sequential signing step. When using steps, number every signer
    /// from 1 without gaps. Signers in one step act in parallel. A digital
    /// certificate signer must have a step to themselves.
    pub fn step(mut self, step: u32) -> Self {
        self.step = Some(step);
        self
    }

    /// Set the verification method for this signer.
    pub fn verification_method(mut self, method: VerificationMethod) -> Self {
        self.verification_method = Some(method);
        self
    }

    /// Set notification methods for this signer.
    pub fn notification_methods(mut self, methods: Vec<NotificationMethod>) -> Self {
        self.notification_methods = Some(methods);
        self
    }
}

#[derive(Debug, Clone, Serialize)]
struct Approver {
    id: String,
    verification_method: VerificationMethod,
}

/// Optional controls for assignment creation, pricing and scheduling.
#[derive(Debug, Clone, Default)]
#[non_exhaustive]
pub struct AssignmentCreateOptions {
    /// Case-sensitive key for one immediate assignment on this document.
    pub idempotency_key: Option<String>,
    /// Maximum credits this request may spend.
    pub max_total_credits: Option<f64>,
    /// IDs of signers that should use embedded signing sessions.
    pub embedded_signer_ids: Vec<String>,
    /// Capacities keyed by signer ID; omitted signers use plain signing.
    pub signer_capacities: BTreeMap<String, SignerCapacity>,
    second_capacities: BTreeMap<String, (SignerCapacity, Vec<SignerCapacity>)>,
    approvers: Vec<Approver>,
    allow_handoff: Option<bool>,
    /// Require each signer to scroll to the end before signing.
    pub require_scroll_to_end: Option<bool>,
    /// Require a signature image for virtual signing, except with a digital certificate.
    pub require_signature_image: Option<bool>,
    /// Automatic email reminder cadence for assignment creation or scheduling.
    pub reminder: Option<ReminderFrequency>,
    /// Hide the signers from each other.
    pub hide_signers: Option<bool>,
    /// Also hide how many signers there are. Needs `hide_signers`.
    pub hide_signer_count: Option<bool>,
    field_overrides: Vec<(usize, usize, PlacedFieldOverride)>,
}

/// Name and required flag one document gives a placed field, in place of its
/// definition's, which stays as it is.
///
/// Not used for `signature`, `initial` or `signatureDate` fields.
#[derive(Debug, Clone, Default)]
pub struct PlacedFieldOverride {
    name: Option<String>,
    required: Option<bool>,
}

impl PlacedFieldOverride {
    /// Name shown to the signer (`field_name`): text without HTML, at most 255 characters.
    pub fn name(mut self, name: impl Into<String>) -> Self {
        self.name = Some(name.into());
        self
    }

    /// Whether the signer must fill the field on this document (`field_required`).
    pub fn required(mut self, required: bool) -> Self {
        self.required = Some(required);
        self
    }

    /// Write the override on a placement of the document at JSON pointer `document`.
    pub(super) fn apply(
        &self,
        payload: &mut serde_json::Value,
        document: &str,
        entry: usize,
        field: usize,
    ) -> Result<()> {
        let placed = payload
            .pointer_mut(&format!("{document}/entries/{entry}/fields/{field}"))
            .ok_or_else(|| Error::Validation("field override matches no placed field".into()))?;
        if let Some(name) = &self.name {
            placed["field_name"] = name.as_str().into();
        }
        if let Some(required) = self.required {
            placed["field_required"] = required.into();
        }
        Ok(())
    }
}

/// Automatic email reminder cadence for an assignment or envelope.
///
/// Reminders are available on paid plans, apply only to signers notified by
/// email, and are limited to five per signer. The service sends them on
/// weekdays from 09:00 to 18:00 São Paulo time and charges each like a manual
/// email reminder. The cadence starts with the invitation and resets after
/// any manual or automatic reminder.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ReminderFrequency {
    /// Send an automatic reminder each eligible weekday.
    Daily,
    /// Send an automatic reminder once per eligible week.
    Weekly,
}

impl AssignmentCreateOptions {
    /// Reuse this key to recover the assignment after a lost creation response.
    /// Keys belong to a document and never expire. The API ignores an empty key
    /// and ignores keys from OAuth clients lacking `documents:read`.
    /// Estimates omit the key and scheduling rejects it.
    pub fn idempotency_key(mut self, key: impl Into<String>) -> Self {
        self.idempotency_key = Some(key.into());
        self
    }

    /// Add a workspace contact who must approve before signing starts.
    /// Use Email or Whatsapp verification. Requires a paid plan.
    pub fn approver(
        mut self,
        id: impl Into<String>,
        verification_method: VerificationMethod,
    ) -> Self {
        self.approvers.push(Approver {
            id: id.into(),
            verification_method,
        });
        self
    }

    /// Let verified Email or Whatsapp signers transfer their pending documents
    /// once at the original invitation prices. Off by default. Requires a paid plan.
    pub fn allow_handoff(mut self, allow: bool) -> Self {
        self.allow_handoff = Some(allow);
        self
    }

    /// Designate a signer's capacity on the certificate page.
    /// Replaces any previous capacity configured for this signer.
    pub fn sign_as(mut self, id: impl Into<String>, capacity: SignerCapacity) -> Self {
        let id = id.into();
        self.second_capacities.remove(&id);
        self.signer_capacities.insert(id, capacity);
        self
    }

    /// List this signer once in the body. The API invites, verifies and charges
    /// them once for two distinct capacities. For virtual signing pass `[]`.
    /// For collect, supply a capacity for each of their fields in entry order,
    /// using both capacities at least once.
    pub fn sign_in_two_capacities(
        mut self,
        id: impl Into<String>,
        first: SignerCapacity,
        second: SignerCapacity,
        fields: impl IntoIterator<Item = SignerCapacity>,
    ) -> Self {
        let id = id.into();
        self.signer_capacities.insert(id.clone(), first);
        self.second_capacities
            .insert(id, (second, fields.into_iter().collect()));
        self
    }

    /// Ask the signing page to require scrolling on creation or scheduling.
    pub fn require_scroll_to_end(mut self, required: bool) -> Self {
        self.require_scroll_to_end = Some(required);
        self
    }

    /// Require a saved or newly uploaded signature image when creating or
    /// scheduling a request. Collect already requires one. Certificate signers
    /// are exempt. Missing images cause `400 SignatureMissing` at signing time.
    pub fn require_signature_image(mut self, required: bool) -> Self {
        self.require_signature_image = Some(required);
        self
    }

    /// Set a finite, nonnegative spending ceiling.
    pub fn max_total_credits(mut self, credits: f64) -> Self {
        self.max_total_credits = Some(credits);
        self
    }

    /// Mark a signer in the request as embedded.
    pub fn embedded_signer(mut self, id: impl Into<String>) -> Self {
        self.embedded_signer_ids.push(id.into());
        self
    }

    /// Hide the signers from each other: what a signer's code reads, their
    /// messages and their certified copy name no other signer, approver or copy
    /// receiver. The sender is still named, and so is anyone the document's own
    /// text names. The sender, approvers and copy receivers get the whole document. Requires a paid plan and no digital certificate signer.
    pub fn hide_signers(mut self, hide: bool) -> Self {
        self.hide_signers = Some(hide);
        self
    }

    /// Also hide how many signers there are. The API answers `400` unless
    /// [`hide_signers`](Self::hide_signers) is on. Hash verification then
    /// answers null signer counts for everyone.
    pub fn hide_signer_count(mut self, hide: bool) -> Self {
        self.hide_signer_count = Some(hide);
        self
    }

    /// Rename a placed field, or change whether it is required, on this
    /// document only. `entry` and `field` are zero-based positions in the
    /// body's `entries` and in that entry's `fields`.
    pub fn override_field(
        mut self,
        entry: usize,
        field: usize,
        placed: PlacedFieldOverride,
    ) -> Self {
        self.field_overrides.push((entry, field, placed));
        self
    }

    /// Set automatic reminders for assignment creation or scheduling.
    pub fn reminder(mut self, reminder: ReminderFrequency) -> Self {
        self.reminder = Some(reminder);
        self
    }
}

pub(crate) fn validate_credit_ceiling(ceiling: Option<f64>) -> Result<()> {
    if ceiling.is_some_and(|value| !value.is_finite() || value < 0.0) {
        return Err(Error::Validation(
            "max_total_credits must be finite and nonnegative".into(),
        ));
    }
    Ok(())
}

pub(super) fn validate_transfer(document_ids: &[String], reason: &str) -> Result<()> {
    if document_ids.is_empty() || document_ids.iter().any(|id| id.trim().is_empty()) {
        return Err(Error::Validation(
            "provide the pending document IDs in order".into(),
        ));
    }
    if reason.trim().is_empty() || reason.chars().count() > 255 {
        return Err(Error::Validation(
            "reason must contain 1–255 characters".into(),
        ));
    }
    Ok(())
}

/// Sender's selection for replacing a pending participant.
#[derive(Clone, Serialize)]
pub struct ReplaceSignerBody {
    document_ids: Vec<String>,
    signer_id: String,
    reason: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    max_total_credits: Option<f64>,
}

impl ReplaceSignerBody {
    /// Preserve the document order from [`AssignmentsApi::replacement_preview`].
    /// The signer ID names the new workspace contact.
    pub fn new<I, S>(
        document_ids: I,
        signer_id: impl Into<String>,
        reason: impl Into<String>,
    ) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        Self {
            document_ids: document_ids.into_iter().map(Into::into).collect(),
            signer_id: signer_id.into(),
            reason: reason.into(),
            max_total_credits: None,
        }
    }

    /// Limit what the new invitation may cost.
    pub fn max_total_credits(mut self, credits: f64) -> Self {
        self.max_total_credits = Some(credits);
        self
    }
}

/// Enforce the 2000-character limit shared by every decline route.
pub(crate) fn validate_decline_reason(reason: &str) -> Result<()> {
    if reason.chars().count() > 2000 {
        return Err(Error::Validation(
            "decline_reason must contain at most 2000 characters".into(),
        ));
    }
    Ok(())
}

/// `POST /documents/{document_id}/assignments` request body.
///
/// New integrations should use `signers`. `signer_ids` stands in for it with
/// [`AssignmentMethod::Virtual`] only: each contact is invited and verified by
/// e-mail, all at the same step. Scheduled sends refuse it.
/// A signer using [`VerificationMethod::DigitalCertificate`] requires
/// [`AssignmentMethod::Virtual`]; collect assignments contain placed fields,
/// which the certificate flow cannot complete.
///
/// # Request payload
///
/// ```json
/// {
///   "method": "virtual",
///   "signers": [
///     { "id": "19e6b92e7895332ed9708535d8c", "step": 1,
///       "verification_method": "Email", "notification_methods": ["Email"] }
///   ],
///   "message": "Please review and sign this contract.",
///   "expires_at": "2026-12-31T23:59:59Z",
///   "copy_receiver_ids": []
/// }
/// ```
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateAssignmentBody {
    /// Delivery method.
    pub method: AssignmentMethod,
    /// Bulk list of signer identifiers (use when no overrides are needed).
    #[serde(
        rename = "signer_ids",
        alias = "signerIds",
        skip_serializing_if = "Vec::is_empty",
        default
    )]
    pub signer_ids: Vec<String>,
    /// Per-signer configurations (when overrides are needed).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub signers: Option<Vec<CreateAssignmentSigner>>,
    /// Field placements for collect assignments.
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub entries: Vec<AssignmentEntry>,
    /// Optional invitation message.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    /// Compatibility expiration field accepted by the API but not in the
    /// published contract. Prefer [`expires_at`](Self::expires_at).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expiration: Option<String>,
    /// Optional expiration timestamp (ISO-8601).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<String>,
    /// Optional list of copy-receivers (IDs of signers that only receive
    /// the final certificated copy).
    #[serde(
        alias = "copy_receivers",
        skip_serializing_if = "Vec::is_empty",
        default
    )]
    pub copy_receiver_ids: Vec<String>,
}

impl CreateAssignmentBody {
    /// Build a bulk request with one or more signer IDs.
    ///
    /// The IDs are serialized using the current `signers: [{ id }]` request
    /// shape. Use [`CreateAssignmentBody::legacy_signer_ids`] only when the
    /// legacy `signer_ids` alias is specifically required.
    pub fn new<I, S>(method: AssignmentMethod, signer_ids: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        let signers = signer_ids
            .into_iter()
            .map(CreateAssignmentSigner::new)
            .collect::<Vec<_>>();
        Self::from_signers(method, signers)
    }

    /// Build a request from per-signer configuration objects.
    pub fn from_signers<I>(method: AssignmentMethod, signers: I) -> Self
    where
        I: IntoIterator<Item = CreateAssignmentSigner>,
    {
        let signers = signers.into_iter().collect::<Vec<_>>();
        Self {
            method,
            signer_ids: Vec::new(),
            signers: (!signers.is_empty()).then_some(signers),
            entries: Vec::new(),
            message: None,
            expiration: None,
            expires_at: None,
            copy_receiver_ids: Vec::new(),
        }
    }

    /// Set the optional invitation message.
    pub fn message<S: Into<String>>(mut self, message: S) -> Self {
        self.message = Some(message.into());
        self
    }

    /// Set the expiration timestamp.
    pub fn expires_at<S: Into<String>>(mut self, ts: S) -> Self {
        self.expires_at = Some(ts.into());
        self
    }

    /// Set the compatibility `expiration` field, which is not in the published
    /// contract. Prefer [`expires_at`](Self::expires_at).
    pub fn expiration<S: Into<String>>(mut self, ts: S) -> Self {
        self.expiration = Some(ts.into());
        self
    }

    /// Use per-signer overrides instead of a bulk list.
    ///
    /// Equivalent to [`signers`](Self::signers), which accepts any
    /// `IntoIterator` rather than requiring a `Vec`.
    #[deprecated(since = "3.12.0", note = "use `signers`")]
    pub fn with_signers(self, signers: Vec<CreateAssignmentSigner>) -> Self {
        self.signers(signers)
    }

    /// Set per-signer overrides.
    pub fn signers<I>(mut self, signers: I) -> Self
    where
        I: IntoIterator<Item = CreateAssignmentSigner>,
    {
        let signers = signers.into_iter().collect::<Vec<_>>();
        self.signers = Some(signers);
        self.signer_ids.clear();
        self
    }

    /// Send bare contact IDs as `signer_ids` (virtual assignments only). Each
    /// is invited and verified by e-mail, all at the same step.
    pub fn legacy_signer_ids<I, S>(mut self, signer_ids: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.signer_ids = signer_ids.into_iter().map(Into::into).collect();
        self.signers = None;
        self
    }

    /// Set collect-assignment entries.
    pub fn entries(mut self, entries: Vec<AssignmentEntry>) -> Self {
        self.entries = entries;
        self
    }

    /// Add copy-only recipients.
    pub fn copy_receivers<I, S>(mut self, ids: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.copy_receiver_ids = ids.into_iter().map(Into::into).collect();
        self
    }
}

fn assignment_payload(
    body: &CreateAssignmentBody,
    options: &AssignmentCreateOptions,
) -> Result<serde_json::Value> {
    validate_create_assignment(body)?;
    validate_credit_ceiling(options.max_total_credits)?;
    let mut payload = serde_json::to_value(body)?;
    if let Some(ceiling) = options.max_total_credits {
        payload["max_total_credits"] = serde_json::json!(ceiling);
    }
    if let Some(reminder) = options.reminder {
        payload["reminder"] = serde_json::to_value(reminder)?;
    }
    if let Some(required) = options.require_scroll_to_end {
        payload["require_scroll_to_end"] = serde_json::json!(required);
    }
    if let Some(required) = options.require_signature_image {
        payload["require_signature_image"] = required.into();
    }
    apply_assignment_signers(&mut payload, body, options)?;
    Ok(payload)
}

pub(super) fn validate_embedded(verification: Option<&str>) -> Result<()> {
    if verification.is_some_and(|v| !matches!(v, "Email" | "Whatsapp" | "Bypass")) {
        return Err(Error::Validation(
            "embedded signers require Email, Whatsapp or Bypass verification".into(),
        ));
    }
    Ok(())
}

pub(super) fn validate_notification(
    verification: Option<&VerificationMethod>,
    notifications: &[NotificationMethod],
) -> Result<()> {
    if notifications.len() > 1 {
        return Err(Error::Validation(
            "only one notification method is allowed per signer".into(),
        ));
    }
    if let (Some(method), [channel]) = (verification, notifications) {
        if matches!(method.as_str(), "Email" | "Whatsapp") && method.as_str() != channel.as_str() {
            return Err(Error::Validation(
                "Email and Whatsapp verification require the matching notification method".into(),
            ));
        }
    }
    Ok(())
}

pub(super) fn apply_signer_options<'a>(
    payload: &mut serde_json::Value,
    ids: impl Iterator<Item = &'a str> + Clone,
    capacities: &BTreeMap<String, SignerCapacity>,
    embedded: &[String],
) -> Result<()> {
    // Several signers can share a template role, so an option reaches every match.
    let matching = |id: &str| {
        let found: Vec<_> = ids
            .clone()
            .enumerate()
            .filter_map(|(i, key)| (key == id && !id.trim().is_empty()).then_some(i))
            .collect();
        if found.is_empty() {
            return Err(Error::Validation(
                "signer option matches no signer or role ID".into(),
            ));
        }
        Ok(found)
    };
    for id in embedded {
        for i in matching(id)? {
            let signer = &mut payload["signers"][i];
            validate_embedded(signer["verification_method"].as_str())?;
            signer["embedded"] = true.into();
        }
    }
    for (id, capacity) in capacities {
        for i in matching(id)? {
            payload["signers"][i]["sign_as"] = serde_json::to_value(capacity)?;
        }
    }
    Ok(())
}

pub(super) fn apply_hidden_signers(
    payload: &mut serde_json::Value,
    hide_signers: Option<bool>,
    hide_signer_count: Option<bool>,
) {
    if let Some(hide) = hide_signers {
        payload["hide_signers"] = hide.into();
    }
    if let Some(hide) = hide_signer_count {
        payload["hide_signer_count"] = hide.into();
    }
}

fn apply_assignment_signers(
    payload: &mut serde_json::Value,
    body: &CreateAssignmentBody,
    options: &AssignmentCreateOptions,
) -> Result<()> {
    let signers = body.signers.as_deref().unwrap_or_default();
    if let Some(allow) = options.allow_handoff {
        payload["allow_handoff"] = allow.into();
    }
    apply_hidden_signers(payload, options.hide_signers, options.hide_signer_count);
    for (entry, field, placed) in &options.field_overrides {
        placed.apply(payload, "", *entry, *field)?;
    }
    if !options.approvers.is_empty() {
        let mut ids = HashSet::new();
        for approver in &options.approvers {
            if approver.id.trim().is_empty() || !ids.insert(approver.id.trim().to_ascii_lowercase())
            {
                return Err(Error::Validation(
                    "approvers require distinct contact IDs".into(),
                ));
            }
            if !matches!(approver.verification_method.as_str(), "Email" | "Whatsapp") {
                return Err(Error::Validation(
                    "approvers require Email or Whatsapp verification".into(),
                ));
            }
        }
        payload["approvers"] = serde_json::to_value(&options.approvers)?;
    }
    apply_signer_options(
        payload,
        signers.iter().map(|s| s.id.as_str()),
        &options.signer_capacities,
        &options.embedded_signer_ids,
    )?;
    if options.second_capacities.is_empty() {
        return Ok(());
    }
    // Insert backwards so that original signer indices remain valid.
    for (index, signer) in signers.iter().enumerate().rev() {
        let Some((second, fields)) = options.second_capacities.get(&signer.id) else {
            continue;
        };
        let first = &payload["signers"][index]["sign_as"];
        let second = serde_json::to_value(second)?;
        if first.is_null() || first == &second {
            return Err(Error::Validation(
                "two distinct signing capacities are required".into(),
            ));
        }
        let capacities = fields
            .iter()
            .map(serde_json::to_value)
            .collect::<std::result::Result<Vec<_>, _>>()?;
        if body.method == AssignmentMethod::Collect
            && (!capacities.contains(first) || !capacities.contains(&second))
        {
            return Err(Error::Validation(
                "each capacity needs a collect field".into(),
            ));
        }
        if capacities.iter().any(|c| c != first && c != &second) {
            return Err(Error::Validation(
                "field capacity must match the signer".into(),
            ));
        }
        let mut capacities = capacities.into_iter();
        if body.method == AssignmentMethod::Collect {
            for (page, entry) in body.entries.iter().enumerate() {
                for (i, field) in entry.fields.iter().enumerate() {
                    if field.signer_id == signer.id {
                        payload["entries"][page]["fields"][i]["sign_as"] = capacities
                            .next()
                            .ok_or_else(|| Error::Validation("missing field capacity".into()))?;
                    }
                }
            }
        }
        if capacities.next().is_some() {
            return Err(Error::Validation("unexpected field capacity".into()));
        }
        let rows = payload["signers"]
            .as_array_mut()
            .ok_or_else(|| Error::Validation("missing signers".into()))?;
        let mut other = rows[index].clone();
        other["sign_as"] = second;
        rows.insert(index + 1, other);
    }
    Ok(())
}

fn validate_create_assignment(body: &CreateAssignmentBody) -> Result<()> {
    if body
        .signers
        .iter()
        .flatten()
        .any(|signer| signer.id.trim().is_empty())
    {
        return Err(Error::Config(
            "every assignment signer must have an id".into(),
        ));
    }
    validate_signer_methods(body)?;
    if body.method == AssignmentMethod::Collect {
        // A collect assignment may leave signers out: they come from its placed fields.
        if !body.entries.iter().any(|entry| !entry.fields.is_empty()) {
            return Err(Error::Config(
                "a collect assignment requires at least one placed field".into(),
            ));
        }
    } else if body.signers.as_ref().is_none_or(Vec::is_empty) && body.signer_ids.is_empty() {
        return Err(Error::Config(
            "assignment creation requires at least one signer".into(),
        ));
    }
    Ok(())
}

fn validate_signer_methods(body: &CreateAssignmentBody) -> Result<()> {
    let mut certificate_by_step = BTreeMap::new();
    for signer in body.signers.iter().flatten() {
        let certificate = signer
            .verification_method
            .as_ref()
            .is_some_and(|m| m.as_str() == "DigitalCertificate");
        if body.method == AssignmentMethod::Collect && certificate {
            return Err(Error::Validation(
                DIGITAL_CERTIFICATE_REQUIRES_VIRTUAL_CODE.into(),
            ));
        }
        if certificate_by_step
            .insert(signer.step.unwrap_or(1), certificate)
            .is_some_and(|previous| previous || certificate)
        {
            return Err(Error::Validation(
                "a digital certificate signer must be alone in their signing step".into(),
            ));
        }
        validate_notification(
            signer.verification_method.as_ref(),
            signer.notification_methods.as_deref().unwrap_or_default(),
        )?;
    }
    Ok(())
}

/// Entry used to place fields on a document page for collect assignments.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AssignmentEntry {
    /// Document page identifier.
    pub page_id: String,
    /// Fields placed on this page.
    pub fields: Vec<AssignmentField>,
}

impl AssignmentEntry {
    /// Build an assignment entry.
    pub fn new<S: Into<String>>(page_id: S, fields: Vec<AssignmentField>) -> Self {
        Self {
            page_id: page_id.into(),
            fields,
        }
    }
}

/// Field placement used in a collect assignment entry.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AssignmentField {
    /// Signer identifier.
    pub signer_id: String,
    /// Field definition identifier.
    pub field_id: String,
    /// Visual placement settings, required by the API. Set them with
    /// [`display_settings`](Self::display_settings).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub display_settings: Option<serde_json::Value>,
}

impl AssignmentField {
    /// Build a field placement.
    pub fn new<S, F>(signer_id: S, field_id: F) -> Self
    where
        S: Into<String>,
        F: Into<String>,
    {
        Self {
            signer_id: signer_id.into(),
            field_id: field_id.into(),
            display_settings: None,
        }
    }

    /// Set `left`, `top`, `width`, `height` and `fontSize` in 150-DPI page
    /// pixels. Keep the rectangle inside the page bounds. Radio buttons
    /// need one line per choice. Optional presentation keys are `fontFamily`
    /// and `backgroundColor`.
    pub fn display_settings(mut self, settings: impl Into<serde_json::Value>) -> Self {
        self.display_settings = Some(settings.into());
        self
    }
}

/// Body for `POST /documents/{document_id}/assignments/estimate-cost`.
///
/// Kept as an alias for source compatibility. Before sending, the SDK projects
/// it onto the endpoint's documented pricing fields (`method`, `entries` and each
/// signer's `id`, `step` and methods). The API needs an ID when the request has
/// approvers or a contact signs in two capacities.
pub type EstimateAssignmentCostBody = CreateAssignmentBody;

#[derive(Serialize)]
struct EstimateAssignmentSignerPayload<'a> {
    #[serde(skip_serializing_if = "str::is_empty")]
    id: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    step: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    verification_method: Option<&'a VerificationMethod>,
    #[serde(skip_serializing_if = "Option::is_none")]
    notification_methods: Option<&'a Vec<NotificationMethod>>,
}

#[derive(Serialize)]
struct EstimateAssignmentPayload<'a> {
    method: AssignmentMethod,
    // Always emitted: the API prices per signer in both methods and rejects a body without it.
    signers: Vec<EstimateAssignmentSignerPayload<'a>>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    entries: &'a Vec<AssignmentEntry>,
}

impl<'a> From<&'a EstimateAssignmentCostBody> for EstimateAssignmentPayload<'a> {
    fn from(body: &'a EstimateAssignmentCostBody) -> Self {
        let configured =
            body.signers
                .iter()
                .flatten()
                .map(|signer| EstimateAssignmentSignerPayload {
                    id: &signer.id,
                    step: signer.step,
                    verification_method: signer.verification_method.as_ref(),
                    notification_methods: signer.notification_methods.as_ref(),
                });
        // Creation reads `signer_ids` only without `signers`; each is a default Email signer.
        let legacy = body
            .signer_ids
            .iter()
            .filter(|_| body.signers.as_ref().is_none_or(Vec::is_empty))
            .map(|id| EstimateAssignmentSignerPayload {
                id,
                step: None,
                verification_method: None,
                notification_methods: None,
            });
        Self {
            method: body.method,
            signers: configured.chain(legacy).collect(),
            entries: &body.entries,
        }
    }
}

/// Builder for `GET /assignments`.
#[derive(Debug)]
#[must_use = "a request builder does nothing until `.send()` is awaited"]
pub struct ListAssignmentsRequest<'a> {
    http: &'a HttpClient,
    account_id: Option<String>,
    sort: Option<String>,
    page: Option<u32>,
    per_page: Option<u32>,
}

impl<'a> ListAssignmentsRequest<'a> {
    /// Sort by `created_at` (the default), `expires_at`, or `id`; prefix with
    /// `-` for descending order.
    pub fn sort<S: Into<String>>(mut self, sort: S) -> Self {
        self.sort = Some(sort.into());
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

    /// Execute the request.
    ///
    /// `GET /assignments` with optional `sort`, `page`, and `per-page` query
    /// parameters. The `accountId` parameter names the workspace and is sent
    /// when the request came from [`AssignmentsApi::list`]; it is required
    /// unless the request uses an OAuth token.
    ///
    /// # Request payload
    ///
    /// No request body. Resource identifiers are supplied in the route. Query
    /// parameters are URL-encoded; only configured filters are sent.
    ///
    /// ```json
    /// { "accountId": "acc_1234567890abcdef12345678", "sort": "-created_at", "page": 1, "per-page": 20 }
    /// ```
    ///
    /// # Response payload
    ///
    /// ```json
    /// { "status": 200, "message": "", "data": [
    ///   { "resource": "assignment", "id": "103033c9d2cec233bf65eea04999",
    ///     "document_id": "103b041f599e7dcdbbbf3cb9382d", "created_at": "2026-11-24T12:00:00Z",
    ///     "sender_email": "user@example.invalid",
    ///     "method": "virtual", "expires_at": null, "message": "Please sign",
    ///     "copy_receivers": [], "items": [],
    ///     "signers": [ { "id": "19e6b92e7895332ed9708535d8c", "full_name": "Maria Silva",
    ///       "email": "user@example.invalid", "whatsapp_phone_number": null,
    ///       "has_accepted_terms": false, "completed": false, "notification_history": [],
    ///       "verification_method": "Email", "notification_methods": ["Email"],
    ///       "step": 1, "notified": true } ],
    ///     "summary": { "signer_count": 1, "completed_count": 0, "signers": [] },
    ///     "signing_urls": [ { "signer_id": "19e6b92e7895332ed9708535d8c",
    ///       "url": "https://app.example.invalid/sign/103033c950d865a248a11c5cf96c" } ] }
    /// ]}
    /// ```
    pub async fn send(self) -> Result<Page<Assignment>> {
        let mut query: Vec<(&str, String)> = Vec::with_capacity(4);
        if let Some(account_id) = self.account_id {
            query.push(("accountId", account_id));
        }
        if let Some(v) = self.sort {
            query.push(("sort", v));
        }
        crate::pagination::push_paging(&mut query, self.page, self.per_page);
        let mut req = self.http.request(Method::GET, "assignments")?;
        req = req.query(&query);
        self.http.send_paged(req).await
    }
}

/// Assignment endpoints.
#[derive(Debug)]
pub struct AssignmentsApi<'a> {
    http: &'a HttpClient,
}

impl<'a> AssignmentsApi<'a> {
    pub(crate) fn new(http: &'a HttpClient) -> Self {
        Self { http }
    }

    /// List a workspace's assignments, oldest first.
    ///
    /// `GET /assignments?accountId={account_id}`. Returns a builder that adds
    /// optional sorting and pagination and sends the request. `accountId` is
    /// the workspace ID and is required unless the request uses an OAuth
    /// token; with one, use [`Self::list_current`].
    ///
    /// [`ListAssignmentsRequest::send`] documents the response payload and
    /// pagination headers.
    ///
    /// # Request payload
    ///
    /// See [`ListAssignmentsRequest::send`] for the route and query fields.
    ///
    /// # Response payload
    ///
    /// See [`ListAssignmentsRequest::send`] for the JSON response example.
    pub fn list<S: Into<String>>(&self, account_id: S) -> ListAssignmentsRequest<'_> {
        ListAssignmentsRequest {
            http: self.http,
            account_id: Some(account_id.into()),
            sort: None,
            page: None,
            per_page: None,
        }
    }

    /// List assignments for the workspace of an OAuth token.
    ///
    /// `GET /assignments` without `accountId`, with the documented sort and
    /// pagination parameters. The workspace is taken from the OAuth token; any
    /// other credential must name it through [`Self::list`].
    /// [`ListAssignmentsRequest::send`] documents the response payload and
    /// pagination headers.
    ///
    /// # Request payload
    ///
    /// See [`ListAssignmentsRequest::send`] for the route and query fields.
    ///
    /// # Response payload
    ///
    /// See [`ListAssignmentsRequest::send`] for the JSON response example.
    pub fn list_current(&self) -> ListAssignmentsRequest<'_> {
        ListAssignmentsRequest {
            http: self.http,
            account_id: None,
            sort: None,
            page: None,
            per_page: None,
        }
    }

    /// Request signatures from one or more signers.
    ///
    /// `POST /documents/{document_id}/assignments`.
    /// [`VerificationMethod::DigitalCertificate`] requires
    /// [`AssignmentMethod::Virtual`]. A collect request with a certificate
    /// signer is rejected locally with [`DIGITAL_CERTIFICATE_REQUIRES_VIRTUAL_CODE`].
    ///
    /// # Request payload
    ///
    /// ```json
    /// {
    ///   "method": "virtual",
    ///   "signers": [
    ///     { "id": "19e6b92e7895332ed9708535d8c", "step": 1,
    ///       "verification_method": "Email", "notification_methods": ["Email"] }
    ///   ],
    ///   "message": "Please review and sign this contract.",
    ///   "expires_at": "2026-12-31T23:59:59Z"
    /// }
    /// ```
    ///
    /// # Response payload
    ///
    /// ```json
    /// { "status": 200, "message": "", "data": {
    ///   "resource": "assignment", "id": "103033c9d2cec233bf65eea04999",
    ///   "document_id": "103b041f599e7dcdbbbf3cb9382d", "created_at": "2026-11-24T12:00:00Z",
    ///   "sender_email": "user@example.invalid", "method": "virtual", "expires_at": null,
    ///   "message": "Please review and sign this contract.", "copy_receivers": [],
    ///   "signers": [ { "id": "19e6b92e7895332ed9708535d8c", "full_name": "Maria Silva",
    ///     "email": "user@example.invalid", "whatsapp_phone_number": null,
    ///     "has_accepted_terms": false, "completed": false, "notification_history": [],
    ///     "verification_method": "Email", "notification_methods": ["Email"],
    ///     "step": 1, "notified": true } ],
    ///   "items": [ { "id": "103033c9d33326458deb74fc3052", "page": null,
    ///     "signer": { "id": "19e6b92e7895332ed9708535d8c" },
    ///     "field": { "id": "102d25a48bc7357b93f9b8e01b24", "type": "virtual" },
    ///     "display_settings": [], "value": null, "completed": false } ],
    ///   "summary": { "signer_count": 1, "completed_count": 0, "signers": [] },
    ///   "signing_urls": [ { "signer_id": "19e6b92e7895332ed9708535d8c",
    ///     "url": "https://app.assinafy.com.br/sign/103033c950d865a248a11c5cf96c" } ] }
    /// }
    /// ```
    pub async fn create<S: AsRef<str>>(
        &self,
        document_id: S,
        body: &CreateAssignmentBody,
    ) -> Result<Assignment> {
        self.create_with_options(document_id, body, &AssignmentCreateOptions::default())
            .await
    }

    /// Create an assignment with spending, embedded-signing and reminder controls.
    ///
    /// `POST /documents/{document_id}/assignments`. Embedded signers require
    /// Email or Whatsapp verification and the account's Embed feature.
    /// All approvers must approve before the first signing step. Rejection stops
    /// the document. Approvers do not count as signers.
    ///
    /// With a nonempty `Idempotency-Key`, repeating the request returns the
    /// current assignment without sending or charging again, even if the body
    /// changed. OAuth requires `documents:read` for this protection. If the
    /// original request is still running (`409 IdempotencyKeyInUse`), wait
    /// before trying the same key again. The SDK makes no automatic replay.
    ///
    /// # Request payload
    ///
    /// ```json
    /// {"method":"virtual","signers":[{"id":"signer","embedded":true}],"approvers":[{"id":"reviewer","verification_method":"Email"}],"allow_handoff":false,"require_scroll_to_end":true,"require_signature_image":true,"hide_signers":true,"hide_signer_count":true,"reminder":"weekly","max_total_credits":1.5}
    /// ```
    /// Optional header: `Idempotency-Key: unique-assignment-key`.
    ///
    /// [`AssignmentCreateOptions::override_field`] adds `field_name` and
    /// `field_required` to a placed field:
    ///
    /// ```json
    /// {"method":"collect","signers":[{"id":"signer"}],"entries":[{"page_id":"page","fields":[{"signer_id":"signer","field_id":"field","display_settings":{"left":100,"top":100,"width":300,"height":40,"fontSize":18},"field_name":"Job title","field_required":false}]}]}
    /// ```
    ///
    /// # Response payload
    ///
    /// ```json
    /// {"status":200,"message":"","data":{"resource":"assignment","id":"assignment","document_id":"document","created_at":"2026-12-24T12:00:00Z","sender_email":"user@example.invalid","method":"virtual","expires_at":null,"message":null,"copy_receivers":[],"signers":[{"id":"signer","full_name":"Maria Silva","completed":false,"notified":false,"verification_method":"Email","notification_methods":["Email"],"notification_history":[]}],"items":[{"id":"item","signer":{"id":"signer"},"field":{"id":"field","type":"virtual"},"completed":false}],"summary":{"signer_count":1,"completed_count":0,"signers":[{"id":"signer","completed":false}]},"signing_urls":[{"signer_id":"signer","url":null,"embedded":true}]}}
    /// ```
    pub async fn create_with_options<S: AsRef<str>>(
        &self,
        document_id: S,
        body: &CreateAssignmentBody,
        options: &AssignmentCreateOptions,
    ) -> Result<Assignment> {
        let payload = assignment_payload(body, options)?;
        let path = self
            .http
            .path(&["documents", document_id.as_ref(), "assignments"])?;
        let req = self.http.request(Method::POST, &path)?.json(&payload);
        let req = super::with_idempotency_key(req, options.idempotency_key.as_deref());
        self.http.send_data(req).await
    }

    /// Estimate the cost of an assignment without creating it.
    ///
    /// `POST /documents/{document_id}/assignments/estimate-cost`.
    /// [`VerificationMethod::DigitalCertificate`] requires
    /// [`AssignmentMethod::Virtual`]. A collect request with a certificate
    /// signer is rejected locally with [`DIGITAL_CERTIFICATE_REQUIRES_VIRTUAL_CODE`].
    ///
    /// # Request payload
    ///
    /// ```json
    /// {
    ///   "method": "virtual",
    ///   "signers": [
    ///     { "id": "103033c9cd9426bbbb78eccd2c79", "verification_method": "Whatsapp", "notification_methods": ["Whatsapp"] }
    ///   ]
    /// }
    /// ```
    ///
    /// # Response payload
    ///
    /// ```json
    /// { "status": 200, "message": "", "data": {
    ///   "documents": 1, "credits": 0, "needs_extra_document": false,
    ///   "extra_document_cost": 0, "total_credits": 0, "breakdown": [],
    ///   "document_balance": 80, "credit_balance": 0, "has_sufficient_resources": true,
    ///   "blocking_reason": null, "message": null } }
    /// ```
    pub async fn estimate_cost<S: AsRef<str>>(
        &self,
        document_id: S,
        body: &EstimateAssignmentCostBody,
    ) -> Result<CostEstimate> {
        self.estimate_cost_with_options(document_id, body, &AssignmentCreateOptions::default())
            .await
    }

    /// Estimate an assignment with signer capacities
    /// (`POST /documents/{documentId}/assignments/estimate-cost`).
    /// The API checks signing steps and embedded eligibility. A contact signing
    /// in two capacities is priced once. Reminders, credit ceilings, scrolling,
    /// signature image requirements and the idempotency key are omitted.
    ///
    /// # Request payload
    /// ```json
    /// {"method":"virtual","signers":[{"id":"signer_1","sign_as":"Party"},{"id":"signer_1","sign_as":"Witness"}],"approvers":[{"id":"reviewer","verification_method":"Email"}],"allow_handoff":true,"hide_signers":true}
    /// ```
    ///
    /// # Response payload
    /// ```json
    /// {"status":200,"message":"","data":{"documents":1,"credits":0,"needs_extra_document":false,"extra_document_cost":1,"total_credits":0,"breakdown":[],"document_balance":10,"credit_balance":10,"has_sufficient_resources":true,"blocking_reason":null,"message":null}}
    /// ```
    pub async fn estimate_cost_with_options<S: AsRef<str>>(
        &self,
        document_id: S,
        body: &EstimateAssignmentCostBody,
        options: &AssignmentCreateOptions,
    ) -> Result<CostEstimate> {
        validate_signer_methods(body)?;
        let path = self.http.path(&[
            "documents",
            document_id.as_ref(),
            "assignments",
            "estimate-cost",
        ])?;
        let payload = EstimateAssignmentPayload::from(body);
        // The API prices per signer in both delivery modes.
        if payload.signers.is_empty() {
            return Err(Error::Validation(
                "at least one signer is required for a cost estimate".into(),
            ));
        }
        let mut payload = serde_json::to_value(payload)?;
        apply_assignment_signers(&mut payload, body, options)?;
        let req = self.http.request(Method::POST, &path)?.json(&payload);
        self.http.send_envelope(req).await
    }

    fn replacement_path(&self, document_id: &str, signer_id: &str) -> Result<String> {
        self.http.path(&[
            "documents",
            document_id,
            "signers",
            signer_id,
            "replacement",
        ])
    }

    /// Preview a sender replacement, including pending documents in order,
    /// required channels and invitation credits.
    /// `GET /documents/{documentId}/signers/{signerId}/replacement`.
    ///
    /// # Request payload
    /// No body or query parameters. Use the current participant's ID in the path.
    ///
    /// # Response payload
    /// Convert the returned `data` with
    /// [`SignerReplacementPreview::try_from`](crate::models::SignerReplacementPreview).
    /// ```json
    /// {"status":200,"message":"","data":{"documents":[{"id":"doc_1","name":"contract.pdf"}],"channels":["Email"],"credits":0}}
    /// ```
    pub async fn replacement_preview(
        &self,
        document_id: &str,
        signer_id: &str,
    ) -> Result<serde_json::Value> {
        let path = self.replacement_path(document_id, signer_id)?;
        let req = self.http.request_workspace(Method::GET, &path)?;
        self.http.send_envelope(req).await
    }

    /// Replace a pending participant with a workspace contact, preserving
    /// existing signatures and fields.
    /// `POST /documents/{documentId}/signers/{signerId}/replacement`.
    /// On 409, get a new preview and confirm the change before submitting again.
    ///
    /// # Request payload
    /// The current signer goes in the path, the replacement in the body.
    /// ```json
    /// {"document_ids":["doc_1"],"signer_id":"signer_2","reason":"New representative","max_total_credits":0}
    /// ```
    /// # Response payload
    /// HTTP 200 confirms replacement. `data` is an empty list.
    /// ```json
    /// {"status":200,"message":"","data":[]}
    /// ```
    pub async fn replace_signer(
        &self,
        document_id: &str,
        signer_id: &str,
        body: &ReplaceSignerBody,
    ) -> Result<serde_json::Value> {
        validate_transfer(&body.document_ids, &body.reason)?;
        validate_credit_ceiling(body.max_total_credits)?;
        if body.signer_id.trim().is_empty() {
            return Err(Error::Validation(
                "a replacement contact ID is required".into(),
            ));
        }
        let path = self.replacement_path(document_id, signer_id)?;
        let req = self.http.request_workspace(Method::POST, &path)?.json(body);
        self.http.send_envelope(req).await
    }

    /// Extend an assignment's expiration deadline.
    ///
    /// `PUT /documents/{document_id}/assignments/{assignmentId}/reset-expiration`.
    /// Pass `Some(timestamp)` to set a deadline at least one hour ahead.
    /// `None` sends `expires_at: null`, which removes the expiration; the key
    /// itself is always sent because the API requires it. Not allowed once
    /// the document is closed.
    ///
    /// # Request payload
    ///
    /// ```json
    /// { "expires_at": "2026-12-31T23:59:59Z" }
    /// ```
    ///
    /// # Response payload
    ///
    /// ```json
    /// { "status": 200, "message": "", "data": {
    ///   "resource": "assignment", "id": "103033c9d2cec233bf65eea04999",
    ///   "document_id": "103b041f599e7dcdbbbf3cb9382d", "created_at": "2026-11-24T12:00:00Z",
    ///   "sender_email": "user@example.invalid",
    ///   "method": "virtual", "expires_at": "2026-12-31T23:59:59Z",
    ///   "message": "Please sign", "copy_receivers": [], "signers": [], "items": [],
    ///   "summary": { "signer_count": 1, "completed_count": 0, "signers": [] },
    ///   "signing_urls": [ { "signer_id": "19e6b92e7895332ed9708535d8c",
    ///     "url": "https://app.example.invalid/sign/103033c950d865a248a11c5cf96c" } ] } }
    /// ```
    pub async fn reset_expiration<D: AsRef<str>, A: AsRef<str>>(
        &self,
        document_id: D,
        assignment_id: A,
        new_expires_at: Option<&str>,
    ) -> Result<Assignment> {
        let path = self.http.path(&[
            "documents",
            document_id.as_ref(),
            "assignments",
            assignment_id.as_ref(),
            "reset-expiration",
        ])?;
        let req = self
            .http
            .request(Method::PUT, &path)?
            .json(&reset_expiration_payload(new_expires_at));
        self.http.send_envelope(req).await
    }

    /// Set an assignment's expiration to a timestamp.
    ///
    /// `PUT /documents/{document_id}/assignments/{assignmentId}/reset-expiration`
    /// with `{ "expires_at": "2026-12-31T23:59:59Z" }`. Returns the complete [`Assignment`]
    /// payload documented by [`Self::reset_expiration`].
    ///
    /// # Request payload
    ///
    /// JSON body setting the new expiration.
    ///
    /// ```json
    /// { "expires_at": "2026-12-31T23:59:59Z" }
    /// ```
    ///
    /// # Response payload
    ///
    /// The updated assignment in the standard envelope; see
    /// [`reset_expiration`](Self::reset_expiration) for the complete shape.
    ///
    /// ```json
    /// { "status": 200, "message": "", "data": {
    ///   "resource": "assignment", "id": "103033c9d2cec233bf65eea04999",
    ///   "document_id": "103b041f599e7dcdbbbf3cb9382d", "created_at": "2026-11-24T12:00:00Z",
    ///   "expires_at": "2026-12-31T23:59:59Z",
    ///   "signers": [], "items": [], "signing_urls": []
    /// } }
    /// ```
    pub async fn reset_expiration_at<D: AsRef<str>, A: AsRef<str>>(
        &self,
        document_id: D,
        assignment_id: A,
        new_expires_at: &str,
    ) -> Result<Assignment> {
        self.reset_expiration(document_id, assignment_id, Some(new_expires_at))
            .await
    }

    /// Re-send the signature-request notification to a specific signer.
    ///
    /// `PUT /documents/{document_id}/assignments/{assignment_id}/signers/{signer_id}/resend`.
    ///
    /// Answers `400` when the signer has nothing to sign now, when their
    /// identity check was declined or abandoned (create a new assignment), or
    /// when they were reminded less than 2 minutes ago or 10 times in 24
    /// hours. A `503` counts as a reminder: do not repeat it immediately.
    ///
    /// # Request payload
    ///
    /// No request body. Resource identifiers are supplied in the route.
    ///
    /// # Response payload
    ///
    /// ```json
    /// { "status": 200, "message": "", "data": {
    ///   "is_sent": true, "document_id": "103b041f599e7dcdbbbf3cb9382d",
    ///   "signer_id": "103b041f4a97d41ca92debc3a4de" } }
    /// ```
    pub async fn resend_to_signer<D: AsRef<str>, A: AsRef<str>, S: AsRef<str>>(
        &self,
        document_id: D,
        assignment_id: A,
        signer_id: S,
    ) -> Result<ResendNotificationResult> {
        let path = self.http.path(&[
            "documents",
            document_id.as_ref(),
            "assignments",
            assignment_id.as_ref(),
            "signers",
            signer_id.as_ref(),
            "resend",
        ])?;
        let req = self.http.request(Method::PUT, &path)?;
        self.http.send_envelope(req).await
    }

    /// Estimate the cost of re-sending a notification to one signer.
    ///
    /// `POST /documents/{document_id}/assignments/{assignment_id}/signers/{signer_id}/estimate-resend-cost`.
    ///
    /// # Request payload
    ///
    /// No request body. Resource identifiers are supplied in the route.
    ///
    /// # Response payload
    ///
    /// ```json
    /// { "status": 200, "message": "", "data": {
    ///   "total": 0.45,
    ///   "breakdown": [ { "code": "NotificationWhatsappResend", "name": "Whatsapp Notification Resend", "cost": 0.45 } ],
    ///   "credit_balance": 10, "has_sufficient_credits": true } }
    /// ```
    ///
    /// A reminder uses no document, so this route answers with its own shape:
    /// `total` rather than `total_credits`, and `has_sufficient_credits`.
    /// [`CostEstimate::total_credits`] and
    /// [`CostEstimate::has_sufficient_resources`] mirror those two values; the
    /// document fields (`documents`, `needs_extra_document`,
    /// `extra_document_cost`, `document_balance`) do not apply and keep their
    /// defaults.
    pub async fn estimate_resend_cost<D: AsRef<str>, A: AsRef<str>, S: AsRef<str>>(
        &self,
        document_id: D,
        assignment_id: A,
        signer_id: S,
    ) -> Result<CostEstimate> {
        let path = self.http.path(&[
            "documents",
            document_id.as_ref(),
            "assignments",
            assignment_id.as_ref(),
            "signers",
            signer_id.as_ref(),
            "estimate-resend-cost",
        ])?;
        let req = self.http.request(Method::POST, &path)?;
        self.http.send_envelope(req).await
    }

    /// List WhatsApp notifications for an assignment.
    ///
    /// `GET /documents/{document_id}/assignments/{assignment_id}/whatsapp-notifications`.
    ///
    /// A message body can contain the signer's verification code and a button
    /// URL can contain their credential. Never log either.
    ///
    /// # Request payload
    ///
    /// No request body. Resource identifiers are supplied in the route.
    ///
    /// # Response payload
    ///
    /// ```json
    /// { "status": 200, "message": "", "data": [
    ///   { "sent_at": "2026-11-24T12:00:00Z",
    ///     "header": "Documento para assinatura: Contrato de Servico",
    ///     "body": "Olá, você tem um documento para assinar.",
    ///     "buttons": [ { "text": "Abrir documento" } ],
    ///     "phone_number": "+5511999990001", "signer_id": "103033c9cd9426bbbb78eccd2c79" } ]
    /// }
    /// ```
    ///
    /// Button URLs, when returned, carry signer credentials: never log them
    /// (their `Debug` output is redacted).
    pub async fn whatsapp_notifications<D: AsRef<str>, A: AsRef<str>>(
        &self,
        document_id: D,
        assignment_id: A,
    ) -> Result<Vec<WhatsAppNotification>> {
        let path = self.http.path(&[
            "documents",
            document_id.as_ref(),
            "assignments",
            assignment_id.as_ref(),
            "whatsapp-notifications",
        ])?;
        let req = self.http.request(Method::GET, &path)?;
        self.http.send_envelope(req).await
    }

    /// Schedule an assignment (`POST /documents/{documentId}/scheduled-sends`).
    /// Nothing is charged or sent now. The API requires `send_at` one hour to
    /// 90 days ahead and any expiration at least two hours after it. One pending
    /// send is allowed per document. Poll `Client::scheduled_sends` for its result;
    /// a background failure records a reason and notifies the scheduling member.
    /// Requires `documents:write` with OAuth. Scheduling has no idempotency key.
    /// Never automatically retry creation.
    ///
    /// # Request payload
    /// ```json
    /// {"send_at":"2027-01-02T12:00:00Z","method":"virtual","signers":[{"id":"signer_123","sign_as":"Witness"}],"require_signature_image":true}
    /// ```
    ///
    /// # Response payload
    /// ```json
    /// {"status":200,"message":"","data":{"resource":"scheduled_send","id":"scheduled_123","type":"assignment","document_ids":["document_123"],"status":"pending","send_at":"2027-01-02T12:00:00Z","next_attempt_at":null,"assignment_id":null,"envelope_id":null,"failure_reason":null,"created_at":"2026-12-22T12:00:00Z","processed_at":null}}
    /// ```
    pub async fn schedule(
        &self,
        document_id: &str,
        body: &CreateAssignmentBody,
        options: &AssignmentCreateOptions,
        send_at: impl Into<super::ScheduledSendTime>,
    ) -> Result<ScheduledSend> {
        if options.idempotency_key.is_some() {
            return Err(Error::Validation(
                "scheduling does not support idempotency keys".into(),
            ));
        }
        // The scheduled-send route requires `signers`; it refuses legacy `signer_ids`.
        if body.signers.as_ref().is_none_or(Vec::is_empty) {
            return Err(Error::Config(
                "a scheduled assignment requires at least one signer in `signers`".into(),
            ));
        }
        let mut payload = assignment_payload(body, options)?;
        payload["send_at"] = serde_json::to_value(send_at.into())?;
        let path = self
            .http
            .path(&["documents", document_id, "scheduled-sends"])?;
        let req = self
            .http
            .request_workspace(Method::POST, &path)?
            .json(&payload);
        self.http.send_envelope(req).await
    }

    fn identity_path(
        &self,
        document_id: &str,
        assignment_id: &str,
        signer_id: &str,
        rest: &[&str],
    ) -> Result<String> {
        let mut segments = vec![
            "documents",
            document_id,
            "assignments",
            assignment_id,
            "signers",
            signer_id,
            "identity-verification",
        ];
        segments.extend_from_slice(rest);
        self.http.path(&segments)
    }

    /// Read a signer's identity verification evidence and account review state.
    ///
    /// `GET /documents/{document_id}/assignments/{assignment_id}/signers/{signer_id}/identity-verification`.
    /// Uses workspace authentication. While `InReview`, the signer may sign but
    /// certification waits for approval (`pending_identity_review` after all signers finish).
    /// Evidence images are available only while the review is open.
    ///
    /// # Request payload
    ///
    /// No body or query. Supply the document, assignment and signer IDs in the route.
    ///
    /// # Response payload
    ///
    /// ```json
    /// {
    ///   "status": 200, "message": "",
    ///   "data": {
    ///     "id": "verification-id", "status": "InReview",
    ///     "verification_method": "IdDocumentFaceMatchBasic",
    ///     "reason_codes": [{ "code": "NAME_MISMATCH", "description": "Name differs" }],
    ///     "evidence_available": true,
    ///     "expected": { "name": "Maria Silva", "cpf": null },
    ///     "document": { "type": "CNH", "name": "MARIA SILVA", "cpf": null },
    ///     "matches": { "cpf": null, "name": 0.52, "birth_date": null },
    ///     "checks": [{ "name": "name", "result": "review", "score": 0.52, "reasons": ["NAME_MISMATCH"] }],
    ///     "images": ["document_front", "document_back", "face"],
    ///     "ruleset_version": "2026-10-12.2", "evidence_sha256": null,
    ///     "reviewed_by": null, "reviewed_at": null, "review_note": null, "completed_at": null
    ///   }
    /// }
    /// ```
    pub async fn identity_verification<D: AsRef<str>, A: AsRef<str>, S: AsRef<str>>(
        &self,
        document_id: D,
        assignment_id: A,
        signer_id: S,
    ) -> Result<SignerIdentityReview> {
        let path = self.identity_path(
            document_id.as_ref(),
            assignment_id.as_ref(),
            signer_id.as_ref(),
            &[],
        )?;
        let req = self.http.request_workspace(Method::GET, &path)?;
        self.http.send_envelope(req).await
    }

    /// Download one evidence image or document PDF for an open identity review.
    ///
    /// `GET /documents/{document_id}/assignments/{assignment_id}/signers/{signer_id}/identity-verification/images/{name}`.
    /// Uses workspace authentication. Pass a name from the review's `images`:
    /// `document_front`, `document_back`, `document_pdf` or `face`. Once the review
    /// is decided, the API returns `404`. Returns bytes and the response content type.
    /// Not available to third-party OAuth applications (`403`), whatever their scopes.
    ///
    /// # Request payload
    ///
    /// No body or query. Supply resource IDs and the evidence name in the route.
    ///
    /// # Response payload
    ///
    /// ```text
    /// Content-Type: image/jpeg (or image/png, application/pdf)
    /// <raw evidence bytes>
    /// ```
    pub async fn download_identity_image<
        D: AsRef<str>,
        A: AsRef<str>,
        S: AsRef<str>,
        N: AsRef<str>,
    >(
        &self,
        document_id: D,
        assignment_id: A,
        signer_id: S,
        name: N,
    ) -> Result<(bytes::Bytes, String)> {
        let path = self.identity_path(
            document_id.as_ref(),
            assignment_id.as_ref(),
            signer_id.as_ref(),
            &["images", name.as_ref()],
        )?;
        let req = self.http.request_workspace(Method::GET, &path)?;
        self.http.send_download(req).await
    }

    /// Approve or reject a signer's identity verification under account review.
    ///
    /// `POST /documents/{document_id}/assignments/{assignment_id}/signers/{signer_id}/identity-verification/review`.
    /// Uses workspace authentication. Requires `InReview` and a document in
    /// `pending_signature` or `pending_identity_review`. Approval allows certification
    /// after all signatures and reviews finish. Rejection cancels the document
    /// (`rejected_by_user`) and notifies all signers and copy receivers. The note is private.
    /// Not available to third-party OAuth applications (`403`), whatever their scopes.
    ///
    /// # Request payload
    ///
    /// ```json
    /// { "decision": "Approved", "note": "Identity checked" }
    /// ```
    ///
    /// # Response payload
    ///
    /// ```json
    /// {
    ///   "status": 200, "message": "",
    ///   "data": {
    ///     "id": "verification-id", "status": "Approved",
    ///     "verification_method": "IdDocumentFaceMatchBasic",
    ///     "reason_codes": [{ "code": "NAME_MISMATCH", "description": "Name differs" }],
    ///     "evidence_available": true,
    ///     "expected": { "name": "Maria Silva", "cpf": null },
    ///     "document": { "type": "CNH", "name": "MARIA SILVA", "cpf": null },
    ///     "matches": { "cpf": null, "name": 0.52, "birth_date": null },
    ///     "checks": [{ "name": "name", "result": "review", "score": 0.52, "reasons": ["NAME_MISMATCH"] }],
    ///     "images": [], "ruleset_version": "2026-10-12.2", "evidence_sha256": null,
    ///     "reviewed_by": { "id": "user-id", "name": "Maria Silva" },
    ///     "reviewed_at": "2026-10-16T12:00:00Z", "review_note": "Identity checked",
    ///     "completed_at": "2026-10-16T12:00:00Z"
    ///   }
    /// }
    /// ```
    pub async fn review_identity_verification<D: AsRef<str>, A: AsRef<str>, S: AsRef<str>>(
        &self,
        document_id: D,
        assignment_id: A,
        signer_id: S,
        body: &IdentityReviewBody,
    ) -> Result<SignerIdentityReview> {
        let path = self.identity_path(
            document_id.as_ref(),
            assignment_id.as_ref(),
            signer_id.as_ref(),
            &["review"],
        )?;
        let req = self.http.request_workspace(Method::POST, &path)?.json(body);
        self.http.send_envelope(req).await
    }

    /// Sign a document assignment on behalf of a signer access-code flow.
    ///
    /// `POST /documents/{document_id}/assignments/{assignment_id}`.
    ///
    /// For virtual signing send an empty array after confirming signer data.
    /// A `400 SignatureMissing` requires the signer to upload their image with
    /// [`SignerSelfApi::upload_signature`](crate::resources::SignerSelfApi::upload_signature).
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
        self.send_items(document_id, assignment_id, items, false)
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
        self.send_items(document_id, assignment_id, items, false)
            .await
    }

    pub(super) async fn send_items<V: Serialize>(
        &self,
        document_id: impl AsRef<str>,
        assignment_id: impl AsRef<str>,
        items: impl IntoIterator<Item = SignDocumentItem<V>>,
        scrolled: bool,
    ) -> Result<serde_json::Value> {
        let path = self.http.path(&[
            "documents",
            document_id.as_ref(),
            "assignments",
            assignment_id.as_ref(),
        ])?;
        let items: Vec<_> = items.into_iter().collect();
        let mut req = self.http.request_signer(Method::POST, &path)?.json(&items);
        if scrolled {
            req = req.query(&[("scrolled_to_end", true)]);
        }
        self.http.send_envelope(req).await
    }

    /// Reject a document assignment on behalf of a signer access-code flow.
    ///
    /// `PUT /documents/{document_id}/assignments/{assignment_id}/reject`.
    /// The decline reason must contain at most 2000 characters.
    ///
    /// # Request payload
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
    pub async fn reject<D: AsRef<str>, A: AsRef<str>, R: AsRef<str>>(
        &self,
        document_id: D,
        assignment_id: A,
        reason: R,
    ) -> Result<()> {
        validate_decline_reason(reason.as_ref())?;
        let path = self.http.path(&[
            "documents",
            document_id.as_ref(),
            "assignments",
            assignment_id.as_ref(),
            "reject",
        ])?;
        let req = self
            .http
            .request_signer(Method::PUT, &path)?
            .json(&serde_json::json!({ "decline_reason": reason.as_ref() }));
        self.http.send_no_content(req).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decline_reason_is_limited_to_2000_characters() {
        // Characters, not bytes: 2000 two-byte characters still pass.
        assert!(validate_decline_reason(&"é".repeat(2000)).is_ok());
        assert!(matches!(
            validate_decline_reason(&"a".repeat(2001)),
            Err(Error::Validation(_))
        ));
    }

    #[test]
    fn reset_expiration_none_serializes_null() {
        assert_eq!(
            reset_expiration_payload(None),
            serde_json::json!({ "expires_at": null })
        );
    }

    #[test]
    fn reset_expiration_some_serializes_timestamp() {
        assert_eq!(
            reset_expiration_payload(Some("2026-06-01T12:00:00Z")),
            serde_json::json!({ "expires_at": "2026-06-01T12:00:00Z" })
        );
    }

    #[test]
    fn estimate_payload_strips_create_only_fields() {
        let body = CreateAssignmentBody::new(AssignmentMethod::Virtual, ["signer-id"])
            .message("not part of pricing")
            .expires_at("2026-12-31T23:59:59Z")
            .copy_receivers(["copy-id"])
            .signers([CreateAssignmentSigner::new("signer-id")
                .verification_method(VerificationMethod::Whatsapp)
                .notification_methods(vec![NotificationMethod::Whatsapp])]);

        assert_eq!(
            serde_json::to_value(EstimateAssignmentPayload::from(&body)).unwrap(),
            serde_json::json!({
                "method": "virtual",
                "signers": [{
                    "id": "signer-id",
                    "verification_method": "Whatsapp",
                    "notification_methods": ["Whatsapp"]
                }]
            })
        );
    }

    #[test]
    fn assignment_create_requires_signers_with_ids() {
        let empty = CreateAssignmentBody::from_signers(AssignmentMethod::Virtual, []);
        assert!(matches!(
            validate_create_assignment(&empty),
            Err(Error::Config(_))
        ));

        let missing_id = CreateAssignmentBody::from_signers(
            AssignmentMethod::Virtual,
            [CreateAssignmentSigner::default()],
        );
        assert!(matches!(
            validate_create_assignment(&missing_id),
            Err(Error::Config(_))
        ));

        let valid = CreateAssignmentBody::new(AssignmentMethod::Virtual, ["signer-id"]);
        assert!(validate_create_assignment(&valid).is_ok());

        let legacy = CreateAssignmentBody::from_signers(AssignmentMethod::Virtual, [])
            .legacy_signer_ids(["signer-id"]);
        assert!(validate_create_assignment(&legacy).is_ok());

        let collect = CreateAssignmentBody::from_signers(AssignmentMethod::Collect, []);
        assert!(validate_create_assignment(&collect).is_err());
        let empty = collect
            .clone()
            .entries(vec![AssignmentEntry::new("page", vec![])]);
        assert!(validate_create_assignment(&empty).is_err());
        assert!(
            validate_create_assignment(&CreateAssignmentBody::new(
                AssignmentMethod::Collect,
                ["signer-id"]
            ))
            .is_err()
        );
        let placed = collect.entries(vec![AssignmentEntry::new(
            "page",
            vec![AssignmentField::new("signer-id", "field-id")],
        )]);
        assert!(validate_create_assignment(&placed).is_ok());
    }

    #[test]
    fn digital_certificate_needs_its_own_step_in_either_order() {
        let certificate = CreateAssignmentSigner::new("a")
            .verification_method(VerificationMethod::DigitalCertificate);
        let email = CreateAssignmentSigner::new("b");
        for signers in [
            [certificate.clone(), email.clone()],
            [email.clone().step(1), certificate.clone().step(1)],
        ] {
            let body = CreateAssignmentBody::from_signers(AssignmentMethod::Virtual, signers);
            assert!(matches!(
                validate_signer_methods(&body),
                Err(Error::Validation(_))
            ));
        }
        for signers in [
            [certificate.step(1), email.clone().step(2)],
            [email, CreateAssignmentSigner::new("c")],
        ] {
            let body = CreateAssignmentBody::from_signers(AssignmentMethod::Virtual, signers);
            assert!(validate_create_assignment(&body).is_ok());
        }
    }

    #[test]
    fn digital_certificate_requires_virtual_assignments() {
        let body = CreateAssignmentBody::from_signers(
            AssignmentMethod::Collect,
            [CreateAssignmentSigner::new("signer-id")
                .verification_method(VerificationMethod::DigitalCertificate)],
        );
        let Err(Error::Validation(code)) = validate_create_assignment(&body) else {
            panic!("collect certificate assignment was accepted");
        };
        assert_eq!(code, DIGITAL_CERTIFICATE_REQUIRES_VIRTUAL_CODE);

        let other_variant = CreateAssignmentBody::from_signers(
            AssignmentMethod::Collect,
            [CreateAssignmentSigner::new("signer-id")
                .verification_method(VerificationMethod::Other("DigitalCertificate".into()))],
        );
        assert!(matches!(
            validate_signer_methods(&other_variant),
            Err(Error::Validation(code)) if code == DIGITAL_CERTIFICATE_REQUIRES_VIRTUAL_CODE
        ));

        let virtual_body = CreateAssignmentBody::from_signers(
            AssignmentMethod::Virtual,
            [CreateAssignmentSigner::new("signer-id")
                .verification_method(VerificationMethod::DigitalCertificate)],
        );
        assert!(validate_create_assignment(&virtual_body).is_ok());
    }

    #[tokio::test]
    async fn create_and_estimate_reject_collect_certificate_before_sending() {
        let client = crate::Client::builder()
            .api_key("example-redacted-api-key")
            .base_url(crate::BaseUrl::custom("http://127.0.0.1:0/v1").unwrap())
            .build()
            .unwrap();
        let body = CreateAssignmentBody::from_signers(
            AssignmentMethod::Collect,
            [CreateAssignmentSigner::new("signer-id")
                .verification_method(VerificationMethod::DigitalCertificate)],
        );

        assert!(matches!(
            client.assignments().create("document-id", &body).await,
            Err(Error::Validation(code)) if code == DIGITAL_CERTIFICATE_REQUIRES_VIRTUAL_CODE
        ));
        assert!(matches!(
            client
                .assignments()
                .estimate_cost("document-id", &body)
                .await,
            Err(Error::Validation(code)) if code == DIGITAL_CERTIFICATE_REQUIRES_VIRTUAL_CODE
        ));
    }

    /// A legacy `signer_ids` caller must still be priced for that many signers.
    #[test]
    fn estimate_payload_prices_legacy_signer_ids_as_default_signers() {
        let body = CreateAssignmentBody::from_signers(AssignmentMethod::Virtual, [])
            .legacy_signer_ids(["a", "b"]);
        let json = serde_json::to_value(EstimateAssignmentPayload::from(&body)).unwrap();
        assert_eq!(
            json,
            serde_json::json!({ "method": "virtual", "signers": [{"id": "a"}, {"id": "b"}] })
        );
    }

    /// An empty list would be rejected upstream, so the payload never hides it.
    #[test]
    fn estimate_payload_keeps_an_empty_signer_list_visible() {
        let body = CreateAssignmentBody::from_signers(AssignmentMethod::Virtual, []);
        let json = serde_json::to_value(EstimateAssignmentPayload::from(&body)).unwrap();
        assert_eq!(
            json,
            serde_json::json!({ "method": "virtual", "signers": [] })
        );
    }
}
