//! Follows one value hop by hop. A flow is plain data (hops, outcome labels, status rules), so any
//! system can be described without changing code. With no flow, services are listed in time order.
use crate::search::types::SourceResult;
use chrono::{DateTime, Utc};
use regex::{Regex, RegexBuilder};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

fn two() -> f64 {
    2.0
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Flow {
    pub name: String,
    #[serde(default)]
    pub description: String,
    /// The flow is only considered when some line or service name matches this.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub applies_when: Option<String>,
    /// Lines of one hop on one service within this many seconds show as one row.
    #[serde(default = "two")]
    pub burst_seconds: f64,
    pub hops: Vec<Hop>,
    #[serde(default)]
    pub outcomes: Vec<Outcome>,
    #[serde(default)]
    pub rules: Vec<Rule>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Hop {
    pub code: String,
    pub name: String,
    /// Regex on the pod, log group or file name.
    pub service: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exclude: Option<String>,
    /// Not reported as missing.
    #[serde(default)]
    pub optional: bool,
    /// Checked before the others, on the message alone when `service` is ".".
    #[serde(default)]
    pub priority: bool,
    /// Not reported as missing when one of these hops was seen.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub skipped_if: Vec<String>,
    /// For services whose lines do not carry the value: take lines close in time to other hops.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub near: Option<Near>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Near {
    pub find: String,
    #[serde(default = "two")]
    pub within_seconds: f64,
    pub anchors: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Outcome {
    pub pattern: String,
    /// May use $1, $2 for what the pattern captured.
    pub label: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Cond {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hop: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pattern: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exclude: Option<String>,
    /// Holds only when `hop` was first seen clearly before this other hop.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before: Option<String>,
}

/// The first rule with a `status` whose conditions hold names the status; every `note` that holds is shown.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Rule {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    /// "ok", "warning" or "error"
    #[serde(default)]
    pub level: String,
    pub when: Vec<Cond>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unless: Vec<Cond>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Row {
    pub timestamp: Option<DateTime<Utc>>,
    pub code: String,
    pub hop: String,
    pub service: String,
    pub outcome: String,
    pub error: bool,
    /// Index into the result's sources.
    pub source: usize,
    pub line_no: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Note {
    pub level: String,
    pub text: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Trace {
    /// Empty when no flow was used.
    pub flow: String,
    pub status: String,
    pub level: String,
    pub notes: Vec<Note>,
    pub rows: Vec<Row>,
    pub missing: Vec<String>,
}

fn regex(pattern: &str) -> anyhow::Result<Regex> {
    RegexBuilder::new(pattern)
        .size_limit(1 << 20)
        .build()
        .map_err(|e| anyhow::anyhow!("pattern \"{pattern}\": {e}"))
}

fn optional(pattern: &Option<String>) -> anyhow::Result<Option<Regex>> {
    pattern.as_deref().filter(|p| !p.is_empty()).map(regex).transpose()
}

struct CHop {
    code: String,
    name: String,
    service: Regex,
    message: Option<Regex>,
    exclude: Option<Regex>,
    optional: bool,
    priority: bool,
    skipped_if: Vec<String>,
    near: Option<(Regex, f64, Vec<String>)>,
}

struct CCond {
    hop: Option<String>,
    pattern: Option<Regex>,
    exclude: Option<Regex>,
    before: Option<String>,
}

pub struct Compiled {
    pub name: String,
    applies_when: Option<Regex>,
    burst: f64,
    hops: Vec<CHop>,
    outcomes: Vec<(Regex, String)>,
    rules: Vec<(Rule, Vec<CCond>, Vec<CCond>)>,
}

/// A service whose lines must be collected even without the searched value.
#[derive(Clone)]
pub struct Side {
    pub service: Regex,
    pub find: Regex,
}

/// A line the trace works on.
#[derive(Debug, Clone)]
pub struct Input {
    pub timestamp: Option<DateTime<Utc>>,
    pub source: usize,
    pub service: String,
    pub text: String,
    pub line_no: u64,
    pub error: bool,
}

impl Flow {
    pub fn compile(&self) -> anyhow::Result<Compiled> {
        anyhow::ensure!(!self.name.trim().is_empty(), "Give the flow a name");
        anyhow::ensure!(!self.hops.is_empty() && self.hops.len() <= 200, "A flow needs between 1 and 200 hops");
        anyhow::ensure!(self.outcomes.len() <= 200 && self.rules.len() <= 200, "Too many outcomes or rules");
        let conds = |list: &[Cond]| -> anyhow::Result<Vec<CCond>> {
            list.iter()
                .map(|c| {
                    Ok(CCond {
                        hop: c.hop.clone(),
                        pattern: optional(&c.pattern)?,
                        exclude: optional(&c.exclude)?,
                        before: c.before.clone(),
                    })
                })
                .collect()
        };
        let hops = self
            .hops
            .iter()
            .map(|h| {
                anyhow::ensure!(!h.code.is_empty() && !h.service.is_empty(), "Every hop needs a code and a service pattern");
                Ok(CHop {
                    code: h.code.clone(),
                    name: h.name.clone(),
                    service: regex(&h.service)?,
                    message: optional(&h.message)?,
                    exclude: optional(&h.exclude)?,
                    optional: h.optional,
                    priority: h.priority,
                    skipped_if: h.skipped_if.clone(),
                    near: match &h.near {
                        Some(n) => Some((regex(&n.find)?, n.within_seconds.clamp(0.0, 3600.0), n.anchors.clone())),
                        None => None,
                    },
                })
            })
            .collect::<anyhow::Result<Vec<_>>>()?;
        Ok(Compiled {
            name: self.name.clone(),
            applies_when: optional(&self.applies_when)?,
            burst: self.burst_seconds.clamp(0.0, 3600.0),
            hops,
            outcomes: self
                .outcomes
                .iter()
                .map(|o| Ok((regex(&o.pattern)?, o.label.clone())))
                .collect::<anyhow::Result<_>>()?,
            rules: self
                .rules
                .iter()
                .map(|r| Ok((r.clone(), conds(&r.when)?, conds(&r.unless)?)))
                .collect::<anyhow::Result<_>>()?,
        })
    }
}

static HASH_SUFFIX: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(-\d{5}-deployment-[a-z0-9-]+|-deployment-[a-z0-9]+-[a-z0-9]{5}|-[a-f0-9]{6,10}-[a-z0-9]{5}|-\d{1,3})$").unwrap());
static PREFIX: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(?:\[?\d{4}-\d\d-\d\d[T ]\d\d:\d\d:\d\d(?:[.,]\d+)?(?:Z|[+-]\d\d:?\d\d)?\]?\s*)?(?:(?:TRACE|DEBUG|INFO|WARN|WARNING|ERROR|FATAL)\s+)?")
        .unwrap()
});
static SIGNAL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?i)\b(outcome|status|httpStatus|result|stream|messageId|errorCode)["']?\s*(?:=|:| - )\s*["']?([A-Za-z0-9_./-]{1,60})"#).unwrap()
});
static THOUSANDS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(\d),(\d{3})\b").unwrap());

/// "orders-7f8d9c-x2k4p" and ".../default/orders" both read as "orders".
pub fn service_name(source: &str) -> String {
    let last = source.trim_end_matches('/').rsplit('/').next().unwrap_or(source);
    HASH_SUFFIX.replace(last, "").into_owned()
}

fn summary(text: &str) -> String {
    let body = &text[PREFIX.find(text).map_or(0, |m| m.end())..];
    let flat = body.split_whitespace().collect::<Vec<_>>().join(" ");
    match flat.char_indices().nth(160) {
        Some((i, _)) => format!("{}…", &flat[..i]),
        None => flat,
    }
}

impl Compiled {
    pub fn sides(&self) -> Vec<Side> {
        self.hops
            .iter()
            .filter_map(|h| {
                h.near.as_ref().map(|(find, _, _)| Side {
                    service: h.service.clone(),
                    find: find.clone(),
                })
            })
            .collect()
    }

    fn classify(&self, service: &str, text: &str) -> Option<usize> {
        let fits = |h: &CHop| {
            h.near.is_none()
                && h.service.is_match(service)
                && h.message.as_ref().is_none_or(|m| m.is_match(text))
                && !h.exclude.as_ref().is_some_and(|x| x.is_match(text))
        };
        self.hops
            .iter()
            .position(|h| h.priority && fits(h))
            .or_else(|| self.hops.iter().position(|h| !h.priority && fits(h)))
            // A line with the value from a service that is otherwise only found by time.
            .or_else(|| {
                self.hops.iter().position(|h| {
                    h.near.is_some()
                        && h.service.is_match(service)
                        && h.message.as_ref().is_none_or(|m| m.is_match(text))
                        && !h.exclude.as_ref().is_some_and(|x| x.is_match(text))
                })
            })
    }

    fn labels(&self, text: &str) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for (re, template) in &self.outcomes {
            let Some(c) = re.captures(text) else { continue };
            let mut label = String::new();
            c.expand(template, &mut label);
            let mut label = label.split_whitespace().collect::<Vec<_>>().join(" ");
            while THOUSANDS.is_match(&label) {
                label = THOUSANDS.replace_all(&label, "$1$2").into_owned();
            }
            if !label.is_empty() && !out.contains(&label) {
                out.push(label);
            }
        }
        out
    }

    /// How well the flow explains these lines; None when it does not apply.
    fn score(&self, lines: &[Input]) -> Option<(bool, usize)> {
        let scoped = match &self.applies_when {
            Some(re) => {
                if !lines.iter().any(|l| re.is_match(&l.service) || re.is_match(&l.text)) {
                    return None;
                }
                true
            }
            None => false,
        };
        let mapped = lines.iter().filter(|l| self.classify(&l.service, &l.text).is_some()).count();
        (mapped > 0 && mapped * 4 >= lines.len()).then_some((scoped, mapped))
    }
}

/// The saved flow that fits best, if any.
pub fn choose<'a>(flows: &'a [Compiled], lines: &[Input]) -> Option<&'a Compiled> {
    flows
        .iter()
        .filter_map(|f| f.score(lines).map(|s| (s, f)))
        .max_by_key(|(s, _)| *s)
        .map(|(_, f)| f)
}

struct Event {
    hop: Option<usize>,
    line: Input,
    labels: Vec<String>,
}

fn sorted(mut lines: Vec<Input>) -> Vec<Input> {
    lines.sort_by_key(|l| (l.timestamp.is_none(), l.timestamp));
    lines
}

/// `matched` contain the searched value; `side` are candidate lines for hops found by time.
pub fn build(flow: Option<&Compiled>, matched: Vec<Input>, side: Vec<Input>) -> Trace {
    match flow {
        Some(flow) => with_flow(flow, matched, side),
        None => without_flow(matched),
    }
}

fn without_flow(matched: Vec<Input>) -> Trace {
    let mut codes: HashMap<String, usize> = HashMap::new();
    let mut rows: Vec<(Row, Vec<String>, Option<DateTime<Utc>>)> = Vec::new();
    let mut open: HashMap<String, usize> = HashMap::new();
    let mut failed_at = None;
    for line in sorted(matched) {
        let service = service_name(&line.service);
        let next = codes.len() + 1;
        let code = *codes.entry(service.clone()).or_insert(next);
        let labels: Vec<String> = SIGNAL
            .captures_iter(&line.text)
            .map(|c| format!("{}={}", &c[1], c[2].trim_end_matches(['.', '-'])))
            .collect();
        if line.error && failed_at.is_none() {
            failed_at = Some(service.clone());
        }
        if let Some(&i) = open.get(&service) {
            let (row, have, last) = &mut rows[i];
            if line.timestamp.zip(*last).is_some_and(|(a, b)| (a - b).num_milliseconds() <= 2000) && row.error == line.error {
                have.extend(labels.into_iter().filter(|l| !have.contains(l)).collect::<Vec<_>>());
                *last = line.timestamp;
                continue;
            }
        }
        open.insert(service.clone(), rows.len());
        rows.push((
            Row {
                timestamp: line.timestamp,
                code: code.to_string(),
                hop: service.clone(),
                service: line.service.clone(),
                outcome: summary(&line.text),
                error: line.error,
                source: line.source,
                line_no: line.line_no,
            },
            labels,
            line.timestamp,
        ));
    }
    let rows: Vec<Row> = rows
        .into_iter()
        .map(|(mut row, labels, _)| {
            // An error keeps its own words; otherwise the recognised fields read best.
            if !labels.is_empty() && !row.error {
                row.outcome = labels.join(", ");
            }
            row
        })
        .collect();
    let (status, level) = match (&failed_at, rows.last()) {
        (Some(s), _) => (format!("error seen in {s}"), "error"),
        (None, Some(last)) => (format!("no error seen, last in {}", last.hop), "ok"),
        (None, None) => ("not found".to_string(), "warning"),
    };
    Trace {
        flow: String::new(),
        status,
        level: level.into(),
        notes: Vec::new(),
        rows,
        missing: Vec::new(),
    }
}

fn with_flow(flow: &Compiled, matched: Vec<Input>, side: Vec<Input>) -> Trace {
    let mut events: Vec<Event> = sorted(matched)
        .into_iter()
        .map(|line| Event {
            hop: flow.classify(&line.service, &line.text),
            labels: flow.labels(&line.text),
            line,
        })
        .collect();

    // Lines that lack the value join the hop whose anchor is closest in time.
    let anchors: Vec<(String, DateTime<Utc>)> = events
        .iter()
        .filter_map(|e| Some((flow.hops[e.hop?].code.clone(), e.line.timestamp?)))
        .collect();
    let mut seen: HashSet<(Option<DateTime<Utc>>, String)> = events.iter().map(|e| (e.line.timestamp, e.line.text.clone())).collect();
    for line in side {
        let Some(at) = line.timestamp else { continue };
        let best = flow
            .hops
            .iter()
            .enumerate()
            .filter_map(|(i, h)| {
                let (find, within, after) = h.near.as_ref()?;
                if !h.service.is_match(&line.service) || !find.is_match(&line.text) {
                    return None;
                }
                if !h.message.as_ref().is_none_or(|m| m.is_match(&line.text)) || h.exclude.as_ref().is_some_and(|x| x.is_match(&line.text)) {
                    return None;
                }
                let gap = anchors
                    .iter()
                    .filter(|(code, _)| after.contains(code))
                    .map(|(_, t)| (at - *t).num_milliseconds().abs())
                    .min()?;
                (gap as f64 <= within * 1000.0).then_some((gap, i))
            })
            .min();
        if let Some((_, hop)) = best
            && seen.insert((line.timestamp, line.text.clone()))
        {
            events.push(Event {
                hop: Some(hop),
                labels: flow.labels(&line.text),
                line,
            });
        }
    }
    events.sort_by_key(|e| (e.line.timestamp.is_none(), e.line.timestamp));

    let code = |e: &Event| e.hop.map(|h| flow.hops[h].code.as_str()).unwrap_or("");
    let first = |hop: &str| events.iter().filter(|e| code(e) == hop).find_map(|e| e.line.timestamp);
    let holds = |c: &CCond| {
        if let (Some(hop), Some(other)) = (&c.hop, &c.before) {
            // Under 50 ms is clock skew between machines, not an order.
            if !first(hop).zip(first(other)).is_some_and(|(a, b)| (b - a).num_milliseconds() > 50) {
                return false;
            }
        }
        events.iter().any(|e| {
            c.hop.as_deref().is_none_or(|h| code(e) == h)
                && c.pattern.as_ref().is_none_or(|p| p.is_match(&e.line.text))
                && !c.exclude.as_ref().is_some_and(|x| x.is_match(&e.line.text))
        })
    };
    let mut status = None;
    let mut notes = Vec::new();
    for (rule, when, unless) in &flow.rules {
        if events.is_empty() || when.is_empty() || !when.iter().all(holds) || unless.iter().any(holds) {
            continue;
        }
        if let (Some(s), None) = (&rule.status, &status) {
            status = Some((s.clone(), if rule.level.is_empty() { "ok".to_string() } else { rule.level.clone() }));
        }
        if let Some(n) = &rule.note {
            notes.push(Note {
                level: rule.level.clone(),
                text: n.clone(),
            });
        }
    }

    let seen_codes: HashSet<&str> = events.iter().map(code).collect();
    let missing: Vec<String> = if events.is_empty() {
        Vec::new()
    } else {
        flow.hops
            .iter()
            .filter(|h| !h.optional && !seen_codes.contains(h.code.as_str()) && !h.skipped_if.iter().any(|s| seen_codes.contains(s.as_str())))
            .map(|h| h.code.clone())
            .collect()
    };
    let (status, level) = status.unwrap_or_else(|| {
        if events.is_empty() {
            return ("not found".into(), "warning".into());
        }
        if let Some(e) = events.iter().find(|e| e.line.error) {
            let at = e.hop.map_or_else(
                || service_name(&e.line.service),
                |h| format!("hop {} ({})", flow.hops[h].code, flow.hops[h].name),
            );
            return (format!("error seen at {at}"), "error".into());
        }
        match events.iter().rev().find_map(|e| e.hop) {
            _ if missing.is_empty() => ("completed".into(), "ok".into()),
            Some(h) => (
                format!("in progress, last seen at hop {} ({})", flow.hops[h].code, flow.hops[h].name),
                "warning".into(),
            ),
            None => ("in progress".into(), "warning".into()),
        }
    });

    // One row per burst of a hop on a service, even when other services' lines fall in between.
    let mut rows: Vec<Row> = Vec::new();
    let mut labels: Vec<Vec<String>> = Vec::new();
    let mut open: HashMap<(usize, String), (usize, DateTime<Utc>)> = HashMap::new();
    for e in &events {
        let key = e.hop.map(|h| (h, e.line.service.clone()));
        if let (Some(key), Some(at)) = (&key, e.line.timestamp) {
            if let Some((i, last)) = open.get(key).copied()
                && (at - last).num_milliseconds() as f64 <= flow.burst * 1000.0
            {
                let new: Vec<String> = e.labels.iter().filter(|l| !labels[i].contains(l)).cloned().collect();
                labels[i].extend(new);
                rows[i].error |= e.line.error;
                open.insert(key.clone(), (i, at));
                continue;
            }
            open.insert(key.clone(), (rows.len(), at));
        }
        let (row_code, hop) = match e.hop {
            Some(h) => (flow.hops[h].code.clone(), flow.hops[h].name.clone()),
            None => (String::new(), format!("unmapped ({})", service_name(&e.line.service))),
        };
        rows.push(Row {
            timestamp: e.line.timestamp,
            code: row_code,
            hop,
            service: e.line.service.clone(),
            outcome: summary(&e.line.text),
            error: e.line.error,
            source: e.line.source,
            line_no: e.line.line_no,
        });
        labels.push(e.labels.clone());
    }
    for (row, l) in rows.iter_mut().zip(labels) {
        if !l.is_empty() {
            row.outcome = l.join(", ");
        }
    }
    Trace {
        flow: flow.name.clone(),
        status,
        level,
        notes,
        rows,
        missing,
    }
}

/// The matched lines of a search, ready to trace.
pub fn inputs(sources: &[SourceResult]) -> Vec<Input> {
    sources
        .iter()
        .enumerate()
        .flat_map(|(i, s)| {
            s.blocks.iter().flatten().filter(|l| l.is_match).map(move |l| Input {
                timestamp: l.timestamp,
                source: i,
                service: s.info.pod.clone(),
                text: l.original.clone(),
                line_no: l.line_no,
                error: l.detections.iter().any(|d| d.severity != "low"),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn line(ms: i64, service: &str, text: &str) -> Input {
        Input {
            timestamp: Utc.timestamp_millis_opt(1_790_000_000_000 + ms).single(),
            source: 0,
            service: service.into(),
            text: text.into(),
            line_no: 1,
            error: text.contains("ERROR"),
        }
    }

    fn flow() -> Compiled {
        serde_json::from_str::<Flow>(
            r#"{"name":"checkout","hops":[
              {"code":"1","name":"Request in","service":"frontend"},
              {"code":"2","name":"Login check","service":"auth","near":{"find":"authenticate","within_seconds":2,"anchors":["1"]}},
              {"code":"3","name":"Pay","service":"payment"},
              {"code":"4","name":"Notify","service":"notify","optional":true}],
             "outcomes":[{"pattern":"reqSeq=([0-9,]+)","label":"reqSeq=$1"}],
             "rules":[{"status":"declined","level":"error","when":[{"hop":"3","pattern":"declined"}]},
                      {"status":"paid","level":"ok","when":[{"hop":"3","pattern":"charged"}]}]}"#,
        )
        .unwrap()
        .compile()
        .unwrap()
    }

    #[test]
    fn maps_hops_joins_by_time_and_lists_missing() {
        let t = build(
            Some(&flow()),
            vec![
                line(0, "frontend-1", "received AP1 reqSeq=2,163"),
                line(300, "frontend-1", "sent AP1 reqSeq=2163"),
            ],
            vec![
                line(500, "auth-1", "authenticate() ok"),
                line(60_000, "auth-1", "authenticate() ok, someone else"),
            ],
        );
        assert_eq!(t.rows.iter().map(|r| r.code.as_str()).collect::<Vec<_>>(), ["1", "2"]);
        assert_eq!(t.rows[0].outcome, "reqSeq=2163");
        assert_eq!(t.missing, ["3"]);
        assert!(t.status.starts_with("in progress, last seen at hop 2"));
    }

    #[test]
    fn rules_name_the_status_and_choice_needs_a_fit() {
        let f = [flow()];
        let lines = vec![line(0, "frontend-1", "AP1"), line(100, "payment-1", "charged AP1")];
        assert!(choose(&f, &lines).is_some());
        assert_eq!(build(Some(&f[0]), lines, vec![]).status, "paid");
        assert!(choose(&f, &[line(0, "other", "AP1")]).is_none());
    }

    #[test]
    fn works_without_any_flow() {
        let t = build(
            None,
            vec![
                line(0, "orders-7f8d9c4b1-x2k4p", "2026-01-01 10:00:00 INFO got AP1 status=NEW"),
                line(900, "/aws/eks/c/default/billing", "ERROR AP1 boom"),
            ],
            vec![],
        );
        assert_eq!(t.rows.iter().map(|r| r.hop.as_str()).collect::<Vec<_>>(), ["orders", "billing"]);
        assert_eq!(t.rows[0].outcome, "status=NEW");
        assert_eq!(t.status, "error seen in billing");
    }
}
