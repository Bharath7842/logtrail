//! Scans one log, line by line, in bounded memory.
use super::context_extractor::ContextExtractor;
use super::text_replace::Replacer;
use super::timestamps;
use super::types::*;
use crate::detection::error_detector::ErrorDetector;
use crate::masking::mask;
use crate::trace::Side;
use aho_corasick::AhoCorasick;
use chrono::{DateTime, FixedOffset, Utc};
use regex::{Regex, RegexBuilder};
use std::sync::Arc;
use tokio::io::{AsyncBufRead, AsyncBufReadExt};
use tokio_util::sync::CancellationToken;

pub const MAX_LINE: usize = 64 * 1024;
pub const MAX_KEPT_LINES: usize = 4000;

pub enum Matcher {
    Literal { ac: AhoCorasick, terms: Vec<String>, exact: bool },
    Regex(Vec<(Regex, String)>),
}

pub fn split_values(value: &str) -> Vec<String> {
    value.lines().map(str::trim).filter(|s| !s.is_empty()).map(String::from).collect()
}

impl Matcher {
    pub fn new(value: &str, mode: MatchMode, case_sensitive: bool) -> anyhow::Result<Self> {
        let terms = split_values(value);
        anyhow::ensure!(!terms.is_empty(), "Enter the ID or text to search for");
        anyhow::ensure!(
            terms.len() <= 50 && terms.iter().all(|t| t.len() <= 500),
            "Search for up to 50 values of 500 characters each"
        );
        if mode == MatchMode::Regex {
            let compiled = terms
                .into_iter()
                .map(|t| {
                    let re = RegexBuilder::new(&t).case_insensitive(!case_sensitive).size_limit(1 << 20).build()?;
                    Ok((re, t))
                })
                .collect::<Result<Vec<_>, regex::Error>>()?;
            return Ok(Self::Regex(compiled));
        }
        let ac = AhoCorasick::builder().ascii_case_insensitive(!case_sensitive).build(&terms)?;
        Ok(Self::Literal {
            ac,
            terms,
            exact: mode == MatchMode::Exact,
        })
    }

    /// The searched values present in this line.
    pub fn matches(&self, line: &str) -> Vec<String> {
        let mut found = Vec::new();
        match self {
            Self::Literal { ac, terms, exact } => {
                for m in ac.find_overlapping_iter(line) {
                    let whole = !exact
                        || (!line[..m.start()].chars().next_back().is_some_and(char::is_alphanumeric)
                            && !line[m.end()..].chars().next().is_some_and(char::is_alphanumeric));
                    let term = &terms[m.pattern().as_usize()];
                    if whole && !found.contains(term) {
                        found.push(term.clone());
                    }
                }
            }
            Self::Regex(list) => {
                for (re, term) in list {
                    if re.is_match(line) {
                        found.push(term.clone());
                    }
                }
            }
        }
        found
    }
}

/// Settings shared by every source in one search.
pub struct Plan {
    pub matcher: Matcher,
    pub detector: Option<ErrorDetector>,
    pub replacer: Replacer,
    pub since: Option<DateTime<Utc>>,
    pub until: Option<DateTime<Utc>>,
    pub before: usize,
    pub after: usize,
    /// Lines kept from one log, matches and their context together.
    pub max_lines: usize,
    pub max_bytes: u64,
    pub now: DateTime<Utc>,
    pub cancel: CancellationToken,
    /// Services whose lines are needed even without the value.
    pub sides: Vec<Side>,
}

struct Raw {
    ts: Option<DateTime<Utc>>,
    text: String,
    matched: Vec<String>,
}

pub struct Scanner {
    plan: Arc<Plan>,
    extractor: ContextExtractor<Raw>,
    offset: FixedOffset,
    last_ts: Option<DateTime<Utc>>,
    line_no: u64,
    bytes: u64,
    matches: u64,
    long_lines: bool,
    untimed: bool,
    /// The last time a line carried itself, with the source's time for that line.
    own: Option<(DateTime<Utc>, DateTime<Utc>)>,
    finds: Vec<Regex>,
    side: Vec<SideLine>,
}

impl Scanner {
    pub fn new(plan: Arc<Plan>, offset: FixedOffset) -> Self {
        let extractor = ContextExtractor::new(plan.before, plan.after, plan.max_lines);
        Self {
            plan,
            extractor,
            offset,
            last_ts: None,
            line_no: 0,
            bytes: 0,
            matches: 0,
            long_lines: false,
            untimed: false,
            own: None,
            finds: Vec::new(),
            side: Vec::new(),
        }
    }

    /// Names the log being read, so lines a flow needs can be kept.
    pub fn for_service(mut self, service: &str) -> Self {
        self.finds = self.plan.sides.iter().filter(|s| s.service.is_match(service)).map(|s| s.find.clone()).collect();
        self
    }

    /// The application's own time is better than the collector's, when both plainly mean the same moment.
    /// Later lines of a multi-line entry take the time of its first line.
    fn time_of(&mut self, source: Option<DateTime<Utc>>, text: &str) -> Option<DateTime<Utc>> {
        let own = timestamps::parse(text, self.offset, self.plan.now);
        let Some(source) = source else { return own.or(self.last_ts) };
        match own {
            Some(t) if (t - source).num_seconds().abs() <= 120 => {
                self.own = Some((t, source));
                Some(t)
            }
            _ => match self.own {
                Some((t, at)) if (source - at).num_milliseconds().abs() <= 5000 => Some(t),
                _ => Some(source),
            },
        }
    }

    /// `ts` is the time reported by the log source, when it has one.
    pub fn feed(&mut self, ts: Option<DateTime<Utc>>, text: &str) {
        self.line_no += 1;
        let ts = self.time_of(ts, text);
        self.last_ts = ts;
        if let Some(t) = ts {
            if self.plan.since.is_some_and(|s| t < s) || self.plan.until.is_some_and(|u| t > u) {
                return;
            }
        } else if self.plan.since.is_some() || self.plan.until.is_some() {
            self.untimed = true;
        }
        if self.side.len() < 2000 && self.finds.iter().any(|f| f.is_match(text)) {
            self.side.push(SideLine {
                timestamp: ts,
                text: mask(text).into_owned(),
            });
        }
        let matched = self.plan.matcher.matches(text);
        let is_match = !matched.is_empty();
        self.matches += u64::from(is_match);
        self.extractor.push(
            self.line_no,
            is_match,
            Raw {
                ts,
                text: text.to_string(),
                matched,
            },
        );
    }

    /// Reads until end, size limit or cancel. `k8s_times` strips the leading API timestamp.
    pub async fn read<R: AsyncBufRead + Unpin>(&mut self, mut reader: R, k8s_times: bool) -> std::io::Result<()> {
        let mut buf = Vec::new();
        loop {
            let chunk = tokio::select! {
                _ = self.plan.cancel.cancelled() => return Ok(()),
                c = reader.fill_buf() => c?,
            };
            if chunk.is_empty() {
                break;
            }
            let newline = chunk.iter().position(|b| *b == b'\n');
            let take = newline.map_or(chunk.len(), |i| i + 1);
            let room = MAX_LINE.saturating_sub(buf.len());
            let content = newline.unwrap_or(chunk.len());
            buf.extend_from_slice(&chunk[..content.min(room)]);
            self.long_lines |= content > room;
            reader.consume(take);
            self.bytes += take as u64;
            if newline.is_some() {
                self.line(&buf, k8s_times);
                buf.clear();
            }
            if self.bytes > self.plan.max_bytes {
                return Err(std::io::Error::other(format!(
                    "stopped after {} MB; narrow the time range to see the rest",
                    self.plan.max_bytes / 1_048_576
                )));
            }
        }
        if !buf.is_empty() {
            self.line(&buf, k8s_times);
        }
        Ok(())
    }

    fn line(&mut self, bytes: &[u8], k8s_times: bool) {
        let text = String::from_utf8_lossy(bytes);
        let text = text.trim_end_matches('\r');
        if k8s_times
            && let Some((stamp, rest)) = text.split_once(' ')
            && let Ok(t) = DateTime::parse_from_rfc3339(stamp)
        {
            self.feed(Some(t.with_timezone(&Utc)), rest);
            return;
        }
        self.feed(None, text);
    }

    pub fn finish(self, info: SourceInfo, keywords: &[String], failure: Option<String>) -> SourceResult {
        let mut out = SourceResult {
            info,
            lines_scanned: self.line_no,
            match_count: self.matches,
            ..Default::default()
        };
        if self.long_lines {
            out.warnings.push("Very long lines were cut at 64 KB".into());
        }
        if self.untimed {
            out.warnings
                .push("Some lines have no readable time, so the time range could not filter them".into());
        }
        if self.extractor.truncated {
            out.warnings
                .push(format!("Only the first {} context lines are shown; narrow the search", self.plan.max_lines));
        }
        let mut seen: Vec<bool> = vec![false; keywords.len()];
        let lowered: Vec<String> = keywords.iter().map(|k| k.to_lowercase()).collect();
        let (mut error_on_match, mut trouble_nearby) = (false, false);
        for block in self.extractor.finish() {
            let lines = block
                .into_iter()
                .map(|(line_no, is_match, raw)| {
                    let detections = self.plan.detector.as_ref().map(|d| d.detect(&raw.text)).unwrap_or_default();
                    let is_error = detections.iter().any(|d| d.severity != "low");
                    out.error_count += u64::from(is_error);
                    error_on_match |= is_match && is_error;
                    trouble_nearby |= !detections.is_empty();
                    let lower = raw.text.to_lowercase();
                    for (i, k) in lowered.iter().enumerate() {
                        seen[i] |= lower.contains(k.as_str());
                    }
                    let original = mask(&raw.text).into_owned();
                    let display = self.plan.replacer.apply(&original);
                    ResultLine {
                        line_no,
                        timestamp: raw.ts,
                        original,
                        display,
                        is_match,
                        matched: raw.matched,
                        detections,
                    }
                })
                .collect();
            out.blocks.push(lines);
        }
        out.keywords = keywords.iter().zip(seen).map(|(k, found)| KeywordHit { keyword: k.clone(), found }).collect();
        let failed = failure.is_some();
        if let Some(f) = failure {
            out.warnings.push(mask(&f).into_owned());
        }
        out.side = self.side;
        out.status = if out.match_count == 0 {
            if failed { SourceStatus::Incomplete } else { SourceStatus::NotSeen }
        } else if error_on_match {
            SourceStatus::Error
        } else if trouble_nearby {
            SourceStatus::Warning
        } else {
            SourceStatus::NoErrorSeen
        };
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_means_whole_id() {
        let m = Matcher::new("123\nabc-9", MatchMode::Exact, false).unwrap();
        assert_eq!(m.matches("txn=123, ok"), vec!["123"]);
        assert_eq!(m.matches("order ABC-9 done"), vec!["abc-9"]);
        assert!(m.matches("txn=41235").is_empty());
        let p = Matcher::new("123", MatchMode::Partial, false).unwrap();
        assert_eq!(p.matches("txn=41235").len(), 1);
    }

    fn plan(value: &str) -> Arc<Plan> {
        Arc::new(Plan {
            matcher: Matcher::new(value, MatchMode::Exact, false).unwrap(),
            detector: Some(ErrorDetector::new(vec![]).unwrap()),
            replacer: Replacer::new(&[]).unwrap(),
            since: None,
            until: None,
            before: 2,
            after: 2,
            max_lines: MAX_KEPT_LINES,
            max_bytes: 1 << 20,
            now: Utc::now(),
            cancel: CancellationToken::new(),
            sides: Vec::new(),
        })
    }

    #[tokio::test]
    async fn status_separates_confirmed_from_nearby() {
        let scan = |log: &'static str| async move {
            let mut s = Scanner::new(plan("7"), FixedOffset::east_opt(0).unwrap());
            s.read(log.as_bytes(), false).await.unwrap();
            s.finish(SourceInfo::default(), &[], None).status
        };
        assert_eq!(scan("start id 7\nERROR db down for 7\n").await, SourceStatus::Error);
        assert_eq!(scan("start id 7\nERROR something else\n").await, SourceStatus::Warning);
        assert_eq!(scan("start id 7\ndone\n").await, SourceStatus::NoErrorSeen);
        assert_eq!(scan("nothing\n").await, SourceStatus::NotSeen);
    }
}
