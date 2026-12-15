//! Review steps, in the order of the web version's "Review steps" menu
//! (`app/Services/ProjectSteps.php`), with the state of each one.

use std::collections::HashMap;

use serde::Serialize;

use crate::framework::ProjectFramework;
use crate::php;
use crate::templates::TemplateType;
use crate::ProjectInfo;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum StepGroup {
    Planning,
    Conducting,
    Reporting,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewStep {
    /// Stable identifier, used by the interface for the route and the translation.
    pub key: &'static str,
    pub group: StepGroup,
    /// Phase of the implementation plan in which the step gets a screen.
    pub available_in_phase: u8,
    /// Only appears when the project turns the quality assessment on.
    pub optional_quality: bool,
}

const fn step(key: &'static str, group: StepGroup, phase: u8) -> ReviewStep {
    ReviewStep {
        key,
        group,
        available_in_phase: phase,
        optional_quality: false,
    }
}

pub const REVIEW_STEPS: &[ReviewStep] = &[
    step("projectInfo", StepGroup::Planning, 0),
    step("questionFramework", StepGroup::Planning, 1),
    step("searchStrings", StepGroup::Planning, 1),
    step("researchQuestions", StepGroup::Planning, 1),
    step("inclusionCriteria", StepGroup::Planning, 1),
    step("exclusionCriteria", StepGroup::Planning, 1),
    step("promptTemplates", StepGroup::Planning, 1),
    step("studies", StepGroup::Conducting, 2),
    step("duplicates", StepGroup::Conducting, 2),
    step("initialSelection", StepGroup::Conducting, 4),
    step("finalSelection", StepGroup::Conducting, 5),
    step("extraction", StepGroup::Conducting, 6),
    ReviewStep {
        optional_quality: true,
        ..step("qualityAssessment", StepGroup::Conducting, 6)
    },
    step("report", StepGroup::Reporting, 7),
    step("prisma", StepGroup::Reporting, 7),
];

/// Visible steps for a project.
pub fn steps_for(quality_assessment: bool) -> Vec<ReviewStep> {
    REVIEW_STEPS
        .iter()
        .copied()
        .filter(|s| quality_assessment || !s.optional_quality)
        .collect()
}

/// Detail of a step's state; the interface builds the translated text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum StepDetail {
    Complete,
    /// Missing fields of the project information.
    MissingInfo {
        fields: Vec<&'static str>,
    },
    NoFramework,
    #[serde(rename_all = "camelCase")]
    Framework {
        name: &'static str,
        pending: usize,
    },
    Count {
        count: usize,
    },
    /// Templates by type; quality only counts with the phase on.
    Templates {
        counts: Vec<(TemplateType, usize)>,
    },
    /// Classification in the duplicate removal.
    #[serde(rename_all = "camelCase")]
    Duplicates {
        total: usize,
        unclassified: usize,
        removed: usize,
    },
    /// Initial selection decisions among the studies kept after the duplicates.
    #[serde(rename_all = "camelCase")]
    InitialSelection {
        total: usize,
        included: usize,
        excluded: usize,
        unclassified: usize,
        /// Only with sample calibration on in the project.
        calibration: Option<CalibrationStage>,
    },
    /// Final selection decisions among those included in the initial selection.
    #[serde(rename_all = "camelCase")]
    FinalSelection {
        total: usize,
        included: usize,
        excluded: usize,
        unclassified: usize,
    },
    /// Extractions created (the web considers the step done with one).
    #[serde(rename_all = "camelCase")]
    Extraction {
        runs: usize,
        /// Studies included in the final selection.
        total: usize,
    },
    /// Final selection studies with any score, in any assessment.
    #[serde(rename_all = "camelCase")]
    Quality {
        runs: usize,
        assessed: usize,
        total: usize,
    },
    /// Research questions with an answer.
    #[serde(rename_all = "camelCase")]
    Report {
        answered: usize,
        total: usize,
    },
    /// PRISMA checklist items reported or not applicable.
    #[serde(rename_all = "camelCase")]
    Prisma {
        answered: usize,
        total: usize,
    },
    /// The step does not have a screen in this version yet.
    NotYetAvailable,
}

/// Where the sample calibration is (`SampleCalibration::summary`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(tag = "stage", rename_all = "camelCase")]
pub enum CalibrationStage {
    NoSample,
    /// Studies of the sample with a decision.
    Sample {
        decided: usize,
        size: usize,
    },
    /// Approved configuration running on the rest.
    Approved,
    /// Consolidated; `pending` studies are still waiting for human review.
    Consolidated {
        pending: usize,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StepStatus {
    #[serde(flatten)]
    pub step: ReviewStep,
    pub done: bool,
    pub detail: StepDetail,
}

/// Planning counts used by the steps.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PlanningCounts {
    pub research_questions: usize,
    pub inclusion_criteria: usize,
    pub exclusion_criteria: usize,
    pub search_strings: usize,
    pub templates: HashMap<TemplateType, usize>,
    pub studies: usize,
    /// Studies by `duplicates_status`: included, excluded, and not classified.
    pub duplicates_included: usize,
    pub duplicates_excluded: usize,
    pub duplicates_unclassified: usize,
    /// Studies kept after the duplicates by `initial_status`.
    pub initial_included: usize,
    pub initial_excluded: usize,
    pub initial_unclassified: usize,
    pub calibration: Option<CalibrationStage>,
    /// Included in the initial selection by `final_status`.
    pub final_included: usize,
    pub final_excluded: usize,
    pub final_unclassified: usize,
    /// Studies with `final_status = 1`: those that extraction and quality cover.
    pub appraisal_total: usize,
    pub extraction_runs: usize,
    pub quality_runs: usize,
    /// Studies included in the final selection with any quality score.
    pub quality_assessed: usize,
    /// Research questions with an answer.
    pub research_questions_answered: usize,
    /// PRISMA checklist items answered.
    pub prisma_answered: usize,
}

/// State of each visible step. Steps of phases not implemented yet are `NotYetAvailable`.
pub fn statuses(
    info: &ProjectInfo,
    framework: &ProjectFramework,
    counts: &PlanningCounts,
) -> Vec<StepStatus> {
    steps_for(info.quality_assessment)
        .into_iter()
        .map(|step| {
            let (done, detail) = match step.key {
                "projectInfo" => info_status(info),
                "questionFramework" => match framework.name() {
                    None => (false, StepDetail::NoFramework),
                    Some(name) => {
                        let pending = framework.pending_elements();
                        (
                            !framework.elements.is_empty() && pending == 0,
                            StepDetail::Framework { name, pending },
                        )
                    }
                },
                "searchStrings" => count(counts.search_strings),
                "researchQuestions" => count(counts.research_questions),
                "inclusionCriteria" => count(counts.inclusion_criteria),
                "exclusionCriteria" => count(counts.exclusion_criteria),
                "promptTemplates" => {
                    let kinds: &[TemplateType] = if info.quality_assessment {
                        &TemplateType::ALL
                    } else {
                        &TemplateType::ALL[..3]
                    };
                    let per: Vec<_> = kinds
                        .iter()
                        .map(|k| (*k, counts.templates.get(k).copied().unwrap_or(0)))
                        .collect();
                    (
                        per.iter().all(|(_, n)| *n > 0),
                        StepDetail::Templates { counts: per },
                    )
                }
                "studies" => count(counts.studies),
                "duplicates" => {
                    let total = counts.duplicates_included
                        + counts.duplicates_excluded
                        + counts.duplicates_unclassified;
                    (
                        total > 0 && counts.duplicates_unclassified == 0,
                        StepDetail::Duplicates {
                            total,
                            unclassified: counts.duplicates_unclassified,
                            removed: counts.duplicates_excluded,
                        },
                    )
                }
                "initialSelection" => {
                    let total = counts.initial_included
                        + counts.initial_excluded
                        + counts.initial_unclassified;
                    (
                        total > 0 && counts.initial_unclassified == 0,
                        StepDetail::InitialSelection {
                            total,
                            included: counts.initial_included,
                            excluded: counts.initial_excluded,
                            unclassified: counts.initial_unclassified,
                            calibration: if info.sample_calibration {
                                counts.calibration.or(Some(CalibrationStage::NoSample))
                            } else {
                                None
                            },
                        },
                    )
                }
                "finalSelection" => {
                    let total =
                        counts.final_included + counts.final_excluded + counts.final_unclassified;
                    (
                        total > 0 && counts.final_unclassified == 0,
                        StepDetail::FinalSelection {
                            total,
                            included: counts.final_included,
                            excluded: counts.final_excluded,
                            unclassified: counts.final_unclassified,
                        },
                    )
                }
                "extraction" => (
                    counts.extraction_runs > 0,
                    StepDetail::Extraction {
                        runs: counts.extraction_runs,
                        total: counts.appraisal_total,
                    },
                ),
                "qualityAssessment" => (
                    counts.appraisal_total > 0 && counts.quality_assessed >= counts.appraisal_total,
                    StepDetail::Quality {
                        runs: counts.quality_runs,
                        assessed: counts.quality_assessed,
                        total: counts.appraisal_total,
                    },
                ),
                "report" => (
                    counts.research_questions > 0
                        && counts.research_questions_answered == counts.research_questions,
                    StepDetail::Report {
                        answered: counts.research_questions_answered,
                        total: counts.research_questions,
                    },
                ),
                "prisma" => (
                    counts.prisma_answered == crate::prisma::ITEMS.len(),
                    StepDetail::Prisma {
                        answered: counts.prisma_answered,
                        total: crate::prisma::ITEMS.len(),
                    },
                ),
                _ => (false, StepDetail::NotYetAvailable),
            };
            StepStatus { step, done, detail }
        })
        .collect()
}

fn count(n: usize) -> (bool, StepDetail) {
    (n > 0, StepDetail::Count { count: n })
}

/// Done with a description and an objective; the detail lists every empty field (the web also
/// treats the text "Not provided" as empty).
fn info_status(info: &ProjectInfo) -> (bool, StepDetail) {
    let empty = |v: &Option<String>| {
        v.as_deref()
            .map(|s| php::trim(s).is_empty() || s == "Not provided")
            .unwrap_or(true)
    };
    let fields: Vec<&'static str> = [
        ("description", &info.description),
        ("objective", &info.objective),
        ("researchTimeInterval", &info.research_time_interval),
        ("area", &info.area),
        ("typeOfPublication", &info.type_of_publication),
    ]
    .into_iter()
    .filter(|(_, v)| empty(v))
    .map(|(k, _)| k)
    .collect();
    let has = |v: &Option<String>| v.as_deref().is_some_and(|s| !php::trim(s).is_empty());
    let done = has(&info.description) && has(&info.objective);
    let detail = if fields.is_empty() {
        StepDetail::Complete
    } else {
        StepDetail::MissingInfo { fields }
    };
    (done, detail)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::framework::Element;

    fn info() -> ProjectInfo {
        ProjectInfo {
            uuid: "u".into(),
            name: "RSL".into(),
            description: Some("d".into()),
            objective: Some("o".into()),
            research_time_interval: None,
            area: Some("Not provided".into()),
            type_of_publication: Some("Journals".into()),
            quality_assessment: false,
            sample_calibration: false,
            created_at: String::new(),
            updated_at: String::new(),
        }
    }

    fn status<'a>(all: &'a [StepStatus], key: &str) -> &'a StepStatus {
        all.iter().find(|s| s.step.key == key).expect("etapa")
    }

    #[test]
    fn quality_step_only_when_enabled() {
        assert!(!steps_for(false)
            .iter()
            .any(|s| s.key == "qualityAssessment"));
        assert!(steps_for(true).iter().any(|s| s.key == "qualityAssessment"));
    }

    #[test]
    fn keys_are_unique() {
        let mut keys: Vec<_> = REVIEW_STEPS.iter().map(|s| s.key).collect();
        keys.sort_unstable();
        keys.dedup();
        assert_eq!(keys.len(), REVIEW_STEPS.len());
    }

    #[test]
    fn project_info_done_with_description_and_objective() {
        let all = statuses(
            &info(),
            &ProjectFramework::default(),
            &PlanningCounts::default(),
        );
        let s = status(&all, "projectInfo");
        assert!(s.done);
        assert_eq!(
            s.detail,
            StepDetail::MissingInfo {
                fields: vec!["researchTimeInterval", "area"]
            }
        );
    }

    #[test]
    fn framework_done_when_every_element_is_described() {
        let mut fw = ProjectFramework {
            framework: Some("pcc".into()),
            elements: vec![Element {
                key: "P".into(),
                label: "Population".into(),
                description: String::new(),
                keywords: vec![],
                not_applicable: false,
                search: true,
            }],
            ..Default::default()
        };
        let all = statuses(&info(), &fw, &PlanningCounts::default());
        assert!(!status(&all, "questionFramework").done);
        fw.elements[0].description = "Students".into();
        let all = statuses(&info(), &fw, &PlanningCounts::default());
        let s = status(&all, "questionFramework");
        assert!(s.done);
        assert_eq!(
            s.detail,
            StepDetail::Framework {
                name: "PCC",
                pending: 0
            }
        );
    }

    #[test]
    fn templates_need_one_of_each_phase() {
        let mut counts = PlanningCounts::default();
        counts.templates.insert(TemplateType::Initial, 2);
        counts.templates.insert(TemplateType::Final, 1);
        let all = statuses(&info(), &ProjectFramework::default(), &counts);
        assert!(!status(&all, "promptTemplates").done);
        counts.templates.insert(TemplateType::Extraction, 1);
        let all = statuses(&info(), &ProjectFramework::default(), &counts);
        assert!(status(&all, "promptTemplates").done);

        let mut with_quality = info();
        with_quality.quality_assessment = true;
        let all = statuses(&with_quality, &ProjectFramework::default(), &counts);
        assert!(
            !status(&all, "promptTemplates").done,
            "the quality template is missing"
        );
        assert_eq!(
            status(&all, "qualityAssessment").detail,
            StepDetail::Quality {
                runs: 0,
                assessed: 0,
                total: 0
            }
        );
    }

    #[test]
    fn extraction_and_quality_steps() {
        let mut quality_on = info();
        quality_on.quality_assessment = true;
        let mut counts = PlanningCounts {
            appraisal_total: 2,
            quality_runs: 1,
            quality_assessed: 1,
            ..Default::default()
        };
        let all = statuses(&quality_on, &ProjectFramework::default(), &counts);
        assert!(!status(&all, "extraction").done);
        assert!(!status(&all, "qualityAssessment").done);
        counts.extraction_runs = 1;
        counts.quality_assessed = 2;
        let all = statuses(&quality_on, &ProjectFramework::default(), &counts);
        assert!(status(&all, "extraction").done);
        let q = status(&all, "qualityAssessment");
        assert!(q.done);
        assert_eq!(
            q.detail,
            StepDetail::Quality {
                runs: 1,
                assessed: 2,
                total: 2
            }
        );
    }

    #[test]
    fn final_selection_done_when_every_included_study_is_decided() {
        let mut counts = PlanningCounts {
            final_included: 3,
            final_excluded: 1,
            final_unclassified: 1,
            ..Default::default()
        };
        let all = statuses(&info(), &ProjectFramework::default(), &counts);
        assert!(!status(&all, "finalSelection").done);
        counts.final_unclassified = 0;
        let all = statuses(&info(), &ProjectFramework::default(), &counts);
        let s = status(&all, "finalSelection");
        assert!(s.done);
        assert_eq!(
            s.detail,
            StepDetail::FinalSelection {
                total: 4,
                included: 3,
                excluded: 1,
                unclassified: 0
            }
        );
        let none = statuses(
            &info(),
            &ProjectFramework::default(),
            &PlanningCounts::default(),
        );
        assert!(
            !status(&none, "finalSelection").done,
            "without studies, it is not done"
        );
    }
}
