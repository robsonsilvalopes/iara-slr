/// Current time in RFC 3339, UTC, with milliseconds (sortable as text).
pub(crate) fn now() -> String {
    format!("{:.3}", jiff::Timestamp::now())
}
