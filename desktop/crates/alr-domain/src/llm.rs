//! Regras dos modelos de IA que precisam bater com a web (`ReasoningEffort.php`): os níveis de
//! esforço de raciocínio que cada modelo do OpenRouter aceita e o parâmetro do pedido.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// Onde o modelo roda. Na web: `available_models.type` (`openrouter` | `local`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Provider {
    OpenRouter,
    Ollama,
}

impl Provider {
    pub const ALL: [Provider; 2] = [Provider::OpenRouter, Provider::Ollama];

    /// Nome estável (fila de tarefas, arquivos).
    pub fn as_str(self) -> &'static str {
        match self {
            Provider::OpenRouter => "openRouter",
            Provider::Ollama => "ollama",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|p| p.as_str() == value)
    }

    /// O `type` da tabela `available_models` da web.
    pub fn web_type(self) -> &'static str {
        match self {
            Provider::OpenRouter => "openrouter",
            Provider::Ollama => "local",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Provider::OpenRouter => "OpenRouter",
            Provider::Ollama => "Ollama",
        }
    }
}

/// Esforço de raciocínio de uma triagem do OpenRouter, do menor ao maior.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ReasoningEffort {
    None,
    Minimal,
    Low,
    Medium,
    High,
}

impl ReasoningEffort {
    /// Os níveis que uma triagem pode usar, do menor ao maior raciocínio.
    pub const LEVELS: [ReasoningEffort; 5] = [
        ReasoningEffort::None,
        ReasoningEffort::Minimal,
        ReasoningEffort::Low,
        ReasoningEffort::Medium,
        ReasoningEffort::High,
    ];

    /// Padrão quando o modelo aceita: melhor recall na triagem por título e resumo
    /// (Heller et al., 2026).
    pub const PREFERRED: ReasoningEffort = ReasoningEffort::Medium;

    pub fn as_str(self) -> &'static str {
        match self {
            ReasoningEffort::None => "none",
            ReasoningEffort::Minimal => "minimal",
            ReasoningEffort::Low => "low",
            ReasoningEffort::Medium => "medium",
            ReasoningEffort::High => "high",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        Self::LEVELS.into_iter().find(|l| l.as_str() == value)
    }

    /// O trecho extra do corpo do `chat/completions` para este esforço.
    pub fn request_parameters(effort: Option<Self>) -> Option<Value> {
        effort.map(|e| json!({ "effort": e.as_str() }))
    }
}

/// Os níveis que o modelo aceita e o que vem marcado.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EffortLevels {
    pub levels: Vec<ReasoningEffort>,
    pub default: Option<ReasoningEffort>,
}

/// Níveis e padrão a partir do objeto `reasoning` de um modelo em `GET /api/v1/models`:
/// `supported_efforts` lista os níveis aceitos (`null`: todos; ausente: o esforço não pode ser
/// escolhido), `default_effort` é o nível do próprio modelo, e modelos com `mandatory` não
/// desligam o raciocínio (`none`).
pub fn effort_levels(reasoning: Option<&Value>) -> EffortLevels {
    let Some(reasoning) = reasoning.and_then(Value::as_object) else {
        return EffortLevels::default();
    };
    let Some(supported) = reasoning.get("supported_efforts") else {
        return EffortLevels::default();
    };
    let accepted = |level: ReasoningEffort| match supported {
        Value::Null => true,
        Value::Array(items) => items.iter().any(|v| v.as_str() == Some(level.as_str())),
        Value::String(s) => s == level.as_str(),
        _ => false,
    };
    let mandatory = reasoning.get("mandatory").is_some_and(truthy);
    let levels: Vec<ReasoningEffort> = ReasoningEffort::LEVELS
        .into_iter()
        .filter(|&l| accepted(l) && !(mandatory && l == ReasoningEffort::None))
        .collect();
    let Some(&highest) = levels.last() else {
        return EffortLevels::default();
    };

    let model_default = reasoning
        .get("default_effort")
        .and_then(Value::as_str)
        .and_then(ReasoningEffort::parse);
    let default = if levels.contains(&ReasoningEffort::PREFERRED) {
        ReasoningEffort::PREFERRED
    } else if let Some(d) = model_default.filter(|d| levels.contains(d)) {
        d
    } else {
        // O padrão do modelo está acima dos níveis oferecidos aqui (xhigh, max): o maior.
        highest
    };
    EffortLevels {
        levels,
        default: Some(default),
    }
}

/// `!empty()` do PHP para os valores que aparecem num JSON.
fn truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|f| f != 0.0),
        Value::String(s) => !s.is_empty() && s != "0",
        Value::Array(a) => !a.is_empty(),
        Value::Object(o) => !o.is_empty(),
    }
}

/// Tokens de raciocínio de uma resposta do `chat/completions` (já fazem parte de
/// `completion_tokens` e são cobrados como saída).
pub fn reasoning_tokens(usage: Option<&Value>) -> Option<u64> {
    let tokens = usage?
        .get("completion_tokens_details")?
        .get("reasoning_tokens")?;
    match tokens {
        Value::Number(n) => n.as_u64().or_else(|| n.as_f64().map(|f| f as u64)),
        Value::String(s) => s.trim().parse::<f64>().ok().map(|f| f as u64),
        _ => None,
    }
}

/// Preço por token como o OpenRouter manda (`"0.0000025"`), em dólares por milhão de tokens.
pub fn price_per_million(per_token: Option<&Value>) -> Option<f64> {
    let value = match per_token? {
        Value::Number(n) => n.as_f64()?,
        Value::String(s) => s.trim().parse::<f64>().ok()?,
        _ => return None,
    };
    // -1 marca preço variável (roteadores como openrouter/auto).
    (value >= 0.0).then_some(value * 1_000_000.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ReasoningEffort::*;

    fn levels(v: Value) -> EffortLevels {
        effort_levels(Some(&v))
    }

    // Os mesmos casos do ReasoningEffortTest.php da web.

    #[test]
    fn levels_follow_the_models_supported_efforts() {
        assert_eq!(
            levels(
                json!({"supported_efforts": ["max", "high", "medium", "low", "none"], "default_effort": "high"})
            ),
            EffortLevels {
                levels: vec![None, Low, Medium, High],
                default: Some(Medium)
            }
        );
    }

    #[test]
    fn null_supported_efforts_means_every_level() {
        assert_eq!(
            levels(json!({"supported_efforts": null})).levels,
            ReasoningEffort::LEVELS.to_vec()
        );
    }

    #[test]
    fn a_model_without_effort_selection_has_no_levels() {
        assert_eq!(effort_levels(Option::None), EffortLevels::default());
        assert_eq!(effort_levels(Some(&Value::Null)), EffortLevels::default());
        assert_eq!(levels(json!({"mandatory": false})), EffortLevels::default());
        assert_eq!(
            levels(json!({"supported_efforts": ["max", "xhigh"]})),
            EffortLevels::default()
        );
    }

    #[test]
    fn mandatory_reasoning_cannot_be_turned_off() {
        assert!(
            !levels(json!({"supported_efforts": null, "mandatory": true}))
                .levels
                .contains(&None)
        );
    }

    #[test]
    fn default_falls_back_to_the_models_own_then_the_highest() {
        assert_eq!(
            levels(json!({"supported_efforts": ["high", "low"], "default_effort": "low"})).default,
            Some(Low)
        );
        assert_eq!(
            levels(
                json!({"supported_efforts": ["xhigh", "high", "low"], "default_effort": "xhigh"})
            )
            .default,
            Some(High)
        );
    }

    #[test]
    fn request_parameters_only_for_a_level() {
        assert_eq!(
            ReasoningEffort::request_parameters(Some(Medium)),
            Some(json!({"effort": "medium"}))
        );
        assert_eq!(
            ReasoningEffort::request_parameters(Option::None),
            Option::None
        );
        assert_eq!(ReasoningEffort::parse("extreme"), Option::None);
    }

    #[test]
    fn reasoning_tokens_from_usage() {
        assert_eq!(
            reasoning_tokens(Some(
                &json!({"completion_tokens_details": {"reasoning_tokens": 42}})
            )),
            Some(42)
        );
        assert_eq!(
            reasoning_tokens(Some(&json!({"completion_tokens": 10}))),
            Option::None
        );
        assert_eq!(reasoning_tokens(Option::None), Option::None);
    }

    #[test]
    fn prices_per_million_tokens() {
        assert_eq!(price_per_million(Some(&json!("0.0000025"))), Some(2.5));
        assert_eq!(price_per_million(Some(&json!("0"))), Some(0.0));
        assert_eq!(price_per_million(Some(&json!("-1"))), Option::None);
        assert_eq!(price_per_million(Some(&json!("abc"))), Option::None);
        assert_eq!(price_per_million(Option::None), Option::None);
    }

    #[test]
    fn provider_names_round_trip() {
        for p in Provider::ALL {
            assert_eq!(Provider::parse(p.as_str()), Some(p));
        }
        assert_eq!(Provider::Ollama.web_type(), "local");
    }
}
