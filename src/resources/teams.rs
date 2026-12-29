//! Teams and member credential reach.

use std::collections::BTreeMap;

use reqwest::Method;
use serde::Serialize;

use super::Deleted;
use crate::error::{Error, Result};
use crate::http::HttpClient;
use crate::models::{MemberCredentials, Team, TeamMembersAdded, TeamMoveResult, TeamVisibility};

/// Body for creating (`POST /accounts/{account_id}/teams`) or partially
/// updating (`PUT /accounts/{account_id}/teams/{team_id}`) a team.
///
/// [`TeamBody::new`] is the create body; [`TeamBody::default`] is an empty
/// update that the setters fill.
///
/// # Request payload
///
/// ```json
/// {"name": "Legal", "visibility": "sender"}
/// ```
#[derive(Debug, Clone, Default, Serialize)]
pub struct TeamBody {
    #[serde(skip_serializing_if = "Option::is_none")]
    name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    visibility: Option<TeamVisibility>,
}

impl TeamBody {
    /// Create body with the required name (at most 64 characters).
    pub fn new(name: impl Into<String>) -> Self {
        Self::default().name(name)
    }

    /// Set the name.
    pub fn name(mut self, name: impl Into<String>) -> Self {
        self.name = Some(name.into());
        self
    }

    /// Set who sees the team's documents; the server defaults to `team`.
    pub fn visibility(mut self, visibility: TeamVisibility) -> Self {
        self.visibility = Some(visibility);
        self
    }
}

/// Body for `PUT /accounts/{account_id}/members/{user_id}/credentials`.
///
/// `true` lets a credential see every team; `false` narrows it to what the
/// member sees. Unset credentials are left unchanged.
///
/// # Request payload
///
/// ```json
/// {"api_key": false, "oauth_grants": {"10a3f2c4e5d6b7a8c9d0e1f2a3b4": true}}
/// ```
#[derive(Debug, Clone, Default, Serialize)]
pub struct MemberCredentialsBody {
    #[serde(skip_serializing_if = "Option::is_none")]
    api_key: Option<bool>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    oauth_grants: BTreeMap<String, bool>,
}

impl MemberCredentialsBody {
    /// Start an empty update.
    pub fn new() -> Self {
        Self::default()
    }

    /// Set whether the member's API key sees every team.
    pub fn api_key(mut self, workspace_wide: bool) -> Self {
        self.api_key = Some(workspace_wide);
        self
    }

    /// Set whether one OAuth grant (by grant ID) sees every team.
    pub fn oauth_grant(mut self, grant_id: impl Into<String>, workspace_wide: bool) -> Self {
        self.oauth_grants.insert(grant_id.into(), workspace_wide);
        self
    }
}

/// Team endpoints for a specific account.
///
/// A document or envelope filed under a team is seen by its members (or, for
/// a `sender` team, by its sender) and by workspace owners. Changing teams
/// and member credentials is limited to owners; OAuth applications need
/// `teams:read` / `teams:write` and cannot read or set credential reach.
/// Workspaces whose plan lacks Teams receive `403` when creating or changing
/// a team or adding members.
#[derive(Debug)]
pub struct TeamsApi<'a> {
    http: &'a HttpClient,
    account_id: String,
}

impl<'a> TeamsApi<'a> {
    pub(crate) fn new(http: &'a HttpClient, account_id: String) -> Self {
        Self { http, account_id }
    }

    fn path(&self, rest: &[&str]) -> Result<String> {
        let mut segments = vec!["accounts", self.account_id.as_str()];
        segments.extend_from_slice(rest);
        self.http.path(&segments)
    }

    /// List the workspace's teams, by name.
    ///
    /// `GET /accounts/{account_id}/teams`.
    ///
    /// # Request payload
    ///
    /// No request body or query parameters.
    ///
    /// # Response payload
    ///
    /// ```json
    /// {"status": 200, "message": "", "data": [
    ///   {"id": "10a3f2c4e5d6b7a8c9d0e1f2a3b4", "name": "Legal", "visibility": "team",
    ///    "member_ids": ["10a3f2c4e5d6b7a8c9d0e1f2a3b5"],
    ///    "created_at": "2026-12-01T12:00:00Z", "updated_at": "2026-12-01T12:00:00Z"}
    /// ]}
    /// ```
    pub async fn list(&self) -> Result<Vec<Team>> {
        let req = self.http.request(Method::GET, &self.path(&["teams"])?)?;
        self.http.send_envelope(req).await
    }

    /// Create a team (owners only).
    ///
    /// `POST /accounts/{account_id}/teams`.
    ///
    /// # Request payload
    ///
    /// ```json
    /// {"name": "Legal", "visibility": "team"}
    /// ```
    ///
    /// # Response payload
    ///
    /// ```json
    /// {"status": 200, "message": "", "data": {
    ///   "id": "10a3f2c4e5d6b7a8c9d0e1f2a3b4", "name": "Legal", "visibility": "team",
    ///   "member_ids": [], "created_at": "2026-12-01T12:00:00Z", "updated_at": "2026-12-01T12:00:00Z"
    /// }}
    /// ```
    pub async fn create(&self, body: &TeamBody) -> Result<Team> {
        self.create_inner(body, None).await
    }

    /// Create a team with an idempotency key.
    ///
    /// `POST /accounts/{account_id}/teams`.
    ///
    /// Retrying with the same `Idempotency-Key` after a lost response returns
    /// what the first request created and creates nothing, whatever the body
    /// says. Use a new key for each team you mean to create. While the first
    /// request is still running the API answers `409 IdempotencyKeyInUse`. An
    /// empty key, or an OAuth token without the resource's `read` scope, gives
    /// no such protection.
    ///
    /// # Request payload
    ///
    /// Header: `Idempotency-Key: unique-team-key`.
    ///
    /// ```json
    /// {"name":"Legal","visibility":"team"}
    /// ```
    ///
    /// # Response payload
    ///
    /// ```json
    /// {"status":200,"message":"","data":{"id":"team_1","name":"Legal","visibility":"team","member_ids":[],"created_at":"2026-12-01T12:00:00Z","updated_at":"2026-12-01T12:00:00Z"}}
    /// ```
    pub async fn create_with_idempotency_key(
        &self,
        body: &TeamBody,
        idempotency_key: &str,
    ) -> Result<Team> {
        self.create_inner(body, Some(idempotency_key)).await
    }

    async fn create_inner(&self, body: &TeamBody, key: Option<&str>) -> Result<Team> {
        if body.name.as_deref().is_none_or(str::is_empty) {
            return Err(Error::Config("team creation requires a name".into()));
        }
        let req = self
            .http
            .request(Method::POST, &self.path(&["teams"])?)?
            .json(body);
        let req = super::with_idempotency_key(req, key);
        self.http.send_envelope(req).await
    }

    /// Rename a team or change its visibility (owners only).
    ///
    /// `PUT /accounts/{account_id}/teams/{team_id}`.
    ///
    /// # Request payload
    ///
    /// ```json
    /// {"visibility": "sender"}
    /// ```
    ///
    /// # Response payload
    ///
    /// ```json
    /// {"status": 200, "message": "", "data": {
    ///   "id": "10a3f2c4e5d6b7a8c9d0e1f2a3b4", "name": "Legal", "visibility": "sender",
    ///   "member_ids": [], "created_at": "2026-12-01T12:00:00Z", "updated_at": "2026-12-02T09:30:00Z"
    /// }}
    /// ```
    pub async fn update(&self, team_id: impl AsRef<str>, body: &TeamBody) -> Result<Team> {
        let path = self.path(&["teams", team_id.as_ref()])?;
        let req = self.http.request(Method::PUT, &path)?.json(body);
        self.http.send_envelope(req).await
    }

    /// Delete an empty team (owners only). A team that still holds documents,
    /// envelopes or templates answers `409`; use [`TeamsApi::delete_moving_contents`].
    ///
    /// `DELETE /accounts/{account_id}/teams/{team_id}`.
    ///
    /// # Request payload
    ///
    /// No request body or query parameters.
    ///
    /// # Response payload
    ///
    /// ```json
    /// {"status": 200, "message": "", "data": {"deleted": true}}
    /// ```
    pub async fn delete(&self, team_id: impl AsRef<str>) -> Result<bool> {
        self.send_delete(team_id.as_ref(), None).await
    }

    /// Move everything a team holds, then delete it (owners only).
    /// `Some(id)` refiles under another team; `None` refiles under no team,
    /// where the whole workspace sees it.
    ///
    /// `DELETE /accounts/{account_id}/teams/{team_id}?team_id={destination}`.
    ///
    /// # Request payload
    ///
    /// No request body. The `team_id` query parameter is always sent; it is
    /// empty for no team.
    ///
    /// ```json
    /// {"team_id": "10a3f2c4e5d6b7a8c9d0e1f2a3b6"}
    /// ```
    ///
    /// # Response payload
    ///
    /// ```json
    /// {"status": 200, "message": "", "data": {"deleted": true}}
    /// ```
    pub async fn delete_moving_contents(
        &self,
        team_id: impl AsRef<str>,
        destination: Option<&str>,
    ) -> Result<bool> {
        let destination = super::team_destination(destination)?.unwrap_or("");
        self.send_delete(team_id.as_ref(), Some(destination)).await
    }

    async fn send_delete(&self, team_id: &str, destination: Option<&str>) -> Result<bool> {
        let path = self.path(&["teams", team_id])?;
        let mut req = self.http.request(Method::DELETE, &path)?;
        if let Some(destination) = destination {
            req = req.query(&[("team_id", destination)]);
        }
        let result: Deleted = self.http.send_envelope(req).await?;
        Ok(result.deleted)
    }

    /// Add workspace members to a team (owners only). The response lists each
    /// added member's credentials and whether each sees every team.
    ///
    /// `POST /accounts/{account_id}/teams/{team_id}/members`.
    ///
    /// # Request payload
    ///
    /// ```json
    /// {"user_ids": ["10a3f2c4e5d6b7a8c9d0e1f2a3b5"]}
    /// ```
    ///
    /// # Response payload
    ///
    /// ```json
    /// {"status": 200, "message": "", "data": {
    ///   "team": {"id": "10a3f2c4e5d6b7a8c9d0e1f2a3b4", "name": "Legal", "visibility": "team",
    ///            "member_ids": ["10a3f2c4e5d6b7a8c9d0e1f2a3b5"],
    ///            "created_at": "2026-12-01T12:00:00Z", "updated_at": "2026-12-02T09:30:00Z"},
    ///   "credentials": [
    ///     {"user_id": "10a3f2c4e5d6b7a8c9d0e1f2a3b5", "api_key": false,
    ///      "oauth_grants": [{"id": "10a3f2c4e5d6b7a8c9d0e1f2a3b7", "client": "Example Integration", "workspace_wide": false}]}
    ///   ]
    /// }}
    /// ```
    pub async fn add_members<I, S>(
        &self,
        team_id: impl AsRef<str>,
        user_ids: I,
    ) -> Result<TeamMembersAdded>
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        let user_ids: Vec<String> = user_ids.into_iter().map(Into::into).collect();
        let path = self.path(&["teams", team_id.as_ref(), "members"])?;
        let req = self
            .http
            .request(Method::POST, &path)?
            .json(&serde_json::json!({ "user_ids": user_ids }));
        self.http.send_envelope(req).await
    }

    /// Remove a member from a team (owners only).
    ///
    /// `DELETE /accounts/{account_id}/teams/{team_id}/members/{user_id}`.
    ///
    /// # Request payload
    ///
    /// No request body. Resource identifiers are supplied in the route.
    ///
    /// # Response payload
    ///
    /// ```json
    /// {"status": 200, "message": "", "data": {
    ///   "id": "10a3f2c4e5d6b7a8c9d0e1f2a3b4", "name": "Legal", "visibility": "team",
    ///   "member_ids": [], "created_at": "2026-12-01T12:00:00Z", "updated_at": "2026-12-02T10:00:00Z"
    /// }}
    /// ```
    pub async fn remove_member(
        &self,
        team_id: impl AsRef<str>,
        user_id: impl AsRef<str>,
    ) -> Result<Team> {
        let path = self.path(&["teams", team_id.as_ref(), "members", user_id.as_ref()])?;
        let req = self.http.request(Method::DELETE, &path)?;
        self.http.send_envelope(req).await
    }

    /// Refile every document, envelope and template of a team (owners only). `Some(id)`
    /// moves them under another team; `None` sends JSON `null`, filing them
    /// under no team, where the whole workspace sees them.
    ///
    /// `PUT /accounts/{account_id}/teams/{team_id}/move`.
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
    /// {"status": 200, "message": "", "data": {"documents": 12, "envelopes": 2, "templates": 3}}
    /// ```
    pub async fn move_contents(
        &self,
        team_id: impl AsRef<str>,
        destination: Option<&str>,
    ) -> Result<TeamMoveResult> {
        let path = self.path(&["teams", team_id.as_ref(), "move"])?;
        let req = self
            .http
            .request(Method::PUT, &path)?
            .json(&serde_json::json!({ "team_id": super::team_destination(destination)? }));
        self.http.send_envelope(req).await
    }

    /// Read a member's credential reach (owners only; not available to OAuth
    /// applications): their API key in this workspace and their integrations'
    /// active OAuth grants, each with whether it sees every team.
    ///
    /// `GET /accounts/{account_id}/members/{user_id}/credentials`.
    ///
    /// # Request payload
    ///
    /// No request body. Resource identifiers are supplied in the route.
    ///
    /// # Response payload
    ///
    /// ```json
    /// {"status": 200, "message": "", "data": {
    ///   "api_key": true,
    ///   "oauth_grants": [{"id": "10a3f2c4e5d6b7a8c9d0e1f2a3b7", "client": "Example Integration", "workspace_wide": false}]
    /// }}
    /// ```
    pub async fn member_credentials(&self, user_id: impl AsRef<str>) -> Result<MemberCredentials> {
        let path = self.path(&["members", user_id.as_ref(), "credentials"])?;
        let req = self.http.request(Method::GET, &path)?;
        self.http.send_envelope(req).await
    }

    /// Widen (`true`) or narrow (`false`) a member's credential reach (owners
    /// only; not available to OAuth applications). Widening needs the plan's
    /// Teams feature; narrowing never does.
    ///
    /// `PUT /accounts/{account_id}/members/{user_id}/credentials`.
    ///
    /// # Request payload
    ///
    /// ```json
    /// {"api_key": false, "oauth_grants": {"10a3f2c4e5d6b7a8c9d0e1f2a3b7": true}}
    /// ```
    ///
    /// # Response payload
    ///
    /// ```json
    /// {"status": 200, "message": "", "data": {
    ///   "api_key": false,
    ///   "oauth_grants": [{"id": "10a3f2c4e5d6b7a8c9d0e1f2a3b7", "client": "Example Integration", "workspace_wide": true}]
    /// }}
    /// ```
    pub async fn set_member_credentials(
        &self,
        user_id: impl AsRef<str>,
        body: &MemberCredentialsBody,
    ) -> Result<MemberCredentials> {
        let path = self.path(&["members", user_id.as_ref(), "credentials"])?;
        let req = self.http.request(Method::PUT, &path)?.json(body);
        self.http.send_envelope(req).await
    }
}
