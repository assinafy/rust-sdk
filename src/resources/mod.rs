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
mod templates;
mod users;
mod webhooks;

pub use accounts::{
    AccountApi, AccountsApi, CreateAccountBody, DocumentStatsQuery, NotificationSenderType,
    UpdateAccountBody, UpdateNotificationPolicyBody, UpdateNotificationPolicyEvents,
    UploadLogoRequest,
};
pub use activities::{ActivitiesApi, ListActivitiesRequest};
pub use assignments::{
    AssignmentCreateOptions, AssignmentEntry, AssignmentField, AssignmentsApi,
    CreateAssignmentBody, CreateAssignmentSigner, DIGITAL_CERTIFICATE_REQUIRES_VIRTUAL_CODE,
    EstimateAssignmentCostBody, IdentityReviewBody, IdentityReviewDecision, ListAssignmentsRequest,
    ReminderFrequency,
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
    CreateFieldBody, FieldsApi, ListFieldsRequest, UpdateFieldBody, ValidateFieldEntry,
};
pub use oauth::{
    AuthorizationRequest, OAuthApi, PkceChallenge, RevokeRequest, TokenRequest, scope,
};
pub use public::{PublicApi, SendTokenBody, SendTokenResult};
pub use scheduled_sends::{ListScheduledSendsRequest, ScheduledSendTime, ScheduledSendsApi};
pub use signer_self::{
    ConfirmSignerDataBody, DeclineMultipleDocumentsBody, ListSignerDocumentsRequest,
    SignMultipleDocumentsBody, SignerSelfApi, VerifyCodeBody,
};
pub use signers::{CreateSignerBody, ListSignersRequest, SignersApi, UpdateSignerBody};
pub use tags::{CreateTagBody, ListTagsRequest, TagsApi, UpdateTagBody};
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
