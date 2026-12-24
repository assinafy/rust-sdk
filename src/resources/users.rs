//! Endpoints for the authenticated user under `/users`.

use reqwest::Method;
use serde::Deserialize;

use crate::error::{Error, Result};
use crate::http::HttpClient;
use crate::models::{DocumentStatsRow, NotificationPreferences, SelfUser, UserProfile};

use super::accounts::DocumentStatsQuery;

partial_bool_update! {
    /// Partial body for `PUT /users/self/notification-preferences`.
    ///
    /// Set only the preferences that should change; omitted preferences retain
    /// their current values. The API rejects an empty object, so
    /// [`UsersApi::update_notification_preferences`] validates that at least one
    /// setter was used before sending the request.
    ///
    /// # Example request payload
    ///
    /// ```json
    /// {
    ///   "DocumentCompleted": false,
    ///   "SignerDeclined": true
    /// }
    /// ```
    pub struct UpdateNotificationPreferencesBody {
        document_completed => "Enable or disable the document-completed e-mail.",
        signer_declined => "Enable or disable the signer-declined e-mail.",
        document_cancelled => "Enable or disable the document-cancelled e-mail.",
        document_about_to_expire => "Enable or disable the document-about-to-expire e-mail.",
        document_expired => "Enable or disable the document-expired e-mail.",
        document_expiration_reset => "Enable or disable the document-expiration-reset e-mail.",
        document_processing_failed => "Enable or disable the document-processing-failed e-mail.",
        template_processing_failed => "Enable or disable the template-processing-failed e-mail.",
        signer_email_failed => "Email me when a signature request email cannot be delivered.",
        signer_whatsapp_failed => "Enable or disable the signer-WhatsApp-failed e-mail.",
        contract_renewal_notice => "Enable or disable the contract-renewal-notice e-mail.",
        contract_expiring => "Enable or disable the contract-expiring e-mail.",
        contract_expired => "Enable or disable the contract-expired e-mail.",
        contract_renewed => "Enable or disable the contract-renewed e-mail.",
        plan_limit_near => "Notify the owner when a Free workspace nears its monthly document limit.",
        plan_limit_reached => "Notify the owner when a Free workspace reaches its monthly document limit.",
    }
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum SelfUserResponse {
    WithAccounts(SelfUser),
    Profile(UserProfile),
}

/// User endpoints scoped to the authenticated credential.
#[derive(Debug)]
pub struct UsersApi<'a> {
    http: &'a HttpClient,
}

impl<'a> UsersApi<'a> {
    pub(crate) fn new(http: &'a HttpClient) -> Self {
        Self { http }
    }

    /// Retrieve the authenticated user's profile.
    ///
    /// `GET /users/self`. Returns the profile alone. Use [`Self::me_with_accounts`]
    /// for workspace memberships. OAuth clients should use
    /// [`OAuthApi::userinfo`](crate::resources::OAuthApi::userinfo).
    ///
    /// # Request payload
    /// No request body or query parameters.
    ///
    /// # Response payload
    /// ```json
    /// {"status":200,"message":"","data":{"user":{"id":"user_1","name":"Maria Silva","email":"user@example.invalid","telephone":null,"government_id":null,"is_email_verified":true,"is_mfa_enabled":false,"is_password_set":true,"language":"en","has_accepted_terms":true,"created_at":"2026-05-12T18:05:11Z","to_be_deleted_at":null},"accounts":[]}}
    /// ```
    pub async fn me(&self) -> Result<UserProfile> {
        Ok(self.me_with_accounts().await?.user)
    }

    /// Read the profile and workspace memberships in one `GET /users/self` request.
    /// Direct profile responses yield an empty account list. OAuth tokens receive
    /// `403`. Use [`crate::Client::accounts_api`] with `account:read` for OAuth.
    ///
    /// # Request payload
    /// No request body or query parameters.
    ///
    /// # Response payload
    /// ```json
    /// {"status":200,"message":"","data":{
    ///   "user":{"id":"user_1","name":"Maria Silva","email":"user@example.invalid",
    ///     "telephone":null,"government_id":null,"is_email_verified":true,
    ///     "is_mfa_enabled":false,"is_password_set":true,"language":"en",
    ///     "has_accepted_terms":true,"created_at":"2026-05-12T18:05:11Z","to_be_deleted_at":null},
    ///   "accounts":[{"resource":"account","id":"acc_1234567890abcdef12345678",
    ///     "name":"Example Workspace","primary_color":"2072b9","secondary_color":"ffffff",
    ///     "notification_sender_type":"Account","roles":["owner"],"is_delete_allowed":true,
    ///     "require_mfa":false,"created_at":"2026-05-12T18:05:11Z"}]}}
    /// ```
    pub async fn me_with_accounts(&self) -> Result<SelfUser> {
        let req = self.http.request(Method::GET, "users/self")?;
        Ok(match self.http.send_envelope(req).await? {
            SelfUserResponse::WithAccounts(data) => data,
            SelfUserResponse::Profile(user) => SelfUser {
                user,
                accounts: Vec::new(),
            },
        })
    }

    /// Retrieve document-funnel statistics summed across all accounts the
    /// authenticated user currently belongs to.
    ///
    /// `GET /users/self/stats`. Monthly queries return the last 12 months,
    /// most recent first. Daily queries return every day in the requested
    /// month. The API zero-fills both series. OAuth access tokens receive
    /// `403`; use this workspace's account statistics instead.
    ///
    /// # Request payload
    ///
    /// No request body. Logical query fields:
    ///
    /// ```json
    /// { "granularity": "monthly" }
    /// ```
    ///
    /// # Response payload
    ///
    /// ```json
    /// { "status": 200, "message": "", "data": [{
    ///   "period": "2026-06",
    ///   "documents_uploaded": 42,
    ///   "documents_sent": 37,
    ///   "signature_requests": 61,
    ///   "signature_requests_notification_email": 55,
    ///   "signature_requests_notification_whatsapp": 6,
    ///   "signature_requests_verification_email": 51,
    ///   "signature_requests_verification_whatsapp": 6,
    ///   "signature_requests_verification_digital_certificate": 4,
    ///   "signature_requests_viewed": 44,
    ///   "signature_requests_completed": 52,
    ///   "documents_certified": 30
    /// }] }
    /// ```
    pub async fn stats(&self, query: &DocumentStatsQuery) -> Result<Vec<DocumentStatsRow>> {
        let req = self
            .http
            .request(Method::GET, "users/self/stats")?
            .query(query);
        self.http.send_envelope(req).await
    }

    /// Retrieve owner-facing document, contract and plan e-mail preferences.
    ///
    /// `GET /users/self/notification-preferences`. All keys are always
    /// returned; each defaults to `true` until changed. OAuth access tokens
    /// receive `403`.
    ///
    /// # Request payload
    ///
    /// No request body. Resource identifiers are supplied in the route.
    ///
    /// # Response payload
    ///
    /// ```json
    /// { "status": 200, "message": "", "data": {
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
    /// } }
    /// ```
    pub async fn notification_preferences(&self) -> Result<NotificationPreferences> {
        let req = self
            .http
            .request(Method::GET, "users/self/notification-preferences")?;
        self.http.send_envelope(req).await
    }

    /// Update one or more owner-facing document, contract or plan e-mail preferences.
    ///
    /// `PUT /users/self/notification-preferences`. Omitted keys keep their
    /// current values. An empty update is rejected locally as
    /// [`Error::Validation`]; the API likewise rejects empty objects, unknown
    /// keys, and non-boolean values. The full updated preference map is
    /// returned. OAuth access tokens receive `403`.
    ///
    /// # Request payload
    ///
    /// ```json
    /// { "DocumentCompleted": false, "SignerDeclined": true }
    /// ```
    ///
    /// # Response payload
    ///
    /// ```json
    /// { "status": 200, "message": "", "data": {
    ///   "DocumentCompleted": false,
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
    /// } }
    /// ```
    pub async fn update_notification_preferences(
        &self,
        body: &UpdateNotificationPreferencesBody,
    ) -> Result<NotificationPreferences> {
        if body.is_empty() {
            return Err(Error::Validation(
                "notification preference update must contain at least one preference".to_owned(),
            ));
        }

        let req = self
            .http
            .request(Method::PUT, "users/self/notification-preferences")?
            .json(body);
        self.http.send_envelope(req).await
    }
}

partial_bool_update! {
    /// Partial update of personal push preferences. Omitted keys remain unchanged.
    pub struct UpdatePushPreferencesBody {
        signer_viewed => "Enable or disable SignerViewed.",
        signer_signed => "Enable or disable SignerSigned.",
        document_completed => "Enable or disable DocumentCompleted.",
        signer_declined => "Enable or disable SignerDeclined.",
        document_about_to_expire => "Enable or disable DocumentAboutToExpire.",
        document_expired => "Enable or disable DocumentExpired.",
        signer_identity_review_required => "Enable or disable SignerIdentityReviewRequired.",
        signer_whatsapp_failed => "Enable or disable SignerWhatsappFailed.",
    }
}

impl UsersApi<'_> {
    /// Read personal push preferences. OAuth access tokens receive `403`.
    /// `GET /users/self/push-preferences`.
    /// # Request payload
    /// No body or query parameters.
    /// # Response payload
    /// ```json
    /// {"status":200,"message":"","data":{"SignerViewed":true,"SignerSigned":true,"DocumentCompleted":true,"SignerDeclined":true,"DocumentAboutToExpire":true,"DocumentExpired":true,"SignerIdentityReviewRequired":true,"SignerWhatsappFailed":true}}
    /// ```
    pub async fn push_preferences(&self) -> Result<crate::models::user::PushPreferences> {
        let req = self
            .http
            .request(Method::GET, "users/self/push-preferences")?;
        self.http.send_envelope(req).await
    }
    /// Update personal push preferences. OAuth access tokens receive `403`.
    /// `PUT /users/self/push-preferences`.
    /// # Request payload
    /// ```json
    /// {"SignerViewed":false}
    /// ```
    /// # Response payload
    /// ```json
    /// {"status":200,"message":"","data":{"SignerViewed":false,"SignerSigned":true,"DocumentCompleted":true,"SignerDeclined":true,"DocumentAboutToExpire":true,"DocumentExpired":true,"SignerIdentityReviewRequired":true,"SignerWhatsappFailed":true}}
    /// ```
    pub async fn update_push_preferences(
        &self,
        body: &UpdatePushPreferencesBody,
    ) -> Result<crate::models::user::PushPreferences> {
        if body.is_empty() {
            return Err(Error::Validation(
                "push preference update must not be empty".into(),
            ));
        }
        let req = self
            .http
            .request(Method::PUT, "users/self/push-preferences")?
            .json(body);
        self.http.send_envelope(req).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notification_preference_update_is_partial_and_rejects_empty_bodies() {
        assert!(UpdateNotificationPreferencesBody::new().is_empty());

        let body = UpdateNotificationPreferencesBody::new()
            .document_completed(false)
            .signer_email_failed(false)
            .signer_whatsapp_failed(true)
            .contract_expiring(false)
            .plan_limit_near(false)
            .plan_limit_reached(true);
        assert!(!body.is_empty());
        assert_eq!(
            serde_json::to_value(body).unwrap(),
            serde_json::json!({
                "DocumentCompleted": false,
                "SignerEmailFailed": false,
                "SignerWhatsappFailed": true,
                "ContractExpiring": false,
                "PlanLimitNear": false,
                "PlanLimitReached": true
            })
        );
    }

    #[tokio::test]
    async fn empty_notification_preference_update_is_a_validation_error() {
        let client = crate::Client::builder().build().unwrap();
        assert!(matches!(
            client
                .users()
                .update_notification_preferences(&UpdateNotificationPreferencesBody::new())
                .await,
            Err(Error::Validation(_))
        ));
    }

    #[test]
    fn notification_preferences_decode_all_api_keys() {
        let preferences: NotificationPreferences = serde_json::from_value(serde_json::json!({
            "DocumentCompleted": false,
            "SignerDeclined": true,
            "DocumentCancelled": false,
            "DocumentAboutToExpire": true,
            "DocumentExpired": false,
            "DocumentExpirationReset": true,
            "DocumentProcessingFailed": false,
            "TemplateProcessingFailed": true,
            "SignerEmailFailed": false,
            "SignerWhatsappFailed": false,
            "ContractRenewalNotice": true,
            "ContractExpiring": false,
            "ContractExpired": true,
            "ContractRenewed": false,
            "PlanLimitNear": false,
            "PlanLimitReached": false
        }))
        .unwrap();

        assert!(!preferences.document_completed);
        assert!(preferences.signer_declined);
        assert!(preferences.document_about_to_expire);
        assert!(preferences.document_expiration_reset);
        assert!(preferences.template_processing_failed);
        assert!(!preferences.signer_email_failed);
        assert!(!preferences.signer_whatsapp_failed);
        assert!(preferences.contract_renewal_notice);
        assert!(!preferences.contract_expiring);
        assert!(preferences.contract_expired);
        assert!(!preferences.contract_renewed);
        assert!(!preferences.plan_limit_near);
        assert!(!preferences.plan_limit_reached);
    }
}
