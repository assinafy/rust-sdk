//! API resource handles, one per logical area of the Assinafy API.
//!
//! Resource handles are created by calling the corresponding accessor on
//! [`Client`](crate::Client). They borrow from the client and are cheap to
//! create per call:
//!
//! ```no_run
//! # use assinafy::Client;
//! # async fn run() -> assinafy::Result<()> {
//! let client = Client::from_api_key("k")?;
//! let signers_api = client.signers("acc_123");
//! let _list = signers_api.list().send().await?;
//! # Ok(()) }
//! ```

/// Generates a partial update body of optional booleans sent with PascalCase
/// keys, with one builder setter per field and `is_empty`.
macro_rules! partial_bool_update {
    (
        $(#[$meta:meta])*
        $vis:vis struct $name:ident {
            $(
                $field:ident => $setter_doc:literal
            ),+ $(,)?
        }
    ) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Default, ::serde::Serialize)]
        #[serde(rename_all = "PascalCase")]
        $vis struct $name {
            $(
                #[serde(skip_serializing_if = "Option::is_none")]
                $field: Option<bool>,
            )+
        }

        impl $name {
            /// Start an empty partial update.
            pub fn new() -> Self {
                Self::default()
            }

            $(
                #[doc = $setter_doc]
                pub fn $field(mut self, enabled: bool) -> Self {
                    self.$field = Some(enabled);
                    self
                }
            )+

            /// Whether this update contains no preferences.
            pub fn is_empty(&self) -> bool {
                true $(&& self.$field.is_none())+
            }
        }
    };
}

mod accounts;
mod activities;
mod assignments;
mod contracts;
mod documents;
mod embed;
mod envelopes;
mod fields;
mod oauth;
mod public;
mod scheduled_sends;
mod signer_self;
mod signers;
mod tags;
mod teams;
mod templates;
mod users;
mod webhooks;

pub use accounts::{
    AccountApi, AccountColors, AccountsApi, CreateAccountBody, DocumentStatsQuery,
    NotificationSenderType, UpdateAccountBody, UpdateAccountIdentityBody,
    UpdateNotificationPolicyBody, UpdateNotificationPolicyEvents, UploadLogoRequest,
};
pub use activities::{ActivitiesApi, ListActivitiesRequest};
pub use assignments::{
    AssignmentCreateOptions, AssignmentEntry, AssignmentField, AssignmentsApi,
    CreateAssignmentBody, CreateAssignmentSigner, DIGITAL_CERTIFICATE_REQUIRES_VIRTUAL_CODE,
    EstimateAssignmentCostBody, IdentityReviewBody, IdentityReviewDecision, ListAssignmentsRequest,
    PlacedFieldOverride, ReminderFrequency, ReplaceSignerBody,
};
pub use contracts::{
    ContractsApi, ListContractsRequest, RenewContractBody, TerminateContractBody,
    UpdateContractBody,
};
pub use documents::{
    DocumentsApi, ListDocumentsRequest, SearchDocumentsRequest, UploadDocumentRequest,
};
pub use embed::{EmbedOriginBody, EmbeddedSigningApi, ExchangeEmbedSessionBody};
pub use envelopes::{
    AddEnvelopeDocumentBody, CreateEnvelopeBody, CreateEnvelopeRequest, EnvelopeDocumentBody,
    EnvelopeSignerConfig, EnvelopesApi, ListEnvelopeActivitiesRequest, ListEnvelopesRequest,
    UpdateEnvelopeBody,
};
pub use fields::{
    ChoiceFieldOptions, CreateFieldBody, FieldsApi, ListFieldsRequest, UpdateFieldBody,
    ValidateFieldEntry,
};
pub use oauth::{
    AuthorizationRequest, OAuthApi, PkceChallenge, RevokeRequest, TokenRequest, scope,
};
pub use public::{PublicApi, SendTokenBody, SendTokenResult};
pub use scheduled_sends::{ListScheduledSendsRequest, ScheduledSendTime, ScheduledSendsApi};
pub use signer_self::{
    ConfirmSignerDataBody, DeclineMultipleDocumentsBody, HandoffBody, ListSignerDocumentsRequest,
    SignMultipleDocumentsBody, SignerSelfApi, VerifyCodeBody,
};
pub use signers::{CreateSignerBody, ListSignersRequest, SignersApi, UpdateSignerBody};
pub use tags::{CreateTagBody, ListTagsRequest, TagsApi, UpdateTagBody};
pub use teams::{MemberCredentialsBody, TeamBody, TeamsApi};
pub use templates::{
    CreateDocumentFromTemplateBody, CreateTemplateRequest, EditorField, EstimateTemplateCostBody,
    ListTemplatesRequest, TemplateDocumentOptions, TemplateDocumentSigner, TemplateRoleBinding,
    TemplatesApi,
};
pub use users::{UpdateNotificationPreferencesBody, UpdatePushPreferencesBody, UsersApi};
pub use webhooks::{
    ListWebhookDispatchesRequest, RegisterWebhookBody, WEBHOOK_TIMESTAMP_TOLERANCE,
    WebhookEndpointBody, WebhooksApi, verify_webhook_signature,
};

fn with_idempotency_key(
    req: reqwest::RequestBuilder,
    key: Option<&str>,
) -> reqwest::RequestBuilder {
    match key {
        Some(key) => req.header("Idempotency-Key", key),
        None => req,
    }
}

/// `{"deleted": bool}` data returned by delete routes.
#[derive(serde::Deserialize)]
struct Deleted {
    deleted: bool,
}

/// Destination of a team move: `None` is "no team". An empty id is refused,
/// because the API would read it as "no team" and widen who sees the contents.
fn team_destination(team_id: Option<&str>) -> crate::Result<Option<&str>> {
    match team_id {
        Some("") => Err(crate::Error::Config(
            "team id must not be empty; pass None to file under no team".into(),
        )),
        other => Ok(other),
    }
}

// Preserve explicit null separately from a missing partial-update field.
fn deserialize_nullable<'de, D, T>(
    deserializer: D,
) -> std::result::Result<Option<Option<T>>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: serde::Deserialize<'de>,
{
    <Option<T> as serde::Deserialize>::deserialize(deserializer).map(Some)
}
