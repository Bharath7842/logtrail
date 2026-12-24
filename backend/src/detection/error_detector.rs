//! Deterministic error detection. Built-in rules cover errors, exceptions, timeouts and connectivity;
//! admins can add their own.
use crate::search::types::Detection;
use regex::{Regex, RegexBuilder, RegexSet};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DetectionRule {
    pub name: String,
    pub pattern: String,
    pub classification: String,
    pub severity: String,
}

const BUILTIN: &[(&str, &str, &str, &str)] = &[
    (
        "ERROR",
        r#"\bERROR\b|\[error\]|(?i:"(?:level|severity)"\s*:\s*"error")|(?i:\blevel=error\b)|^\s*(?:fail|error):|\bERR\b"#,
        "Error",
        "high",
    ),
    (
        "FATAL",
        r#"\bFATAL\b|\bCRITICAL\b|^\s*crit:|(?i:"(?:level|severity)"\s*:\s*"(?:fatal|critical)")|(?i:\blevel=fatal\b)|^panic: "#,
        "Critical",
        "critical",
    ),
    (
        "Exception",
        r"\b[A-Za-z0-9_.$]*Exception\b|Traceback \(most recent call last\)|\bStacktrace\b|UnhandledPromiseRejection|(?i:unhandled exception)|^goroutine \d+ \[|\b(?:Type|Reference|Value|Key|Attribute|Runtime)Error\b",
        "Exception",
        "high",
    ),
    (
        "Timeout",
        r"(?i:\btime[d]?[ -]?out\b|\btimeout\b|TimeoutException|deadline exceeded|\bETIMEDOUT\b)",
        "Timeout",
        "high",
    ),
    (
        "Connection refused",
        r"(?i:connection refused|\bECONNREFUSED\b)",
        "Connectivity failure",
        "high",
    ),
    (
        "Connection reset",
        r"(?i:connection reset|\bECONNRESET\b|broken pipe)",
        "Connectivity failure",
        "high",
    ),
    (
        "Database connection failed",
        r"(?i:database connection failed|could not connect to (?:the )?(?:database|server)|unable to acquire jdbc connection|CannotGetJdbcConnectionException)",
        "Database failure",
        "high",
    ),
    (
        "OutOfMemoryError",
        r"OutOfMemoryError|\bOOMKilled\b|(?i:out of memory|heap out of memory)",
        "Resource failure",
        "critical",
    ),
    (
        "Retry failed",
        r"(?i:retr(?:y|ies) (?:failed|exhausted)|max retries (?:exceeded|reached))",
        "Retry failure",
        "medium",
    ),
    (
        "HTTP 500",
        r#"(?i:\bHTTP(?:/[\d.]+)?"?\s+500\b|\bstatus(?:[ _]?code)?["']?\s*[=:]\s*500\b)"#,
        "Server error",
        "high",
    ),
    (
        "HTTP 502",
        r#"(?i:\bHTTP(?:/[\d.]+)?"?\s+502\b|\bstatus(?:[ _]?code)?["']?\s*[=:]\s*502\b|bad gateway)"#,
        "Gateway error",
        "high",
    ),
    (
        "HTTP 503",
        r#"(?i:\bHTTP(?:/[\d.]+)?"?\s+503\b|\bstatus(?:[ _]?code)?["']?\s*[=:]\s*503\b|service unavailable)"#,
        "Service unavailable",
        "high",
    ),
    (
        "WARN",
        r#"\bWARN(?:ING)?\b|(?i:"(?:level|severity)"\s*:\s*"warn(?:ing)?")|(?i:\blevel=warn\b)"#,
        "Warning",
        "low",
    ),
];

pub fn builtin_rules() -> Vec<DetectionRule> {
    BUILTIN
        .iter()
        .map(|(n, p, c, s)| DetectionRule {
            name: (*n).into(),
            pattern: (*p).into(),
            classification: (*c).into(),
            severity: (*s).into(),
        })
        .collect()
}

pub fn compile(pattern: &str) -> Result<Regex, regex::Error> {
    RegexBuilder::new(pattern).size_limit(1 << 20).build()
}

pub struct ErrorDetector {
    set: RegexSet,
    rules: Vec<DetectionRule>,
}

impl ErrorDetector {
    pub fn new(custom: Vec<DetectionRule>) -> anyhow::Result<Self> {
        let mut rules = builtin_rules();
        rules.extend(custom.into_iter().filter(|r| compile(&r.pattern).is_ok()));
        let set = regex::RegexSetBuilder::new(rules.iter().map(|r| r.pattern.as_str()))
            .size_limit(1 << 24)
            .build()?;
        Ok(Self { set, rules })
    }

    pub fn detect(&self, line: &str) -> Vec<Detection> {
        self.set
            .matches(line)
            .into_iter()
            .map(|i| {
                let r = &self.rules[i];
                Detection {
                    classification: r.classification.clone(),
                    severity: r.severity.clone(),
                    rule: r.name.clone(),
                }
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_common_formats() {
        let d = ErrorDetector::new(vec![]).unwrap();
        let class = |l: &str| d.detect(l).into_iter().map(|x| x.classification).collect::<Vec<_>>();
        assert!(class("2026-01-01 ERROR o.s.Boot - boom").contains(&"Error".to_string()));
        assert!(class("java.net.SocketTimeoutException: Read timed out").contains(&"Timeout".to_string()));
        assert!(class(r#"{"level":"fatal","msg":"x"}"#).contains(&"Critical".to_string()));
        assert!(class("GET /x HTTP/1.1\" 503").contains(&"Service unavailable".to_string()));
        assert!(class("errors=0 connectTimeout=30 amount=500 processed").is_empty());
    }
}
