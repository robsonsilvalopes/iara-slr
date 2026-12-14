//! Calibração por amostra da seleção inicial (`SampleCalibration.php`): limites, sorteio da
//! amostra, métricas com intervalo por bootstrap, selos e as regras da consolidação.
//!
//! 1. Sorteia-se uma amostra dos estudos mantidos após os duplicados (fração e semente gravadas).
//! 2. Pessoas triam a amostra; a decisão do próprio estudo é a referência.
//! 3. Configurações de IA rodam só na amostra.
//! 4. Cada uma é comparada com a referência e ganha um selo.
//! 5. Uma configuração aprovada roda no resto.
//! 6. A consolidação grava as decisões da IA no resto e manda os casos duvidosos para revisão.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use thiserror::Error;

use crate::php;
use crate::random::Randomizer;
use crate::screening::Origin;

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

/// Pedidos da calibração que a web recusa.
#[derive(Debug, Clone, PartialEq, Error, Serialize)]
#[serde(tag = "code", rename_all = "camelCase")]
pub enum CalibrationError {
    #[error("sample calibration is off in the project information")]
    Disabled,
    #[error("there are no studies kept after the duplicates to draw from")]
    NoEligible,
    #[error("the sample has already been drawn")]
    AlreadyDrawn,
    #[error("the sample has not been drawn yet")]
    NoSample,
    #[error("delete the screenings of the sample and of the remaining studies first")]
    HasScreenings,
    #[error("the new fraction must be larger than the current one")]
    FractionNotLarger { current: f64 },
    #[error("this screening is not an AI configuration of the sample")]
    NotAConfig,
    #[error("borderline configuration: confirm to apply it to the remaining studies")]
    BorderlineNeedsConfirmation,
    #[error("only an approved configuration can be applied to the remaining studies")]
    NotApproved { seal: Seal },
    #[error("repeated runs only make sense with a temperature above zero")]
    RepeatsNeedTemperature,
    #[error("apply an approved configuration to the remaining studies before consolidating")]
    NothingToConsolidate,
}

// ---------------------------------------------------------------- sorteio

/// Reamostragens do intervalo de 95% por bootstrap.
pub const BOOTSTRAP_RESAMPLES: usize = 1000;

/// Ordem sorteada dos estudos elegíveis: os ids em ordem crescente, embaralhados pela semente
/// como o `Randomizer(new Mt19937($seed))->shuffleArray()` da web.
pub fn permutation(ids: &[i64], seed: i64) -> Vec<i64> {
    let mut ids = ids.to_vec();
    ids.sort_unstable();
    // `new Mt19937($seed)` usa os 32 bits de baixo da semente.
    Randomizer::new(seed as u32).shuffle(&mut ids);
    ids
}

/// Tamanho da amostra: a fração dos elegíveis, arredondada para cima, ao menos um.
pub fn sample_size(eligible: usize, fraction: f64) -> usize {
    if eligible == 0 {
        return 0;
    }
    let size = (eligible as f64 * fraction).ceil();
    let size = if size.is_finite() && size > 1.0 {
        size as usize
    } else {
        1
    };
    size.min(eligible)
}

// ---------------------------------------------------------------- métricas

/// Tabela 2×2 da IA (positivo = incluído) contra a referência humana.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Counts {
    pub tp: u32,
    pub fp: u32,
    #[serde(rename = "fn")]
    pub fn_: u32,
    pub tn: u32,
}

impl Counts {
    pub fn total(&self) -> u32 {
        self.tp + self.fp + self.fn_ + self.tn
    }

    /// Soma um par (referência ou primeira triagem, IA ou segunda triagem).
    pub fn add(&mut self, reference: bool, other: bool) {
        match (reference, other) {
            (true, true) => self.tp += 1,
            (true, false) => self.fn_ += 1,
            (false, true) => self.fp += 1,
            (false, false) => self.tn += 1,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct Metrics {
    pub recall: Option<f64>,
    pub precision: Option<f64>,
    pub kappa: Option<f64>,
    pub accuracy: Option<f64>,
}

impl Metrics {
    pub fn get(&self, metric: Metric) -> Option<f64> {
        match metric {
            Metric::Recall => self.recall,
            Metric::Kappa => self.kappa,
        }
    }
}

/// Kappa de Cohen de uma tabela 2×2.
pub fn kappa(c: Counts) -> Option<f64> {
    let n = f64::from(c.total());
    if n == 0.0 {
        return None;
    }
    let (tp, fp, fn_, tn) = (
        f64::from(c.tp),
        f64::from(c.fp),
        f64::from(c.fn_),
        f64::from(c.tn),
    );
    let po = (tp + tn) / n;
    let pe = ((tp + fp) * (tp + fn_) + (fn_ + tn) * (fp + tn)) / (n * n);
    if (1.0 - pe).abs() < 1e-12 {
        return Some(if po >= 1.0 - 1e-12 { 1.0 } else { 0.0 });
    }
    Some((po - pe) / (1.0 - pe))
}

/// Recall, precisão, kappa e acurácia.
pub fn metrics(c: Counts) -> Metrics {
    let ratio = |a: u32, b: u32| (b > 0).then(|| f64::from(a) / f64::from(b));
    Metrics {
        recall: ratio(c.tp, c.tp + c.fn_),
        precision: ratio(c.tp, c.tp + c.fp),
        kappa: kappa(c),
        accuracy: ratio(c.tp + c.tn, c.total()),
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct Interval {
    pub low: Option<f64>,
    pub high: Option<f64>,
}

/// Intervalos de 95% por bootstrap de percentis.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct Ci {
    pub recall: Interval,
    pub precision: Interval,
    pub kappa: Interval,
    pub accuracy: Interval,
}

impl Ci {
    pub fn get(&self, metric: Metric) -> Interval {
        match metric {
            Metric::Recall => self.recall,
            Metric::Kappa => self.kappa,
        }
    }
}

fn percentile(sorted: &[f64], p: f64) -> f64 {
    let index = p * (sorted.len() - 1) as f64;
    let lower = index.floor() as usize;
    let upper = index.ceil() as usize;
    sorted[lower] + (sorted[upper] - sorted[lower]) * (index - lower as f64)
}

/// Bootstrap de percentis sobre os estudos: só depende das contagens da tabela e da semente
/// (a da calibração mais o número da triagem), com o sorteio do PHP.
pub fn bootstrap(counts: Counts, seed: i64) -> Ci {
    let n = counts.total();
    let bounds = [
        counts.tp,
        counts.tp + counts.fp,
        counts.tp + counts.fp + counts.fn_,
    ];
    let mut rng = Randomizer::new(seed as u32);
    let mut values: [Vec<f64>; 4] = Default::default();
    if n > 0 {
        for _ in 0..BOOTSTRAP_RESAMPLES {
            let mut c = Counts::default();
            for _ in 0..n {
                let r = rng.get_int(0, i64::from(n) - 1) as u32;
                if r < bounds[0] {
                    c.tp += 1;
                } else if r < bounds[1] {
                    c.fp += 1;
                } else if r < bounds[2] {
                    c.fn_ += 1;
                } else {
                    c.tn += 1;
                }
            }
            let m = metrics(c);
            for (i, v) in [m.recall, m.precision, m.kappa, m.accuracy]
                .into_iter()
                .enumerate()
            {
                if let Some(v) = v {
                    values[i].push(v);
                }
            }
        }
    }
    let interval = |list: &mut Vec<f64>| {
        if list.is_empty() {
            return Interval::default();
        }
        list.sort_by(f64::total_cmp);
        Interval {
            low: Some(percentile(list, 0.025)),
            high: Some(percentile(list, 0.975)),
        }
    };
    let [recall, precision, kappa, accuracy] = &mut values;
    Ci {
        recall: interval(recall),
        precision: interval(precision),
        kappa: interval(kappa),
        accuracy: interval(accuracy),
    }
}

// ---------------------------------------------------------------- selos

/// As métricas com limite.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Metric {
    Recall,
    Kappa,
}

impl Metric {
    fn label(self) -> &'static str {
        match self {
            Metric::Recall => "Recall",
            Metric::Kappa => "Kappa",
        }
    }

    fn threshold(self, settings: &CalibrationSettings) -> f64 {
        match self {
            Metric::Recall => settings.recall,
            Metric::Kappa => settings.kappa,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Seal {
    Approved,
    Borderline,
    Rejected,
    /// Menos estudos incluídos na amostra que o mínimo.
    Insufficient,
    /// A referência humana da amostra ainda não está completa.
    WaitingReference,
    /// A IA ainda não respondeu para todos os estudos da amostra.
    Processing,
}

impl Seal {
    /// Chave da web (`SampleCalibration::SEALS`).
    pub fn web_key(self) -> &'static str {
        match self {
            Seal::Approved => "approved",
            Seal::Borderline => "borderline",
            Seal::Rejected => "rejected",
            Seal::Insufficient => "insufficient",
            Seal::WaitingReference => "waiting_reference",
            Seal::Processing => "processing",
        }
    }

    pub fn applicable(self) -> bool {
        matches!(self, Seal::Approved | Seal::Borderline)
    }
}

/// Por que uma configuração não foi aprovada.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum SealReason {
    Below {
        metric: Metric,
        value: Option<f64>,
        threshold: f64,
    },
    CiBelow {
        metric: Metric,
        low: f64,
        threshold: f64,
    },
    NearThreshold {
        metric: Metric,
        value: f64,
        margin: f64,
        threshold: f64,
    },
    Insufficient {
        included: usize,
        min: i64,
    },
}

/// `number_format($v, 3)` do PHP (arredonda metade para longe do zero).
pub fn fmt3(value: Option<f64>) -> String {
    match value {
        None => "n/a".into(),
        Some(v) => {
            let rounded = (v * 1000.0).round() / 1000.0;
            let s = format!("{rounded:.3}");
            if s == "-0.000" {
                "0.000".into()
            } else {
                s
            }
        }
    }
}

impl SealReason {
    /// O texto da web, guardado na aprovação.
    pub fn web_text(&self) -> String {
        match self {
            SealReason::Below {
                metric,
                value,
                threshold,
            } => format!(
                "{} {} below {}",
                metric.label(),
                fmt3(*value),
                fmt3(Some(*threshold))
            ),
            SealReason::CiBelow {
                metric,
                low,
                threshold,
            } => format!(
                "{} 95% interval lower bound {} below {}",
                metric.label(),
                fmt3(Some(*low)),
                fmt3(Some(*threshold))
            ),
            SealReason::NearThreshold {
                metric,
                value,
                margin,
                threshold,
            } => format!(
                "{} {} less than {} above {}",
                metric.label(),
                fmt3(Some(*value)),
                fmt3(Some(*margin)),
                fmt3(Some(*threshold))
            ),
            SealReason::Insufficient { included, min } => {
                format!("{included} included studies in the sample, fewer than {min}")
            }
        }
    }
}

/// Selo de uma configuração com estudos incluídos suficientes na amostra.
pub fn seal(
    metrics: &Metrics,
    ci: Option<&Ci>,
    settings: &CalibrationSettings,
) -> (Seal, Vec<SealReason>) {
    let checks = [Metric::Recall, Metric::Kappa];
    let mut reasons = Vec::new();
    for metric in checks {
        let threshold = metric.threshold(settings);
        let value = metrics.get(metric);
        match value {
            Some(v) if v >= threshold => {
                let low = ci.and_then(|c| c.get(metric).low);
                if let (true, Some(low)) = (settings.require_ci, low) {
                    if low < threshold {
                        reasons.push(SealReason::CiBelow {
                            metric,
                            low,
                            threshold,
                        });
                    }
                }
            }
            _ => reasons.push(SealReason::Below {
                metric,
                value,
                threshold,
            }),
        }
    }
    if !reasons.is_empty() {
        return (Seal::Rejected, reasons);
    }
    for metric in checks {
        let threshold = metric.threshold(settings);
        let value = metrics.get(metric).unwrap_or_default();
        if value - threshold < settings.margin {
            reasons.push(SealReason::NearThreshold {
                metric,
                value,
                margin: settings.margin,
                threshold,
            });
        }
    }
    let seal = if reasons.is_empty() {
        Seal::Approved
    } else {
        Seal::Borderline
    };
    (seal, reasons)
}

/// Resposta de uma configuração de IA para um estudo da amostra.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AiAnswer {
    pub status: Option<bool>,
    /// A IA respondeu (mesmo que sem decisão legível, ou com erro).
    pub has_output: bool,
}

/// Avaliação de uma configuração de IA na amostra.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConfigEvaluation {
    pub processed: usize,
    pub total: usize,
    /// Respostas sem decisão legível (contam como inclusão, iriam para revisão humana).
    pub unparsed: usize,
    pub counts: Option<Counts>,
    pub metrics: Option<Metrics>,
    pub ci: Option<Ci>,
    pub seal: Seal,
    pub reasons: Vec<SealReason>,
}

/// Compara uma configuração de IA com a referência humana (`evaluateConfig`). `sample` traz,
/// para cada estudo da amostra, a decisão de referência e a resposta da IA, se houver.
pub fn evaluate_config(
    sample: &[(Option<bool>, Option<AiAnswer>)],
    settings: &CalibrationSettings,
    bootstrap_seed: i64,
) -> ConfigEvaluation {
    let answered = |a: &&AiAnswer| a.status.is_some() || a.has_output;
    let processed = sample
        .iter()
        .filter_map(|(_, a)| a.as_ref())
        .filter(answered)
        .count();
    let unparsed = sample
        .iter()
        .filter_map(|(_, a)| a.as_ref())
        .filter(|a| a.status.is_none() && a.has_output)
        .count();
    let mut out = ConfigEvaluation {
        processed,
        total: sample.len(),
        unparsed,
        counts: None,
        metrics: None,
        ci: None,
        seal: Seal::Processing,
        reasons: Vec::new(),
    };
    if processed < sample.len() {
        return out;
    }
    let mut counts = Counts::default();
    for (reference, answer) in sample {
        let Some(reference) = reference else {
            continue;
        };
        // Resposta não interpretável conta como inclusão (iria para a revisão humana).
        let ai = answer.and_then(|a| a.status).unwrap_or(true);
        counts.add(*reference, ai);
    }
    let decided = sample.iter().filter(|(r, _)| r.is_some()).count();
    let included = sample.iter().filter(|(r, _)| *r == Some(true)).count();
    let m = metrics(counts);
    let ci = bootstrap(counts, bootstrap_seed);
    out.counts = Some(counts);
    out.metrics = Some(m);
    out.ci = Some(ci);
    if sample.is_empty() || decided < sample.len() {
        out.seal = Seal::WaitingReference;
    } else if (included as i64) < settings.min_included {
        out.seal = Seal::Insufficient;
        out.reasons.push(SealReason::Insufficient {
            included,
            min: settings.min_included,
        });
    } else {
        let (s, reasons) = seal(&m, Some(&ci), settings);
        out.seal = s;
        out.reasons = reasons;
    }
    out
}

/// A configuração a sugerir: aprovada (depois limítrofe) com maior recall, depois kappa, depois
/// o menor custo. Devolve o índice em `configs` (pares de avaliação e custo).
pub fn suggested(configs: &[(&ConfigEvaluation, f64)]) -> Option<usize> {
    let mut candidates: Vec<usize> = (0..configs.len())
        .filter(|&i| configs[i].0.seal.applicable())
        .collect();
    let key = |i: usize| {
        let (c, cost) = configs[i];
        let m = c.metrics.unwrap_or_default();
        (
            u8::from(c.seal != Seal::Approved),
            -m.recall.unwrap_or_default(),
            -m.kappa.unwrap_or_default(),
            cost,
        )
    };
    candidates.sort_by(|&a, &b| {
        let (ka, kb) = (key(a), key(b));
        ka.0.cmp(&kb.0)
            .then(ka.1.total_cmp(&kb.1))
            .then(ka.2.total_cmp(&kb.2))
            .then(ka.3.total_cmp(&kb.3))
    });
    candidates.first().copied()
}

/// Concordância entre duas triagens humanas nos estudos que as duas decidiram.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Agreement {
    pub kappa: Option<f64>,
    pub compared: u32,
    pub counts: Counts,
    /// Estudos em que as duas divergem, na ordem da primeira.
    pub divergent: Vec<String>,
}

/// `humanAgreement`: compara as decisões das duas triagens (só as dadas nas duas).
pub fn agreement(first: &[(String, bool)], second: &[(String, bool)]) -> Agreement {
    let mut counts = Counts::default();
    let mut divergent = Vec::new();
    for (study, a) in first {
        let Some((_, b)) = second.iter().find(|(s, _)| s == study) else {
            continue;
        };
        counts.add(*a, *b);
        if a != b {
            divergent.push(study.clone());
        }
    }
    Agreement {
        kappa: kappa(counts),
        compared: counts.total(),
        counts,
        divergent,
    }
}

// ---------------------------------------------------------------- consolidação

/// Por que a consolidação mandou um estudo para a revisão humana.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ReviewReason {
    /// Exclusão sem nenhum critério com nota extrema.
    WeakExclusion,
    /// A resposta da IA não pôde ser interpretada.
    Unparsed,
    /// As execuções repetidas divergem.
    Disagreement,
}

impl ReviewReason {
    pub const ALL: [ReviewReason; 3] = [
        ReviewReason::WeakExclusion,
        ReviewReason::Unparsed,
        ReviewReason::Disagreement,
    ];

    pub fn web_key(self) -> &'static str {
        match self {
            ReviewReason::WeakExclusion => "weak_exclusion",
            ReviewReason::Unparsed => "unparsed",
            ReviewReason::Disagreement => "disagreement",
        }
    }

    /// `SampleCalibration::REVIEW_REASONS`.
    pub fn web_text(self) -> &'static str {
        match self {
            ReviewReason::WeakExclusion => "weak exclusion (no criterion with an extreme score)",
            ReviewReason::Unparsed => "the AI response could not be interpreted",
            ReviewReason::Disagreement => "the repeated runs disagree",
        }
    }
}

/// O que a consolidação faz com um estudo do resto.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Consolidated {
    Decided(bool),
    Review(ReviewReason),
}

/// Uma resposta da IA para o estudo numa das execuções.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RunResult {
    pub status: Option<bool>,
    /// Ao menos um critério com nota extrema (ver `CriteriaMap::is_firm_exclusion`).
    pub firm_exclusion: bool,
}

/// Decisão da consolidação para um estudo com resposta em todas as execuções.
pub fn consolidate_study(results: &[RunResult]) -> Consolidated {
    let Some(first) = results.first() else {
        return Consolidated::Review(ReviewReason::Unparsed);
    };
    if results.iter().any(|r| r.status != first.status) {
        return Consolidated::Review(ReviewReason::Disagreement);
    }
    match first.status {
        None => Consolidated::Review(ReviewReason::Unparsed),
        Some(false) if results.iter().any(|r| !r.firm_exclusion) => {
            Consolidated::Review(ReviewReason::WeakExclusion)
        }
        Some(status) => Consolidated::Decided(status),
    }
}

/// A decisão do estudo foi dada por uma pessoa e a consolidação não a toca.
pub fn is_human_decision(origin: Option<Origin>, status: Option<bool>) -> bool {
    matches!(
        origin,
        Some(Origin::Human | Origin::Reviewed | Origin::NaBulk)
    ) || (origin.is_none() && status.is_some())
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

    fn counts(tp: u32, fp: u32, fn_: u32, tn: u32) -> Counts {
        Counts { tp, fp, fn_, tn }
    }

    #[test]
    fn sample_sizes() {
        assert_eq!(sample_size(0, 0.2), 0);
        assert_eq!(sample_size(10, 0.2), 2);
        assert_eq!(sample_size(11, 0.2), 3);
        assert_eq!(sample_size(3, 0.01), 1);
        assert_eq!(sample_size(5, 1.0), 5);
    }

    #[test]
    fn permutation_sorts_first_and_is_reproducible() {
        let a = permutation(&[5, 3, 9, 1, 7], 42);
        let b = permutation(&[1, 3, 5, 7, 9], 42);
        assert_eq!(a, b);
        let mut sorted = a.clone();
        sorted.sort_unstable();
        assert_eq!(sorted, vec![1, 3, 5, 7, 9]);
        // Aumentar a amostra segue a mesma ordem.
        let longer = permutation(&(1..=100).collect::<Vec<_>>(), 7);
        assert_eq!(longer, permutation(&(1..=100).rev().collect::<Vec<_>>(), 7));
    }

    #[test]
    fn kappa_and_metrics() {
        // Exemplo clássico: 20 sim/sim, 5 sim/não, 10 não/sim, 15 não/não → kappa 0,4.
        let c = counts(20, 10, 5, 15);
        let k = kappa(c).expect("kappa");
        assert!((k - 0.4).abs() < 1e-12);
        let m = metrics(c);
        assert_eq!(m.recall, Some(20.0 / 25.0));
        assert_eq!(m.precision, Some(20.0 / 30.0));
        assert_eq!(m.accuracy, Some(35.0 / 50.0));
        assert_eq!(kappa(Counts::default()), None);
        // Concordância total num só valor: pe = 1.
        assert_eq!(kappa(counts(4, 0, 0, 0)), Some(1.0));
        assert_eq!(metrics(counts(0, 2, 0, 3)).recall, None);
    }

    #[test]
    fn bootstrap_is_seeded_and_brackets_the_estimate() {
        let c = counts(40, 5, 3, 52);
        let a = bootstrap(c, 1234);
        assert_eq!(a, bootstrap(c, 1234));
        let recall = metrics(c).recall.expect("recall");
        let (low, high) = (a.recall.low.expect("low"), a.recall.high.expect("high"));
        assert!(low <= recall && recall <= high, "{low} {recall} {high}");
        assert!(low > 0.8 && high <= 1.0);
        assert_ne!(a, bootstrap(c, 1235));
        assert_eq!(bootstrap(Counts::default(), 1), Ci::default());
    }

    #[test]
    fn seals_follow_thresholds_margin_and_ci() {
        let settings = CalibrationSettings::default();
        let m = |recall: f64, kappa: f64| Metrics {
            recall: Some(recall),
            precision: None,
            kappa: Some(kappa),
            accuracy: None,
        };
        assert_eq!(
            seal(&m(0.97, 0.9), None, &settings),
            (Seal::Approved, vec![])
        );
        let (s, r) = seal(&m(0.91, 0.9), None, &settings);
        assert_eq!(s, Seal::Borderline);
        assert_eq!(r[0].web_text(), "Recall 0.910 less than 0.030 above 0.900");
        let (s, r) = seal(&m(0.85, 0.9), None, &settings);
        assert_eq!(s, Seal::Rejected);
        assert_eq!(r[0].web_text(), "Recall 0.850 below 0.900");
        let strict = CalibrationSettings {
            require_ci: true,
            ..settings
        };
        let ci = Ci {
            recall: Interval {
                low: Some(0.88),
                high: Some(0.99),
            },
            ..Ci::default()
        };
        let (s, r) = seal(&m(0.97, 0.9), Some(&ci), &strict);
        assert_eq!(s, Seal::Rejected);
        assert_eq!(
            r[0].web_text(),
            "Recall 95% interval lower bound 0.880 below 0.900"
        );
        assert_eq!(fmt3(Some(0.0625)), "0.063");
        assert_eq!(fmt3(None), "n/a");
    }

    #[test]
    fn config_evaluation_counts_unparsed_as_inclusion() {
        let settings = CalibrationSettings {
            min_included: 2,
            ..CalibrationSettings::default()
        };
        let yes = |s: Option<bool>| {
            Some(AiAnswer {
                status: s,
                has_output: true,
            })
        };
        let sample = vec![
            (Some(true), yes(Some(true))),
            (Some(true), yes(None)),
            (Some(false), yes(Some(false))),
            (Some(false), yes(Some(true))),
        ];
        let e = evaluate_config(&sample, &settings, 10);
        assert_eq!((e.processed, e.unparsed), (4, 1));
        assert_eq!(e.counts, Some(counts(2, 1, 0, 1)));
        assert_eq!(e.seal, Seal::Rejected);

        let pending = vec![(Some(true), yes(Some(true))), (Some(false), None)];
        assert_eq!(
            evaluate_config(&pending, &settings, 1).seal,
            Seal::Processing
        );
        let waiting = vec![(Some(true), yes(Some(true))), (None, yes(Some(false)))];
        assert_eq!(
            evaluate_config(&waiting, &settings, 1).seal,
            Seal::WaitingReference
        );
        let few = vec![
            (Some(true), yes(Some(true))),
            (Some(false), yes(Some(false))),
        ];
        let e = evaluate_config(&few, &settings, 1);
        assert_eq!(e.seal, Seal::Insufficient);
        assert_eq!(
            e.reasons[0].web_text(),
            "1 included studies in the sample, fewer than 2"
        );
    }

    #[test]
    fn suggestion_prefers_approved_then_recall_kappa_cost() {
        let eval = |seal: Seal, recall: f64, kappa: f64| ConfigEvaluation {
            processed: 1,
            total: 1,
            unparsed: 0,
            counts: None,
            metrics: Some(Metrics {
                recall: Some(recall),
                precision: None,
                kappa: Some(kappa),
                accuracy: None,
            }),
            ci: None,
            seal,
            reasons: vec![],
        };
        let a = eval(Seal::Borderline, 0.99, 0.9);
        let b = eval(Seal::Approved, 0.95, 0.85);
        let c = eval(Seal::Approved, 0.95, 0.85);
        let d = eval(Seal::Rejected, 1.0, 1.0);
        assert_eq!(
            suggested(&[(&a, 0.0), (&b, 0.5), (&c, 0.2), (&d, 0.0)]),
            Some(2)
        );
        assert_eq!(suggested(&[(&d, 0.0)]), None);
    }

    #[test]
    fn agreement_between_two_humans() {
        let a = vec![
            ("s1".to_string(), true),
            ("s2".into(), false),
            ("s3".into(), true),
        ];
        let b = vec![
            ("s2".to_string(), true),
            ("s1".into(), true),
            ("s4".into(), false),
        ];
        let g = agreement(&a, &b);
        assert_eq!(g.compared, 2);
        assert_eq!(g.divergent, vec!["s2".to_string()]);
        // s1: as duas incluem (tp); s2: a primeira exclui e a segunda inclui (fp).
        assert_eq!(g.counts, counts(1, 1, 0, 0));
    }

    #[test]
    fn consolidation_rules() {
        let r = |status: Option<bool>, firm: bool| RunResult {
            status,
            firm_exclusion: firm,
        };
        assert_eq!(
            consolidate_study(&[r(Some(true), false)]),
            Consolidated::Decided(true)
        );
        assert_eq!(
            consolidate_study(&[r(Some(false), true)]),
            Consolidated::Decided(false)
        );
        assert_eq!(
            consolidate_study(&[r(Some(false), true), r(Some(false), false)]),
            Consolidated::Review(ReviewReason::WeakExclusion)
        );
        assert_eq!(
            consolidate_study(&[r(Some(true), false), r(None, false)]),
            Consolidated::Review(ReviewReason::Disagreement)
        );
        assert_eq!(
            consolidate_study(&[r(None, false)]),
            Consolidated::Review(ReviewReason::Unparsed)
        );
        assert!(is_human_decision(Some(Origin::NaBulk), Some(true)));
        assert!(is_human_decision(None, Some(false)));
        assert!(!is_human_decision(Some(Origin::Review), None));
        assert!(!is_human_decision(Some(Origin::Ai), Some(true)));
        assert!(!is_human_decision(None, None));
    }
}
