use chrono::{DateTime, NaiveDateTime, Utc};

pub mod jwt;
pub mod password;
pub mod text;

/// Current UTC time stored in database `DATETIME` columns.
pub fn now() -> NaiveDateTime {
    Utc::now().naive_utc()
}

/// Serialize `DATETIME` values as RFC 3339 UTC strings.
pub fn format_datetime(value: Option<NaiveDateTime>) -> Option<String> {
    value.map(|datetime| {
        DateTime::<Utc>::from_naive_utc_and_offset(datetime, Utc)
            .to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
    })
}
