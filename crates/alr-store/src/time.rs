/// Momento atual em RFC 3339, UTC, com milissegundos (ordenável como texto).
pub(crate) fn now() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}
