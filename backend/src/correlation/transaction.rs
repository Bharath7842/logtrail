//! Puts matching events from every source on one timeline. Order comes from timestamps, never from
//! the on-screen pod order, and a missing event is reported as not seen rather than as a failure.
use crate::search::types::{SourceResult, SourceStatus};
use chrono::{DateTime, Utc};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::LazyLock;

static RELATED: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?i)\b(request[_-]?id|req[_-]?id|correlation[_-]?id|trace[_-]?id|x-request-id|txn[_-]?id|transaction[_-]?id|order[_-]?id)["']?\s*[:=]\s*["']?([A-Za-z0-9][A-Za-z0-9._-]{3,63})"#).unwrap()
});

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Event {
    pub timestamp: Option<DateTime<Utc>>,
    /// Index into the result's source list.
    pub source: usize,
    pub label: String,
    pub container: String,
    pub message: String,
    pub classification: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RelatedId {
    pub name: String,
    pub value: String,
    pub count: u32,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Correlation {
    pub events: Vec<Event>,
    /// Selected sources in which the value was not observed.
    pub not_seen: Vec<String>,
    pub related_ids: Vec<RelatedId>,
}

pub fn label(s: &SourceResult) -> String {
    let base = if s.info.display_name.is_empty() { &s.info.pod } else { &s.info.display_name };
    if s.info.previous { format!("{base} (previous run)") } else { base.clone() }
}

pub fn correlate(sources: &[SourceResult], searched: &[String]) -> Correlation {
    let mut events = Vec::new();
    let mut related: BTreeMap<(String, String), u32> = BTreeMap::new();
    for (i, s) in sources.iter().enumerate() {
        for line in s.blocks.iter().flatten().filter(|l| l.is_match) {
            for c in RELATED.captures_iter(&line.original) {
                let value = c[2].trim_end_matches('.').to_string();
                if !searched.iter().any(|v| v.eq_ignore_ascii_case(&value)) {
                    *related.entry((c[1].to_string(), value)).or_default() += 1;
                }
            }
            let worst = line.detections.iter().find(|d| d.severity != "low").or_else(|| line.detections.first());
            events.push(Event {
                timestamp: line.timestamp,
                source: i,
                label: label(s),
                container: s.info.container.clone(),
                message: line.display.clone(),
                classification: worst.map(|d| d.classification.clone()),
            });
        }
    }
    // Untimed events go last, in the order they were read.
    events.sort_by_key(|e| (e.timestamp.is_none(), e.timestamp));
    events.truncate(2000);
    let mut related_ids: Vec<RelatedId> = related.into_iter().map(|((name, value), count)| RelatedId { name, value, count }).collect();
    related_ids.sort_by_key(|r| std::cmp::Reverse(r.count));
    related_ids.truncate(20);
    let mut not_seen: Vec<String> = sources
        .iter()
        .filter(|s| matches!(s.status, SourceStatus::NotSeen | SourceStatus::Incomplete))
        .filter(|s| !sources.iter().any(|o| label(o) == label(s) && o.match_count > 0))
        .map(label)
        .collect();
    not_seen.sort();
    not_seen.dedup();
    Correlation { events, not_seen, related_ids }
}
