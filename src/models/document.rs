//! Document models.

use std::collections::BTreeMap;
use std::fmt;

use serde::{Deserialize, Serialize};

use super::assignment::{Assignment, AssignmentSigner};
use super::tag::Tag;

/// A document stored in an account.
#[derive(Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct Document {
    /// Resource discriminator (always `"document"` when present).
    #[serde(default)]
    pub resource: Option<String>,
    /// Document identifier.
    pub id: String,
    /// Owning account identifier.
    #[serde(default)]
    pub account_id: Option<String>,
    /// If created from a template, the template identifier.
    #[serde(default)]
    pub template_id: Option<String>,
    /// Team the document is filed under; `None` when the whole workspace sees it.
    #[serde(default)]
    pub team_id: Option<String>,
    /// Display name.
    pub name: String,
    /// Current status. Unknown server-side values are preserved via
    /// [`DocumentStatus::Unknown`].
    pub status: DocumentStatus,
    /// Download URLs keyed by artifact name: always `"original"`, plus
    /// `"thumbnail"` once one exists. A certificated document also carries
    /// `"certificated"`, `"certificate-page"` and `"bundle"`, and `"pades"`
    /// when it was signed with a digital certificate.
    #[serde(default)]
    pub artifacts: BTreeMap<String, String>,
    /// Pages within the document.
    #[serde(default)]
    pub pages: Vec<DocumentPage>,
    /// Expanded assignment, when one exists.
    #[serde(default)]
    pub assignment: Option<Assignment>,
    /// Signer represented by the current signer access code, when returned by
    /// signer-facing document endpoints.
    #[serde(default)]
    pub current_signer: Option<AssignmentSigner>,
    /// Whether the document is closed (signed, declined, expired, etc.).
    #[serde(default)]
    pub is_closed: bool,
    /// Whether everyone has signed and certification has yet to start.
    /// Only returned by document search with `expand=awaiting_certification`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub awaiting_certification: Option<bool>,
    /// Signing URL for the document (when applicable).
    #[serde(default)]
    pub signing_url: Option<String>,
    /// Code printed on the certificate page and accepted by the public
    /// verification endpoint.
    #[serde(default)]
    pub verification_code: Option<String>,
    /// Public verification page for the certificated document.
    #[serde(default)]
    pub verification_url: Option<String>,
    /// Envelope identifier when requested with `expand=envelope_id`.
    #[serde(default)]
    pub envelope_id: Option<String>,
    /// Envelope identity when requested with `expand=envelope`.
    #[serde(default)]
    pub envelope: Option<DocumentEnvelopeRef>,
    /// Whether the signer code satisfies this document's identity or certificate
    /// check for reading. Only present on signer lists. Other access rules still apply.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is_readable: Option<bool>,
    /// Whether this signer's access code is closed, on signer-facing reads.
    #[serde(default)]
    pub is_signer_access_closed: Option<bool>,
    /// Present on an open signing page with `expand=require_scroll_to_end`.
    /// If true, wait for the signer to scroll to the end before signing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub require_scroll_to_end: Option<bool>,
    /// Certified-copy delivery availability on signer-facing reads.
    #[serde(default)]
    pub certified_copy: Option<CertifiedCopyAvailability>,
    /// Whether contract terms exist for this document or its contract family.
    /// `None` means the endpoint did not determine it.
    #[serde(default)]
    pub has_contract: Option<bool>,
    /// Decline reason supplied by the signer or user, if any.
    #[serde(default)]
    pub decline_reason: Option<String>,
    /// Identity of the signer or user that declined the document.
    #[serde(default)]
    pub declined_by: Option<DeclinedBy>,
    /// Tags attached to the document.
    #[serde(default)]
    pub tags: Vec<Tag>,
    /// Creation timestamp (ISO-8601 string or Unix epoch number).
    #[serde(default)]
    pub created_at: Option<serde_json::Value>,
    /// Last-modification timestamp.
    #[serde(default)]
    pub updated_at: Option<serde_json::Value>,
}

impl fmt::Debug for Document {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Document")
            .field("resource", &self.resource)
            .field("id", &self.id)
            .field("account_id", &self.account_id)
            .field("template_id", &self.template_id)
            .field("team_id", &self.team_id)
            .field("name", &self.name)
            .field("status", &self.status)
            .field("artifacts", &"**redacted**")
            .field("pages", &self.pages)
            .field("assignment", &self.assignment)
            .field("current_signer", &self.current_signer)
            .field("is_closed", &self.is_closed)
            .field("awaiting_certification", &self.awaiting_certification)
            .field("signing_url", &"**redacted**")
            .field("verification_code", &self.verification_code)
            .field("verification_url", &self.verification_url)
            .field("envelope_id", &self.envelope_id)
            .field("envelope", &self.envelope)
            .field("require_scroll_to_end", &self.require_scroll_to_end)
            .field("is_readable", &self.is_readable)
            .field("is_signer_access_closed", &self.is_signer_access_closed)
            .field("certified_copy", &self.certified_copy)
            .field("has_contract", &self.has_contract)
            .field("decline_reason", &self.decline_reason)
            .field("declined_by", &self.declined_by)
            .field("tags", &self.tags)
            .field("created_at", &self.created_at)
            .field("updated_at", &self.updated_at)
            .finish()
    }
}

/// Envelope identity returned by a document expansion.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct DocumentEnvelopeRef {
    /// Envelope identifier.
    pub id: String,
    /// Envelope display name.
    pub name: String,
}

/// Whether the current signer can request another certified copy.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct CertifiedCopyAvailability {
    /// Whether requesting a copy is currently allowed.
    pub available: bool,
    /// Delivery channel: `Email` or `Whatsapp`; JSON `null` (decoded as `None`)
    /// when there is none.
    #[serde(default)]
    pub notification_method: Option<super::NotificationMethod>,
    /// Remaining WhatsApp re-sends; absent for email delivery.
    #[serde(default)]
    pub resends_left: Option<u32>,
}

/// A single page within a document.
#[derive(Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct DocumentPage {
    /// Page identifier.
    pub id: String,
    /// 1-based page number.
    pub number: u32,
    /// Height in pixels.
    pub height: u32,
    /// Width in pixels.
    pub width: u32,
    /// URL to download the page as JPEG.
    #[serde(default)]
    pub download_url: Option<String>,
}

impl fmt::Debug for DocumentPage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DocumentPage")
            .field("id", &self.id)
            .field("number", &self.number)
            .field("height", &self.height)
            .field("width", &self.width)
            .field("download_url", &"**redacted**")
            .finish()
    }
}

/// Identifies the actor that declined a document.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct DeclinedBy {
    /// Resource discriminator (always `"signer"` when present).
    #[serde(default)]
    pub resource: Option<String>,
    /// Identifier of the declining signer/user.
    pub id: String,
    /// Full name, when available.
    #[serde(default)]
    pub full_name: Option<String>,
    /// Email, when available.
    #[serde(default)]
    pub email: Option<String>,
    /// WhatsApp phone number in E.164 format, when available.
    #[serde(default)]
    pub whatsapp_phone_number: Option<String>,
    /// Government ID (CPF/CNPJ), when recorded.
    #[serde(default)]
    pub government_id: Option<String>,
    /// Whether the signer has accepted the platform terms.
    #[serde(default)]
    pub has_accepted_terms: bool,
    /// Language the signer chose for the signing page and e-mails, if any.
    #[serde(default)]
    pub language: Option<String>,
}

/// Well-known artifact names. Custom names are accepted via
/// [`ArtifactName::Other`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ArtifactName {
    /// Original uploaded file.
    Original,
    /// Final certificated PDF (signed + audit trail).
    Certificated,
    /// Standalone certificate page.
    CertificatePage,
    /// PAdES-compliant signed PDF.
    Pades,
    /// Zip of the original, certificated and certificate-page artifacts, plus
    /// the pades artifact on documents that have one.
    Bundle,
    /// Thumbnail image.
    Thumbnail,
    /// Custom artifact name using RFC 3986 unreserved characters
    /// (`A-Z`, `a-z`, `0-9`, `-`, `_`, `.`, or `~`).
    Other(String),
}

impl ArtifactName {
    /// Returns the wire-format string used in URLs.
    pub fn as_str(&self) -> &str {
        match self {
            ArtifactName::Original => "original",
            ArtifactName::Certificated => "certificated",
            ArtifactName::CertificatePage => "certificate-page",
            ArtifactName::Pades => "pades",
            ArtifactName::Bundle => "bundle",
            ArtifactName::Thumbnail => "thumbnail",
            ArtifactName::Other(s) => s.as_str(),
        }
    }
}

impl fmt::Display for ArtifactName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl From<&str> for ArtifactName {
    fn from(s: &str) -> Self {
        match s {
            "original" => ArtifactName::Original,
            "certificated" => ArtifactName::Certificated,
            "certificate-page" => ArtifactName::CertificatePage,
            "pades" => ArtifactName::Pades,
            "bundle" => ArtifactName::Bundle,
            "thumbnail" => ArtifactName::Thumbnail,
            other => ArtifactName::Other(other.to_owned()),
        }
    }
}

impl From<String> for ArtifactName {
    fn from(s: String) -> Self {
        ArtifactName::from(s.as_str())
    }
}

/// Document lifecycle status.
///
/// Unknown variants the API may add are surfaced through
/// [`DocumentStatus::Unknown`] rather than failing deserialization. A document
/// held for an identity review decodes as
/// `Unknown("pending_identity_review")`; read it with
/// [`as_str`](DocumentStatus::as_str).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DocumentStatus {
    /// Upload still in progress.
    Uploading,
    /// Upload complete; processing has not started.
    Uploaded,
    /// Metadata extraction underway.
    MetadataProcessing,
    /// Metadata extracted; document ready to be assigned.
    MetadataReady,
    /// Signature deadline reached.
    Expired,
    /// Final certificate being generated.
    Certificating,
    /// Document is fully signed and certificated.
    Certificated,
    /// At least one signer declined.
    RejectedBySigner,
    /// Awaiting signatures from one or more signers.
    PendingSignature,
    /// Cancelled by a user, including through `DocumentsApi::cancel` or an
    /// identity-review rejection.
    RejectedByUser,
    /// Processing failed.
    Failed,
    /// Any value the SDK does not yet model.
    #[serde(untagged)]
    Unknown(String),
}

impl DocumentStatus {
    /// Returns the wire-format string.
    pub fn as_str(&self) -> &str {
        match self {
            DocumentStatus::Uploading => "uploading",
            DocumentStatus::Uploaded => "uploaded",
            DocumentStatus::MetadataProcessing => "metadata_processing",
            DocumentStatus::MetadataReady => "metadata_ready",
            DocumentStatus::Expired => "expired",
            DocumentStatus::Certificating => "certificating",
            DocumentStatus::Certificated => "certificated",
            DocumentStatus::RejectedBySigner => "rejected_by_signer",
            DocumentStatus::PendingSignature => "pending_signature",
            DocumentStatus::RejectedByUser => "rejected_by_user",
            DocumentStatus::Failed => "failed",
            DocumentStatus::Unknown(s) => s.as_str(),
        }
    }
}

impl fmt::Display for DocumentStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// One entry from `GET /documents/statuses`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct DocumentStatusInfo {
    /// Status code.
    pub code: DocumentStatus,
    /// Whether documents in this status may be deleted.
    pub deletable: bool,
}

/// Result of `GET /documents/{signature_hash}/verify`.
///
/// When the hash is not found (or the document is not signed), [`is_valid`] is
/// `false` and the descriptive fields are `None`. Note that the API returns
/// `page_count` and `signer_count` as **strings** (e.g. `"1"`).
///
/// [`is_valid`]: DocumentVerification::is_valid
#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct DocumentVerification {
    /// The signature hash that was looked up (echoed back).
    #[serde(default)]
    pub hash: Option<String>,
    /// Document identifier, when the hash resolves to a certificated document.
    #[serde(default)]
    pub id: Option<String>,
    /// Agreement code printed on the document certificate, when found.
    #[serde(default)]
    pub agreement_code: Option<String>,
    /// Document status, when found.
    #[serde(default)]
    pub status: Option<String>,
    /// Page count as reported by the API (a string such as `"1"`), when found.
    #[serde(default)]
    pub page_count: Option<String>,
    /// Signer count as reported by the API (a string such as `"1"`), when found.
    #[serde(default)]
    pub signer_count: Option<String>,
    /// Number of signers that have completed signing, when found.
    #[serde(default)]
    pub completed_count: Option<u32>,
    /// Completion timestamp (ISO-8601), when found.
    #[serde(default)]
    pub completed_at: Option<String>,
    /// First recorded certification timestamp, absent for some historical documents.
    #[serde(default)]
    pub certificated_at: Option<String>,
    /// When retention erased the files and signer data, if applicable.
    #[serde(default)]
    pub erased_at: Option<String>,
    /// Timestamp the verification was performed (ISO-8601).
    #[serde(default)]
    pub verified_at: Option<String>,
    /// Whether the document is a valid, signed Assinafy document.
    pub is_valid: bool,
    /// Verification details, including signing and erasure dates for erased documents.
    #[serde(default)]
    pub message: String,
}

/// Public, unauthenticated view of a document returned by
/// `GET /public/documents/{document_id}`.
///
/// The current API documents the full [`Document`] shape. All fields other
/// than `id` and `name` remain optional here because a reduced form returns
/// only `resource`, `id`, `name`, `page_count`, and `created_by`.
#[derive(Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct PublicDocument {
    /// Resource discriminator (always `"document"` when present).
    #[serde(default)]
    pub resource: Option<String>,
    /// Document identifier.
    pub id: String,
    /// Owning account identifier, when included.
    #[serde(default)]
    pub account_id: Option<String>,
    /// Source template identifier, when included.
    #[serde(default)]
    pub template_id: Option<String>,
    /// Document file name.
    pub name: String,
    /// Current document status, when included.
    #[serde(default)]
    pub status: Option<DocumentStatus>,
    /// Downloadable artifacts keyed by artifact name.
    #[serde(default)]
    pub artifacts: BTreeMap<String, String>,
    /// Pages within the document.
    #[serde(default)]
    pub pages: Vec<DocumentPage>,
    /// Expanded assignment, when included.
    #[serde(default)]
    pub assignment: Option<Assignment>,
    /// Whether the document is closed, when included.
    #[serde(default)]
    pub is_closed: Option<bool>,
    /// Signing URL, when available.
    #[serde(default)]
    pub signing_url: Option<String>,
    /// Code printed on the certificate page, when certificated.
    #[serde(default)]
    pub verification_code: Option<String>,
    /// Public verification page, when certificated.
    #[serde(default)]
    pub verification_url: Option<String>,
    /// Whether contract terms exist for this document or its contract family,
    /// when the endpoint determines it.
    #[serde(default)]
    pub has_contract: Option<bool>,
    /// Decline reason, when the document was declined.
    #[serde(default)]
    pub decline_reason: Option<String>,
    /// Identity of the signer or user that declined the document.
    #[serde(default)]
    pub declined_by: Option<DeclinedBy>,
    /// Tags attached to the document.
    #[serde(default)]
    pub tags: Vec<Tag>,
    /// Creation timestamp (ISO-8601 string or Unix epoch number).
    #[serde(default)]
    pub created_at: Option<serde_json::Value>,
    /// Last-modification timestamp.
    #[serde(default)]
    pub updated_at: Option<serde_json::Value>,
    /// Page count, in its decimal text form. Present in the reduced document
    /// returned by send-token (where the API sends an integer) and by the
    /// reduced form (where it is a string such as `"1"`); both decode here.
    #[serde(default, deserialize_with = "number_or_string")]
    pub page_count: Option<String>,
    /// Display name of the user that created the document. Present in the
    /// reduced document returned by send-token.
    #[serde(default)]
    pub created_by: Option<String>,
}

impl fmt::Debug for PublicDocument {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PublicDocument")
            .field("resource", &self.resource)
            .field("id", &self.id)
            .field("account_id", &self.account_id)
            .field("template_id", &self.template_id)
            .field("name", &self.name)
            .field("status", &self.status)
            .field("artifacts", &"**redacted**")
            .field("pages", &self.pages)
            .field("assignment", &self.assignment)
            .field("is_closed", &self.is_closed)
            .field("signing_url", &"**redacted**")
            .field("verification_code", &self.verification_code)
            .field("verification_url", &self.verification_url)
            .field("has_contract", &self.has_contract)
            .field("decline_reason", &self.decline_reason)
            .field("declined_by", &self.declined_by)
            .field("tags", &self.tags)
            .field("created_at", &self.created_at)
            .field("updated_at", &self.updated_at)
            .field("page_count", &self.page_count)
            .field("created_by", &self.created_by)
            .finish()
    }
}

/// Decodes an optional count the API sends either as a JSON number or as a
/// numeric string, keeping its decimal text.
fn number_or_string<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<String>, D::Error> {
    Ok(
        match Option::<serde_json::Value>::deserialize(deserializer)? {
            Some(serde_json::Value::String(text)) => Some(text),
            Some(serde_json::Value::Number(number)) => Some(number.to_string()),
            Some(serde_json::Value::Null) | None => None,
            Some(_) => {
                return Err(serde::de::Error::invalid_type(
                    serde::de::Unexpected::Other("a non-numeric value"),
                    &"a number or a numeric string",
                ));
            }
        },
    )
}

/// Workspace retention policy for finished documents.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct DocumentRetentionSetting {
    /// ISO 8601 period in months, or null when automatic hiding is disabled.
    #[serde(deserialize_with = "Option::deserialize")]
    pub period: Option<String>,
}

/// A document's status under its workspace's retention policy.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct DocumentRetention {
    /// Announced hiding date (YYYY-MM-DD), or null before an announcement.
    #[serde(deserialize_with = "Option::deserialize")]
    pub deletes_on: Option<String>,
    /// An owner exempted the document from automatic hiding and erasure.
    pub kept: bool,
}

/// A document hidden by retention that an owner can still restore.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct HiddenDocument {
    /// Document identifier.
    pub id: String,
    /// Display name, if one was stored.
    #[serde(default)]
    pub name: Option<String>,
    /// Date the document was hidden (YYYY-MM-DD).
    pub hidden_on: String,
    /// Scheduled erasure date (YYYY-MM-DD). Erasure pauses on ineligible plans.
    pub erases_on: String,
}
