//! User models.

use serde::{Deserialize, Serialize};

use super::account::Account;

/// Authenticated user profile returned by `GET /v1/users/self`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[non_exhaustive]
pub struct UserProfile {
    /// Server-assigned identifier.
    pub id: String,
    /// Display name.
    pub name: String,
    /// Email address.
    pub email: String,
    /// Optional phone number.
    #[serde(default)]
    pub telephone: Option<String>,
    /// Optional government ID (e.g. CPF/CNPJ).
    #[serde(default)]
    pub government_id: Option<String>,
    /// Whether the user verified their email.
    #[serde(default)]
    pub is_email_verified: bool,
    /// Whether the user has accepted the terms of use.
    #[serde(default)]
    pub has_accepted_terms: bool,
    /// Whether the profile reports multi-factor authentication enabled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is_mfa_enabled: Option<bool>,
    /// Whether the user has a password set (as opposed to social login only).
    #[serde(default)]
    pub is_password_set: bool,
    /// ISO-8601 creation timestamp.
    #[serde(default)]
    pub created_at: String,
    /// If non-null, the date the user requested account deletion.
    #[serde(default)]
    pub to_be_deleted_at: Option<String>,
    /// Language chosen for messages, e-mails and push alerts (`pt-BR` or
    /// `en`). `None` until chosen.
    #[serde(default)]
    pub language: Option<String>,
}

/// Account membership listed alongside the user profile.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct UserAccount {
    /// Resource discriminator, when supplied.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resource: Option<String>,
    /// Account identifier.
    pub id: String,
    /// Account name.
    pub name: String,
    /// Workspace primary color, when present.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub primary_color: Option<String>,
    /// Workspace secondary color, when present.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub secondary_color: Option<String>,
    /// Sender shown on signature notifications.
    #[serde(
        default,
        deserialize_with = "super::unknown_as_none",
        skip_serializing_if = "Option::is_none"
    )]
    pub notification_sender_type: Option<super::NotificationSenderType>,
    /// Roles the authenticated user holds on this account (e.g. `["owner"]`).
    #[serde(default)]
    pub roles: Vec<String>,
    /// Whether the user may delete this account.
    #[serde(default)]
    pub is_delete_allowed: bool,
    /// Whether members must use two-factor authentication in Assinafy apps.
    /// This does not change API key or third-party OAuth access.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub require_mfa: Option<bool>,
    /// ISO-8601 creation timestamp.
    #[serde(default)]
    pub created_at: String,
}

impl From<UserAccount> for Account {
    fn from(ua: UserAccount) -> Self {
        Account {
            resource: ua.resource,
            id: ua.id,
            name: ua.name,
            roles: ua.roles,
            is_delete_allowed: ua.is_delete_allowed,
            require_mfa: ua.require_mfa,
            primary_color: ua.primary_color,
            secondary_color: ua.secondary_color,
            notification_sender_type: ua.notification_sender_type,
            limits: None,
            signing_features: None,
            created_at: Some(ua.created_at),
        }
    }
}

/// Profile and workspace memberships from
/// [`UsersApi::me_with_accounts`](crate::resources::UsersApi::me_with_accounts).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct SelfUser {
    /// Authenticated user.
    pub user: UserProfile,
    /// Accounts the user has access to.
    #[serde(default)]
    pub accounts: Vec<UserAccount>,
}

/// Owner-facing document, contract and plan e-mail preferences for the authenticated user.
///
/// Returned in full by both notification-preference endpoints. `true` means
/// the corresponding e-mail is enabled across every account the user belongs
/// to. Account and security e-mails are not configurable and are not included.
///
/// # Example payload
///
/// ```json
/// {
///   "DocumentCompleted": true,
///   "SignerDeclined": true,
///   "DocumentCancelled": true,
///   "DocumentAboutToExpire": true,
///   "DocumentExpired": true,
///   "DocumentExpirationReset": true,
///   "DocumentProcessingFailed": true,
///   "TemplateProcessingFailed": true,
///   "SignerEmailFailed": true,
///   "SignerWhatsappFailed": true,
///   "ContractRenewalNotice": true,
///   "ContractExpiring": true,
///   "ContractExpired": true,
///   "ContractRenewed": true,
///   "PlanLimitNear": true,
///   "PlanLimitReached": true
/// }
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct NotificationPreferences {
    /// Every signer has signed and the document is certified.
    #[serde(rename = "DocumentCompleted", default = "default_true")]
    pub document_completed: bool,
    /// A signer declined to sign.
    #[serde(rename = "SignerDeclined", default = "default_true")]
    pub signer_declined: bool,
    /// The document was cancelled.
    #[serde(rename = "DocumentCancelled", default = "default_true")]
    pub document_cancelled: bool,
    /// The signature deadline is approaching.
    #[serde(rename = "DocumentAboutToExpire", default = "default_true")]
    pub document_about_to_expire: bool,
    /// The signature deadline passed.
    #[serde(rename = "DocumentExpired", default = "default_true")]
    pub document_expired: bool,
    /// The signature deadline was extended.
    #[serde(rename = "DocumentExpirationReset", default = "default_true")]
    pub document_expiration_reset: bool,
    /// An uploaded document could not be processed.
    #[serde(rename = "DocumentProcessingFailed", default = "default_true")]
    pub document_processing_failed: bool,
    /// A template could not be processed.
    #[serde(rename = "TemplateProcessingFailed", default = "default_true")]
    pub template_processing_failed: bool,
    /// A signature request email could not be delivered to a signer.
    #[serde(rename = "SignerEmailFailed", default = "default_true")]
    pub signer_email_failed: bool,
    /// A WhatsApp notification to a signer could not be delivered.
    #[serde(rename = "SignerWhatsappFailed", default = "default_true")]
    pub signer_whatsapp_failed: bool,
    /// A tracked contract entered its notice period.
    #[serde(rename = "ContractRenewalNotice", default = "default_true")]
    pub contract_renewal_notice: bool,
    /// A tracked contract ends in 45 or 30 days.
    #[serde(rename = "ContractExpiring", default = "default_true")]
    pub contract_expiring: bool,
    /// A tracked contract ended without renewal.
    #[serde(rename = "ContractExpired", default = "default_true")]
    pub contract_expired: bool,
    /// A tracked contract was automatically renewed.
    #[serde(rename = "ContractRenewed", default = "default_true")]
    pub contract_renewed: bool,
    /// A Free workspace the user owns is near its monthly document limit.
    #[serde(rename = "PlanLimitNear", default = "default_true")]
    pub plan_limit_near: bool,
    /// A Free workspace the user owns has reached its monthly document limit.
    #[serde(rename = "PlanLimitReached", default = "default_true")]
    pub plan_limit_reached: bool,
}

fn default_true() -> bool {
    true
}

/// Personal push-notification preferences, independent of e-mail preferences.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[non_exhaustive]
pub struct PushPreferences {
    /// A signer opened the document for the first time.
    #[serde(rename = "SignerViewed", default)]
    pub signer_viewed: Option<bool>,
    /// A signer signed the document.
    #[serde(rename = "SignerSigned", default)]
    pub signer_signed: Option<bool>,
    /// Every signer has signed and the document is certified.
    #[serde(rename = "DocumentCompleted", default)]
    pub document_completed: Option<bool>,
    /// A signer declined to sign.
    #[serde(rename = "SignerDeclined", default)]
    pub signer_declined: Option<bool>,
    /// The signature deadline is approaching.
    #[serde(rename = "DocumentAboutToExpire", default)]
    pub document_about_to_expire: Option<bool>,
    /// The signature deadline passed.
    #[serde(rename = "DocumentExpired", default)]
    pub document_expired: Option<bool>,
    /// A signer's identity awaits the sender's review. The e-mail for this is always sent.
    #[serde(rename = "SignerIdentityReviewRequired", default)]
    pub signer_identity_review_required: Option<bool>,
    /// A WhatsApp notification to a signer could not be delivered.
    #[serde(rename = "SignerWhatsappFailed", default)]
    pub signer_whatsapp_failed: Option<bool>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn user_timestamps_default_but_identifiers_remain_required() {
        let profile: UserProfile = serde_json::from_value(serde_json::json!({
            "id": "6401df46d6a6b0c692d9ec49",
            "name": "Maria Silva",
            "email": "user@example.invalid"
        }))
        .unwrap();
        assert!(profile.created_at.is_empty());

        let account: UserAccount = serde_json::from_value(serde_json::json!({
            "id": "acc_1234567890abcdef12345678",
            "name": "Example Workspace"
        }))
        .unwrap();
        assert!(account.created_at.is_empty());

        assert!(
            serde_json::from_value::<UserProfile>(serde_json::json!({
                "name": "Maria Silva",
                "email": "user@example.invalid"
            }))
            .is_err()
        );
    }
}
