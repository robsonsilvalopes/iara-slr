//! Questões de avaliação de qualidade. As telas chegam na Fase 6; aqui fica o necessário
//! para guardar as questões e levá-las no JSON do projeto.

use std::cmp::Ordering;

use serde::{Deserialize, Serialize};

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
    /// Duas casas decimais, como `decimal(8,2)` na web.
    pub score: f64,
    pub description: Option<String>,
}

pub const MAX_OPTIONS: usize = 20;
pub const SCORE_LIMIT: f64 = 999_999.0;

/// Arredonda para duas casas como o `round()` do PHP: pré-arredonda a 15 dígitos
/// significativos (para que 1.005 vire 1.01, e não 1.00 pelo erro de representação)
/// e então arredonda a metade para longe do zero.
pub fn round_score(score: f64) -> f64 {
    let scaled = score * 100.0;
    let pre: f64 = format!("{scaled:.14e}").parse().unwrap_or(scaled);
    pre.round() / 100.0
}

/// Ordem natural dos códigos (`QA2` antes de `QA10`), como `SORT_NATURAL`.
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

#[cfg(test)]
mod tests {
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
