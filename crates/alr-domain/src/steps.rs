//! Etapas da revisão, na mesma ordem do menu "Review steps" da versão web
//! (`app/Services/ProjectSteps.php`). A Fase 0 só usa a lista para montar a navegação;
//! o cálculo de "feito / faltando" vem com as fases de cada etapa.

use serde::Serialize;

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
    step("researchQuestions", StepGroup::Planning, 1),
    step("inclusionCriteria", StepGroup::Planning, 1),
    step("exclusionCriteria", StepGroup::Planning, 1),
    step("searchStrings", StepGroup::Planning, 1),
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

#[cfg(test)]
mod tests {
    use super::*;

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
}
