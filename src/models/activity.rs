//! Document activity log model.

use serde::{Deserialize, Serialize};

/// Origin metadata captured with an activity entry.
#[derive(Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct ActivityOrigin {
    /// Originating IP.
    #[serde(default)]
    pub ip: Option<String>,
    /// Where the address is, when known: `city`, `region`, `region_code`,
    /// `postal_code`, `country`, `continent`, `latitude`, `longitude`,
    /// `timezone` and `metro_code`, any of which may be missing.
    #[serde(default)]
    pub location: Option<serde_json::Value>,
    /// User-Agent string from the originating request.
    #[serde(default, rename = "user-agent", alias = "user_agent")]
    pub user_agent: Option<String>,
}

impl std::fmt::Debug for ActivityOrigin {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ActivityOrigin")
            .field("ip", &self.ip)
            .field("location", &self.location.as_ref().map(|_| "**redacted**"))
            .field("user_agent", &self.user_agent)
            .finish()
    }
}

/// One entry from `GET /documents/{id}/activities`.
///
/// `Debug` omits the message, payload and origin, which can identify people.
#[derive(Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct Activity {
    /// Activity identifier.
    pub id: i64,
    /// Event code (e.g. `signature_requested`, `assignment_created`).
    pub event: String,
    /// Human-readable description.
    #[serde(default)]
    pub message: Option<String>,
    /// Event-specific payload. The exact schema varies by event.
    #[serde(default)]
    pub payload: serde_json::Value,
    /// Origin metadata.
    #[serde(default)]
    pub origin: Option<ActivityOrigin>,
    /// ISO-8601 timestamp.
    pub created_at: String,
}

impl std::fmt::Debug for Activity {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Activity")
            .field("id", &self.id)
            .field("event", &self.event)
            .field("created_at", &self.created_at)
            .finish_non_exhaustive()
    }
}
