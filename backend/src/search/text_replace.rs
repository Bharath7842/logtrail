//! Search-and-replace rules. They only ever change the display copy.
use crate::configuration::search_rules::SearchRule;
use regex::{NoExpand, Regex, RegexBuilder};
use std::borrow::Cow;

pub struct Replacer {
    rules: Vec<(Regex, String)>,
}

impl Replacer {
    pub fn new(rules: &[SearchRule]) -> anyhow::Result<Self> {
        let mut compiled = Vec::new();
        for r in rules.iter().filter(|r| r.enabled && !r.search_text.is_empty()) {
            let pattern = if r.matching_mode == "regex" {
                r.search_text.clone()
            } else {
                regex::escape(&r.search_text)
            };
            let re = RegexBuilder::new(&pattern)
                .case_insensitive(!r.case_sensitive)
                .size_limit(1 << 20)
                .build()
                .map_err(|e| anyhow::anyhow!("rule \"{}\": {e}", r.search_text))?;
            compiled.push((re, r.replacement_text.clone()));
        }
        Ok(Self { rules: compiled })
    }

    pub fn apply(&self, line: &str) -> String {
        let mut out = Cow::Borrowed(line);
        for (re, to) in &self.rules {
            if let Cow::Owned(next) = re.replace_all(&out, NoExpand(to)) {
                out = Cow::Owned(next);
            }
        }
        out.into_owned()
    }
}
