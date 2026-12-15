//! General information of the project (one systematic review per project).
//!
//! Mirrors the columns of the web version's `projects` that describe the project. The fields of the
//! question framework, the calibration, and PRISMA have been stored in the database since Phase 0,
//! but only get rules and screens in the following phases.

use serde::{Deserialize, Serialize};

/// Maximum size of the project name (the web uses `string`, 255 characters).
pub const NAME_MAX_CHARS: usize = 255;

/// General information of the project, as the interface sees it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectInfo {
    pub uuid: String,
    pub name: String,
    pub description: Option<String>,
    pub objective: Option<String>,
    pub research_time_interval: Option<String>,
    pub area: Option<String>,
    pub type_of_publication: Option<String>,
    pub quality_assessment: bool,
    pub sample_calibration: bool,
    pub created_at: String,
    pub updated_at: String,
}

/// Change to the general information sent by the interface.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectInfoUpdate {
    pub name: String,
    pub description: Option<String>,
    pub objective: Option<String>,
    pub research_time_interval: Option<String>,
    pub area: Option<String>,
    pub type_of_publication: Option<String>,
    pub quality_assessment: bool,
    pub sample_calibration: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ValidationError {
    #[error("the project name is required")]
    NameRequired,
    #[error("the project name is longer than {NAME_MAX_CHARS} characters")]
    NameTooLong,
}

impl ProjectInfoUpdate {
    /// Normalizes (trims spaces; empty text becomes absent) and validates.
    pub fn normalized(self) -> Result<Self, ValidationError> {
        let name = validate_name(&self.name)?;
        Ok(Self {
            name,
            description: clean(self.description),
            objective: clean(self.objective),
            research_time_interval: clean(self.research_time_interval),
            area: clean(self.area),
            type_of_publication: clean(self.type_of_publication),
            ..self
        })
    }
}

/// Validates a project name and returns it trimmed.
pub fn validate_name(name: &str) -> Result<String, ValidationError> {
    let name = name.trim();
    if name.is_empty() {
        return Err(ValidationError::NameRequired);
    }
    if name.chars().count() > NAME_MAX_CHARS {
        return Err(ValidationError::NameTooLong);
    }
    Ok(name.to_string())
}

fn clean(value: Option<String>) -> Option<String> {
    value
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn update(name: &str) -> ProjectInfoUpdate {
        ProjectInfoUpdate {
            name: name.into(),
            description: Some("  ".into()),
            objective: Some("  Mapear ferramentas  ".into()),
            research_time_interval: None,
            area: None,
            type_of_publication: None,
            quality_assessment: false,
            sample_calibration: true,
        }
    }

    #[test]
    fn trims_and_drops_empty_text() {
        let u = update("  Minha RSL ").normalized().expect("valid");
        assert_eq!(u.name, "Minha RSL");
        assert_eq!(u.description, None);
        assert_eq!(u.objective.as_deref(), Some("Mapear ferramentas"));
        assert!(u.sample_calibration);
    }

    #[test]
    fn rejects_empty_name() {
        assert_eq!(
            update("   ").normalized(),
            Err(ValidationError::NameRequired)
        );
    }

    #[test]
    fn rejects_long_name_counting_chars_not_bytes() {
        let ok = "é".repeat(NAME_MAX_CHARS);
        assert!(validate_name(&ok).is_ok());
        let too_long = "é".repeat(NAME_MAX_CHARS + 1);
        assert_eq!(validate_name(&too_long), Err(ValidationError::NameTooLong));
    }
}
