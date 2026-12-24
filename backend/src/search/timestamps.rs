//! Best-effort timestamps for the common Java, Spring, Python, Node, Go, .NET, nginx and syslog formats.
use chrono::{DateTime, Datelike, FixedOffset, NaiveDateTime, TimeZone, Utc};
use regex::Regex;
use std::sync::LazyLock;

static ISO: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(\d{4})[-/](\d{2})[-/](\d{2})[T ](\d{2}:\d{2}:\d{2})(?:[.,](\d{1,9}))?\s?(Z\b|[+-]\d{2}:?\d{2}\b)?").unwrap());
static WEB: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\[(\d{2}/[A-Z][a-z]{2}/\d{4}:\d{2}:\d{2}:\d{2} [+-]\d{4})\]").unwrap());
static SYSLOG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^((?:Jan|Feb|Mar|Apr|May|Jun|Jul|Aug|Sep|Oct|Nov|Dec)\s+\d{1,2} \d{2}:\d{2}:\d{2})").unwrap());
static EPOCH: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#""(?:time|ts|timestamp|@timestamp)"\s*:\s*(\d{10}(?:\d{3})?)(?:\.\d+)?\b"#).unwrap());

/// `offset` applies to timestamps that carry no time zone.
pub fn parse(line: &str, offset: FixedOffset, now: DateTime<Utc>) -> Option<DateTime<Utc>> {
    let mut end = line.len().min(200);
    while !line.is_char_boundary(end) {
        end -= 1;
    }
    let head = &line[..end];
    if let Some(c) = ISO.captures(head) {
        let frac = c.get(5).map_or("0", |m| m.as_str());
        let text = format!("{}-{}-{} {}.{}", &c[1], &c[2], &c[3], &c[4], frac);
        let naive = NaiveDateTime::parse_from_str(&text, "%Y-%m-%d %H:%M:%S%.f").ok()?;
        let zone = match c.get(6).map(|m| m.as_str()) {
            Some("Z") => FixedOffset::east_opt(0)?,
            Some(z) => parse_offset(z)?,
            None => offset,
        };
        return zone.from_local_datetime(&naive).single().map(|d| d.with_timezone(&Utc));
    }
    if let Some(c) = WEB.captures(head) {
        return DateTime::parse_from_str(&c[1], "%d/%b/%Y:%H:%M:%S %z").ok().map(|d| d.with_timezone(&Utc));
    }
    if let Some(c) = SYSLOG.captures(head) {
        let text = format!("{} {}", now.with_timezone(&offset).year(), &c[1]);
        let naive = NaiveDateTime::parse_from_str(&text, "%Y %b %e %H:%M:%S").ok()?;
        return offset.from_local_datetime(&naive).single().map(|d| d.with_timezone(&Utc));
    }
    let c = EPOCH.captures(head)?;
    let n: i64 = c[1].parse().ok()?;
    if c[1].len() == 13 {
        Utc.timestamp_millis_opt(n).single()
    } else {
        Utc.timestamp_opt(n, 0).single()
    }
}

/// "+05:30", "+0530" or "Z".
pub fn parse_offset(text: &str) -> Option<FixedOffset> {
    if text == "Z" || text.is_empty() {
        return FixedOffset::east_opt(0);
    }
    let sign = match text.as_bytes()[0] {
        b'+' => 1,
        b'-' => -1,
        _ => return None,
    };
    let digits: String = text[1..].chars().filter(|c| *c != ':').collect();
    if digits.len() != 4 || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let h: i32 = digits[..2].parse().ok()?;
    let m: i32 = digits[2..].parse().ok()?;
    FixedOffset::east_opt(sign * (h * 3600 + m * 60))
}
