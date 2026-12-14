//! Perguntas de pesquisa, critérios de inclusão e de exclusão, e strings de busca.

use serde::{Deserialize, Serialize};

use crate::php;

pub const CUSTOM_ID_MAX: usize = 30;
pub const DATABASE_MAX: usize = 250;

/// Listas numeradas do protocolo: o código (`RQ1`, `IC1`, `EC1`) e um texto.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum NumberedKind {
    ResearchQuestion,
    InclusionCriterion,
    ExclusionCriterion,
}

impl NumberedKind {
    pub const ALL: [NumberedKind; 3] = [
        NumberedKind::ResearchQuestion,
        NumberedKind::InclusionCriterion,
        NumberedKind::ExclusionCriterion,
    ];

    pub fn prefix(self) -> &'static str {
        match self {
            NumberedKind::ResearchQuestion => "RQ",
            NumberedKind::InclusionCriterion => "IC",
            NumberedKind::ExclusionCriterion => "EC",
        }
    }

    /// Campo do texto no JSON de exportação da web.
    pub fn text_field(self) -> &'static str {
        match self {
            NumberedKind::ResearchQuestion => "research_question",
            NumberedKind::InclusionCriterion => "inclusion_criteria",
            NumberedKind::ExclusionCriterion => "exclusion_criteria",
        }
    }

    /// Só as perguntas de pesquisa têm resposta (preenchida no relatório).
    pub fn has_answer(self) -> bool {
        self == NumberedKind::ResearchQuestion
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NumberedItem {
    pub uuid: String,
    pub custom_id: String,
    pub text: String,
    pub answer: Option<String>,
}

/// Item enviado pela interface. Código vazio: o próximo livre (`RQ3`...).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NumberedInput {
    pub custom_id: Option<String>,
    pub text: String,
    /// `None` mantém a resposta atual numa alteração.
    pub answer: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PlanningError {
    #[error("the text is required")]
    TextRequired,
    #[error("the code is longer than 30 characters")]
    CustomIdTooLong,
    #[error("the database name is required")]
    DatabaseRequired,
    #[error("the database name is longer than 250 characters")]
    DatabaseTooLong,
    #[error("the search string is required")]
    StringRequired,
}

impl NumberedInput {
    pub fn normalized(self) -> Result<Self, PlanningError> {
        let text = php::trim(&self.text).to_string();
        if text.is_empty() {
            return Err(PlanningError::TextRequired);
        }
        let custom_id = self
            .custom_id
            .map(|c| php::trim(&c).to_string())
            .filter(|c| !c.is_empty());
        if custom_id
            .as_ref()
            .is_some_and(|c| c.chars().count() > CUSTOM_ID_MAX)
        {
            return Err(PlanningError::CustomIdTooLong);
        }
        Ok(Self {
            custom_id,
            text,
            answer: self.answer.map(|a| php::trim(&a).to_string()),
        })
    }
}

/// Próximo código livre: o maior `<PREFIXO><n>` mais um.
pub fn next_custom_id<'a>(
    prefix: &str,
    existing: impl IntoIterator<Item = &'a str>,
    case_insensitive: bool,
) -> String {
    let max = existing
        .into_iter()
        .filter_map(|id| {
            let head = id.get(..prefix.len())?;
            let matches = if case_insensitive {
                head.eq_ignore_ascii_case(prefix)
            } else {
                head == prefix
            };
            let digits = &id[prefix.len()..];
            (matches && !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit()))
                .then(|| digits.parse::<u64>().ok())
                .flatten()
        })
        .max()
        .unwrap_or(0);
    format!("{prefix}{}", max + 1)
}

/// Bases com API de busca (`search_strings.api_source`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ApiSource {
    Ieee,
    Scopus,
    Openalex,
    Pubmed,
}

impl ApiSource {
    pub const ALL: [ApiSource; 4] = [
        ApiSource::Ieee,
        ApiSource::Scopus,
        ApiSource::Openalex,
        ApiSource::Pubmed,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            ApiSource::Ieee => "ieee",
            ApiSource::Scopus => "scopus",
            ApiSource::Openalex => "openalex",
            ApiSource::Pubmed => "pubmed",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            ApiSource::Ieee => "IEEE Xplore",
            ApiSource::Scopus => "Scopus",
            ApiSource::Openalex => "OpenAlex",
            ApiSource::Pubmed => "PubMed",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|a| a.as_str() == s)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchString {
    pub uuid: String,
    pub database: String,
    pub api_source: Option<ApiSource>,
    pub string: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchStringInput {
    pub database: String,
    pub api_source: Option<ApiSource>,
    pub string: String,
}

impl SearchStringInput {
    pub fn normalized(self) -> Result<Self, PlanningError> {
        let database = php::trim(&self.database).to_string();
        if database.is_empty() {
            return Err(PlanningError::DatabaseRequired);
        }
        if database.chars().count() > DATABASE_MAX {
            return Err(PlanningError::DatabaseTooLong);
        }
        let string = php::trim(&self.string).to_string();
        if string.is_empty() {
            return Err(PlanningError::StringRequired);
        }
        Ok(Self {
            database,
            string,
            ..self
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn next_ids() {
        assert_eq!(next_custom_id("RQ", [], false), "RQ1");
        assert_eq!(next_custom_id("RQ", ["RQ1", "RQ7", "RQ2"], false), "RQ8");
        assert_eq!(
            next_custom_id("IC", ["IC2", "IC2a", "X9", "ic9"], false),
            "IC3"
        );
        assert_eq!(next_custom_id("QA", ["qa4", "QA2"], true), "QA5");
        assert_eq!(next_custom_id("EC", ["EC"], false), "EC1");
    }

    #[test]
    fn numbered_input_normalization() {
        let ok = NumberedInput {
            custom_id: Some("  ".into()),
            text: "  What?  ".into(),
            answer: None,
        }
        .normalized()
        .expect("válido");
        assert_eq!(ok.custom_id, None);
        assert_eq!(ok.text, "What?");

        let long = NumberedInput {
            custom_id: Some("x".repeat(31)),
            text: "t".into(),
            answer: None,
        };
        assert_eq!(long.normalized(), Err(PlanningError::CustomIdTooLong));
    }

    #[test]
    fn search_string_validation() {
        let input = SearchStringInput {
            database: " Scopus ".into(),
            api_source: Some(ApiSource::Scopus),
            string: " TITLE-ABS-KEY(x) ".into(),
        };
        let ok = input.clone().normalized().expect("válido");
        assert_eq!(ok.database, "Scopus");
        assert_eq!(ok.string, "TITLE-ABS-KEY(x)");
        assert_eq!(
            SearchStringInput {
                database: "d".repeat(251),
                ..input.clone()
            }
            .normalized(),
            Err(PlanningError::DatabaseTooLong)
        );
        assert_eq!(
            SearchStringInput {
                string: " ".into(),
                ..input
            }
            .normalized(),
            Err(PlanningError::StringRequired)
        );
    }
}
