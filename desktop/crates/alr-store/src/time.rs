/// Momento atual em RFC 3339, UTC, com milissegundos (ordenável como texto).
pub(crate) fn now() -> String {
    format!("{:.3}", jiff::Timestamp::now())
}
