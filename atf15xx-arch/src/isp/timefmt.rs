//! C `ctime()` formatting (§6.3): `Www Mmm dd hh:mm:ss yyyy`, day space-padded to width 2.

use chrono::{DateTime, Local, TimeZone, Utc};

/// `ctime()` layout; `%e` is the space-padded day of month.
pub const CTIME_FORMAT: &str = "%a %b %e %H:%M:%S %Y";

pub fn format<Tz: TimeZone>(t: &DateTime<Tz>) -> String
where
    Tz::Offset: std::fmt::Display,
{
    t.format(CTIME_FORMAT).to_string()
}

/// Local time now, as ATMISP writes it.
pub fn now_local() -> String {
    format(&Local::now())
}

/// The time a build stamps its files with, in `fmt` (a chrono format): `SOURCE_DATE_EPOCH`
/// (seconds, rendered in UTC) if the environment has it, the convention for reproducible
/// builds, else the local time now. The date line is the only thing in a build's files that
/// is not a function of its input.
pub fn build_time(fmt: &str) -> String {
    match std::env::var("SOURCE_DATE_EPOCH").ok().and_then(|s| s.trim().parse::<i64>().ok()).and_then(|s| Utc.timestamp_opt(s, 0).single())
    {
        Some(t) => t.format(fmt).to_string(),
        None => Local::now().format(fmt).to_string(),
    }
}

/// A Unix timestamp rendered in UTC (used for `SOURCE_DATE_EPOCH`).
pub fn from_epoch_utc(epoch: i64) -> Option<String> {
    Utc.timestamp_opt(epoch, 0).single().map(|t| format(&t))
}

#[cfg(test)]
mod tests {
    #[test]
    fn ctime_format() {
        // 2026-11-05 09:03:07 UTC was a Thursday
        assert_eq!(super::from_epoch_utc(1793869387).unwrap(), "Thu Nov  5 09:03:07 2026");
    }
}
