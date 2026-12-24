//! Hides secrets in anything shown, stored or exported. Matching runs on the raw line first.
use regex::Regex;
use std::borrow::Cow;
use std::sync::LazyLock;

static RULES: LazyLock<Vec<(Regex, &'static str)>> = LazyLock::new(|| {
    [
        (r#"(?i)(authorization["']?\s*[:=]\s*["']?(?:bearer|basic)\s+)[^\s"',;]+"#, "${1}********"),
        (r#"(?i)(\b(?:bearer)\s+)[A-Za-z0-9._~+/=-]{16,}"#, "${1}********"),
        (r#"(?i)((?:password|passwd|pwd|secret|client[_-]?secret|api[_-]?key|access[_-]?key|access[_-]?token|refresh[_-]?token|auth[_-]?token|token)["']?\s*[:=]\s*["']?)[^\s"',;&}*]+"#, "${1}********"),
        (r"eyJ[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{8,}", "********"),
        (r"\b(?:AKIA|ASIA)[0-9A-Z]{16}\b", "********"),
        (r"-----BEGIN [A-Z ]*PRIVATE KEY-----.*", "********"),
        (r"(?i)\b([a-z][a-z0-9+.-]*://[^/\s:@]+:)[^/\s@]+@", "${1}********@"),
    ]
    .into_iter()
    .map(|(p, r)| (Regex::new(p).expect("mask rule"), r))
    .collect()
});

pub fn mask(line: &str) -> Cow<'_, str> {
    let mut out = Cow::Borrowed(line);
    for (re, rep) in RULES.iter() {
        if let Cow::Owned(next) = re.replace_all(&out, *rep) {
            out = Cow::Owned(next);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hides_secrets_but_keeps_ids() {
        let m = mask("txn=898888377 password=hunter2 Authorization: Bearer abcdefghijklmnop123 db postgres://app:s3cr3t@db/x");
        assert!(m.contains("898888377"));
        assert!(!m.contains("hunter2") && !m.contains("abcdefghijklmnop123") && !m.contains("s3cr3t"), "{m}");
    }
}
