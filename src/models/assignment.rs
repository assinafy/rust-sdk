//! Assignment (signature-request) models.

use std::fmt;

use serde::{Deserialize, Deserializer, Serialize};

/// Delivery method for an assignment.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AssignmentMethod {
    /// Signers are notified and sign remotely.
    Virtual,
    /// Signers fill fields placed on document pages.
    Collect,
}

impl AssignmentMethod {
    /// Wire-format string.
    pub fn as_str(&self) -> &'static str {
        match self {
            AssignmentMethod::Virtual => "virtual",
            AssignmentMethod::Collect => "collect",
        }
    }
}

impl fmt::Display for AssignmentMethod {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Verification method applied to a signer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum VerificationMethod {
    /// Email code.
    Email,
    /// WhatsApp code.
    Whatsapp,
    /// ICP-Brasil digital certificate. Requires a virtual assignment; collect
    /// assignments and template roles with placed signer fields cannot be
    /// completed by the certificate flow.
    DigitalCertificate,
    /// Skip verification (only allowed in specific configurations).
    Bypass,
    /// Any value the SDK does not yet model.
    #[serde(untagged)]
    Other(String),
}

impl VerificationMethod {
    /// Identity document and face verification through a hosted capture session.
    ///
    /// Encodes `IdDocumentFaceMatchBasic` using [`Self::Other`]. Use with exactly
    /// one notification channel; the signer must consent before capture starts.
    pub fn id_document_face_match_basic() -> Self {
        Self::Other("IdDocumentFaceMatchBasic".into())
    }

    /// Wire-format string.
    pub fn as_str(&self) -> &str {
        match self {
            VerificationMethod::Email => "Email",
            VerificationMethod::Whatsapp => "Whatsapp",
            VerificationMethod::DigitalCertificate => "DigitalCertificate",
            VerificationMethod::Bypass => "Bypass",
            VerificationMethod::Other(s) => s.as_str(),
        }
    }
}

/// Notification channel.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum NotificationMethod {
    /// Email channel.
    Email,
    /// WhatsApp channel.
    Whatsapp,
    /// Any value the SDK does not yet model.
    #[serde(untagged)]
    Other(String),
}

impl NotificationMethod {
    /// Wire-format string.
    pub fn as_str(&self) -> &str {
        match self {
            NotificationMethod::Email => "Email",
            NotificationMethod::Whatsapp => "Whatsapp",
            NotificationMethod::Other(s) => s.as_str(),
        }
    }
}

/// Furthest delivery stage a notification reached.
///
/// The API reports `sent`, `delivered`, `opened` and `failed`. `delivered` and
/// `opened` arrive through [`Self::Other`]; compare [`Self::as_str`] to match
/// them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum NotificationStatus {
    /// Notification was successfully sent.
    Sent,
    /// Notification delivery failed.
    Failed,
    /// Any value the SDK does not yet model.
    #[serde(untagged)]
    Other(String),
}

impl NotificationStatus {
    /// Wire-format string, including the unmodelled value held by
    /// [`Self::Other`].
    pub fn as_str(&self) -> &str {
        match self {
            NotificationStatus::Sent => "sent",
            NotificationStatus::Failed => "failed",
            NotificationStatus::Other(s) => s.as_str(),
        }
    }
}

/// Notification event type.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NotificationEvent {
    /// Initial signature request dispatched.
    SignatureRequest,
    /// Document close to expiring.
    DocumentAboutToExpire,
    /// Document has expired.
    DocumentExpired,
    /// Document was cancelled by the owner.
    DocumentCanceled,
    /// Document was declined by a signer.
    DocumentDeclined,
    /// Signed copy delivered.
    SignedDelivery,
    /// Any value the SDK does not yet model.
    #[serde(untagged)]
    Unknown(String),
}

/// Single notification delivery attempt for a signer.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct NotificationHistoryEntry {
    /// Event triggering the notification.
    pub event: NotificationEvent,
    /// Delivery status.
    pub status: NotificationStatus,
    /// Reason for failed delivery: `MailboxFull`, `AddressNotFound`,
    /// `AddressSuppressed`, `ContentRejected`, `MarkedAsSpam`, `NotOnWhatsapp`,
    /// `RecipientRestricted`, `NotSent` or `Unknown`. Future codes are preserved.
    #[serde(default)]
    pub error_code: Option<String>,
    /// Provider error message (when failed).
    #[serde(default)]
    pub error_message: Option<String>,
    /// Timestamp the notification was sent (when status is `Sent`).
    #[serde(default)]
    pub sent_at: Option<String>,
    /// Timestamp the notification failed (when status is `Failed`).
    #[serde(default)]
    pub failed_at: Option<String>,
    /// First delivery time, included by the document notification-history route.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delivered_at: Option<String>,
    /// First open/click or reported WhatsApp read; a hint, not proof of reading.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub opened_at: Option<String>,
}

/// Notification history for one signer of a document.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct SignerNotificationHistory {
    /// Signer identifier.
    pub signer_id: String,
    /// Delivery records, including delivery and open timestamps when available.
    pub notification_history: Vec<NotificationHistoryEntry>,
}

/// Capacity in which the sender designates a signer on the certificate page.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub enum SignerCapacity {
    /// Plain signing, the default.
    Sign,
    /// Approval on the certificate. For review before signing, use
    /// [`approver`](crate::resources::AssignmentCreateOptions::approver).
    Approve,
    /// Acknowledgement.
    Acknowledge,
    /// Party to the document.
    Party,
    /// Witness designated by the sender.
    Witness,
    /// Intervening party.
    Intervening,
    /// Receipt.
    Receipt,
    /// Issuer, endorser or guarantor.
    IssuerEndorserGuarantor,
    /// Issuer, endorser, guarantor or surety.
    IssuerEndorserGuarantorSurety,
    /// Surety.
    Surety,
    /// Party and surety.
    PartySurety,
    /// Joint debtor.
    JointDebtor,
    /// Party and joint debtor.
    PartyJointDebtor,
    /// Contracting party.
    ContractingParty,
    /// Contracted party.
    ContractedParty,
    /// Landlord.
    Landlord,
    /// Tenant.
    Tenant,
    /// Buyer.
    Buyer,
    /// Seller.
    Seller,
    /// Attorney in fact.
    AttorneyInFact,
    /// Legal representative.
    LegalRepresentative,
    /// Employer.
    Employer,
    /// Employee.
    Employee,
    /// A future server value, retained unchanged.
    #[serde(untagged)]
    Other(String),
}

/// The capacity assigned to one signer, in assignment signer order.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct DocumentSignerCapacity {
    /// Signer identifier.
    pub signer_id: String,
    /// Capacity designated when the assignment was created.
    pub sign_as: SignerCapacity,
}

/// Signer assigned to an assignment.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct AssignmentSigner {
    /// Resource type discriminator (`"signer"`).
    #[serde(default)]
    pub resource: Option<String>,
    /// Signer identifier.
    pub id: String,
    /// Full name, empty on a closed signer-access response.
    #[serde(default)]
    pub full_name: String,
    /// Email address.
    #[serde(default)]
    pub email: Option<String>,
    /// WhatsApp phone number (E.164).
    #[serde(default)]
    pub whatsapp_phone_number: Option<String>,
    /// Government ID (CPF/CNPJ), when recorded.
    #[serde(default)]
    pub government_id: Option<String>,
    /// Whether the signer has accepted the terms.
    #[serde(default)]
    pub has_accepted_terms: bool,
    /// Method used to verify the signer's identity.
    #[serde(default)]
    pub verification_method: Option<VerificationMethod>,
    /// Latest identity verification state. `InReview` holds document certification.
    #[serde(default)]
    pub identity_verification_status: Option<super::IdentityVerificationStatus>,
    /// Notification channels used to reach the signer.
    #[serde(default)]
    pub notification_methods: Option<Vec<NotificationMethod>>,
    /// 1-based signing order, when sequential signing is in effect.
    #[serde(default)]
    pub step: Option<u32>,
    /// Whether the initial notification was dispatched.
    #[serde(default)]
    pub notified: Option<bool>,
    /// Whether all items assigned to this signer are completed.
    #[serde(default)]
    pub completed: Option<bool>,
    /// Delivery history for notifications sent to this signer.
    #[serde(default, deserialize_with = "null_as_default")]
    pub notification_history: Vec<NotificationHistoryEntry>,
    /// Language the signer chose for the signing page and e-mails, if any.
    #[serde(default)]
    pub language: Option<String>,
    /// `Approver` on a document's `current_signer` who reviews instead of signing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<super::ParticipantRole>,
    /// Whether the sender lets this `current_signer` hand the document off.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub allow_handoff: Option<bool>,
}

pub(super) fn null_as_default<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de> + Default,
{
    Ok(Option::<T>::deserialize(deserializer)?.unwrap_or_default())
}

/// Copy-only recipient who receives the final signed document.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct CopyReceiver {
    /// Recipient identifier.
    pub id: String,
    /// Full name, empty when the response omits it.
    #[serde(default)]
    pub full_name: String,
    /// Email address.
    #[serde(default)]
    pub email: Option<String>,
    /// WhatsApp phone number (E.164).
    #[serde(default)]
    pub whatsapp_phone_number: Option<String>,
    /// Whether the recipient has accepted the terms.
    #[serde(default)]
    pub has_accepted_terms: bool,
}

/// Signer summary embedded in an [`AssignmentItem`].
///
/// Item payloads are intentionally smaller than the full assignment signer
/// payload, so every field except the identifier is optional.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct AssignmentItemSigner {
    /// Signer identifier.
    pub id: String,
    /// Full name, when included.
    #[serde(default)]
    pub full_name: Option<String>,
    /// Email address, when included.
    #[serde(default)]
    pub email: Option<String>,
    /// WhatsApp phone number, when included.
    #[serde(default)]
    pub whatsapp_phone_number: Option<String>,
    /// Whether the signer accepted the terms, when included.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub has_accepted_terms: Option<bool>,
    /// Language the signer chose, when included.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
}

/// Field summary embedded in an [`AssignmentItem`].
#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct AssignmentItemField {
    /// Field identifier.
    pub id: String,
    /// Human-readable field name, when included.
    #[serde(default)]
    pub name: Option<String>,
    /// Field type, such as `signature` or `virtual`.
    #[serde(default, rename = "type")]
    pub kind: Option<String>,
    /// Options captured when the assignment was sent. Use these for signing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub choices: Option<Vec<String>>,
    /// Current presentation of the field.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display: Option<super::ChoiceDisplay>,
    /// Whether a value is mandatory. A required checkbox must be checked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is_required: Option<bool>,
    /// Whether the server fills the value, as for a signature date. Leave
    /// these items out when signing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is_read_only: Option<bool>,
    /// Pattern checked against text, person name and company name values.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub regex: Option<String>,
    /// Whether the field is shown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is_visible: Option<bool>,
}

/// A single item within an assignment (signature placeholder, field, etc.).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct AssignmentItem {
    /// Item identifier.
    pub id: String,
    /// Page the item lives on, if any.
    #[serde(default)]
    pub page: Option<crate::models::document::DocumentPage>,
    /// Signer the item is assigned to.
    #[serde(default)]
    pub signer: Option<AssignmentItemSigner>,
    /// Field definition, if applicable, with the name and required flag the
    /// document was sent with.
    #[serde(default)]
    pub field: Option<AssignmentItemField>,
    /// Name this document gave the field, already in `field.name`; `None` when
    /// it keeps its definition's.
    #[serde(default)]
    pub field_name: Option<String>,
    /// Display settings for the item. Genuinely polymorphic on the wire
    /// (an array when unset, an object when configured), so it stays
    /// untyped.
    #[serde(default)]
    pub display_settings: Option<serde_json::Value>,
    /// Captured value.
    #[serde(default)]
    pub value: Option<serde_json::Value>,
    /// Whether the item is completed.
    #[serde(default)]
    pub completed: bool,
}

/// Invitation information for a signer whose turn has arrived. An email
/// invitation URL opens a resend page. It does not grant document access.
#[derive(Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct SigningUrl {
    /// Signer identifier.
    pub signer_id: String,
    /// Invitation page URL; empty when the server returns `null` for a
    /// WhatsApp-only or embedded signer.
    #[serde(default, deserialize_with = "null_as_default")]
    pub url: String,
    /// Whether this signer signs through an embedded session.
    #[serde(default)]
    pub embedded: bool,
}

impl fmt::Debug for SigningUrl {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SigningUrl")
            .field("signer_id", &self.signer_id)
            .field("url", &"**redacted**")
            .field("embedded", &self.embedded)
            .finish()
    }
}

/// Aggregated completion summary returned with an assignment.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct AssignmentSummary {
    /// Total signers in the assignment.
    #[serde(default)]
    pub signer_count: u32,
    /// Number of signers that have completed all their items.
    #[serde(default)]
    pub completed_count: u32,
    /// Per-signer summary.
    #[serde(default)]
    pub signers: Vec<AssignmentSummarySigner>,
}

/// A single signer entry inside [`AssignmentSummary`].
#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct AssignmentSummarySigner {
    /// Signer identifier.
    pub id: String,
    /// Full name, empty on a closed signer-access response.
    #[serde(default)]
    pub full_name: String,
    /// Email address.
    #[serde(default)]
    pub email: Option<String>,
    /// WhatsApp phone number (E.164), when the signer has one.
    #[serde(default)]
    pub whatsapp_phone_number: Option<String>,
    /// Whether the signer accepted the terms.
    #[serde(default)]
    pub has_accepted_terms: bool,
    /// Whether the signer has completed all of their items.
    pub completed: bool,
}

/// A signature request attached to a document.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct Assignment {
    /// Resource discriminator (always `"assignment"` when present).
    #[serde(default)]
    pub resource: Option<String>,
    /// Assignment identifier.
    pub id: String,
    /// Document this assignment belongs to; `None` only if the document was
    /// deleted.
    #[serde(default)]
    pub document_id: Option<String>,
    /// Email of the user that created the assignment.
    #[serde(default)]
    pub sender_email: Option<String>,
    /// Delivery method; `None` for a value this SDK version does not know.
    #[serde(default, deserialize_with = "super::unknown_as_none")]
    pub method: Option<AssignmentMethod>,
    /// Assignment status, outside the published contract; present when returned.
    #[serde(default)]
    pub status: Option<String>,
    /// Expiration timestamp using the compatibility field name. Prefer
    /// [`expires_at`](Self::expires_at).
    #[serde(default)]
    pub expiration: Option<String>,
    /// Expiry timestamp (ISO-8601).
    #[serde(default)]
    pub expires_at: Option<String>,
    /// Optional invitation message.
    #[serde(default)]
    pub message: Option<String>,
    /// Signers assigned to the document.
    #[serde(default)]
    pub signers: Vec<AssignmentSigner>,
    /// Copy-only recipients.
    #[serde(default)]
    pub copy_receivers: Vec<CopyReceiver>,
    /// Assignment items.
    #[serde(default)]
    pub items: Vec<AssignmentItem>,
    /// Completion summary.
    #[serde(default)]
    pub summary: Option<AssignmentSummary>,
    /// Direct signing URLs.
    #[serde(default)]
    pub signing_urls: Vec<SigningUrl>,
    /// Whether the signers are hidden from each other. A signer's code then
    /// reads only their own entries in `signers`, `copy_receivers` and `summary`.
    #[serde(default)]
    pub hide_signers: bool,
    /// Whether the number of signers is hidden too. A signer's code then reads
    /// a `summary` that counts only them and a `step` of 1.
    #[serde(default)]
    pub hide_signer_count: bool,
    /// Completion timestamp, outside the published contract; present when returned.
    #[serde(default)]
    pub completed_at: Option<serde_json::Value>,
    /// Creation timestamp (ISO-8601).
    #[serde(default)]
    pub created_at: Option<serde_json::Value>,
    /// Last-modification timestamp, outside the published contract; present
    /// when returned.
    #[serde(default)]
    pub updated_at: Option<serde_json::Value>,
}

/// Response returned by assignment notification resend endpoints.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct ResendNotificationResult {
    /// Whether a notification was sent.
    #[serde(default)]
    pub is_sent: bool,
    /// Document identifier.
    #[serde(default)]
    pub document_id: Option<String>,
    /// Signer identifier.
    #[serde(default)]
    pub signer_id: Option<String>,
}

/// Backward-compatible name for a resend cost line.
pub type ResendCostBreakdownItem = crate::models::cost::CostBreakdownItem;

/// Reminder cost estimate; [`CostEstimate`](crate::models::cost::CostEstimate)
/// lists the fields a reminder estimate carries.
pub type ResendCostEstimate = crate::models::cost::CostEstimate;

/// Value of a collect item for [`AssignmentsApi::sign_with_values`](crate::resources::AssignmentsApi::sign_with_values).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum SignValue {
    /// Text or an exact option from [`AssignmentItemField::choices`].
    Text(String),
    /// A numeric field, including zero.
    Number(serde_json::Number),
    /// A checkbox. Required checkboxes must be true.
    Checkbox(bool),
    /// Leave an optional field empty (JSON null).
    Empty,
}

/// One filled field submitted by the signer-facing sign endpoint.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SignDocumentItem<V = String> {
    /// Assignment item identifier.
    #[serde(rename = "itemId")]
    pub item_id: String,
    /// Field definition identifier.
    #[serde(rename = "fieldId")]
    pub field_id: String,
    /// Document page identifier.
    #[serde(rename = "pageId")]
    pub page_id: String,
    /// Value supplied by the signer.
    pub value: V,
}

impl SignDocumentItem {
    /// Build one signer-filled item.
    pub fn new<I, F, P, V>(item_id: I, field_id: F, page_id: P, value: V) -> Self
    where
        I: Into<String>,
        F: Into<String>,
        P: Into<String>,
        V: Into<String>,
    {
        Self::with_value(item_id, field_id, page_id, value.into())
    }
}

impl<V> SignDocumentItem<V> {
    /// Build an item with a typed [`SignValue`] for a mixed list of fields.
    pub fn with_value(
        item_id: impl Into<String>,
        field_id: impl Into<String>,
        page_id: impl Into<String>,
        value: V,
    ) -> Self {
        Self {
            item_id: item_id.into(),
            field_id: field_id.into(),
            page_id: page_id.into(),
            value,
        }
    }
}

/// WhatsApp message metadata returned for assignment notifications.
///
/// `Debug` redacts the header, body and phone number: the body can carry the
/// signer's verification code.
#[derive(Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct WhatsAppNotification {
    /// Sent timestamp.
    pub sent_at: serde_json::Value,
    /// Message header, empty when the message has none.
    #[serde(default)]
    pub header: String,
    /// Message body. May contain a verification code; do not log it.
    pub body: String,
    /// Buttons shown in the message.
    #[serde(default)]
    pub buttons: Vec<WhatsAppButton>,
    /// Destination phone number.
    pub phone_number: String,
    /// Signer identifier.
    pub signer_id: String,
}

impl fmt::Debug for WhatsAppNotification {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WhatsAppNotification")
            .field("sent_at", &self.sent_at)
            .field("header", &"**redacted**")
            .field("body", &"**redacted**")
            .field("buttons", &self.buttons)
            .field("phone_number", &"**redacted**")
            .field("signer_id", &self.signer_id)
            .finish()
    }
}

/// Button embedded in a WhatsApp notification.
#[derive(Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct WhatsAppButton {
    /// Button text.
    pub text: String,
    /// Button URL, when present. May contain a signer credential; do not log it.
    #[serde(default)]
    pub url: Option<String>,
}

impl fmt::Debug for WhatsAppButton {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WhatsAppButton")
            .field("text", &self.text)
            .field("url", &self.url.as_ref().map(|_| "**redacted**"))
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn assignment_reads_an_unknown_method_as_none() {
        let decode = |method: &str| {
            serde_json::from_value::<Assignment>(serde_json::json!({"id": "a", "method": method}))
                .unwrap()
                .method
        };
        assert_eq!(decode("collect"), Some(AssignmentMethod::Collect));
        assert_eq!(decode("hybrid"), None);
    }

    #[test]
    fn whatsapp_button_debug_redacts_signer_credentials() {
        let button: WhatsAppButton = serde_json::from_value(serde_json::json!({
            "text": "Sign document",
            "url": "https://example.invalid/sign?access_code=secret-sentinel"
        }))
        .unwrap();
        assert!(!format!("{button:?}").contains("secret-sentinel"));
        assert!(
            serde_json::to_string(&button)
                .unwrap()
                .contains("secret-sentinel")
        );
    }

    #[test]
    fn whatsapp_notification_debug_redacts_the_verification_code() {
        let message: WhatsAppNotification = serde_json::from_value(serde_json::json!({
            "sent_at": "2026-11-24T12:00:00Z", "header": "header-sentinel",
            "body": "Your code is 123456", "phone_number": "+5511999990001",
            "signer_id": "signer-id"
        }))
        .unwrap();
        let debug = format!("{message:?}");
        for private in ["header-sentinel", "123456", "+5511999990001"] {
            assert!(!debug.contains(private), "{private}");
        }
        assert!(debug.contains("signer-id"));
        assert_eq!(message.body, "Your code is 123456");
    }

    #[test]
    fn assignment_item_keeps_field_and_signer_details() {
        let field: AssignmentItemField = serde_json::from_value(serde_json::json!({
            "id": "field-id", "type": "signatureDate", "is_read_only": true,
            "is_visible": true, "regex": null
        }))
        .unwrap();
        assert_eq!(field.is_visible, Some(true));
        assert_eq!(field.is_read_only, Some(true));
        assert_eq!(field.regex, None);
        let field: AssignmentItemField =
            serde_json::from_value(serde_json::json!({"id": "field-id", "regex": "/^.{2,}$/"}))
                .unwrap();
        assert_eq!(field.is_read_only, None);
        assert_eq!(field.regex.as_deref(), Some("/^.{2,}$/"));
        let signer: AssignmentItemSigner = serde_json::from_value(serde_json::json!({
            "id": "signer-id", "has_accepted_terms": true, "language": "en"
        }))
        .unwrap();
        assert_eq!(signer.has_accepted_terms, Some(true));
        assert_eq!(signer.language.as_deref(), Some("en"));
    }

    #[test]
    fn notification_status_exposes_every_wire_value() {
        for wire in ["sent", "delivered", "opened", "failed"] {
            let status: NotificationStatus = serde_json::from_value(wire.into()).unwrap();
            assert_eq!(status.as_str(), wire);
        }
        assert_eq!(NotificationStatus::Sent.as_str(), "sent");
        assert_eq!(NotificationStatus::Failed.as_str(), "failed");
    }

    #[test]
    fn names_and_whatsapp_header_may_be_omitted() {
        let receiver: CopyReceiver =
            serde_json::from_value(serde_json::json!({ "id": "receiver-id" })).unwrap();
        assert_eq!(receiver.full_name, "");
        let signer: AssignmentSummarySigner =
            serde_json::from_value(serde_json::json!({ "id": "signer-id", "completed": true }))
                .unwrap();
        assert_eq!(signer.full_name, "");
        let message: WhatsAppNotification = serde_json::from_value(serde_json::json!({
            "sent_at": "2026-11-24T12:00:00Z", "body": "Example",
            "phone_number": "+5511999990001", "signer_id": "signer-id"
        }))
        .unwrap();
        assert_eq!(message.header, "");
    }

    #[test]
    fn assignment_signer_accepts_nullable_notification_history() {
        let signer: AssignmentSigner = serde_json::from_value(serde_json::json!({
            "id": "signer-id",
            "full_name": "Example Signer",
            "notification_history": null
        }))
        .unwrap();
        assert!(signer.notification_history.is_empty());
    }
}
