//! Limites da calibração por amostra (`SampleCalibration::DEFAULTS` e `sanitizeSettings`).
//! A calibração em si chega na Fase 4; aqui ficam os limites, que viajam no JSON do projeto.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::php;

/// Referência do fluxo e dos limites padrão (item 8 do PRISMA).
pub const REFERENCE: &str = "Heller F, Ziegler A, Stoeger H. Systematically evaluating LLM-based title-abstract screening configurations: toward a workflow for systematic reviews. Systematic Reviews. 2026;15:314. doi:10.1186/s13643-026-03397-2";

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct CalibrationSettings {
    pub recall: f64,
    pub kappa: f64,
    pub min_included: i64,
    pub margin: f64,
    pub fraction: f64,
    /// Exige também o limite inferior do intervalo de 95%.
    pub require_ci: bool,
}

impl Default for CalibrationSettings {
    fn default() -> Self {
        Self {
            recall: 0.90,
            kappa: 0.80,
            min_included: 30,
            margin: 0.03,
            fraction: 0.20,
            require_ci: false,
        }
    }
}

impl CalibrationSettings {
    /// Só valores válidos, completados com os padrões e limitados às faixas aceitas.
    pub fn sanitize(input: Option<&Value>) -> Self {
        let mut out = Self::default();
        let Some(Value::Object(map)) = input else {
            return out;
        };
        let num = |key: &str| map.get(key).and_then(php::numeric);
        if let Some(v) = num("recall") {
            out.recall = v;
        }
        if let Some(v) = num("kappa") {
            out.kappa = v;
        }
        if let Some(v) = num("margin") {
            out.margin = v;
        }
        if let Some(v) = num("fraction") {
            out.fraction = v;
        }
        if let Some(v) = num("min_included") {
            // (int) do PHP: trunca em direção a zero
            out.min_included = v.trunc().clamp(i64::MIN as f64, i64::MAX as f64) as i64;
        }
        if let Some(v) = map.get("require_ci") {
            out.require_ci = php::bool_flag(v);
        }
        out.recall = out.recall.clamp(0.0, 1.0);
        out.kappa = out.kappa.clamp(-1.0, 1.0);
        out.margin = out.margin.clamp(0.0, 0.5);
        out.fraction = out.fraction.clamp(0.01, 1.0);
        out.min_included = out.min_included.clamp(1, 100_000);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn defaults_for_missing_or_invalid() {
        assert_eq!(
            CalibrationSettings::sanitize(None),
            CalibrationSettings::default()
        );
        assert_eq!(
            CalibrationSettings::sanitize(Some(&json!({"recall": "abc", "kappa": null}))),
            CalibrationSettings::default()
        );
    }

    #[test]
    fn clamps_and_converts() {
        let s = CalibrationSettings::sanitize(Some(&json!({
            "recall": "1.5", "kappa": -3, "margin": 0.9, "fraction": 0,
            "min_included": "12.9", "require_ci": "yes"
        })));
        assert_eq!(s.recall, 1.0);
        assert_eq!(s.kappa, -1.0);
        assert_eq!(s.margin, 0.5);
        assert_eq!(s.fraction, 0.01);
        assert_eq!(s.min_included, 12);
        assert!(s.require_ci);
    }
}
