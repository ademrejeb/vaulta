//! Time helpers kept in one place so timestamps are always UTC RFC 3339.

use chrono::{DateTime, SecondsFormat, Utc};

pub fn now() -> DateTime<Utc> {
    Utc::now()
}

pub fn to_rfc3339(value: &DateTime<Utc>) -> String {
    value.to_rfc3339_opts(SecondsFormat::Millis, true)
}

pub fn parse_rfc3339(value: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(value)
        .ok()
        .map(|value| value.with_timezone(&Utc))
}

/// Human-friendly relative age such as `3h ago` or `just now`.
pub fn relative(value: DateTime<Utc>) -> String {
    let delta = Utc::now().signed_duration_since(value);
    let seconds = delta.num_seconds();
    if seconds < 45 {
        "just now".to_string()
    } else if seconds < 3_600 {
        format!("{}m ago", seconds / 60)
    } else if seconds < 86_400 {
        format!("{}h ago", seconds / 3_600)
    } else if seconds < 86_400 * 30 {
        format!("{}d ago", seconds / 86_400)
    } else if seconds < 86_400 * 365 {
        format!("{}mo ago", seconds / (86_400 * 30))
    } else {
        format!("{}y ago", seconds / (86_400 * 365))
    }
}
