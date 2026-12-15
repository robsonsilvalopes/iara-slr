//! Quality assessment: the questions with their possible scores, the prompt with
//! `[[qualityquestions]]`, and the reading of the scores, justifications, and passages of the AI's
//! response (the web's `QualityQuestionController` and `QualityAssessmentAi`).

use std::cmp::Ordering;
use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use thiserror::Error;

use crate::extraction::{evidence_from_output, pretty_json, EvidenceKey, EVIDENCE_KEY};
use crate::php;
use crate::screening::str_ireplace;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QualityQuestion {
    pub uuid: String,
    pub custom_id: String,
    pub dimension: Option<String>,
    pub question: String,
    pub options: Vec<QualityOption>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct QualityOption {
    /// Two decimal places, like `decimal(8,2)` on the web.
    pub score: f64,
    pub description: Option<String>,
}

pub const MAX_OPTIONS: usize = 20;
pub const SCORE_LIMIT: f64 = 999_999.0;

/// Rounds to two places like PHP's `round()`: pre-rounds to 15 significant digits (so that 1.005
/// becomes 1.01, and not 1.00 through the representation error) and then rounds half away from
/// zero.
pub fn round_score(score: f64) -> f64 {
    let scaled = score * 100.0;
    let pre: f64 = format!("{scaled:.14e}").parse().unwrap_or(scaled);
    pre.round() / 100.0
}

/// Natural order of the codes (`QA2` before `QA10`), like `SORT_NATURAL`.
pub fn natural_cmp(a: &str, b: &str) -> Ordering {
    let (mut a, mut b) = (a.as_bytes(), b.as_bytes());
    loop {
        match (a.first(), b.first()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(x), Some(y)) if x.is_ascii_digit() && y.is_ascii_digit() => {
                let na = a.iter().take_while(|c| c.is_ascii_digit()).count();
                let nb = b.iter().take_while(|c| c.is_ascii_digit()).count();
                let da = trim_zeros(&a[..na]);
                let db = trim_zeros(&b[..nb]);
                let ord = da.len().cmp(&db.len()).then_with(|| da.cmp(db));
                if ord != Ordering::Equal {
                    return ord;
                }
                a = &a[na..];
                b = &b[nb..];
            }
            (Some(x), Some(y)) => {
                if x != y {
                    return x.cmp(y);
                }
                a = &a[1..];
                b = &b[1..];
            }
        }
    }
}

fn trim_zeros(digits: &[u8]) -> &[u8] {
    let start = digits
        .iter()
        .position(|&c| c != b'0')
        .unwrap_or(digits.len());
    &digits[start..]
}

pub const QUESTION_ID_LIMIT: usize = 30;
pub const DIMENSION_LIMIT: usize = 255;
pub const DESCRIPTION_LIMIT: usize = 5000;
pub const JUSTIFICATION_LIMIT: usize = 10000;

/// A question as it comes from the form.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuestionInput {
    #[serde(default)]
    pub custom_id: Option<String>,
    #[serde(default)]
    pub dimension: Option<String>,
    pub question: String,
    pub options: Vec<QualityOption>,
}

#[derive(Debug, Clone, PartialEq, Error, Serialize)]
#[serde(tag = "code", rename_all = "camelCase")]
pub enum QualityError {
    #[error("the question needs a text")]
    QuestionRequired,
    #[error("the question code is longer than 30 characters")]
    QuestionIdTooLong,
    #[error("the dimension is longer than 255 characters")]
    DimensionTooLong,
    #[error("the code {custom_id} already belongs to another question")]
    QuestionIdTaken { custom_id: String },
    #[error("the question needs 1 to 20 scores")]
    OptionsCount,
    #[error("the scores go from -999999 to 999999")]
    ScoreOutOfRange,
    #[error("a score description is longer than 5000 characters")]
    DescriptionTooLong,
    #[error("each score of the question must be different")]
    DuplicateScores,
    #[error("create the quality questions before an assessment")]
    NoQuestions,
    #[error("the score {score} is not one of the scores of {custom_id}")]
    InvalidScore { score: f64, custom_id: String },
    #[error("the justification is longer than 10000 characters")]
    JustificationTooLong,
    #[error("quality assessment is not enabled in this project")]
    Disabled,
}

impl QuestionInput {
    /// Validation of `QualityQuestionController::validated`: distinct scores with two places; an
    /// empty code is generated later (`QA1`, `QA2`...).
    pub fn normalized(self) -> Result<Self, QualityError> {
        let question = php::trim(&self.question).to_string();
        if question.is_empty() {
            return Err(QualityError::QuestionRequired);
        }
        let custom_id = self
            .custom_id
            .map(|c| php::trim(&c).to_string())
            .filter(|c| !c.is_empty());
        if custom_id
            .as_deref()
            .is_some_and(|c| c.chars().count() > QUESTION_ID_LIMIT)
        {
            return Err(QualityError::QuestionIdTooLong);
        }
        let dimension = self
            .dimension
            .map(|d| php::trim(&d).to_string())
            .filter(|d| !d.is_empty());
        if dimension
            .as_deref()
            .is_some_and(|d| d.chars().count() > DIMENSION_LIMIT)
        {
            return Err(QualityError::DimensionTooLong);
        }
        if self.options.is_empty() || self.options.len() > MAX_OPTIONS {
            return Err(QualityError::OptionsCount);
        }
        let mut options = Vec::with_capacity(self.options.len());
        for o in self.options {
            if !o.score.is_finite() || o.score.abs() > SCORE_LIMIT {
                return Err(QualityError::ScoreOutOfRange);
            }
            let description = o
                .description
                .map(|d| php::trim(&d).to_string())
                .filter(|d| !d.is_empty());
            if description
                .as_deref()
                .is_some_and(|d| d.chars().count() > DESCRIPTION_LIMIT)
            {
                return Err(QualityError::DescriptionTooLong);
            }
            let score = round_score(o.score);
            if options.iter().any(|x: &QualityOption| x.score == score) {
                return Err(QualityError::DuplicateScores);
            }
            options.push(QualityOption { score, description });
        }
        Ok(Self {
            custom_id,
            dimension,
            question,
            options,
        })
    }
}

/// Next `QA<n>` code (`QualityQuestion::generateNextCustomId`, case-insensitive).
pub fn next_question_id<'a>(existing: impl IntoIterator<Item = &'a str>) -> String {
    crate::extraction::next_code("QA", existing, true)
}

/// The scores from highest to lowest, as the web lists them (ties in creation order).
pub fn sort_options(options: &mut [QualityOption]) {
    options.sort_by(|a, b| b.score.partial_cmp(&a.score).unwrap_or(Ordering::Equal));
}

/// The question's key in the JSON: the code, or `Q` + the uuid in a question without a code.
pub fn key_for(question: &QualityQuestion) -> String {
    let id = php::trim(&question.custom_id);
    if id.is_empty() {
        format!("Q{}", question.uuid)
    } else {
        id.to_string()
    }
}

/// The highest possible score of the question.
pub fn max_score(question: &QualityQuestion) -> f64 {
    question
        .options
        .iter()
        .map(|o| o.score)
        .fold(None, |m: Option<f64>, s| Some(m.map_or(s, |m| m.max(s))))
        .unwrap_or(0.0)
}

/// A score without trailing zeros (1, 0.5, 2.25), like `formatScore`.
pub fn format_score(score: f64) -> String {
    let text = format!("{:.2}", round_score(score));
    let text = text.trim_end_matches('0').trim_end_matches('.');
    if text == "-0" {
        "0".into()
    } else {
        text.to_string()
    }
}

/// What replaces `[[qualityquestions]]` (`questionsText`): each question with its scores, the JSON
/// to answer, and the instructions.
pub fn questions_text(questions: &[QualityQuestion]) -> String {
    let mut lines = vec!["Quality assessment questions:".to_string()];
    let mut template = Map::new();
    let mut evidence = Map::new();
    for q in questions {
        let key = key_for(q);
        lines.push(String::new());
        let dimension = q
            .dimension
            .as_deref()
            .filter(|d| !d.is_empty() && *d != "0")
            .map(|d| format!(" [{d}]"))
            .unwrap_or_default();
        lines.push(format!("{key}{dimension}: {}", q.question));
        lines.push("Possible scores:".into());
        for o in &q.options {
            let description = o
                .description
                .as_deref()
                .filter(|d| !d.is_empty() && *d != "0")
                .map(|d| format!(": {d}"))
                .unwrap_or_default();
            lines.push(format!("- {}{description}", format_score(o.score)));
        }
        template.insert(key.clone(), json!({"score": null, "justification": ""}));
        evidence.insert(key, Value::Array(Vec::new()));
    }
    template.insert(EVIDENCE_KEY.into(), Value::Object(evidence));
    let first = questions
        .first()
        .map(key_for)
        .unwrap_or_else(|| "QA1".into());
    format!(
        "{}\n\nAnswer with this JSON:\n{}\n\nIn the json, for each question code ('{first}', ...), give in 'score' one of the possible scores listed for that question \
         (the number only) and in 'justification' a short explanation (one or two sentences) based on the study. \
         In the '{EVIDENCE_KEY}' key, for each question code, list the passages of the study that support the score, \
         copied word for word from the study text (exact sentences, no paraphrasing), at most 5 per question; \
         use an empty list when the study says nothing about it. \
         Use the question codes above as keys, both for the scores and inside the evidence.",
        lines.join("\n"),
        pretty_json(&Value::Object(template)),
    )
}

/// The assessment prompt, in the web's order (`QualityAssessmentAi::prompt`).
pub fn build_prompt(
    template: &str,
    custom_id: &str,
    title: &str,
    framework_text: &str,
    full_text: &str,
    questions: &[QualityQuestion],
) -> String {
    let mut prompt = str_ireplace(template, "[[id]]", custom_id);
    prompt = str_ireplace(&prompt, "[[pico]]", framework_text);
    prompt = str_ireplace(&prompt, "[[qualityquestions]]", &questions_text(questions));
    prompt = str_ireplace(&prompt, "[[title]]", title);
    str_ireplace(&prompt, "[[fullstudy]]", full_text)
}

/// The question's score equal to the value (number or numeric text, with a comma or a point).
pub fn match_score(value: &Value, question: &QualityQuestion) -> Option<f64> {
    let number = match value {
        Value::String(s) => php::numeric_str(&php::trim(s).replace(',', ".")),
        Value::Number(n) => n.as_f64(),
        _ => None,
    }?;
    question
        .options
        .iter()
        .find(|o| (o.score - number).abs() < 0.0001)
        .map(|o| o.score)
}

/// The score and the justification of a question.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScoreAnswer {
    pub score: Option<f64>,
    pub justification: Option<String>,
}

/// The scores by question (uuid → score), for the questions present in the response
/// (`scoresFromOutput`). A score that is not one of the options is left empty, and the given value
/// goes into the justification.
pub fn scores_from_output(
    output: &Map<String, Value>,
    questions: &[QualityQuestion],
) -> Vec<(String, ScoreAnswer)> {
    let mut out = Vec::new();
    for q in questions {
        let Some(answer) = output.get(&key_for(q)).filter(|v| !v.is_null()) else {
            continue;
        };
        let (value, justification) = match answer {
            Value::Object(o) => (
                o.get("score").cloned().unwrap_or(Value::Null),
                o.get("justification")
                    .and_then(php::scalar_string)
                    .map(|j| php::trim(&j).to_string())
                    .unwrap_or_default(),
            ),
            Value::Array(_) => (Value::Null, String::new()),
            other => (other.clone(), String::new()),
        };
        let score = match_score(&value, q);
        let mut justification = justification;
        let given = match &value {
            Value::Null => None,
            Value::String(s) if s.is_empty() => None,
            v => {
                Some(php::scalar_string(v).unwrap_or_else(|| crate::extraction::php_json_encode(v)))
            }
        };
        if let (None, Some(given)) = (score, given) {
            justification = php::trim(&format!(
                "Score given by the AI is not one of the options: {given}. {justification}"
            ))
            .to_string();
        }
        out.push((
            q.uuid.clone(),
            ScoreAnswer {
                score,
                justification: (!justification.is_empty()).then_some(justification),
            },
        ));
    }
    out
}

/// The passages by question (uuid → passages).
pub fn question_evidence(
    output: &Map<String, Value>,
    questions: &[QualityQuestion],
) -> BTreeMap<String, Vec<String>> {
    let keys: Vec<EvidenceKey> = questions
        .iter()
        .map(|q| EvidenceKey {
            uuid: &q.uuid,
            key: key_for(q),
            name: &q.question,
        })
        .collect();
    evidence_from_output(output, &keys)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use serde_json::json;

    fn question(uuid: &str, id: &str, scores: &[(f64, &str)]) -> QualityQuestion {
        QualityQuestion {
            uuid: uuid.into(),
            custom_id: id.into(),
            dimension: Some("Rigor".into()),
            question: format!("Question {id}?"),
            options: scores
                .iter()
                .map(|(s, d)| QualityOption {
                    score: *s,
                    description: (!d.is_empty()).then(|| d.to_string()),
                })
                .collect(),
        }
    }

    #[test]
    fn formats_scores() {
        assert_eq!(format_score(1.0), "1");
        assert_eq!(format_score(0.5), "0.5");
        assert_eq!(format_score(2.25), "2.25");
        assert_eq!(format_score(0.0), "0");
        assert_eq!(format_score(-1.5), "-1.5");
        assert_eq!(format_score(10.0), "10");
    }

    #[test]
    fn questions_text_like_the_web() {
        let qs = vec![question(
            "a",
            "QA1",
            &[(1.0, "Yes"), (0.5, "Partly"), (0.0, "")],
        )];
        let text = questions_text(&qs);
        let expected = "Quality assessment questions:\n\nQA1 [Rigor]: Question QA1?\nPossible scores:\n- 1: Yes\n- 0.5: Partly\n- 0\n\n\
Answer with this JSON:\n{\n    \"QA1\": {\n        \"score\": null,\n        \"justification\": \"\"\n    },\n    \"_evidence\": {\n        \"QA1\": []\n    }\n}\n\n\
In the json, for each question code ('QA1', ...), give in 'score'";
        assert!(text.starts_with(expected), "{text}");
        assert!(text.ends_with("both for the scores and inside the evidence."));
    }

    #[test]
    fn validates_questions() {
        let input = |scores: Vec<f64>| QuestionInput {
            custom_id: Some(" ".into()),
            dimension: None,
            question: " Q? ".into(),
            options: scores
                .into_iter()
                .map(|score| QualityOption {
                    score,
                    description: Some(" ".into()),
                })
                .collect(),
        };
        let ok = input(vec![1.004, 0.5]).normalized().unwrap();
        assert_eq!(ok.custom_id, None);
        assert_eq!(ok.question, "Q?");
        assert_eq!(ok.options[0].score, 1.0);
        assert_eq!(ok.options[0].description, None);
        assert_eq!(
            input(vec![1.001, 1.0]).normalized(),
            Err(QualityError::DuplicateScores)
        );
        assert_eq!(input(vec![]).normalized(), Err(QualityError::OptionsCount));
        assert_eq!(
            input(vec![1e7]).normalized(),
            Err(QualityError::ScoreOutOfRange)
        );
        assert_eq!(next_question_id(["QA1", "qa7", "Q9"]), "QA8");
    }

    #[test]
    fn reads_scores() {
        let qs = vec![
            question("a", "QA1", &[(1.0, ""), (0.5, ""), (0.0, "")]),
            question("b", "QA2", &[(2.0, ""), (0.0, "")]),
            question("c", "QA3", &[(1.0, ""), (0.0, "")]),
            question("d", "QA4", &[(1.0, ""), (0.0, "")]),
        ];
        let out = json!({
            "QA1": {"score": "0,5", "justification": " Clear aims. "},
            "QA2": {"score": 3, "justification": "Strong."},
            "QA3": 1,
            "_evidence": {"QA1": ["The aims were stated clearly."]}
        });
        let map = out.as_object().unwrap();
        let scores = scores_from_output(map, &qs);
        assert_eq!(scores.len(), 3);
        assert_eq!(
            scores[0].1,
            ScoreAnswer {
                score: Some(0.5),
                justification: Some("Clear aims.".into())
            }
        );
        assert_eq!(
            scores[1].1,
            ScoreAnswer {
                score: None,
                justification: Some(
                    "Score given by the AI is not one of the options: 3. Strong.".into()
                )
            }
        );
        assert_eq!(
            scores[2].1,
            ScoreAnswer {
                score: Some(1.0),
                justification: None
            }
        );
        let ev = question_evidence(map, &qs);
        assert_eq!(ev["a"], vec!["The aims were stated clearly.".to_string()]);
    }

    #[test]
    fn options_sorted_high_to_low() {
        let mut q = question("a", "QA1", &[(0.0, "a"), (1.0, "b"), (0.5, "c")]);
        sort_options(&mut q.options);
        let scores: Vec<f64> = q.options.iter().map(|o| o.score).collect();
        assert_eq!(scores, vec![1.0, 0.5, 0.0]);
        assert_eq!(max_score(&q), 1.0);
    }

    use super::*;

    #[test]
    fn natural_order() {
        let mut ids = vec!["QA10", "QA2", "QA1", "QA02b", "B1"];
        ids.sort_by(|a, b| natural_cmp(a, b));
        assert_eq!(ids, vec!["B1", "QA1", "QA2", "QA02b", "QA10"]);
    }

    #[test]
    fn rounding() {
        assert_eq!(round_score(0.555), 0.56);
        assert_eq!(round_score(1.005), 1.01);
        assert_eq!(round_score(-1.005), -1.01);
        assert_eq!(round_score(0.5), 0.5);
        assert_eq!(round_score(2.0), 2.0);
    }
}
