//! PHP behaviors that the web version relies on when reading and normalizing data, reproduced so
//! that the desktop accepts and normalizes a file exactly like the web.

use serde_json::Value;

/// PHP's `trim()`: only space, \t, \n, \r, \0, and \x0B (not the Unicode spaces).
pub fn trim(s: &str) -> &str {
    s.trim_matches([' ', '\t', '\n', '\r', '\0', '\x0B'])
}

/// `preg_replace('/\s+/', ' ', $s)` without the `u` flag: only ASCII spaces.
pub fn collapse_ws(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut in_ws = false;
    for c in s.chars() {
        if matches!(c, ' ' | '\t' | '\n' | '\r' | '\x0B' | '\x0C') {
            if !in_ws {
                out.push(' ');
            }
            in_ws = true;
        } else {
            out.push(c);
            in_ws = false;
        }
    }
    out
}

/// `mb_substr($s, 0, $n)`: the first `n` characters.
pub fn truncate(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}

/// `(string)` of a scalar value, as PHP converts it (bool true = "1", false = ""). Arrays, objects,
/// and null give `None`.
pub fn scalar_string(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => Some(s.clone()),
        Value::Bool(true) => Some("1".into()),
        Value::Bool(false) => Some(String::new()),
        Value::Number(n) => Some(number_string(n)),
        Value::Null | Value::Array(_) | Value::Object(_) => None,
    }
}

fn number_string(n: &serde_json::Number) -> String {
    if let Some(i) = n.as_i64() {
        return i.to_string();
    }
    if let Some(u) = n.as_u64() {
        return u.to_string();
    }
    match n.as_f64() {
        // PHP writes integral floats without decimals: (string) 2.0 === "2"
        Some(f) if f.fract() == 0.0 && f.abs() < 1e15 => format!("{f:.0}"),
        Some(f) => f.to_string(),
        None => n.to_string(),
    }
}

/// `ProjectImporter::text()`: trimmed scalar, otherwise empty text.
pub fn text(v: Option<&Value>) -> String {
    v.and_then(scalar_string)
        .map(|s| trim(&s).to_string())
        .unwrap_or_default()
}

/// `!empty($v)`.
pub fn truthy(v: Option<&Value>) -> bool {
    match v {
        None | Some(Value::Null) | Some(Value::Bool(false)) => false,
        Some(Value::Bool(true)) => true,
        Some(Value::Number(n)) => n.as_f64().is_some_and(|f| f != 0.0),
        Some(Value::String(s)) => !(s.is_empty() || s == "0"),
        Some(Value::Array(a)) => !a.is_empty(),
        Some(Value::Object(o)) => !o.is_empty(),
    }
}

/// `is_numeric($v)` and the value, for numbers and numeric texts.
pub fn numeric(v: &Value) -> Option<f64> {
    match v {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => numeric_str(s),
        _ => None,
    }
}

/// Numeric text in the PHP 8 sense: spaces at the ends, sign, digits, point, and exponent.
pub fn numeric_str(s: &str) -> Option<f64> {
    let t = s.trim_matches([' ', '\t', '\n', '\r', '\x0B', '\x0C']);
    let valid = !t.is_empty()
        && t.chars().any(|c| c.is_ascii_digit())
        && t.chars()
            .all(|c| c.is_ascii_digit() || matches!(c, '.' | '-' | '+' | 'e' | 'E'));
    if valid {
        t.parse::<f64>().ok().filter(|f| f.is_finite())
    } else {
        None
    }
}

/// `filter_var($v, FILTER_VALIDATE_BOOLEAN)`.
pub fn bool_flag(v: &Value) -> bool {
    match v {
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64() == Some(1.0),
        Value::String(s) => matches!(
            trim(s).to_ascii_lowercase().as_str(),
            "1" | "true" | "on" | "yes"
        ),
        _ => false,
    }
}

/// Comparison key of the importer: trimmed, spaces collapsed, lowercase; several values joined by
/// U+001F.
pub fn compare_key(values: &[&str]) -> String {
    values
        .iter()
        .map(|v| collapse_ws(trim(v)).to_lowercase())
        .collect::<Vec<_>>()
        .join("\u{1F}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn php_trim_keeps_unicode_spaces() {
        assert_eq!(trim("\u{a0}x \n"), "\u{a0}x");
    }

    #[test]
    fn scalar_conversion_matches_php() {
        assert_eq!(text(Some(&json!(true))), "1");
        assert_eq!(text(Some(&json!(false))), "");
        assert_eq!(text(Some(&json!(2.0))), "2");
        assert_eq!(text(Some(&json!(0.5))), "0.5");
        assert_eq!(text(Some(&json!(["a"]))), "");
        assert_eq!(text(Some(&json!("  a  "))), "a");
        assert_eq!(text(None), "");
    }

    #[test]
    fn empty_matches_php() {
        for v in [
            json!(null),
            json!(false),
            json!(0),
            json!(""),
            json!("0"),
            json!([]),
        ] {
            assert!(!truthy(Some(&v)), "{v}");
        }
        for v in [
            json!(true),
            json!(1),
            json!("a"),
            json!("false"),
            json!([0]),
        ] {
            assert!(truthy(Some(&v)), "{v}");
        }
    }

    #[test]
    fn numeric_strings() {
        assert_eq!(numeric(&json!(" 0.9 ")), Some(0.9));
        assert_eq!(numeric(&json!("1e2")), Some(100.0));
        assert_eq!(numeric(&json!("inf")), None);
        assert_eq!(numeric(&json!("0,5")), None);
        assert_eq!(numeric(&json!("")), None);
    }

    #[test]
    fn boolean_flags() {
        assert!(bool_flag(&json!("Yes")));
        assert!(bool_flag(&json!("on")));
        assert!(!bool_flag(&json!("no")));
        assert!(!bool_flag(&json!(0)));
    }

    #[test]
    fn comparison_key() {
        assert_eq!(compare_key(&["  Use  of\tLLMs "]), "use of llms");
        assert_eq!(compare_key(&["A", "B"]), "a\u{1F}b");
    }
}
