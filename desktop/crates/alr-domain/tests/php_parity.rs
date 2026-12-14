//! Confere o sorteio em Rust com vetores gerados pelo próprio PHP
//! (`scripts/php/random_vectors.php`). Sem o arquivo de vetores o teste só avisa e passa.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::PathBuf;

use alr_domain::random::{Mt19937, Randomizer};
use serde_json::Value;

fn seed32(v: &Value) -> u32 {
    // O PHP passa a semente ao motor como `(uint32_t) $seed`.
    v.as_i64().expect("semente inteira") as u32
}

fn numbers(v: &Value) -> Vec<i64> {
    v.as_array()
        .expect("lista")
        .iter()
        .map(|x| x.as_i64().expect("inteiro"))
        .collect()
}

#[test]
fn matches_php_random_vectors() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/php_random.json");
    let Ok(text) = std::fs::read_to_string(&path) else {
        eprintln!(
            "sem {}: gere com `php scripts/php/random_vectors.php > {}`",
            path.display(),
            path.display()
        );
        return;
    };
    let data: Value = serde_json::from_str(&text).expect("JSON dos vetores");

    let mut checked = 0;
    for case in data["raw"].as_array().unwrap() {
        let mut mt = Mt19937::new(seed32(&case["seed"]));
        let got: Vec<i64> = (0..numbers(&case["values"]).len())
            .map(|_| i64::from(mt.next_u32()))
            .collect();
        assert_eq!(
            got,
            numbers(&case["values"]),
            "raw, semente {}",
            case["seed"]
        );
        checked += 1;
    }
    for case in data["get_int"].as_array().unwrap() {
        let (min, max) = (case["min"].as_i64().unwrap(), case["max"].as_i64().unwrap());
        let expected = numbers(&case["values"]);
        let mut r = Randomizer::new(seed32(&case["seed"]));
        let got: Vec<i64> = expected.iter().map(|_| r.get_int(min, max)).collect();
        assert_eq!(
            got, expected,
            "getInt({min}, {max}), semente {}",
            case["seed"]
        );
        checked += 1;
    }
    for case in data["shuffle"].as_array().unwrap() {
        let n = case["n"].as_i64().unwrap();
        let mut items: Vec<i64> = (1..=n).collect();
        Randomizer::new(seed32(&case["seed"])).shuffle(&mut items);
        assert_eq!(
            items,
            numbers(&case["values"]),
            "shuffleArray({n}), semente {}",
            case["seed"]
        );
        checked += 1;
    }
    eprintln!("{checked} casos conferidos com o PHP {}", data["php"]);
}
