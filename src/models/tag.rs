//! Tag model.

use serde::{Deserialize, Serialize};

/// A tag that can be applied to documents and templates.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct Tag {
    /// Resource discriminator (always `"tag"` when present).
    #[serde(default)]
    pub resource: Option<String>,
    /// Tag identifier.
    pub id: String,
    /// Display name. Unique per workspace (case-insensitive).
    pub name: String,
    /// 6-character hex color, optionally with a leading `#` (the standalone
    /// tag endpoints return it without `#`, e.g. `"ff8800"`, while inline
    /// document/template tags may include it, e.g. `"#FF0000"`). `None` when
    /// no color is set.
    #[serde(default)]
    pub color: Option<String>,
    /// Whether a document or template uses the tag, including template defaults.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub in_use: Option<bool>,
    /// Number of documents carrying the tag, when expanded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub documents_count: Option<u64>,
    /// Number of templates carrying the tag, when expanded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub templates_count: Option<u64>,
    /// Number of templates applying the tag to new documents, when expanded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_for_templates_count: Option<u64>,
    /// ISO-8601 creation timestamp.
    #[serde(default)]
    pub created_at: Option<String>,
    /// ISO-8601 modification timestamp.
    #[serde(default)]
    pub updated_at: Option<String>,
}
