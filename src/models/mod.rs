//! Strongly-typed representations of every resource the API returns.
//!
//! Every model derives [`Serialize`](serde::Serialize) and
//! [`Deserialize`](serde::Deserialize) and enumerates every known field
//! explicitly (rather than a generic map); most structs are also marked
//! `#[non_exhaustive]` and use `#[serde(default)]` on optional fields, so
//! new server fields can't break downstream matches or struct literals.
//!
//! Where the API returns a discriminated string, an enum is provided
//! (e.g. [`DocumentStatus`]). Any future variant the server adds is
//! preserved rather than causing a hard parse failure — the catch-all
//! variant is spelled `Unknown(String)` on some enums (e.g.
//! [`DocumentStatus`], [`TemplateStatus`]) and `Other(String)` on others
//! (e.g. [`ArtifactName`], [`BlockingReason`]); check the individual enum's
//! docs for its exact spelling.

pub mod account;
pub mod activity;
pub mod assignment;
pub mod contract;
pub mod cost;
pub mod document;
pub mod embed;
pub mod envelope;
pub mod field;
pub mod identity;
pub mod oauth;
pub mod scheduled_send;
pub mod signer;
pub mod tag;
pub mod team;
pub mod template;
pub mod user;
pub mod webhook;

pub use account::{
    Account, AccountAddress, AccountBalances, AccountIdentity, AccountLimits, AccountTheme,
    AccountUsage, Balance, DocumentStatsRow, LogoMetadata, NotificationPolicy,
    NotificationPolicyEvents, NotificationSenderType, SigningFeatures, SubscriptionFeature,
    SubscriptionType,
};
pub use activity::{Activity, ActivityOrigin};
pub use assignment::{
    Assignment, AssignmentItem, AssignmentItemField, AssignmentItemSigner, AssignmentMethod,
    AssignmentSigner, AssignmentSummary, AssignmentSummarySigner, CopyReceiver, NotificationEvent,
    NotificationHistoryEntry, NotificationMethod, NotificationStatus, ResendCostBreakdownItem,
    ResendCostEstimate, ResendNotificationResult, SignDocumentItem, SignValue, SigningUrl,
    VerificationMethod, WhatsAppButton, WhatsAppNotification,
};
pub use assignment::{DocumentSignerCapacity, SignerCapacity, SignerNotificationHistory};
pub use contract::{
    ContractAmendmentStatus, ContractExternalReference, ContractRelationType, ContractStatus,
    DocumentContract, DocumentContractAmendment, DocumentContractDetails,
};
pub use cost::{BlockingReason, CostBreakdownItem, CostEstimate};
pub use document::{
    ArtifactName, CertifiedCopyAvailability, DeclinedBy, Document, DocumentEnvelopeRef,
    DocumentPage, DocumentRetention, DocumentRetentionSetting, DocumentStatus, DocumentStatusInfo,
    DocumentVerification, HiddenDocument, PublicDocument,
};
pub use embed::{EmbedOrigin, EmbedSession, EmbedSessionExchange};
pub use envelope::{
    DocumentEnvelope, EnvelopeActivity, EnvelopeCancellation, EnvelopeDocument,
    EnvelopeReminderResult, EnvelopeSigner,
};
pub use field::{ChoiceDisplay, FieldDefinition, FieldType, FieldValidationResult};
pub use identity::{
    IdentityReviewCheck, IdentityReviewDocument, IdentityReviewExpected, IdentityReviewMatches,
    IdentityReviewReason, IdentityReviewer, IdentityVerification, IdentityVerificationSession,
    IdentityVerificationStatus, SignerIdentityReview,
};
pub use oauth::{AuthorizationServerMetadata, ProtectedResourceMetadata, TokenResponse, UserInfo};
pub use scheduled_send::{ScheduledSend, ScheduledSendStatus, ScheduledSendType};
pub use signer::{
    CertifiedCopyResult, ParticipantRole, ReplacementDocument, Signer, SignerReplacementPreview,
    SignerSelf, SignerTermsAcceptance, SignerType, SignerWorkflow,
};
pub use tag::Tag;
pub use team::{
    MemberCredentials, OAuthGrantReach, Team, TeamMembersAdded, TeamMoveResult, TeamVisibility,
};
pub use template::{
    Template, TemplateField, TemplatePage, TemplateRole, TemplateStatus, TemplateTagRef,
};
pub use user::{NotificationPreferences, PushPreferences, SelfUser, UserAccount, UserProfile};
pub use webhook::{
    WebhookDispatch, WebhookDispatchKind, WebhookEndpoint, WebhookEndpointSecret, WebhookEvent,
    WebhookEventTypeInfo, WebhookSubscription,
};

// Decode a value of an exhaustive public enum, reading a future server value as
// `None` instead of failing the whole response.
fn unknown_as_none<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: serde::de::DeserializeOwned,
{
    use serde::Deserialize;
    Ok(Option::<serde_json::Value>::deserialize(deserializer)?
        .and_then(|value| serde_json::from_value(value).ok()))
}
