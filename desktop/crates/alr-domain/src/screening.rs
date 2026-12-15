//! Initial selection screenings: types, prompt building, and reading of the AI's responses, with
//! the same rules as the web's jobs (`ProcessOpenRouterStudy`, `ProcessOllamaStudy`) and
//! `AiScreeningCriteria`.

use std::collections::HashMap;
use std::sync::LazyLock;

use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use thiserror::Error;

use crate::llm::{effort_levels, EffortLevels, Provider, ReasoningEffort};
use crate::php;

/// Who screens. On the web: `tipo` = `Human`, `AI OpenRouter`, or `AI Local`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ScreeningKind {
    Human,
    OpenRouter,
    Ollama,
}

impl ScreeningKind {
    pub fn as_str(self) -> &'static str {
        match self {
            ScreeningKind::Human => "human",
            ScreeningKind::OpenRouter => "openRouter",
            ScreeningKind::Ollama => "ollama",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        [Self::Human, Self::OpenRouter, Self::Ollama]
            .into_iter()
            .find(|k| k.as_str() == value)
    }

    /// The web's `tipo` (spreadsheets and sync).
    pub fn web_type(self) -> &'static str {
        match self {
            ScreeningKind::Human => "Human",
            ScreeningKind::OpenRouter => "AI OpenRouter",
            ScreeningKind::Ollama => "AI Local",
        }
    }

    pub fn provider(self) -> Option<Provider> {
        match self {
            ScreeningKind::Human => None,
            ScreeningKind::OpenRouter => Some(Provider::OpenRouter),
            ScreeningKind::Ollama => Some(Provider::Ollama),
        }
    }

    pub fn is_ai(self) -> bool {
        self != ScreeningKind::Human
    }
}

/// Screening phase: the initial selection (title and abstract) or the final one (full text).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ScreeningPhase {
    #[default]
    Initial,
    Final,
}

impl ScreeningPhase {
    pub fn as_str(self) -> &'static str {
        match self {
            ScreeningPhase::Initial => "initial",
            ScreeningPhase::Final => "final",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        [Self::Initial, Self::Final]
            .into_iter()
            .find(|p| p.as_str() == value)
    }
}

/// Studies the screening covers: all those kept after the duplicates, only the calibration sample,
/// or only the rest (created when an approved configuration is applied).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Scope {
    #[default]
    All,
    Sample,
    Rest,
}

impl Scope {
    pub fn as_str(self) -> &'static str {
        match self {
            Scope::All => "all",
            Scope::Sample => "sample",
            Scope::Rest => "rest",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        [Self::All, Self::Sample, Self::Rest]
            .into_iter()
            .find(|s| s.as_str() == value)
    }
}

/// Temperature of a new AI screening when the form does not give one (the web's).
pub const DEFAULT_TEMPERATURE: f64 = 0.1;

/// A new screening, as it comes from the form.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScreeningInput {
    pub name: String,
    pub kind: ScreeningKind,
    #[serde(default)]
    pub scope: Scope,
    /// Model identifier at the provider (from "My models").
    pub model_id: Option<String>,
    pub template_uuid: Option<String>,
    pub temperature: Option<f64>,
    pub reasoning_effort: Option<ReasoningEffort>,
    /// `YYYY-MM-DD`.
    pub date: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Error, Serialize)]
#[serde(tag = "code", rename_all = "camelCase")]
pub enum ScreeningError {
    #[error("the screening needs a name")]
    NameRequired,
    #[error("the AI screening needs a model")]
    ModelRequired,
    #[error("the AI screening needs a template")]
    TemplateRequired,
    #[error("the temperature goes from 0 to 2")]
    InvalidTemperature,
    #[error("invalid date")]
    InvalidDate,
    #[error("the template must be one of the project's templates for this selection phase")]
    InvalidTemplate,
    #[error("draw the calibration sample before creating a screening of the sample")]
    SampleRequired,
    #[error("the remaining studies are only screened by applying a configuration approved in the calibration")]
    RestNotAllowed,
    #[error("the file is not a screening exported by IARA-SLR: {detail}")]
    InvalidFile { detail: String },
    #[error("the model does not accept the reasoning effort {effort:?}")]
    EffortNotAccepted {
        effort: ReasoningEffort,
        accepted: Vec<ReasoningEffort>,
    },
}

impl ScreeningInput {
    /// Validates and completes like the web's `store`: a human screening has no model, template,
    /// temperature, or effort; an AI one has a model, a template, and a temperature (0.1 if empty);
    /// the effort only for OpenRouter and only a level the model accepts (`model_reasoning` is the
    /// catalog's `reasoning` object, when known).
    pub fn normalized(mut self, model_reasoning: Option<&Value>) -> Result<Self, ScreeningError> {
        self.name = php::collapse_ws(self.name.trim());
        if self.name.is_empty() {
            return Err(ScreeningError::NameRequired);
        }
        if crate::framework::parse_date(&self.date).is_none() {
            return Err(ScreeningError::InvalidDate);
        }
        if !self.kind.is_ai() {
            self.model_id = None;
            self.template_uuid = None;
            self.temperature = None;
            self.reasoning_effort = None;
            return Ok(self);
        }
        self.model_id = self
            .model_id
            .map(|m| m.trim().to_string())
            .filter(|m| !m.is_empty());
        if self.model_id.is_none() {
            return Err(ScreeningError::ModelRequired);
        }
        if self.template_uuid.as_deref().is_none_or(str::is_empty) {
            return Err(ScreeningError::TemplateRequired);
        }
        let temperature = self.temperature.unwrap_or(DEFAULT_TEMPERATURE);
        if !(0.0..=2.0).contains(&temperature) {
            return Err(ScreeningError::InvalidTemperature);
        }
        self.temperature = Some(temperature);
        if self.kind != ScreeningKind::OpenRouter {
            self.reasoning_effort = None;
        }
        if let (Some(effort), Some(reasoning)) = (self.reasoning_effort, model_reasoning) {
            let EffortLevels { levels, .. } = effort_levels(Some(reasoning));
            if !levels.contains(&effort) {
                return Err(ScreeningError::EffortNotAccepted {
                    effort,
                    accepted: levels,
                });
            }
        }
        Ok(self)
    }
}

// ---------------------------------------------------------------- prompt

/// PHP's `str_ireplace`: replaces every occurrence, case-insensitive (ASCII only).
pub fn str_ireplace(haystack: &str, needle: &str, replacement: &str) -> String {
    if needle.is_empty() {
        return haystack.to_string();
    }
    let lower = haystack.to_ascii_lowercase();
    let needle = needle.to_ascii_lowercase();
    let mut out = String::with_capacity(haystack.len());
    let mut last = 0;
    for (start, _) in lower.match_indices(&needle) {
        out.push_str(&haystack[last..start]);
        out.push_str(replacement);
        last = start + needle.len();
    }
    out.push_str(&haystack[last..]);
    out
}

/// An inclusion or exclusion criterion as it goes into the prompt.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PromptCriterion {
    pub uuid: String,
    pub custom_id: String,
    pub text: String,
}

/// `IC1 - text`, one per line, in creation order.
pub fn criteria_text(criteria: &[PromptCriterion]) -> String {
    criteria
        .iter()
        .map(|c| format!("{} - {}", c.custom_id, c.text))
        .filter(|line| !line.trim().is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

/// What the prompt uses from a study.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PromptStudy {
    pub custom_id: String,
    pub title: String,
    pub abstract_text: Option<String>,
    /// Full text (the PDF's Markdown), in the final selection. With it, `[[fullstudy]]` gets the
    /// text and `[[abstract]]` is left empty, as in the web's `ProcessFinal*Study` jobs.
    #[serde(default)]
    pub full_text: Option<String>,
}

/// The prompt of a study, with the replacements in the web's order: `[[pico]]` before the study's
/// text, so that a `[[pico]]` inside the abstract stays as it is.
pub fn build_prompt(
    template: &str,
    study: &PromptStudy,
    framework_text: &str,
    inclusion: &[PromptCriterion],
    exclusion: &[PromptCriterion],
) -> String {
    let mut prompt = str_ireplace(template, "[[id]]", &study.custom_id);
    prompt = str_ireplace(&prompt, "[[pico]]", framework_text);
    prompt = str_ireplace(&prompt, "[[title]]", &study.title);
    match &study.full_text {
        Some(text) => {
            prompt = str_ireplace(&prompt, "[[fullstudy]]", text);
            prompt = str_ireplace(&prompt, "[[abstract]]", "");
        }
        None => {
            prompt = str_ireplace(
                &prompt,
                "[[abstract]]",
                study.abstract_text.as_deref().unwrap_or_default(),
            );
        }
    }
    prompt = str_ireplace(&prompt, "[[inclusioncriteria]]", &criteria_text(inclusion));
    str_ireplace(&prompt, "[[exclusioncriteria]]", &criteria_text(exclusion))
}

// ---------------------------------------------------------------- responses

/// `status` (or `overall`, from the Likert templates) of a JSON object of the response.
fn status_from_object(json: &Value) -> Option<bool> {
    let object = json.as_object()?;
    let value = match object.get("status") {
        Some(v) if !v.is_null() => v,
        _ => object.get("overall").filter(|v| !v.is_null())?,
    };
    match value {
        Value::Bool(b) => Some(*b),
        Value::String(s) => {
            let s = s.to_ascii_lowercase();
            Some(s == "true" || s == "1" || s == "include")
        }
        Value::Number(n) => Some(n.as_f64().is_some_and(|f| f != 0.0)),
        _ => None,
    }
}

static BALANCED_OBJECT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?s)\{[^{}]*(?:\{[^{}]*\}[^{}]*)*\}").expect("JSON object regex")
});
static STATUS_NUMBER: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"(?s)"status"\s*:\s*(\d+)"#).expect("status regex"));
static CODE_BLOCK: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?s)```(?:json)?\s*(\{[\s\S]*?\})\s*```").expect("code block regex")
});
static GREEDY_OBJECT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?s)\{[\s\S]*\}").expect("object regex"));
static LINE_COMMENT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?m)//.*$").expect("line comment regex"));
static BLOCK_COMMENT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"/\*[\s\S]*?\*/").expect("block comment regex"));

/// Decision of an OpenRouter response: the first JSON object (up to two levels) of the text.
pub fn openrouter_status(content: &str) -> Option<bool> {
    let found = BALANCED_OBJECT.find(content)?;
    let json: Value = serde_json::from_str(found.as_str()).ok()?;
    status_from_object(&json)
}

/// Decision of an Ollama response: `"status": <number>` anywhere; otherwise the object of a
/// ```json``` block or the part from the first `{` to the last `}`, without comments.
pub fn ollama_status(content: &str) -> Option<bool> {
    // PHP's `if ($content)`: empty text and "0" do not count.
    if content.is_empty() || content == "0" {
        return None;
    }
    if let Some(caps) = STATUS_NUMBER.captures(content) {
        let digits = caps.get(1).map(|m| m.as_str()).unwrap_or_default();
        // (int) of a number that is too large saturates; any nonzero digit is true.
        return Some(digits.bytes().any(|b| b != b'0'));
    }
    let candidate = CODE_BLOCK
        .captures(content)
        .and_then(|c| c.get(1))
        .or_else(|| GREEDY_OBJECT.find(content))?
        .as_str();
    let cleaned = LINE_COMMENT.replace_all(candidate, "");
    let cleaned = BLOCK_COMMENT.replace_all(&cleaned, "");
    let json: Value = serde_json::from_str(cleaned.trim()).ok()?;
    status_from_object(&json)
}

/// The AI's decision in the response text, by the provider's rules.
pub fn parse_status(provider: Provider, content: Option<&str>) -> Option<bool> {
    let content = content?;
    match provider {
        Provider::OpenRouter => openrouter_status(content),
        Provider::Ollama => ollama_status(content),
    }
}

/// The response text inside the stored raw body (OpenRouter or Ollama).
pub fn message_content(raw: Option<&str>) -> Option<String> {
    let raw = raw?.trim();
    if raw.is_empty() {
        return None;
    }
    let data: Value = serde_json::from_str(raw).ok()?;
    let content = data
        .pointer("/choices/0/message/content")
        .filter(|v| !v.is_null())
        .or_else(|| data.pointer("/message/content").filter(|v| !v.is_null()))?;
    match content {
        Value::String(s) => Some(s.clone()),
        Value::Array(parts) => {
            let text: String = parts
                .iter()
                .filter_map(|p| p.get("text").and_then(Value::as_str))
                .collect();
            (!text.is_empty()).then_some(text)
        }
        _ => None,
    }
}

/// The score of a criterion in the response (Likert scale from 1 to 7).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CriterionScore {
    /// The code as the AI wrote it, in uppercase.
    pub id: String,
    pub score: i64,
}

/// A criterion counts as applicable with a score of 6 or 7 ("clearly applies").
pub const MIN_SCORE: i64 = 6;
/// Extreme scores that make an AI exclusion firm (calibration consolidation).
pub const EXTREME_EXCLUSION_SCORE: i64 = 7;
pub const EXTREME_INCLUSION_SCORE: i64 = 1;

/// The scores by criterion (`{"criteria": [{"id": "IC1", "score": 6}, ...]}`) of the raw body, read
/// from the part between the first `{` and the last `}` of the text.
pub fn parse_criteria(raw: Option<&str>) -> Vec<CriterionScore> {
    let Some(content) = message_content(raw) else {
        return Vec::new();
    };
    let (Some(start), Some(end)) = (content.find('{'), content.rfind('}')) else {
        return Vec::new();
    };
    if end <= start {
        return Vec::new();
    }
    let Ok(json) = serde_json::from_str::<Value>(&content[start..=end]) else {
        return Vec::new();
    };
    let Some(items) = json.get("criteria").and_then(Value::as_array) else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|item| {
            let id = item.get("id").filter(|v| !v.is_null())?;
            let score = item.get("score").filter(|v| !v.is_null())?;
            let score = php::numeric(score)?;
            let id = php::scalar_string(id)?;
            Some(CriterionScore {
                id: id.trim().to_ascii_uppercase(),
                score: score.trunc() as i64,
            })
        })
        .collect()
}

/// Key of a project criterion as the AI cites it: the code in uppercase.
pub fn criterion_key(custom_id: &str) -> String {
    custom_id.trim().to_ascii_uppercase()
}

/// Codes of the project's criteria → uuid, by type.
#[derive(Debug, Clone, Default)]
pub struct CriteriaMap {
    pub inclusion: HashMap<String, String>,
    pub exclusion: HashMap<String, String>,
}

impl CriteriaMap {
    pub fn new(inclusion: &[PromptCriterion], exclusion: &[PromptCriterion]) -> Self {
        let map = |list: &[PromptCriterion]| {
            list.iter()
                .map(|c| (criterion_key(&c.custom_id), c.uuid.clone()))
                .collect()
        };
        Self {
            inclusion: map(inclusion),
            exclusion: map(exclusion),
        }
    }

    /// Criteria the AI found applicable, as a human screening would mark them: the inclusion ones
    /// in an included study and the exclusion ones in an excluded study.
    pub fn applying(&self, status: Option<bool>, scores: &[CriterionScore]) -> Vec<String> {
        let map = match status {
            Some(true) => &self.inclusion,
            Some(false) => &self.exclusion,
            None => return Vec::new(),
        };
        let mut out: Vec<String> = Vec::new();
        for s in scores {
            if s.score >= MIN_SCORE {
                if let Some(uuid) = map.get(&s.id) {
                    if !out.contains(uuid) {
                        out.push(uuid.clone());
                    }
                }
            }
        }
        out
    }

    /// Firm exclusion: some criterion with an extreme score (exclusion with 7 or inclusion with 1).
    /// Responses without scores are never firm and go to human review.
    pub fn is_firm_exclusion(&self, scores: &[CriterionScore]) -> bool {
        scores.iter().any(|s| {
            (self.exclusion.contains_key(&s.id) && s.score >= EXTREME_EXCLUSION_SCORE)
                || (self.inclusion.contains_key(&s.id) && s.score <= EXTREME_INCLUSION_SCORE)
        })
    }
}

/// Source of the initial selection decision of a study (`origem_selecao_inicial`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Origin {
    Human,
    /// Decided by the AI in the calibration consolidation.
    Ai,
    /// The AI sent it to human review.
    Review,
    /// A person decided a case that the AI decided or sent to review.
    Reviewed,
    /// Included with "include all N/A".
    NaBulk,
}

impl Origin {
    pub fn as_str(self) -> &'static str {
        match self {
            Origin::Human => "human",
            Origin::Ai => "ai",
            Origin::Review => "review",
            Origin::Reviewed => "reviewed",
            Origin::NaBulk => "na_bulk",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        [
            Self::Human,
            Self::Ai,
            Self::Review,
            Self::Reviewed,
            Self::NaBulk,
        ]
        .into_iter()
        .find(|o| o.as_str() == value)
    }

    /// The web's label (spreadsheet of included studies, "Decision source" column).
    pub fn web_label(self) -> &'static str {
        match self {
            Origin::Human => "Human",
            Origin::Ai => "AI (sample calibration)",
            Origin::Review => "Flagged by the AI for human review",
            Origin::Reviewed => "Human review of an AI decision",
            Origin::NaBulk => "Included with \"include all N/A\"",
        }
    }

    /// `SampleCalibration::originLabel`: without a source, a decision counts as human.
    pub fn label_for(origin: Option<Origin>, status: Option<bool>) -> &'static str {
        match origin {
            Some(o) => o.web_label(),
            None if status.is_some() => Origin::Human.web_label(),
            None => "",
        }
    }
}

/// Source of a decision given by a person (`Study::humanOrigin`): deciding a case that the AI
/// decided or sent to review makes it "reviewed"; clearing the decision of a flagged case keeps it
/// flagged.
pub fn human_origin(previous: Option<Origin>, status: Option<bool>) -> Option<Origin> {
    match status {
        None => (previous == Some(Origin::Review)).then_some(Origin::Review),
        Some(_) => match previous {
            Some(Origin::Ai | Origin::Review | Origin::Reviewed) => Some(Origin::Reviewed),
            _ => Some(Origin::Human),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn crit(uuid: &str, id: &str, text: &str) -> PromptCriterion {
        PromptCriterion {
            uuid: uuid.into(),
            custom_id: id.into(),
            text: text.into(),
        }
    }

    #[test]
    fn replaces_like_str_ireplace() {
        assert_eq!(
            str_ireplace("A [[Title]] e [[TITLE]]", "[[title]]", "x"),
            "A x e x"
        );
        assert_eq!(str_ireplace("ação [[id]]", "[[ID]]", "S1"), "ação S1");
        assert_eq!(str_ireplace("nada", "", "x"), "nada");
    }

    #[test]
    fn prompt_in_the_web_order() {
        let study = PromptStudy {
            custom_id: "S7".into(),
            title: "Title".into(),
            abstract_text: Some("Abstract with a literal [[pico]]".into()),
            full_text: None,
        };
        let prompt = build_prompt(
            "[[id]]|[[title]]|[[abstract]]|[[pico]]|[[InclusionCriteria]]|[[exclusioncriteria]]",
            &study,
            "P: people",
            &[
                crit("a", "IC1", "Empirical study"),
                crit("b", "IC2", "In English"),
            ],
            &[crit("c", "EC1", "Review")],
        );
        assert_eq!(
            prompt,
            "S7|Title|Abstract with a literal [[pico]]|P: people|IC1 - Empirical study\nIC2 - In English|EC1 - Review"
        );
    }

    #[test]
    fn final_prompt_uses_the_full_text_and_drops_the_abstract() {
        let study = PromptStudy {
            custom_id: "S2".into(),
            title: "T".into(),
            abstract_text: Some("Resumo".into()),
            full_text: Some("# Article with [[pico]]".into()),
        };
        let prompt = build_prompt(
            "[[pico]]|[[title]]|[[FullStudy]]|[[abstract]]|",
            &study,
            "P: x",
            &[],
            &[],
        );
        assert_eq!(prompt, "P: x|T|# Article with [[pico]]||");
    }

    #[test]
    fn openrouter_reads_the_first_balanced_object() {
        assert_eq!(
            openrouter_status(r#"Answer: {"status": 1, "reason": "ok"}"#),
            Some(true)
        );
        assert_eq!(openrouter_status(r#"{"status": "Exclude"}"#), Some(false));
        assert_eq!(openrouter_status(r#"{"status": "INCLUDE"}"#), Some(true));
        assert_eq!(openrouter_status(r#"{"status": "yes"}"#), Some(false));
        assert_eq!(openrouter_status(r#"{"status": false}"#), Some(false));
        assert_eq!(openrouter_status(r#"{"status": 0.0}"#), Some(false));
        assert_eq!(openrouter_status(r#"{"status": null}"#), None);
        assert_eq!(openrouter_status(r#"{"status": [1]}"#), None);
        // Likert: "overall" when there is no "status".
        assert_eq!(
            openrouter_status(r#"{"criteria": [{"id": "IC1", "score": 6}], "overall": "include"}"#),
            Some(true)
        );
        // Three levels of braces: the expression only reaches two, and the first object it matches
        // is the middle one, without "status" (as in PHP).
        assert_eq!(
            openrouter_status(r#"{"a": {"b": {"status": 1}}, "status": 0}"#),
            None
        );
        assert_eq!(
            openrouter_status(r#"{"reason": {"text": "x"}, "status": "include"}"#),
            Some(true)
        );
        assert_eq!(openrouter_status("no JSON"), None);
        assert_eq!(openrouter_status("{invalid}"), None);
    }

    #[test]
    fn ollama_prefers_a_numeric_status_anywhere() {
        assert_eq!(ollama_status(r#"text "status" : 0 more"#), Some(false));
        assert_eq!(ollama_status(r#"{"status": 2}"#), Some(true));
        assert_eq!(
            ollama_status("```json\n{\"status\": \"include\", // ok\n \"x\": 1}\n```"),
            Some(true)
        );
        assert_eq!(
            ollama_status("antes {\"status\": \"exclude\" /* c */} depois"),
            Some(false)
        );
        assert_eq!(
            ollama_status(r#"{"criteria": [], "overall": "exclude"}"#),
            Some(false)
        );
        assert_eq!(ollama_status("0"), None);
        assert_eq!(ollama_status(""), None);
        assert_eq!(ollama_status("{ quebrado"), None);
    }

    #[test]
    fn content_of_both_envelopes() {
        let or = json!({"choices": [{"message": {"content": "olá"}}]}).to_string();
        let ol = json!({"message": {"role": "assistant", "content": "oi"}}).to_string();
        assert_eq!(message_content(Some(&or)).as_deref(), Some("olá"));
        assert_eq!(message_content(Some(&ol)).as_deref(), Some("oi"));
        assert_eq!(message_content(Some("  ")), None);
        assert_eq!(message_content(Some("{\"error\": \"x\"}")), None);
    }

    #[test]
    fn criteria_scores_and_firm_exclusions() {
        let content = "```json\n{\"criteria\": [{\"id\": \" ic1 \", \"score\": 6}, {\"id\": \"EC2\", \"score\": \"7\"}, {\"id\": \"EC1\", \"score\": 5.9}, {\"id\": \"X\"}, {\"score\": 3}], \"overall\": \"exclude\"}\n```";
        let raw = json!({"choices": [{"message": {"content": content}}]}).to_string();
        let scores = parse_criteria(Some(&raw));
        assert_eq!(
            scores,
            vec![
                CriterionScore {
                    id: "IC1".into(),
                    score: 6
                },
                CriterionScore {
                    id: "EC2".into(),
                    score: 7
                },
                CriterionScore {
                    id: "EC1".into(),
                    score: 5
                },
            ]
        );
        let map = CriteriaMap::new(
            &[crit("i1", "IC1", "a")],
            &[crit("e1", "EC1", "b"), crit("e2", "ec2", "c")],
        );
        assert_eq!(map.applying(Some(false), &scores), vec!["e2".to_string()]);
        assert_eq!(map.applying(Some(true), &scores), vec!["i1".to_string()]);
        assert!(map.applying(None, &scores).is_empty());
        assert!(map.is_firm_exclusion(&scores));
        let weak = vec![CriterionScore {
            id: "EC1".into(),
            score: 6,
        }];
        assert!(!map.is_firm_exclusion(&weak));
        let low_inclusion = vec![CriterionScore {
            id: "IC1".into(),
            score: 1,
        }];
        assert!(map.is_firm_exclusion(&low_inclusion));
        assert!(!map.is_firm_exclusion(&[]));
    }

    #[test]
    fn input_rules_like_the_web_store() {
        let human = ScreeningInput {
            name: "  Reviewer  A ".into(),
            kind: ScreeningKind::Human,
            scope: Scope::All,
            model_id: Some("x".into()),
            template_uuid: Some("t".into()),
            temperature: Some(1.0),
            reasoning_effort: Some(ReasoningEffort::Low),
            date: "2026-12-08".into(),
        };
        let h = human.clone().normalized(None).expect("valid");
        assert_eq!(h.name, "Reviewer A");
        assert_eq!(
            (h.model_id, h.temperature, h.reasoning_effort),
            (None, None, None)
        );

        let ai = ScreeningInput {
            kind: ScreeningKind::OpenRouter,
            temperature: None,
            reasoning_effort: Some(ReasoningEffort::High),
            ..human.clone()
        };
        let a = ai.clone().normalized(None).expect("valid");
        assert_eq!(a.temperature, Some(DEFAULT_TEMPERATURE));
        let reasoning = json!({"supported_efforts": ["low", "medium"]});
        assert!(matches!(
            ai.clone().normalized(Some(&reasoning)),
            Err(ScreeningError::EffortNotAccepted { .. })
        ));
        let local = ScreeningInput {
            kind: ScreeningKind::Ollama,
            ..ai.clone()
        };
        assert_eq!(
            local.normalized(None).expect("valid").reasoning_effort,
            None
        );
        assert_eq!(
            ScreeningInput {
                template_uuid: None,
                ..ai.clone()
            }
            .normalized(None),
            Err(ScreeningError::TemplateRequired)
        );
        assert_eq!(
            ScreeningInput {
                temperature: Some(2.5),
                ..ai.clone()
            }
            .normalized(None),
            Err(ScreeningError::InvalidTemperature)
        );
        assert_eq!(
            ScreeningInput {
                date: "ontem".into(),
                ..ai
            }
            .normalized(None),
            Err(ScreeningError::InvalidDate)
        );
    }

    #[test]
    fn origins_of_human_decisions() {
        use Origin::*;
        assert_eq!(human_origin(None, Some(true)), Some(Human));
        assert_eq!(human_origin(Some(Ai), Some(false)), Some(Reviewed));
        assert_eq!(human_origin(Some(Review), None), Some(Review));
        assert_eq!(human_origin(Some(Human), None), None);
        assert_eq!(human_origin(Some(NaBulk), Some(true)), Some(Human));
        assert_eq!(Origin::label_for(None, Some(false)), "Human");
        assert_eq!(Origin::label_for(None, None), "");
        assert_eq!(Origin::parse("na_bulk"), Some(NaBulk));
    }
}
