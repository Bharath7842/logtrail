//! Best-effort timestamps for the common Java, Spring, Python, Node, Go, .NET, nginx and syslog formats.
use chrono::{DateTime, Datelike, FixedOffset, NaiveDateTime, TimeZone, Utc};
use regex::Regex;
use std::sync::LazyLock;

static ISO: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(\d{4})[-/](\d{2})[-/](\d{2})[T ](\d{2}:\d{2}:\d{2})(?:[.,](\d{1,9}))?\s?(Z\b|[+-]\d{2}:?\d{2}\b)?").unwrap());
/// "29 Dec 2026 17:36:02,156" (log4j), also with dashes or slashes, at the start of the line or after the level.
static DAY_FIRST: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^\W{0,3}(?:[a-z]+\W{1,3})?(\d{1,2})[ /-](Jan|Feb|Mar|Apr|May|Jun|Jul|Aug|Sep|Oct|Nov|Dec)[a-z]*[ /-](\d{4})[T ,]\s?(\d{2}:\d{2}:\d{2})(?:[.,](\d{1,9}))?\s?(Z\b|[+-]\d{2}:?\d{2}\b)?").unwrap()
});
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
    // Before ISO, which would also find a date later on in the message.
    for (format, order, pattern) in [(&DAY_FIRST, [3, 2, 1], "%Y-%b-%d %H:%M:%S%.f"), (&ISO, [1, 2, 3], "%Y-%m-%d %H:%M:%S%.f")] {
        let Some(c) = format.captures(head) else { continue };
        let [y, m, d] = order.map(|i| &c[i]);
        let frac = c.get(5).map_or("0", |m| m.as_str());
        let naive = NaiveDateTime::parse_from_str(&format!("{y}-{m}-{d} {}.{frac}", &c[4]), pattern).ok()?;
        let zone = c.get(6).map_or(Some(offset), |z| parse_offset(&z.as_str().to_uppercase()))?;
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_usual_formats() {
        let at = |line: &str| parse(line, parse_offset("+02:00").unwrap(), Utc::now()).map(|t| t.to_rfc3339());
        let want = Some("2026-12-29T15:36:02.156+00:00".to_string());
        assert_eq!(
            at("29 Dec 2026 17:36:02,156 INFO [com.x.SOAPCompose] - _request = 1884059.SOAP.Ready.1.20261208053458"),
            want
        );
        assert_eq!(at("29-DEC-2026 17:36:02.156 DEBUG x"), want);
        assert_eq!(at("INFO [29 Dec 2026 17:36:02,156] x"), want);
        assert_eq!(at("2026-12-29 17:36:02,156 INFO x"), want);
        assert_eq!(at("2026-12-29T15:36:02.156Z INFO x"), want);
        // The line's own time, not one in its message.
        assert_eq!(at("29 Dec 2026 17:36:02,156 INFO sent at 2026-01-01 00:00:00"), want);
        assert_eq!(at("[29/Dec/2026:17:36:02 +0200] GET /"), Some("2026-12-29T15:36:02+00:00".into()));
        assert_eq!(at("<NPCData><PortingID>20261208053355CELLC8022</PortingID></NPCData>"), None);
    }
}
