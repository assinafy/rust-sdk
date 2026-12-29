//! Template models.

use std::fmt;

use serde::{Deserialize, Serialize};

use super::tag::Tag;

/// Template lifecycle status. The initial `New` state is retained in
/// [`TemplateStatus::Unknown`]. Filters accept either initial letter case.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TemplateStatus {
    /// Upload in progress.
    #[serde(alias = "Uploading")]
    Uploading,
    /// Upload complete; processing not started.
    #[serde(alias = "Uploaded")]
    Uploaded,
    /// Server-side processing in progress.
    #[serde(alias = "Processing")]
    Processing,
    /// Ready to instantiate documents from.
    #[serde(alias = "Ready")]
    Ready,
    /// Processing failed.
    #[serde(alias = "Failed")]
    Failed,
    /// Any value the SDK does not yet model.
    #[serde(untagged)]
    Unknown(String),
}

impl TemplateStatus {
    /// Returns the wire-format string.
    pub fn as_str(&self) -> &str {
        match self {
            TemplateStatus::Uploading => "uploading",
            TemplateStatus::Uploaded => "uploaded",
            TemplateStatus::Processing => "processing",
            TemplateStatus::Ready => "ready",
            TemplateStatus::Failed => "failed",
            TemplateStatus::Unknown(s) => s.as_str(),
        }
    }
}

impl fmt::Display for TemplateStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// A reusable document template.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct Template {
    /// Resource discriminator (always `"template"` when present).
    #[serde(default)]
    pub resource: Option<String>,
    /// Template identifier.
    pub id: String,
    /// Team inherited by new documents. All team members can see its templates.
    #[serde(default)]
    pub team_id: Option<String>,
    /// Template (PDF) filename.
    pub name: String,
    /// Uploaded file name, which a template update can change. Documents
    /// created from the template take the name sent on creation, or the
    /// template's `name`.
    #[serde(default)]
    pub document_name: Option<String>,
    /// Default invitation message.
    #[serde(default)]
    pub message: Option<String>,
    /// Lifecycle status.
    pub status: TemplateStatus,
    /// Pages within the template.
    #[serde(default)]
    pub pages: Vec<TemplatePage>,
    /// Roles defined on the template.
    #[serde(default)]
    pub roles: Vec<TemplateRole>,
    /// Tags attached to the template itself.
    #[serde(default)]
    pub tags: Vec<Tag>,
    /// Tags that will be automatically applied to documents created from this
    /// template. Always on the single-template read; elsewhere only when
    /// expanded.
    #[serde(default)]
    pub default_document_tags: Vec<TemplateTagRef>,
    /// Creation timestamp.
    #[serde(default)]
    pub created_at: Option<String>,
    /// Last modification timestamp.
    #[serde(default)]
    pub updated_at: Option<String>,
}

/// A page within a template.
#[derive(Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct TemplatePage {
    /// Page identifier.
    pub id: String,
    /// 1-based page number.
    pub number: u32,
    /// Page height in pixels.
    pub height: u32,
    /// Page width in pixels.
    pub width: u32,
    /// Pre-signed download URL.
    #[serde(default)]
    pub download_url: Option<String>,
    /// Field placements on this page.
    #[serde(default)]
    pub fields: Vec<TemplateField>,
}

impl fmt::Debug for TemplatePage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TemplatePage")
            .field("id", &self.id)
            .field("number", &self.number)
            .field("height", &self.height)
            .field("width", &self.width)
            .field("download_url", &"**redacted**")
            .field("fields", &self.fields)
            .finish()
    }
}

/// A field placement on a template page.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct TemplateField {
    /// Placement identifier.
    pub id: String,
    /// Field definition identifier. An `editor_fields[].field_id` sent when
    /// creating a document from the template must match this value.
    pub field_id: String,
    /// Role identifier assigned to this field.
    pub role_id: String,
    /// Field label.
    pub label: String,
    /// Free-form display settings.
    #[serde(default)]
    pub display_settings: Option<serde_json::Value>,
    /// Creation timestamp.
    #[serde(default)]
    pub created_at: Option<String>,
    /// Last modification timestamp.
    #[serde(default)]
    pub updated_at: Option<String>,
}

/// A role defined on a template.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct TemplateRole {
    /// Role identifier.
    pub id: String,
    /// Display name.
    pub name: String,
    /// Assignment type (`"Editor"`, etc.).
    pub assignment_type: String,
    /// Creation timestamp.
    #[serde(default)]
    pub created_at: Option<String>,
    /// Last modification timestamp.
    #[serde(default)]
    pub updated_at: Option<String>,
}

/// Reference to a tag included in a template's default document tags.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct TemplateTagRef {
    /// Tag identifier.
    pub id: String,
    /// Tag name.
    pub name: String,
    /// Tag color, when included by the API.
    #[serde(default)]
    pub color: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::TemplateStatus;

    #[test]
    fn status_decodes_contract_and_capitalized_casings() {
        for (lower, capitalized, expected) in [
            ("uploading", "Uploading", TemplateStatus::Uploading),
            ("uploaded", "Uploaded", TemplateStatus::Uploaded),
            ("processing", "Processing", TemplateStatus::Processing),
            ("ready", "Ready", TemplateStatus::Ready),
            ("failed", "Failed", TemplateStatus::Failed),
        ] {
            for wire in [lower, capitalized] {
                let status: TemplateStatus =
                    serde_json::from_value(serde_json::json!(wire)).unwrap();
                assert_eq!(status, expected);
                assert_eq!(status.as_str(), lower);
            }
        }
    }
}
