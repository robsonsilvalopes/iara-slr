//! PRISMA 2020: the flow diagram (new reviews, databases and registers only) computed from the
//! decisions of each phase, with manual adjustments, drawn in SVG like
//! `app/Services/PrismaFlow.php`; and the 42-item checklist with what the project already recorded
//! (`PrismaChecklist.php`).
//!
//! The text of the diagram and the checklist is the same as on the web: it is what goes into the
//! manuscript.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::LazyLock;

use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::php;

/// Numbers that can be adjusted, in the form's order, with the web's label.
pub const ADJUSTABLE: &[(&str, &str)] = &[
    ("registers", "Records identified from registers"),
    ("duplicates", "Duplicate records removed"),
    (
        "automation",
        "Records marked as ineligible by automation tools",
    ),
    ("other_removed", "Records removed for other reasons"),
    ("screened", "Records screened"),
    ("screening_excluded", "Records excluded (screening)"),
    ("sought", "Reports sought for retrieval"),
    ("not_retrieved", "Reports not retrieved"),
    ("assessed", "Reports assessed for eligibility"),
    ("assessed_excluded", "Reports excluded (eligibility)"),
    ("included", "Studies included in review"),
    ("reports_included", "Reports of included studies"),
];

/// Highest number accepted in an adjustment (`max:100000000` on the web).
pub const MAX_ADJUSTMENT: i64 = 100_000_000;
pub const REASONS_TEXT_MAX: usize = 5000;

/// A study as the flow sees it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FlowStudy {
    pub uuid: String,
    /// The search string's database, otherwise the study's source.
    pub database: Option<String>,
    pub duplicates: Option<bool>,
    pub initial: Option<bool>,
    pub final_status: Option<bool>,
    pub has_pdf: bool,
}

/// An exclusion criterion marked in the final selection of a study.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FinalExclusion {
    pub study_uuid: String,
    pub criterion_uuid: String,
    pub custom_id: String,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Database {
    pub name: String,
    pub count: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Reason {
    pub label: String,
    pub count: i64,
}

/// Warnings about what the flow has not decided yet; the interface builds the text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum FlowWarning {
    /// Not yet through the duplicate removal: they count as screened.
    Undeduplicated { count: i64 },
    /// Screened without a decision in the initial selection.
    ScreeningPending { count: i64 },
    /// With a PDF and without a decision in the final selection.
    AssessmentPending { count: i64 },
    /// Included in the initial selection without a PDF or a final decision: "not retrieved".
    NotRetrieved { count: i64 },
    /// Reports with more than one exclusion reason.
    MultipleReasons,
}

/// The diagram's numbers, with the web's keys.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FlowNumbers {
    pub registers: i64,
    pub duplicates: i64,
    pub automation: i64,
    pub other_removed: i64,
    pub screened: i64,
    pub screening_excluded: i64,
    pub sought: i64,
    pub not_retrieved: i64,
    pub assessed: i64,
    pub assessed_excluded: i64,
    pub included: i64,
    pub reports_included: i64,
}

impl FlowNumbers {
    pub fn get(&self, key: &str) -> Option<i64> {
        Some(match key {
            "registers" => self.registers,
            "duplicates" => self.duplicates,
            "automation" => self.automation,
            "other_removed" => self.other_removed,
            "screened" => self.screened,
            "screening_excluded" => self.screening_excluded,
            "sought" => self.sought,
            "not_retrieved" => self.not_retrieved,
            "assessed" => self.assessed,
            "assessed_excluded" => self.assessed_excluded,
            "included" => self.included,
            "reports_included" => self.reports_included,
            _ => return None,
        })
    }

    fn slot(&mut self, key: &str) -> Option<&mut i64> {
        Some(match key {
            "registers" => &mut self.registers,
            "duplicates" => &mut self.duplicates,
            "automation" => &mut self.automation,
            "other_removed" => &mut self.other_removed,
            "screened" => &mut self.screened,
            "screening_excluded" => &mut self.screening_excluded,
            "sought" => &mut self.sought,
            "not_retrieved" => &mut self.not_retrieved,
            "assessed" => &mut self.assessed,
            "assessed_excluded" => &mut self.assessed_excluded,
            "included" => &mut self.included,
            "reports_included" => &mut self.reports_included,
            _ => return None,
        })
    }
}

/// The computed flow and, after `resolve`, with the adjustments.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Flow {
    pub databases: Vec<Database>,
    pub identified: i64,
    pub numbers: FlowNumbers,
    /// The computed numbers, before the adjustments.
    pub computed: FlowNumbers,
    /// Keys adjusted to a value different from the computed one.
    pub adjusted: Vec<String>,
    pub reasons: Vec<Reason>,
    pub reasons_text: String,
    pub warnings: Vec<FlowWarning>,
}

/// The adjustments stored in `project.prisma_flow`, in the web's format: `{"numbers":
/// {"duplicates": 12}, "reasons_text": "..."}`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FlowAdjustments {
    #[serde(default)]
    pub numbers: BTreeMap<String, i64>,
    #[serde(default)]
    pub reasons_text: String,
}

impl FlowAdjustments {
    /// Reads the stored JSON; whatever is not understood is ignored.
    pub fn from_value(value: Option<&Value>) -> Self {
        let Some(value) = value else {
            return Self::default();
        };
        let mut out = Self::default();
        if let Some(numbers) = value.get("numbers").and_then(Value::as_object) {
            for (key, _) in ADJUSTABLE {
                let n = numbers.get(*key).and_then(|v| {
                    v.as_i64()
                        .or_else(|| v.as_f64().map(|f| f as i64))
                        .or_else(|| v.as_str().and_then(|s| php::trim(s).parse().ok()))
                });
                if let Some(n) = n {
                    out.numbers.insert((*key).to_string(), n);
                }
            }
        }
        out.reasons_text = value
            .get("reasons_text")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        out
    }

    /// Only the known keys, between 0 and the maximum, and the trimmed text (`saveFlow`).
    pub fn sanitized(self) -> Result<Self, PrismaError> {
        let mut numbers = BTreeMap::new();
        for (key, value) in self.numbers {
            if !ADJUSTABLE.iter().any(|(k, _)| *k == key) {
                continue;
            }
            if !(0..=MAX_ADJUSTMENT).contains(&value) {
                return Err(PrismaError::NumberOutOfRange);
            }
            numbers.insert(key, value);
        }
        let reasons_text = php::trim(&self.reasons_text).to_string();
        if reasons_text.chars().count() > REASONS_TEXT_MAX {
            return Err(PrismaError::ReasonsTooLong);
        }
        Ok(Self {
            numbers,
            reasons_text,
        })
    }

    pub fn to_value(&self) -> Value {
        json!({ "numbers": self.numbers, "reasons_text": self.reasons_text })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PrismaError {
    #[error("the flow numbers go from 0 to 100,000,000")]
    NumberOutOfRange,
    #[error("the reasons can have at most 5000 characters")]
    ReasonsTooLong,
}

/// The flow numbers computed from the studies (`PrismaFlow::compute`). `exclusions` are the
/// exclusion criteria marked in the final selection.
pub fn compute(studies: &[FlowStudy], exclusions: &[FinalExclusion]) -> Flow {
    // Records per database, in descending order; ties in order of appearance.
    let mut databases: Vec<Database> = Vec::new();
    for s in studies {
        let name = s
            .database
            .as_deref()
            .map(php::trim)
            .filter(|n| !n.is_empty())
            .unwrap_or("Source not specified");
        match databases.iter_mut().find(|d| d.name == name) {
            Some(d) => d.count += 1,
            None => databases.push(Database {
                name: name.to_string(),
                count: 1,
            }),
        }
    }
    databases.sort_by_key(|d| std::cmp::Reverse(d.count));

    let count = |f: &dyn Fn(&FlowStudy) -> bool| studies.iter().filter(|s| f(s)).count() as i64;
    let remaining = |s: &FlowStudy| s.duplicates != Some(false);
    let sought = |s: &FlowStudy| s.initial == Some(true);
    let not_retrieved = |s: &FlowStudy| sought(s) && s.final_status.is_none() && !s.has_pdf;
    let assessed_excluded = |s: &FlowStudy| sought(s) && s.final_status == Some(false);

    let identified = studies.len() as i64;
    let remaining_n = count(&remaining);
    let sought_n = count(&sought);
    let not_retrieved_n = count(&not_retrieved);
    let included = count(&|s| s.final_status == Some(true));
    let numbers = FlowNumbers {
        registers: 0,
        duplicates: identified - remaining_n,
        automation: 0,
        other_removed: 0,
        screened: remaining_n,
        screening_excluded: count(&|s| remaining(s) && s.initial == Some(false)),
        sought: sought_n,
        not_retrieved: not_retrieved_n,
        assessed: sought_n - not_retrieved_n,
        assessed_excluded: count(&assessed_excluded),
        included,
        reports_included: included,
    };

    // Exclusion reasons of the reports: the criteria marked in the final selection.
    let excluded: HashSet<&str> = studies
        .iter()
        .filter(|s| assessed_excluded(s))
        .map(|s| s.uuid.as_str())
        .collect();
    let mut reasons = Vec::new();
    if !excluded.is_empty() {
        let mut per: Vec<(&FinalExclusion, HashSet<&str>)> = Vec::new();
        let mut with_reason: HashSet<&str> = HashSet::new();
        for e in exclusions
            .iter()
            .filter(|e| excluded.contains(e.study_uuid.as_str()))
        {
            with_reason.insert(&e.study_uuid);
            match per
                .iter_mut()
                .find(|(c, _)| c.criterion_uuid == e.criterion_uuid)
            {
                Some((_, set)) => {
                    set.insert(&e.study_uuid);
                }
                None => per.push((e, HashSet::from([e.study_uuid.as_str()]))),
            }
        }
        per.sort_by(|(a, sa), (b, sb)| {
            sb.len()
                .cmp(&sa.len())
                .then_with(|| crate::quality::natural_cmp(&a.custom_id, &b.custom_id))
        });
        for (c, set) in per {
            let code = php::trim(&c.custom_id);
            let label = if code.is_empty() {
                php::trim(&c.text).to_string()
            } else {
                php::trim(&format!("{code}: {}", c.text)).to_string()
            };
            reasons.push(Reason {
                label,
                count: set.len() as i64,
            });
        }
        if with_reason.len() < excluded.len() {
            reasons.push(Reason {
                label: "No reason recorded".into(),
                count: (excluded.len() - with_reason.len()) as i64,
            });
        }
    }

    let mut warnings = Vec::new();
    let undeduplicated = count(&|s| s.duplicates.is_none());
    let screening_pending = count(&|s| remaining(s) && s.initial.is_none());
    let assessment_pending = count(&|s| sought(s) && s.final_status.is_none() && s.has_pdf);
    if undeduplicated > 0 {
        warnings.push(FlowWarning::Undeduplicated {
            count: undeduplicated,
        });
    }
    if screening_pending > 0 {
        warnings.push(FlowWarning::ScreeningPending {
            count: screening_pending,
        });
    }
    if assessment_pending > 0 {
        warnings.push(FlowWarning::AssessmentPending {
            count: assessment_pending,
        });
    }
    if not_retrieved_n > 0 {
        warnings.push(FlowWarning::NotRetrieved {
            count: not_retrieved_n,
        });
    }
    if reasons.iter().map(|r| r.count).sum::<i64>() > numbers.assessed_excluded {
        warnings.push(FlowWarning::MultipleReasons);
    }

    Flow {
        databases,
        identified,
        numbers,
        computed: numbers,
        adjusted: Vec::new(),
        reasons,
        reasons_text: String::new(),
        warnings,
    }
}

/// The computed flow with the project's adjustments (`PrismaFlow::resolve`): derived totals follow
/// the adjusted numbers, unless they were adjusted too.
pub fn resolve(mut flow: Flow, adjustments: &FlowAdjustments) -> Flow {
    flow.computed = flow.numbers;
    flow.adjusted.clear();
    for (key, _) in ADJUSTABLE {
        if let Some(value) = adjustments.numbers.get(*key) {
            if let Some(slot) = flow.numbers.slot(key) {
                *slot = *value;
            }
            if flow.computed.get(key) != Some(*value) {
                flow.adjusted.push((*key).to_string());
            }
        }
    }
    let set = |key: &str| adjustments.numbers.contains_key(key);
    let n = &mut flow.numbers;
    if !set("screened") {
        n.screened =
            (flow.identified + n.registers - n.duplicates - n.automation - n.other_removed).max(0);
    }
    if !set("assessed") {
        n.assessed = (n.sought - n.not_retrieved).max(0);
    }
    if !set("reports_included") {
        n.reports_included = n.included;
    }
    flow.reasons_text = adjustments.reasons_text.clone();
    let custom = parse_reasons(&flow.reasons_text);
    if !custom.is_empty() {
        flow.reasons = custom;
    }
    flow
}

static REASON_LINE: LazyLock<Regex> = LazyLock::new(|| {
    #[allow(clippy::unwrap_used)]
    Regex::new(r"(?is)^(.*?)\s*(?:\(\s*n\s*=\s*(\d+)\s*\)|[:;=-]\s*(\d+))\s*$").unwrap()
});

/// Reasons typed one per line as "Reason: 12" (or "Reason (n = 12)").
pub fn parse_reasons(text: &str) -> Vec<Reason> {
    let mut reasons = Vec::new();
    for line in text.split("\r\n").flat_map(|l| l.split(['\n', '\r'])) {
        let line = php::trim(line);
        if line.is_empty() {
            continue;
        }
        match REASON_LINE.captures(line) {
            Some(m) => {
                let digits = m
                    .get(2)
                    .or_else(|| m.get(3))
                    .map(|d| d.as_str())
                    .unwrap_or("0");
                reasons.push(Reason {
                    label: php::trim(m.get(1).map(|l| l.as_str()).unwrap_or("")).to_string(),
                    count: digits.parse().unwrap_or(i64::MAX),
                });
            }
            None => reasons.push(Reason {
                label: line.to_string(),
                count: 0,
            }),
        }
    }
    reasons
}

// ---------------------------------------------------------------------------------- SVG

const WIDTH: i64 = 1060;
const LEFT_X: i64 = 80;
const RIGHT_X: i64 = 600;
const BOX_W: i64 = 440;
const LINE_H: i64 = 18;
const PAD: i64 = 12;
const GAP: i64 = 36;
const FONT: i64 = 13;

/// `number_format($v, 0, '.', ',')`.
pub fn thousands(value: i64) -> String {
    let digits = value.unsigned_abs().to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    if value < 0 {
        format!("-{out}")
    } else {
        out
    }
}

struct Line {
    text: String,
    indent: i64,
}

struct Row {
    phase: &'static str,
    left: Vec<String>,
    right: Option<Vec<String>>,
}

/// The diagram as an SVG document (white background, PRISMA 2020 layout).
pub fn svg(flow: &Flow, title: &str) -> String {
    let n = &flow.numbers;
    let f = |v: i64| thousands(v);

    let mut identified = vec![
        "Records identified from*:".to_string(),
        format!("Databases (n = {})", f(flow.identified)),
    ];
    for db in &flow.databases {
        identified.push(format!("    {} (n = {})", db.name, f(db.count)));
    }
    identified.push(format!("Registers (n = {})", f(n.registers)));

    let mut reasons = vec!["Reports excluded:".to_string()];
    if flow.reasons.is_empty() {
        reasons.push(format!("    (n = {})", f(n.assessed_excluded)));
    } else {
        for r in &flow.reasons {
            reasons.push(format!("    {} (n = {})", r.label, f(r.count)));
        }
    }

    let rows = vec![
        Row {
            phase: "Identification",
            left: identified,
            right: Some(vec![
                "Records removed before screening:".into(),
                format!("    Duplicate records removed (n = {})", f(n.duplicates)),
                format!(
                    "    Records marked as ineligible by automation tools (n = {})",
                    f(n.automation)
                ),
                format!(
                    "    Records removed for other reasons (n = {})",
                    f(n.other_removed)
                ),
            ]),
        },
        Row {
            phase: "Screening",
            left: vec![
                "Records screened".into(),
                format!("(n = {})", f(n.screened)),
            ],
            right: Some(vec![
                "Records excluded**".into(),
                format!("(n = {})", f(n.screening_excluded)),
            ]),
        },
        Row {
            phase: "Screening",
            left: vec![
                "Reports sought for retrieval".into(),
                format!("(n = {})", f(n.sought)),
            ],
            right: Some(vec![
                "Reports not retrieved".into(),
                format!("(n = {})", f(n.not_retrieved)),
            ]),
        },
        Row {
            phase: "Screening",
            left: vec![
                "Reports assessed for eligibility".into(),
                format!("(n = {})", f(n.assessed)),
            ],
            right: Some(reasons),
        },
        Row {
            phase: "Included",
            left: vec![
                "Studies included in review".into(),
                format!("(n = {})", f(n.included)),
                "Reports of included studies".into(),
                format!("(n = {})", f(n.reports_included)),
            ],
            right: None,
        },
    ];

    let mut out: Vec<String> = Vec::new();
    let mut y: i64 = 20;
    if !title.is_empty() {
        out.push(text(
            (WIDTH / 2) as f64,
            (y + 6) as f64,
            title,
            "middle",
            15,
            true,
            "#111",
        ));
        y += 24;
    }

    out.push(format!(
        r##"<rect x="{LEFT_X}" y="{y}" width="{}" height="34" rx="6" fill="#fbe5a3" stroke="#c9a227"/>"##,
        RIGHT_X + BOX_W - LEFT_X
    ));
    out.push(text(
        (LEFT_X + RIGHT_X + BOX_W) as f64 / 2.0,
        (y + 22) as f64,
        "Identification of studies via databases and registers",
        "middle",
        14,
        true,
        "#111",
    ));
    y += 34 + 24;

    let mut spans: Vec<(&str, i64, i64)> = Vec::new();
    let mut prev_left_bottom: Option<i64> = None;
    for row in &rows {
        let left = wrap_lines(&row.left);
        let right = row.right.as_ref().map(|r| wrap_lines(r));
        let left_h = left.len() as i64 * LINE_H + 2 * PAD;
        let right_h = right
            .as_ref()
            .map_or(0, |r| r.len() as i64 * LINE_H + 2 * PAD);
        let h = left_h.max(right_h);

        let mid = (LEFT_X + BOX_W / 2) as f64;
        if let Some(bottom) = prev_left_bottom {
            out.push(arrow(mid, bottom as f64, mid, y as f64));
        }
        out.push(draw_box(LEFT_X, y, BOX_W, h, &left));
        if let Some(right) = &right {
            out.push(draw_box(RIGHT_X, y, BOX_W, h, right));
            let cy = y as f64 + h as f64 / 2.0;
            out.push(arrow((LEFT_X + BOX_W) as f64, cy, RIGHT_X as f64, cy));
        }

        match spans.iter_mut().find(|(p, _, _)| *p == row.phase) {
            Some(span) => span.2 = y + h,
            None => spans.push((row.phase, y, y + h)),
        }
        prev_left_bottom = Some(y + h);
        y += h + GAP;
    }

    for (phase, top, bottom) in &spans {
        let h = bottom - top;
        out.push(format!(
            r##"<rect x="14" y="{top}" width="44" height="{h}" rx="6" fill="#a8c6e8" stroke="#5b87b8"/>"##
        ));
        // PHP's `%d` truncates the half.
        let cy = (*top as f64 + h as f64 / 2.0) as i64;
        out.push(format!(
            r##"<g transform="translate(36 {cy}) rotate(-90)"><text x="0" y="5" text-anchor="middle" font-family="Arial, Helvetica, sans-serif" font-size="14" font-weight="bold" fill="#1f2d3d">{}</text></g>"##,
            esc(phase)
        ));
    }

    y += 4;
    for note in [
        "*Number of records identified from each database or register searched.",
        "**Records excluded by a human or by automation tools in the screening of titles and abstracts.",
        "Source: Page MJ, et al. The PRISMA 2020 statement. BMJ 2021;372:n71. doi: 10.1136/bmj.n71",
    ] {
        out.push(text(
            LEFT_X as f64,
            y as f64,
            note,
            "start",
            11,
            false,
            "#555",
        ));
        y += 16;
    }
    let height = y + 10;

    format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="{WIDTH}" height="{height}" viewBox="0 0 {WIDTH} {height}" role="img" aria-label="PRISMA 2020 flow diagram"><rect width="100%" height="100%" fill="#ffffff"/>{}</svg>"##,
        out.concat()
    )
}

/// Wraps each line to the width of the box, keeping the indentation of indented lines.
fn wrap_lines(lines: &[String]) -> Vec<Line> {
    let max = ((BOX_W - 2 * PAD) as f64 / (FONT as f64 * 0.52)).floor() as usize;
    let mut wrapped = Vec::new();
    for line in lines {
        let indent: usize = line.chars().take_while(|c| c.is_whitespace()).count();
        let chunks = wrap(php::trim(line), max.saturating_sub(indent).max(1));
        for (i, chunk) in chunks.into_iter().enumerate() {
            let px = match (indent > 0, i == 0) {
                (true, true) => 14,
                (true, false) => 26,
                (false, true) => 0,
                (false, false) => 12,
            };
            wrapped.push(Line {
                text: chunk,
                indent: px,
            });
        }
    }
    wrapped
}

/// Wraps by characters (not bytes), splitting words longer than the width.
fn wrap(text: &str, width: usize) -> Vec<String> {
    let mut lines = Vec::new();
    let mut current = String::new();
    for word in text.split_whitespace() {
        let mut word: Vec<char> = word.chars().collect();
        while word.len() > width {
            if !current.is_empty() {
                lines.push(std::mem::take(&mut current));
            }
            lines.push(word[..width].iter().collect());
            word = word[width..].to_vec();
        }
        let word: String = word.into_iter().collect();
        let candidate = if current.is_empty() {
            word.clone()
        } else {
            format!("{current} {word}")
        };
        if candidate.chars().count() > width && !current.is_empty() {
            lines.push(std::mem::replace(&mut current, word));
        } else {
            current = candidate;
        }
    }
    if !current.is_empty() || lines.is_empty() {
        lines.push(current);
    }
    lines
}

fn draw_box(x: i64, y: i64, w: i64, h: i64, lines: &[Line]) -> String {
    let mut svg = format!(
        r##"<rect x="{x}" y="{y}" width="{w}" height="{h}" rx="4" fill="#ffffff" stroke="#333" stroke-width="1.2"/>"##
    );
    let free = (h - 2 * PAD - lines.len() as i64 * LINE_H) as f64 / 2.0;
    let text_top = y + PAD + free.round() as i64 + 13;
    for (i, line) in lines.iter().enumerate() {
        svg.push_str(&text(
            (x + PAD + line.indent) as f64,
            (text_top + i as i64 * LINE_H) as f64,
            &line.text,
            "start",
            FONT,
            false,
            "#111",
        ));
    }
    svg
}

/// Arrow with its head drawn as a triangle (not every SVG tool draws markers).
fn arrow(x1: f64, y1: f64, x2: f64, y2: f64) -> String {
    let angle = (y2 - y1).atan2(x2 - x1);
    let len = 10.0;
    let spread = 0.45;
    let p1 = (
        x2 - len * (angle - spread).cos(),
        y2 - len * (angle - spread).sin(),
    );
    let p2 = (
        x2 - len * (angle + spread).cos(),
        y2 - len * (angle + spread).sin(),
    );
    let shaft = (
        x2 - (len - 2.0) * angle.cos(),
        y2 - (len - 2.0) * angle.sin(),
    );
    format!(
        r##"<line x1="{}" y1="{}" x2="{}" y2="{}" stroke="#333" stroke-width="1.4"/><polygon points="{},{} {},{} {},{}" fill="#333"/>"##,
        f1(x1),
        f1(y1),
        f1(shaft.0),
        f1(shaft.1),
        f1(x2),
        f1(y2),
        f1(p1.0),
        f1(p1.1),
        f1(p2.0),
        f1(p2.1)
    )
}

/// PHP's `sprintf('%.1f')` (half away from zero).
fn f1(v: f64) -> String {
    let s = format!("{:.1}", (v * 10.0).round() / 10.0);
    if s == "-0.0" {
        "0.0".into()
    } else {
        s
    }
}

fn text(x: f64, y: f64, content: &str, anchor: &str, size: i64, bold: bool, color: &str) -> String {
    format!(
        r#"<text x="{}" y="{}" text-anchor="{anchor}" font-family="Arial, Helvetica, sans-serif" font-size="{size}"{} fill="{color}">{}</text>"#,
        f1(x),
        f1(y),
        if bold { r#" font-weight="bold""# } else { "" },
        esc(content)
    )
}

/// `htmlspecialchars(ENT_QUOTES | ENT_XML1)`.
fn esc(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            c => out.push(c),
        }
    }
    out
}

// ---------------------------------------------------------------------------- Checklist

/// State of an item: reported, not applicable, not reported yet.
pub const STATUSES: &[(&str, &str)] = &[
    ("reported", "Reported"),
    ("not_applicable", "Not applicable"),
    ("not_reported", "Not reported yet"),
];

pub const LOCATION_MAX: usize = 500;
pub const NOTES_MAX: usize = 5000;

/// `[id, section, topic, text]` (Page MJ, et al. BMJ 2021;372:n71, CC BY 4.0).
pub const ITEMS: &[(&str, &str, &str, &str)] = &[
    ("1", "TITLE", "Title", "Identify the report as a systematic review."),
    ("2", "ABSTRACT", "Abstract", "See the PRISMA 2020 for Abstracts checklist."),
    ("3", "INTRODUCTION", "Rationale", "Describe the rationale for the review in the context of existing knowledge."),
    ("4", "INTRODUCTION", "Objectives", "Provide an explicit statement of the objective(s) or question(s) the review addresses."),
    ("5", "METHODS", "Eligibility criteria", "Specify the inclusion and exclusion criteria for the review and how studies were grouped for the syntheses."),
    ("6", "METHODS", "Information sources", "Specify all databases, registers, websites, organisations, reference lists and other sources searched or consulted to identify studies. Specify the date when each source was last searched or consulted."),
    ("7", "METHODS", "Search strategy", "Present the full search strategies for all databases, registers and websites, including any filters and limits used."),
    ("8", "METHODS", "Selection process", "Specify the methods used to decide whether a study met the inclusion criteria of the review, including how many reviewers screened each record and each report retrieved, whether they worked independently, and if applicable, details of automation tools used in the process."),
    ("9", "METHODS", "Data collection process", "Specify the methods used to collect data from reports, including how many reviewers collected data from each report, whether they worked independently, any processes for obtaining or confirming data from study investigators, and if applicable, details of automation tools used in the process."),
    ("10a", "METHODS", "Data items", "List and define all outcomes for which data were sought. Specify whether all results that were compatible with each outcome domain in each study were sought (e.g. for all measures, time points, analyses), and if not, the methods used to decide which results to collect."),
    ("10b", "METHODS", "Data items", "List and define all other variables for which data were sought (e.g. participant and intervention characteristics, funding sources). Describe any assumptions made about any missing or unclear information."),
    ("11", "METHODS", "Study risk of bias assessment", "Specify the methods used to assess risk of bias in the included studies, including details of the tool(s) used, how many reviewers assessed each study and whether they worked independently, and if applicable, details of automation tools used in the process."),
    ("12", "METHODS", "Effect measures", "Specify for each outcome the effect measure(s) (e.g. risk ratio, mean difference) used in the synthesis or presentation of results."),
    ("13a", "METHODS", "Synthesis methods", "Describe the processes used to decide which studies were eligible for each synthesis (e.g. tabulating the study intervention characteristics and comparing against the planned groups for each synthesis (item #5))."),
    ("13b", "METHODS", "Synthesis methods", "Describe any methods required to prepare the data for presentation or synthesis, such as handling of missing summary statistics, or data conversions."),
    ("13c", "METHODS", "Synthesis methods", "Describe any methods used to tabulate or visually display results of individual studies and syntheses."),
    ("13d", "METHODS", "Synthesis methods", "Describe any methods used to synthesize results and provide a rationale for the choice(s). If meta-analysis was performed, describe the model(s), method(s) to identify the presence and extent of statistical heterogeneity, and software package(s) used."),
    ("13e", "METHODS", "Synthesis methods", "Describe any methods used to explore possible causes of heterogeneity among study results (e.g. subgroup analysis, meta-regression)."),
    ("13f", "METHODS", "Synthesis methods", "Describe any sensitivity analyses conducted to assess robustness of the synthesized results."),
    ("14", "METHODS", "Reporting bias assessment", "Describe any methods used to assess risk of bias due to missing results in a synthesis (arising from reporting biases)."),
    ("15", "METHODS", "Certainty assessment", "Describe any methods used to assess certainty (or confidence) in the body of evidence for an outcome."),
    ("16a", "RESULTS", "Study selection", "Describe the results of the search and selection process, from the number of records identified in the search to the number of studies included in the review, ideally using a flow diagram."),
    ("16b", "RESULTS", "Study selection", "Cite studies that might appear to meet the inclusion criteria, but which were excluded, and explain why they were excluded."),
    ("17", "RESULTS", "Study characteristics", "Cite each included study and present its characteristics."),
    ("18", "RESULTS", "Risk of bias in studies", "Present assessments of risk of bias for each included study."),
    ("19", "RESULTS", "Results of individual studies", "For all outcomes, present, for each study: (a) summary statistics for each group (where appropriate) and (b) an effect estimate and its precision (e.g. confidence/credible interval), ideally using structured tables or plots."),
    ("20a", "RESULTS", "Results of syntheses", "For each synthesis, briefly summarise the characteristics and risk of bias among contributing studies."),
    ("20b", "RESULTS", "Results of syntheses", "Present results of all statistical syntheses conducted. If meta-analysis was done, present for each the summary estimate and its precision (e.g. confidence/credible interval) and measures of statistical heterogeneity. If comparing groups, describe the direction of the effect."),
    ("20c", "RESULTS", "Results of syntheses", "Present results of all investigations of possible causes of heterogeneity among study results."),
    ("20d", "RESULTS", "Results of syntheses", "Present results of all sensitivity analyses conducted to assess the robustness of the synthesized results."),
    ("21", "RESULTS", "Reporting biases", "Present assessments of risk of bias due to missing results (arising from reporting biases) for each synthesis assessed."),
    ("22", "RESULTS", "Certainty of evidence", "Present assessments of certainty (or confidence) in the body of evidence for each outcome assessed."),
    ("23a", "DISCUSSION", "Discussion", "Provide a general interpretation of the results in the context of other evidence."),
    ("23b", "DISCUSSION", "Discussion", "Discuss any limitations of the evidence included in the review."),
    ("23c", "DISCUSSION", "Discussion", "Discuss any limitations of the review processes used."),
    ("23d", "DISCUSSION", "Discussion", "Discuss implications of the results for practice, policy, and future research."),
    ("24a", "OTHER INFORMATION", "Registration and protocol", "Provide registration information for the review, including register name and registration number, or state that the review was not registered."),
    ("24b", "OTHER INFORMATION", "Registration and protocol", "Indicate where the review protocol can be accessed, or state that a protocol was not prepared."),
    ("24c", "OTHER INFORMATION", "Registration and protocol", "Describe and explain any amendments to information provided at registration or in the protocol."),
    ("25", "OTHER INFORMATION", "Support", "Describe sources of financial or non-financial support for the review, and the role of the funders or sponsors in the review."),
    ("26", "OTHER INFORMATION", "Competing interests", "Declare any competing interests of review authors."),
    ("27", "OTHER INFORMATION", "Availability of data, code and other materials", "Report which of the following are publicly available and where they can be found: template data collection forms; data extracted from included studies; data used for all analyses; analytic code; any other materials used in the review."),
];

pub const CITATION: &str = "From: Page MJ, McKenzie JE, Bossuyt PM, et al. The PRISMA 2020 statement: an updated guideline for reporting systematic reviews. BMJ 2021;372:n71. doi: 10.1136/bmj.n71. Licensed under CC BY 4.0.";

/// The answer to an item, as in `project.prisma_checklist` (`{"4": {"status": ..}}`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Answer {
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub location: String,
    #[serde(default)]
    pub notes: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChecklistRow {
    pub id: &'static str,
    pub section: &'static str,
    pub topic: &'static str,
    pub text: &'static str,
    pub show_topic: bool,
    pub status: String,
    pub location: String,
    pub notes: String,
    /// What the project recorded for the item ("Recorded in the tool").
    pub suggestion: Option<String>,
}

/// Reads the stored answers; whatever is not understood is ignored.
pub fn answers_from(value: Option<&Value>) -> HashMap<String, Answer> {
    value
        .and_then(Value::as_object)
        .map(|o| {
            o.iter()
                .filter_map(|(k, v)| {
                    let text = |key: &str| {
                        v.get(key)
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_string()
                    };
                    v.is_object().then(|| {
                        (
                            k.clone(),
                            Answer {
                                status: text("status"),
                                location: text("location"),
                                notes: text("notes"),
                            },
                        )
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The items with the answers and the suggestions.
pub fn rows(
    answers: &HashMap<String, Answer>,
    suggestions: &HashMap<&'static str, String>,
) -> Vec<ChecklistRow> {
    let mut previous = None;
    ITEMS
        .iter()
        .map(|(id, section, topic, text)| {
            let answer = answers.get(*id).cloned().unwrap_or_default();
            let row = ChecklistRow {
                id,
                section,
                topic,
                text,
                show_topic: previous != Some(*topic),
                status: answer.status,
                location: answer.location,
                notes: answer.notes,
                suggestion: suggestions.get(id).cloned(),
            };
            previous = Some(*topic);
            row
        })
        .collect()
}

/// Only the known items and fields, trimmed and within the maximum size (`sanitize`).
pub fn sanitize(input: &HashMap<String, Answer>) -> BTreeMap<String, Answer> {
    let mut clean = BTreeMap::new();
    for (id, _, _, _) in ITEMS {
        let Some(answer) = input.get(*id) else {
            continue;
        };
        let status = if STATUSES.iter().any(|(s, _)| *s == answer.status) {
            answer.status.clone()
        } else {
            String::new()
        };
        let cut = |s: &str, max: usize| php::trim(s).chars().take(max).collect::<String>();
        let location = cut(&answer.location, LOCATION_MAX);
        let notes = cut(&answer.notes, NOTES_MAX);
        if !status.is_empty() || !location.is_empty() || !notes.is_empty() {
            clean.insert(
                (*id).to_string(),
                Answer {
                    status,
                    location,
                    notes,
                },
            );
        }
    }
    clean
}

/// Answered items (reported or not applicable): the step is done when all are.
pub fn answered(answers: &HashMap<String, Answer>) -> usize {
    ITEMS
        .iter()
        .filter(|(id, ..)| {
            answers
                .get(*id)
                .is_some_and(|a| a.status == "reported" || a.status == "not_applicable")
        })
        .count()
}

/// A screening, extraction, or assessment, to describe who decided.
#[derive(Debug, Clone, PartialEq)]
pub struct RunLine {
    pub name: String,
    pub kind: crate::screening::ScreeningKind,
    pub reviewer: Option<String>,
    pub model: Option<String>,
    pub template: Option<String>,
    pub reasoning_effort: Option<String>,
    pub temperature: Option<f64>,
    pub date: Option<String>,
}

impl RunLine {
    /// Who did it: the person, or the model, the provider, and the template.
    pub fn who(&self, with_temperature: bool) -> String {
        use crate::screening::ScreeningKind;
        if self.kind == ScreeningKind::Human {
            return format!(
                "human reviewer{}",
                self.reviewer
                    .as_deref()
                    .map(|r| format!(" ({r})"))
                    .unwrap_or_default()
            );
        }
        let mut s = format!(
            "automation: large language model {}{}",
            self.model
                .as_deref()
                .filter(|m| !m.is_empty())
                .unwrap_or("not recorded"),
            if self.kind == ScreeningKind::Ollama {
                " run locally (Ollama)"
            } else {
                " via OpenRouter"
            }
        );
        if let Some(t) = &self.template {
            s.push_str(&format!(", prompt template \"{t}\""));
        }
        if with_temperature {
            if let Some(t) = self.temperature {
                s.push_str(&format!(", temperature {}", t));
            }
        } else if let Some(e) = self.reasoning_effort.as_deref().filter(|e| !e.is_empty()) {
            s.push_str(&format!(", reasoning effort {e}"));
        }
        s
    }

    fn describe(&self, phase: &str) -> String {
        format!(
            "{phase} \"{}\"{}: {}",
            self.name,
            self.date
                .as_deref()
                .map(|d| format!(" ({})", d.get(..10).unwrap_or(d)))
                .unwrap_or_default(),
            self.who(false)
        )
    }
}

/// A search source: the database, whether it was searched through the API, the imported records.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceLine {
    pub database: String,
    pub api: bool,
    /// (records, date of the last import).
    pub imported: Option<(i64, String)>,
    pub string: String,
}

/// The quality assessment for the report and the checklist (`QualityReport::for`).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QualityReport {
    pub questions: Vec<QualityReportQuestion>,
    pub max_total: f64,
    pub assessments: Vec<QualityReportRun>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QualityReportQuestion {
    pub uuid: String,
    pub custom_id: String,
    pub dimension: Option<String>,
    pub question: String,
    /// (formatted score, description).
    pub options: Vec<(String, Option<String>)>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QualityReportRun {
    pub name: String,
    pub kind: crate::screening::ScreeningKind,
    pub model: Option<String>,
    pub template: Option<String>,
    pub reviewer: Option<String>,
    pub date: Option<String>,
    pub who: String,
    pub studies: Vec<QualityReportStudy>,
    pub assessed: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QualityReportStudy {
    pub custom_id: String,
    pub name: String,
    /// Score per question, in the order of the questions.
    pub scores: Vec<Option<f64>>,
    pub assessed: bool,
    pub total: f64,
}

/// What the project recorded, for the checklist suggestions.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ChecklistContext {
    pub objective: Option<String>,
    /// (code, text).
    pub research_questions: Vec<(String, String)>,
    pub framework_text: String,
    /// (label, description) of the filled-in elements that apply.
    pub framework_elements: Vec<(String, String)>,
    pub inclusion: Vec<(String, String)>,
    pub exclusion: Vec<(String, String)>,
    pub research_time_interval: Option<String>,
    pub type_of_publication: Option<String>,
    pub area: Option<String>,
    pub sources: Vec<SourceLine>,
    pub initial_screenings: Vec<RunLine>,
    pub final_screenings: Vec<RunLine>,
    pub calibration: Vec<String>,
    pub extractions: Vec<RunLine>,
    pub quality: Option<QualityReport>,
}

fn filled(v: &Option<String>) -> Option<&str> {
    v.as_deref().map(php::trim).filter(|s| !s.is_empty())
}

fn rq_code(code: &str, i: usize) -> String {
    if code.is_empty() {
        format!("RQ{}", i + 1)
    } else {
        code.to_string()
    }
}

/// What the tool recorded for the items it documents (`suggestions`).
pub fn suggestions(ctx: &ChecklistContext, flow: &Flow) -> HashMap<&'static str, String> {
    let mut s = HashMap::new();

    // 4. Objectives
    let mut lines = Vec::new();
    if let Some(o) = filled(&ctx.objective) {
        lines.push(format!("Objective: {o}"));
    }
    for (i, (code, text)) in ctx.research_questions.iter().enumerate() {
        lines.push(format!("{}: {}", rq_code(code, i), php::trim(text)));
    }
    if !ctx.framework_text.is_empty() {
        lines.push(ctx.framework_text.clone());
    }
    if !lines.is_empty() {
        s.insert("4", lines.join("\n"));
    }

    // 5. Eligibility criteria
    let mut lines = Vec::new();
    let criterion = |kind: &str, code: &str, text: &str| {
        format!(
            "{kind} {}{}",
            if code.is_empty() {
                String::new()
            } else {
                format!("{code}: ")
            },
            php::trim(text)
        )
    };
    for (code, text) in &ctx.inclusion {
        lines.push(criterion("Inclusion", code, text));
    }
    for (code, text) in &ctx.exclusion {
        lines.push(criterion("Exclusion", code, text));
    }
    if let Some(v) = filled(&ctx.research_time_interval) {
        lines.push(format!("Time interval: {v}"));
    }
    if let Some(v) = filled(&ctx.type_of_publication) {
        lines.push(format!("Publication type: {v}"));
    }
    if let Some(v) = filled(&ctx.area) {
        lines.push(format!("Area: {v}"));
    }
    for (label, description) in &ctx.framework_elements {
        lines.push(format!("{label}: {}", php::trim(description)));
    }
    if !lines.is_empty() {
        s.insert("5", lines.join("\n"));
    }

    // 6. Sources, with the import dates; 7. Search strategy
    if !ctx.sources.is_empty() {
        let mut lines: Vec<String> = ctx
            .sources
            .iter()
            .map(|src| {
                format!(
                    "{}{}{}",
                    src.database,
                    if src.api {
                        " (searched through its API)"
                    } else {
                        ""
                    },
                    match &src.imported {
                        Some((total, last)) => format!(
                            ": {total} records imported on {}",
                            last.get(..10).unwrap_or(last)
                        ),
                        None => ": no records imported yet".into(),
                    }
                )
            })
            .collect();
        lines.push("Note: the import date is when the records entered the tool; state the date each source was last searched.".into());
        s.insert("6", lines.join("\n"));
        s.insert(
            "7",
            ctx.sources
                .iter()
                .map(|src| format!("{}:\n{}", src.database, php::trim(&src.string)))
                .collect::<Vec<_>>()
                .join("\n\n"),
        );
    }

    // 8. Selection process; 9. Data collection
    let mut selection: Vec<String> = ctx
        .initial_screenings
        .iter()
        .map(|r| r.describe("Title and abstract screening"))
        .chain(
            ctx.final_screenings
                .iter()
                .map(|r| r.describe("Full-text screening")),
        )
        .collect();
    selection.extend(ctx.calibration.iter().cloned());
    if !selection.is_empty() {
        s.insert("8", selection.join("\n"));
    }
    let collection: Vec<String> = ctx
        .extractions
        .iter()
        .map(|r| r.describe("Data extraction"))
        .collect();
    if !collection.is_empty() {
        s.insert("9", collection.join("\n"));
    }

    // 10a. Data items: the research questions that the extraction answers
    if !ctx.research_questions.is_empty() && !ctx.extractions.is_empty() {
        let rqs: Vec<String> = ctx
            .research_questions
            .iter()
            .enumerate()
            .map(|(i, (code, text))| format!("{}: {}", rq_code(code, i), php::trim(text)))
            .collect();
        s.insert(
            "10a",
            format!(
                "Data extracted to answer the research questions:\n{}",
                rqs.join("\n")
            ),
        );
    }

    // 11 and 18: the quality assessment
    if let Some(q) = ctx.quality.as_ref().filter(|q| !q.questions.is_empty()) {
        let max = crate::quality::format_score(q.max_total);
        let mut lines = vec![format!(
            "Quality assessment of the included studies with {} questions (maximum total score {max}):",
            q.questions.len()
        )];
        for question in &q.questions {
            let options: Vec<String> = question
                .options
                .iter()
                .map(|(label, d)| match d.as_deref().filter(|d| !d.is_empty()) {
                    Some(d) => format!("{label} = {d}"),
                    None => label.clone(),
                })
                .collect();
            lines.push(format!(
                "{}{}: {} Scores: {}.",
                question.custom_id,
                question
                    .dimension
                    .as_deref()
                    .filter(|d| !d.is_empty())
                    .map(|d| format!(" [{d}]"))
                    .unwrap_or_default(),
                question.question,
                options.join("; ")
            ));
        }
        for a in &q.assessments {
            lines.push(format!(
                "Quality assessment \"{}\"{}: {}",
                a.name,
                a.date
                    .as_deref()
                    .map(|d| format!(" ({d})"))
                    .unwrap_or_default(),
                a.who
            ));
        }
        if q.assessments.len() > 1 {
            lines.push("State whether the assessments were done independently and how disagreements were resolved.".into());
        }
        s.insert("11", lines.join("\n"));

        let mut results = Vec::new();
        for a in &q.assessments {
            let assessed: Vec<&QualityReportStudy> =
                a.studies.iter().filter(|st| st.assessed).collect();
            if assessed.is_empty() {
                continue;
            }
            results.push(format!(
                "Quality assessment \"{}\" ({} of {} studies, maximum {max}):",
                a.name,
                assessed.len(),
                a.studies.len()
            ));
            for st in assessed {
                let parts: Vec<String> = q
                    .questions
                    .iter()
                    .zip(&st.scores)
                    .map(|(question, score)| {
                        format!("{} {}", question.custom_id, score_text(*score))
                    })
                    .collect();
                results.push(format!(
                    "{}: {} ({})",
                    if st.custom_id.is_empty() {
                        "-"
                    } else {
                        &st.custom_id
                    },
                    crate::quality::format_score(st.total),
                    parts.join(", ")
                ));
            }
        }
        if !results.is_empty() {
            results.push("The scores per study can be downloaded from each assessment (Download Excel) on the Quality Assessment page.".into());
            s.insert("18", results.join("\n"));
        }
    }

    // 16a / 16b. Study selection
    let n = &flow.numbers;
    let dbs: Vec<String> = flow
        .databases
        .iter()
        .map(|d| format!("{} {}", d.name, d.count))
        .collect();
    s.insert(
        "16a",
        [
            format!(
                "Records identified: {} ({})",
                flow.identified,
                dbs.join("; ")
            ),
            format!("Duplicates removed: {}", n.duplicates),
            format!(
                "Records screened: {}; excluded: {}",
                n.screened, n.screening_excluded
            ),
            format!(
                "Reports sought: {}; not retrieved: {}",
                n.sought, n.not_retrieved
            ),
            format!(
                "Reports assessed: {}; excluded: {}",
                n.assessed, n.assessed_excluded
            ),
            format!("Studies included: {}", n.included),
            "See the PRISMA 2020 flow diagram (PRISMA page of the project).".into(),
        ]
        .join("\n"),
    );
    if !flow.reasons.is_empty() {
        let reasons: Vec<String> = flow
            .reasons
            .iter()
            .map(|r| format!("{}: {}", r.label, r.count))
            .collect();
        s.insert(
            "16b",
            format!("Reasons for excluding reports:\n{}", reasons.join("\n")),
        );
    }

    // 17. Study characteristics
    if n.included > 0 {
        s.insert(
            "17",
            format!(
                "{} studies included. Their list (title, DOI, abstract, link) can be exported from the Final Selection page (Download XLS).",
                n.included
            ),
        );
    }
    s
}

/// A score, or "-" without a score.
pub fn score_text(score: Option<f64>) -> String {
    score.map_or_else(|| "-".into(), crate::quality::format_score)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn study(
        uuid: &str,
        db: &str,
        dup: Option<bool>,
        ini: Option<bool>,
        fin: Option<bool>,
        pdf: bool,
    ) -> FlowStudy {
        FlowStudy {
            uuid: uuid.into(),
            database: Some(db.into()),
            duplicates: dup,
            initial: ini,
            final_status: fin,
            has_pdf: pdf,
        }
    }

    fn sample() -> Vec<FlowStudy> {
        vec![
            study("a", "Scopus", Some(true), Some(true), Some(true), true),
            study("b", "Scopus", Some(true), Some(true), Some(false), true),
            study("c", "IEEE", Some(true), Some(true), Some(false), true),
            study("d", "IEEE", Some(false), None, None, false),
            study("e", "Scopus", Some(true), Some(false), None, false),
            study("f", "", Some(true), Some(true), None, false),
            study("g", "Scopus", None, None, None, false),
        ]
    }

    #[test]
    fn computes_the_flow_numbers() {
        let ex = vec![
            FinalExclusion {
                study_uuid: "b".into(),
                criterion_uuid: "ec2".into(),
                custom_id: "EC2".into(),
                text: "Not empirical".into(),
            },
            FinalExclusion {
                study_uuid: "b".into(),
                criterion_uuid: "ec1".into(),
                custom_id: "EC1".into(),
                text: "Out of scope".into(),
            },
        ];
        let flow = compute(&sample(), &ex);
        assert_eq!(flow.identified, 7);
        assert_eq!(
            flow.databases,
            vec![
                Database {
                    name: "Scopus".into(),
                    count: 4
                },
                Database {
                    name: "IEEE".into(),
                    count: 2
                },
                Database {
                    name: "Source not specified".into(),
                    count: 1
                },
            ]
        );
        let n = flow.numbers;
        assert_eq!(n.duplicates, 1);
        assert_eq!(n.screened, 6);
        assert_eq!(n.screening_excluded, 1);
        assert_eq!(n.sought, 4);
        assert_eq!(n.not_retrieved, 1);
        assert_eq!(n.assessed, 3);
        assert_eq!(n.assessed_excluded, 2);
        assert_eq!(n.included, 1);
        // Tie in the count: natural order of the code; "c" has no reason.
        assert_eq!(
            flow.reasons,
            vec![
                Reason {
                    label: "EC1: Out of scope".into(),
                    count: 1
                },
                Reason {
                    label: "EC2: Not empirical".into(),
                    count: 1
                },
                Reason {
                    label: "No reason recorded".into(),
                    count: 1
                },
            ]
        );
        assert!(flow
            .warnings
            .contains(&FlowWarning::Undeduplicated { count: 1 }));
        assert!(flow
            .warnings
            .contains(&FlowWarning::ScreeningPending { count: 1 }));
        assert!(flow
            .warnings
            .contains(&FlowWarning::NotRetrieved { count: 1 }));
        assert!(flow.warnings.contains(&FlowWarning::MultipleReasons));
    }

    #[test]
    fn adjustments_recompute_the_derived_totals() {
        let flow = compute(&sample(), &[]);
        let adj = FlowAdjustments {
            numbers: BTreeMap::from([("duplicates".into(), 3), ("not_retrieved".into(), 0)]),
            reasons_text: "Wrong population: 2\nNo full text (n = 1)\nOther".into(),
        };
        let flow = resolve(flow, &adj);
        assert_eq!(flow.numbers.duplicates, 3);
        assert_eq!(flow.numbers.screened, 4);
        assert_eq!(flow.numbers.assessed, 4);
        assert_eq!(flow.adjusted, vec!["duplicates", "not_retrieved"]);
        assert_eq!(flow.computed.duplicates, 1);
        assert_eq!(
            flow.reasons,
            vec![
                Reason {
                    label: "Wrong population".into(),
                    count: 2
                },
                Reason {
                    label: "No full text".into(),
                    count: 1
                },
                Reason {
                    label: "Other".into(),
                    count: 0
                },
            ]
        );
    }

    #[test]
    fn sanitizes_the_adjustments() {
        let adj = FlowAdjustments {
            numbers: BTreeMap::from([("registers".into(), 5), ("bogus".into(), 1)]),
            reasons_text: "  x  ".into(),
        }
        .sanitized()
        .unwrap();
        assert_eq!(adj.numbers.len(), 1);
        assert_eq!(adj.reasons_text, "x");
        let bad = FlowAdjustments {
            numbers: BTreeMap::from([("registers".into(), -1)]),
            reasons_text: String::new(),
        };
        assert_eq!(bad.sanitized(), Err(PrismaError::NumberOutOfRange));
        let back = FlowAdjustments::from_value(Some(&json!({
            "numbers": {"registers": 2, "screened": "7"}, "reasons_text": "a: 1"
        })));
        assert_eq!(back.numbers.get("screened"), Some(&7));
    }

    #[test]
    fn draws_the_svg_like_the_web() {
        let flow = compute(&sample(), &[]);
        let svg = svg(&flow, "R&D <review>");
        assert!(svg.starts_with(r#"<svg xmlns="http://www.w3.org/2000/svg" width="1060" height=""#));
        assert!(svg.contains(">R&amp;D &lt;review&gt;</text>"));
        assert!(svg.contains(">Databases (n = 7)</text>"));
        assert!(svg.contains(r#"<text x="106.0""#));
        assert!(svg.contains("translate(36 "));
        assert!(svg.contains(">Identification</text></g>"));
        assert!(svg.ends_with("</svg>"));
        assert_eq!(thousands(1234567), "1,234,567");
        assert_eq!(thousands(12), "12");
    }

    #[test]
    fn wraps_long_lines() {
        let long = format!("    {}", "word ".repeat(30));
        let lines = wrap_lines(&[long]);
        assert!(lines.len() > 1);
        assert_eq!(lines[0].indent, 14);
        assert_eq!(lines[1].indent, 26);
        assert!(lines.iter().all(|l| l.text.chars().count() <= 57));
        assert_eq!(wrap("", 10), vec![String::new()]);
        assert_eq!(wrap("abcdefghij", 4), vec!["abcd", "efgh", "ij"]);
    }

    #[test]
    fn checklist_answers_and_rows() {
        assert_eq!(ITEMS.len(), 42);
        let input = HashMap::from([
            (
                "1".to_string(),
                Answer {
                    status: "reported".into(),
                    location: " p. 1 ".into(),
                    notes: String::new(),
                },
            ),
            (
                "2".to_string(),
                Answer {
                    status: "bogus".into(),
                    ..Answer::default()
                },
            ),
            (
                "99".to_string(),
                Answer {
                    status: "reported".into(),
                    ..Answer::default()
                },
            ),
        ]);
        let clean = sanitize(&input);
        assert_eq!(clean.len(), 1);
        assert_eq!(clean["1"].location, "p. 1");
        let answers: HashMap<String, Answer> = clean.into_iter().collect();
        assert_eq!(answered(&answers), 1);
        let rows = rows(&answers, &HashMap::new());
        assert!(rows[0].show_topic);
        let items_10: Vec<&ChecklistRow> =
            rows.iter().filter(|r| r.topic == "Data items").collect();
        assert!(items_10[0].show_topic && !items_10[1].show_topic);
    }

    #[test]
    fn suggestions_from_the_project() {
        let flow = compute(&sample(), &[]);
        let ctx = ChecklistContext {
            objective: Some("Map LLM use".into()),
            research_questions: vec![("".into(), "What?".into())],
            inclusion: vec![("IC1".into(), "Empirical".into())],
            sources: vec![SourceLine {
                database: "Scopus".into(),
                api: true,
                imported: Some((4, "2026-12-01T10:00:00Z".into())),
                string: "llm AND screening".into(),
            }],
            initial_screenings: vec![RunLine {
                name: "GPT".into(),
                kind: crate::screening::ScreeningKind::OpenRouter,
                reviewer: None,
                model: Some("openai/gpt".into()),
                template: Some("T1".into()),
                reasoning_effort: Some("low".into()),
                temperature: Some(0.0),
                date: Some("2026-12-02".into()),
            }],
            ..ChecklistContext::default()
        };
        let s = suggestions(&ctx, &flow);
        assert_eq!(s["4"], "Objective: Map LLM use\nRQ1: What?");
        assert_eq!(s["5"], "Inclusion IC1: Empirical");
        assert!(s["6"]
            .starts_with("Scopus (searched through its API): 4 records imported on 2026-12-01\n"));
        assert_eq!(s["7"], "Scopus:\nllm AND screening");
        assert_eq!(
            s["8"],
            "Title and abstract screening \"GPT\" (2026-12-02): automation: large language model openai/gpt via OpenRouter, prompt template \"T1\", reasoning effort low"
        );
        assert!(s["16a"]
            .starts_with("Records identified: 7 (Scopus 4; IEEE 2; Source not specified 1)"));
        assert!(!s.contains_key("9"));
    }
}
