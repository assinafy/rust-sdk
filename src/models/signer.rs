//! Signer models.

use serde::{Deserialize, Serialize};

/// Resource discriminator emitted by the API on signer payloads.
pub const SIGNER_RESOURCE: &str = "signer";

/// A person who can sign documents in an account.
///
/// Returned by every signer endpoint. The optional `resource` field is the
/// `"signer"` discriminator the API emits.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct Signer {
    /// Resource type discriminator (always `"signer"` when present).
    #[serde(default)]
    pub resource: Option<String>,
    /// Server-assigned identifier.
    pub id: String,
    /// Full legal name.
    pub full_name: String,
    /// Optional email address (required for `Email` verification flows).
    #[serde(default)]
    pub email: Option<String>,
    /// Optional WhatsApp phone number in E.164 format (required for
    /// `Whatsapp` verification flows).
    #[serde(default)]
    pub whatsapp_phone_number: Option<String>,
    /// Government ID (CPF/CNPJ), when recorded.
    #[serde(default)]
    pub government_id: Option<String>,
    /// Whether the signer has accepted the platform terms.
    #[serde(default)]
    pub has_accepted_terms: bool,
    /// Language chosen on the signing page (`pt-BR` or `en`), kept for the
    /// signer's later requests and e-mails in the workspace. `None` until chosen.
    #[serde(default)]
    pub language: Option<String>,
}

/// Updated signer state returned after accepting the platform terms.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct SignerTermsAcceptance {
    /// Full legal name.
    pub full_name: String,
    /// Email address, when recorded.
    #[serde(default)]
    pub email: Option<String>,
    /// Whether the platform terms have been accepted.
    pub has_accepted_terms: bool,
}

/// Signature image type a signer can upload.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SignerType {
    /// Full signature image.
    Signature,
    /// Initials image.
    Initial,
}

impl SignerType {
    /// Returns the URL path segment (`"signature"` or `"initial"`).
    pub fn as_str(&self) -> &'static str {
        match self {
            SignerType::Signature => "signature",
            SignerType::Initial => "initial",
        }
    }
}

/// Extended signer profile returned by `GET /signers/self`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct SignerSelf {
    /// Resource discriminator (always `"signer"`).
    #[serde(default)]
    pub resource: Option<String>,
    /// Signer identifier.
    pub id: String,
    /// Full legal name.
    pub full_name: String,
    /// Email address.
    #[serde(default)]
    pub email: Option<String>,
    /// WhatsApp phone number in E.164 format.
    #[serde(default)]
    pub whatsapp_phone_number: Option<String>,
    /// Government ID (CPF/CNPJ), when recorded.
    #[serde(default)]
    pub government_id: Option<String>,
    /// Whether the signer has accepted the platform terms.
    #[serde(default)]
    pub has_accepted_terms: bool,
    /// Language chosen on the signing page (`pt-BR` or `en`). `None` until chosen.
    #[serde(default)]
    pub language: Option<String>,
    /// Whether the signer has uploaded a signature image.
    #[serde(default)]
    pub has_signature: bool,
    /// Whether the signer has uploaded an initials image.
    #[serde(default)]
    pub has_initial: bool,
    /// Whether the signer opted to reuse their saved signature/initials across
    /// documents. When `false`, the signer is prompted to draw a fresh
    /// signature for each document.
    #[serde(default)]
    pub is_signature_reusable: bool,
    /// Verification required for this request. Identity document verification
    /// uses the hosted capture flow instead of a six-digit OTP.
    #[serde(default)]
    pub verification_method: Option<super::VerificationMethod>,
}

/// Action available to a verified participant in the current workflow.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[non_exhaustive]
pub enum ParticipantRole {
    /// Sign the assigned items.
    Signer,
    /// Review the document before signing starts.
    Approver,
    /// A future role. Do not assume it grants signing or approval rights.
    #[serde(untagged)]
    Other(String),
}

/// What passes to a new person when a signer hands off or is replaced.
///
/// Convert the JSON returned by
/// [`replacement_preview`](crate::resources::AssignmentsApi::replacement_preview)
/// or held in [`SignerWorkflow::handoff`] with `SignerReplacementPreview::try_from(value)?`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct SignerReplacementPreview {
    /// Pending documents that change hands together. Send their IDs back in this order.
    pub documents: Vec<ReplacementDocument>,
    /// How the new person is invited and verified. They need contact details for each.
    pub channels: Vec<super::NotificationMethod>,
    /// Cost of the new invitation. Always `0` in the signer's own read.
    pub credits: f64,
}

/// A pending document inside [`SignerReplacementPreview`].
#[derive(Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct ReplacementDocument {
    /// Document identifier.
    pub id: String,
    /// Document name.
    #[serde(default)]
    pub name: Option<String>,
}

impl std::fmt::Debug for ReplacementDocument {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ReplacementDocument")
            .field("id", &self.id)
            .field("name", &self.name.as_ref().map(|_| "**redacted**"))
            .finish()
    }
}

impl TryFrom<serde_json::Value> for SignerReplacementPreview {
    type Error = crate::Error;

    fn try_from(value: serde_json::Value) -> crate::Result<Self> {
        // serde's message can quote the value, which holds private data.
        serde_json::from_value(value).map_err(|_| {
            crate::Error::UnexpectedResponse("not a signer replacement preview".into())
        })
    }
}

/// Verified participant's role and current transfer scope.
#[derive(Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct SignerWorkflow {
    /// Role for this request, independent of the signer's certificate capacity.
    pub role: ParticipantRole,
    /// Current transfer scope, or `None` when transfer is unavailable.
    /// Preserve the pending document order and required contact channels.
    /// Convert it with [`SignerReplacementPreview::try_from`].
    #[serde(default)]
    pub handoff: Option<serde_json::Value>,
}

impl std::fmt::Debug for SignerWorkflow {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SignerWorkflow")
            .field("role", &self.role)
            .field("handoff", &self.handoff.as_ref().map(|_| "**redacted**"))
            .finish()
    }
}

/// Availability and delivery result of a certified-copy resend.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct CertifiedCopyResult {
    /// Whether another resend can be requested.
    #[serde(default)]
    pub available: bool,
    /// Original signature-request channel, when available.
    #[serde(default)]
    pub notification_method: Option<super::NotificationMethod>,
    /// WhatsApp resends left; absent for e-mail.
    #[serde(default)]
    pub resends_left: Option<u32>,
    /// Masked destination contact.
    #[serde(default)]
    pub sent_to: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn certified_copy_result_decodes_an_empty_object() {
        let result: CertifiedCopyResult = serde_json::from_str("{}").unwrap();
        assert!(!result.available);
        assert!(result.sent_to.is_none());
    }
}
