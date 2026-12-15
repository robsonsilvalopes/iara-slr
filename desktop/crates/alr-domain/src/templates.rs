//! Prompt templates: types, variables, examples, and validation. The examples are those of
//! `app/Services/TemplateExamples.php`, unchanged.

use serde::{Deserialize, Serialize};

use crate::php;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TemplateType {
    Initial,
    Final,
    Extraction,
    Quality,
}

impl TemplateType {
    pub const ALL: [TemplateType; 4] = [
        TemplateType::Initial,
        TemplateType::Final,
        TemplateType::Extraction,
        TemplateType::Quality,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            TemplateType::Initial => "initial",
            TemplateType::Final => "final",
            TemplateType::Extraction => "extraction",
            TemplateType::Quality => "quality",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|t| t.as_str() == s)
    }

    /// Variables the type accepts, in the order of the web's help.
    pub fn variables(self) -> &'static [&'static str] {
        match self {
            TemplateType::Initial => &[
                "[[id]]",
                "[[title]]",
                "[[abstract]]",
                "[[inclusioncriteria]]",
                "[[exclusioncriteria]]",
                "[[pico]]",
            ],
            TemplateType::Final => &[
                "[[id]]",
                "[[title]]",
                "[[fullstudy]]",
                "[[inclusioncriteria]]",
                "[[exclusioncriteria]]",
                "[[pico]]",
            ],
            TemplateType::Extraction => &[
                "[[id]]",
                "[[title]]",
                "[[fullstudy]]",
                "[[jsondata]]",
                "[[pico]]",
            ],
            TemplateType::Quality => &[
                "[[id]]",
                "[[title]]",
                "[[fullstudy]]",
                "[[qualityquestions]]",
                "[[pico]]",
            ],
        }
    }

    /// Variable without which the AI does not receive what it must answer.
    pub fn required_variable(self) -> Option<&'static str> {
        match self {
            TemplateType::Extraction => Some("[[jsondata]]"),
            TemplateType::Quality => Some("[[qualityquestions]]"),
            _ => None,
        }
    }

    pub fn example(self) -> String {
        match self {
            TemplateType::Initial => initial_example(),
            TemplateType::Final => final_example(),
            TemplateType::Extraction => EXTRACTION_EXAMPLE.to_string(),
            TemplateType::Quality => QUALITY_EXAMPLE.to_string(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Template {
    pub uuid: String,
    pub name: String,
    #[serde(rename = "type")]
    pub kind: TemplateType,
    pub template: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TemplateInput {
    pub name: String,
    #[serde(rename = "type")]
    pub kind: TemplateType,
    pub template: String,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum TemplateError {
    #[error("the template name is required")]
    NameRequired,
    #[error("the template name is longer than 255 characters")]
    NameTooLong,
    #[error("the template text is required")]
    TextRequired,
}

impl TemplateInput {
    pub fn normalized(self) -> Result<Self, TemplateError> {
        let name = php::trim(&self.name).to_string();
        if name.is_empty() {
            return Err(TemplateError::NameRequired);
        }
        if name.chars().count() > 255 {
            return Err(TemplateError::NameTooLong);
        }
        // The web trims every input (Laravel's TrimStrings middleware), including the template.
        let template = php::trim(&self.template).to_string();
        if template.is_empty() {
            return Err(TemplateError::TextRequired);
        }
        Ok(Self {
            name,
            template,
            ..self
        })
    }
}

/// The template lacks the type's required variable (the web shows a warning, without blocking).
pub fn missing_required_variable(kind: TemplateType, template: &str) -> Option<&'static str> {
    kind.required_variable()
        .filter(|v| !template.to_lowercase().contains(v))
}

const LIKERT_SCALE: &str = "1 = strongly disagree, 2 = disagree, 3 = somewhat disagree, 4 = neutral / cannot be determined from %s, 5 = somewhat agree, 6 = agree, 7 = strongly agree.";

fn likert(source: &str) -> String {
    LIKERT_SCALE.replace("%s", source)
}

fn initial_example() -> String {
    INITIAL_EXAMPLE.replace("{scale}", &likert("title and abstract"))
}

fn final_example() -> String {
    FINAL_EXAMPLE.replace("{scale}", &likert("the full text"))
}

const INITIAL_EXAMPLE: &str = r#"Assume you are a researcher in [YOUR RESEARCH AREA], conducting a [systematic literature review / systematic mapping study] on [REVIEW TOPIC]. You are screening a candidate study using ONLY its title and abstract.

[[pico]]

Title: [[title]]
Abstract: [[abstract]]

Rate your agreement (1-7 Likert scale) that the study satisfies each criterion below:
{scale}

Inclusion criteria (a high score means the study meets the criterion):
[[inclusioncriteria]]

Exclusion criteria (a high score means the exclusion criterion applies to the study):
[[exclusioncriteria]]

Screening rules:
- Base your judgment only on the title and abstract. Do not assume information that is not stated.
- Criteria that cannot be assessed from the title and abstract (e.g., full-text accessibility, older versions of the same paper) must receive score 4.
- [DEFINE THE KEY TERMS OF THE REVIEW, e.g., which methods, populations or contexts count and which do not.]
- Reviews, surveys, editorials and other non-primary studies meet the corresponding exclusion criterion.
- Write a short justification (one or two sentences) for every score, citing the evidence from the title or abstract.

Overall decision:
- "exclude" only if at least one exclusion criterion clearly applies (score 6 or 7) or the inclusion criterion is clearly not met (score 1 or 2).
- Otherwise "include". When in doubt, choose "include": the study will be checked again in the full-text stage.

Return ONLY valid JSON, with no text before or after it, in this format:
{
  "criteria": [
    { "id": "IC1", "score": 6, "justification": "..." },
    { "id": "EC1", "score": 4, "justification": "..." }
  ],
  "overall": "include"
}
Include one entry in "criteria" for every inclusion and exclusion criterion listed above, using their IDs."#;

const FINAL_EXAMPLE: &str = r#"Assume you are a researcher in [YOUR RESEARCH AREA], conducting a [systematic literature review / systematic mapping study] on [REVIEW TOPIC]. You are performing the final (full-text) screening of a candidate study. Read the full text below carefully, including the methods, data and results sections.

[[pico]]

Study full text:
[[fullstudy]]

Rate your agreement (1-7 Likert scale) that the study satisfies each criterion below:
{scale}

Inclusion criteria (a high score means the study meets the criterion):
[[inclusioncriteria]]

Exclusion criteria (a high score means the exclusion criterion applies to the study):
[[exclusioncriteria]]

Screening rules:
- Base your judgment only on the full text provided. Do not assume information that is not stated.
- Full-text accessibility: since the full text is provided, that criterion does not apply (score 1), unless the text is truncated, unreadable or contains only the abstract or front matter (then score 6 and say so).
- Retracted papers: if the text is marked as retracted, state it in the justification and set "overall" to "exclude".
- [DEFINE THE KEY TERMS OF THE REVIEW, e.g., what must be a central part of the work (not only mentioned in the related work), and which populations, data or contexts count.]
- Reviews, surveys, editorials, letters, and theses or book chapters that are not peer-reviewed primary research meet the corresponding exclusion criteria.
- Write a short justification (one or two sentences) for every score, citing the specific evidence from the text (e.g., section, dataset, method, results).

Overall decision:
- "exclude" if at least one exclusion criterion clearly applies (score 6 or 7) or the inclusion criterion is not met (score 1, 2 or 3).
- "include" only if the inclusion criterion is met (score 5, 6 or 7) and no exclusion criterion applies (all scores 4 or lower).
- In any other case, choose "include" and start the inclusion criterion justification with "UNCERTAIN:", so that a human reviewer checks it.

Return ONLY valid JSON, with no text before or after it, in this format:
{
  "criteria": [
    { "id": "IC1", "score": 7, "justification": "..." },
    { "id": "EC1", "score": 1, "justification": "..." }
  ],
  "overall": "include"
}
Include one entry in "criteria" for every inclusion and exclusion criterion listed above, using their IDs."#;

const EXTRACTION_EXAMPLE: &str = r#"Assume you are a researcher in [YOUR RESEARCH AREA], conducting a [systematic literature review / systematic mapping study] on [REVIEW TOPIC] ([PERIOD, e.g., 2010 to 2026]). The study below has already been included. Extract the data extraction fields listed below from its full text.

[[pico]]

Data extraction fields:
[[jsondata]]

Study full text:
[[fullstudy]]

Extraction rules:
- Use only information stated in the full text. Do not infer from general knowledge unless the text states it explicitly.
- If a field is not reported, use "Not reported". If it does not apply to the study, use "Not applicable". Never leave a field empty and never invent values.
- When a field has more than one value, separate them with "; ".
- Write values in English, concisely (a short phrase or a list, not long sentences), and keep numbers as reported.
- [LIST CONTROLLED VOCABULARIES FOR THE FIELDS THAT NEED THEM, e.g., "Research type: validation research; evaluation research; solution proposal; ..."]
- For each field, prefer the values of the main proposed approach as reported by the authors.
Return ONLY valid JSON, with no text before or after it: a single object with one key per data extraction field, using the exact field IDs listed above as keys (e.g. "ED1", "ED2"), and the extracted value as a string, plus an "_evidence" key.
In "_evidence", for each field ID, list the passages of the study text that support the value, copied word for word from the full text (exact sentences, no paraphrasing, no ellipsis inside a passage), at most 5 short passages per field. Use an empty list when the value is "Not reported" or "Not applicable".
Example (the values and passages are illustrative):
{
  "ED1": "2022",
  "ED2": "Journal article",
  "ED3": "Not reported",
  "_evidence": {
    "ED1": ["Received 12 January 2022; accepted 3 March 2022"],
    "ED2": [],
    "ED3": []
  }
}"#;

const QUALITY_EXAMPLE: &str = r#"Assume you are a researcher in [YOUR RESEARCH AREA], conducting a [systematic literature review / systematic mapping study] on [REVIEW TOPIC]. The study below has already been included. Assess its quality by answering the quality assessment questions listed below, based on its full text.

[[pico]]

[[qualityquestions]]

Study full text:
[[fullstudy]]

Assessment rules:
- Base each score only on what the full text reports. Do not give credit for information that is not stated.
- For each question, choose exactly one of its possible scores, following the description of when to apply each score.
- When the study does not report what a question asks, choose the score described for "not reported" or the lowest score.
- Write a short justification (one or two sentences) for every score, citing what the study reports.
Return ONLY valid JSON, with no text before or after it, in the format shown above: one key per question code ("QA1", "QA2", ...) with its "score" and "justification", plus the "_evidence" key with the passages copied word for word from the study."#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn examples_fill_the_likert_scale() {
        let initial = TemplateType::Initial.example();
        assert!(initial.contains("4 = neutral / cannot be determined from title and abstract, 5"));
        assert!(!initial.contains("{scale}"));
        assert!(TemplateType::Final
            .example()
            .contains("cannot be determined from the full text"));
        assert!(TemplateType::Extraction.example().contains("[[jsondata]]"));
        assert!(TemplateType::Quality
            .example()
            .contains("[[qualityquestions]]"));
    }

    #[test]
    fn every_example_uses_only_its_variables() {
        for kind in TemplateType::ALL {
            let example = kind.example();
            let mut rest = example.as_str();
            while let Some(start) = rest.find("[[") {
                let end = rest[start..].find("]]").expect("closed variable") + start + 2;
                let var = &rest[start..end];
                assert!(kind.variables().contains(&var), "{kind:?} usa {var}");
                rest = &rest[end..];
            }
        }
    }

    #[test]
    fn warns_when_required_variable_is_missing() {
        assert_eq!(
            missing_required_variable(TemplateType::Extraction, "Extract [[fullstudy]]"),
            Some("[[jsondata]]")
        );
        assert_eq!(
            missing_required_variable(TemplateType::Extraction, "[[JSONDATA]]"),
            None
        );
        assert_eq!(missing_required_variable(TemplateType::Initial, "x"), None);
    }

    #[test]
    fn input_validation() {
        let input = TemplateInput {
            name: "  Likert  ".into(),
            kind: TemplateType::Initial,
            template: "\n text \n".into(),
        };
        let ok = input.clone().normalized().expect("valid");
        assert_eq!(ok.name, "Likert");
        assert_eq!(ok.template, "text");
        assert_eq!(
            TemplateInput {
                name: " ".into(),
                ..input.clone()
            }
            .normalized(),
            Err(TemplateError::NameRequired)
        );
        assert_eq!(
            TemplateInput {
                template: "  ".into(),
                ..input
            }
            .normalized(),
            Err(TemplateError::TextRequired)
        );
    }
}
