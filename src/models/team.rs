//! Teams: which workspace members see which documents and envelopes.

use serde::{Deserialize, Serialize};

/// Who sees a document or envelope filed under a team.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum TeamVisibility {
    /// The team's members see its documents (the default).
    Team,
    /// Each document is seen by its sender only (and by workspace owners).
    Sender,
    /// A future server value.
    #[serde(untagged)]
    Unknown(String),
}

/// A team of a workspace whose plan includes Teams.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct Team {
    /// Resource discriminator, when supplied.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resource: Option<String>,
    /// Team identifier.
    pub id: String,
    /// Display name (at most 64 characters).
    pub name: String,
    /// Who sees the team's documents; `None` when the response leaves it out.
    #[serde(default)]
    pub visibility: Option<TeamVisibility>,
    /// Member user IDs, as the workspace member list gives them.
    #[serde(default)]
    pub member_ids: Vec<String>,
    /// Creation time in ISO 8601 format.
    #[serde(default)]
    pub created_at: Option<String>,
    /// Last update time in ISO 8601 format.
    #[serde(default)]
    pub updated_at: Option<String>,
}

/// One active OAuth grant of a member's integration to the workspace.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct OAuthGrantReach {
    /// Grant identifier, the key used when setting its reach.
    pub id: String,
    /// Integration name, when known.
    #[serde(default)]
    pub client: Option<String>,
    /// Whether the grant sees every team rather than only the member's teams.
    #[serde(default)]
    pub workspace_wide: bool,
}

/// A member's credentials in the workspace and whether each sees every team.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct MemberCredentials {
    /// Member user ID; present only in the add-members response.
    #[serde(default)]
    pub user_id: Option<String>,
    /// Whether the member's API key sees every team; `false` without a key.
    #[serde(default)]
    pub api_key: bool,
    /// The member's integrations' active OAuth grants to the workspace.
    #[serde(default)]
    pub oauth_grants: Vec<OAuthGrantReach>,
}

/// Result of adding members to a team.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct TeamMembersAdded {
    /// The updated team.
    pub team: Team,
    /// Credentials of each member added; empty for OAuth applications.
    #[serde(default)]
    pub credentials: Vec<MemberCredentials>,
}

/// How many documents, envelopes and templates a team move refiled.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[non_exhaustive]
pub struct TeamMoveResult {
    /// Documents moved.
    #[serde(default)]
    pub documents: u64,
    /// Envelopes moved.
    #[serde(default)]
    pub envelopes: u64,
    /// Templates moved.
    #[serde(default)]
    pub templates: u64,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn visibility_preserves_unknown_values() {
        let parsed: Vec<TeamVisibility> =
            serde_json::from_str(r#"["team","sender","department"]"#).unwrap();
        assert_eq!(
            parsed,
            [
                TeamVisibility::Team,
                TeamVisibility::Sender,
                TeamVisibility::Unknown("department".into())
            ]
        );
        assert_eq!(
            serde_json::to_string(&TeamVisibility::Sender).unwrap(),
            r#""sender""#
        );
    }
}
