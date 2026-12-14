//! Etapas da revisão, na ordem do menu "Review steps" da versão web
//! (`app/Services/ProjectSteps.php`), com o estado de cada uma.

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
    /// Identificador estável, usado pela interface para rota e tradução.
    pub key: &'static str,
    pub group: StepGroup,
    /// Fase do plano de implementação em que a etapa ganha tela.
    pub available_in_phase: u8,
    /// Só aparece quando o projeto liga a avaliação de qualidade.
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

/// Etapas visíveis para um projeto.
pub fn steps_for(quality_assessment: bool) -> Vec<ReviewStep> {
    REVIEW_STEPS
        .iter()
        .copied()
        .filter(|s| quality_assessment || !s.optional_quality)
        .collect()
}

/// Detalhe do estado de uma etapa; a interface monta o texto traduzido.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum StepDetail {
    Complete,
    /// Campos das informações do projeto que faltam.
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
    /// Templates por tipo; a qualidade só conta com a fase ligada.
    Templates {
        counts: Vec<(TemplateType, usize)>,
    },
    /// Classificação na remoção de duplicados.
    #[serde(rename_all = "camelCase")]
    Duplicates {
        total: usize,
        unclassified: usize,
        removed: usize,
    },
    /// Decisões da seleção inicial entre os estudos mantidos após os duplicados.
    #[serde(rename_all = "camelCase")]
    InitialSelection {
        total: usize,
        included: usize,
        excluded: usize,
        unclassified: usize,
        /// Só com a calibração por amostra ligada no projeto.
        calibration: Option<CalibrationStage>,
    },
    /// Decisões da seleção final entre os incluídos na seleção inicial.
    #[serde(rename_all = "camelCase")]
    FinalSelection {
        total: usize,
        included: usize,
        excluded: usize,
        unclassified: usize,
    },
    /// Extrações criadas (a web dá a etapa por feita com uma).
    #[serde(rename_all = "camelCase")]
    Extraction {
        runs: usize,
        /// Estudos incluídos na seleção final.
        total: usize,
    },
    /// Estudos da seleção final com alguma nota, em qualquer avaliação.
    #[serde(rename_all = "camelCase")]
    Quality {
        runs: usize,
        assessed: usize,
        total: usize,
    },
    /// Questões de pesquisa com resposta.
    #[serde(rename_all = "camelCase")]
    Report {
        answered: usize,
        total: usize,
    },
    /// Itens do checklist PRISMA relatados ou que não se aplicam.
    #[serde(rename_all = "camelCase")]
    Prisma {
        answered: usize,
        total: usize,
    },
    /// A etapa ainda não tem tela nesta versão.
    NotYetAvailable,
}

/// Onde está a calibração por amostra (`SampleCalibration::summary`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(tag = "stage", rename_all = "camelCase")]
pub enum CalibrationStage {
    NoSample,
    /// Estudos da amostra com decisão.
    Sample {
        decided: usize,
        size: usize,
    },
    /// Configuração aprovada rodando no resto.
    Approved,
    /// Consolidada; `pending` estudos ainda esperam a revisão humana.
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

/// Contagens do planejamento usadas pelas etapas.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PlanningCounts {
    pub research_questions: usize,
    pub inclusion_criteria: usize,
    pub exclusion_criteria: usize,
    pub search_strings: usize,
    pub templates: HashMap<TemplateType, usize>,
    pub studies: usize,
    /// Estudos por `duplicates_status`: incluídos, excluídos e sem classificação.
    pub duplicates_included: usize,
    pub duplicates_excluded: usize,
    pub duplicates_unclassified: usize,
    /// Estudos mantidos após os duplicados por `initial_status`.
    pub initial_included: usize,
    pub initial_excluded: usize,
    pub initial_unclassified: usize,
    pub calibration: Option<CalibrationStage>,
    /// Incluídos na seleção inicial por `final_status`.
    pub final_included: usize,
    pub final_excluded: usize,
    pub final_unclassified: usize,
    /// Estudos com `final_status = 1`: os que a extração e a qualidade cobrem.
    pub appraisal_total: usize,
    pub extraction_runs: usize,
    pub quality_runs: usize,
    /// Estudos incluídos na seleção final com alguma nota de qualidade.
    pub quality_assessed: usize,
    /// Questões de pesquisa com resposta.
    pub research_questions_answered: usize,
    /// Itens do checklist PRISMA respondidos.
    pub prisma_answered: usize,
}

/// Estado de cada etapa visível. Etapas de fases ainda não implementadas ficam como
/// `NotYetAvailable`.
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

/// Feita com descrição e objetivo; o detalhe lista todos os campos vazios
/// (a web também trata o texto "Not provided" como vazio).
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
            "falta o template de qualidade"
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
            "sem estudos, não está feita"
        );
    }
}
