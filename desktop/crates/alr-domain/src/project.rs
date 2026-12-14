//! Informações gerais do projeto (uma revisão sistemática por projeto).
//!
//! Espelha as colunas de `projects` da versão web que descrevem o projeto. Os campos do
//! framework de perguntas, da calibração e do PRISMA são guardados no banco desde a Fase 0,
//! mas só ganham regras e telas nas fases seguintes.

use serde::{Deserialize, Serialize};

/// Tamanho máximo do nome do projeto (a web usa `string`, 255 caracteres).
pub const NAME_MAX_CHARS: usize = 255;

/// Informações gerais do projeto, como a interface as vê.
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

/// Alteração das informações gerais enviada pela interface.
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
    /// Normaliza (apara espaços; texto vazio vira ausente) e valida.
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

/// Valida o nome de um projeto e devolve-o aparado.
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
        let u = update("  Minha RSL ").normalized().expect("válido");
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
