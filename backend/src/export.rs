use crate::search::parallel_search::SearchResults;
use std::fmt::Write;

pub fn txt(r: &SearchResults) -> String {
    let mut out = format!(
        "Search: {}\nStarted: {}\nSources searched: {}, with matches: {}\n",
        r.searched.join(", "),
        r.started,
        r.summary.sources,
        r.summary.sources_with_matches
    );
    for w in &r.warnings {
        let _ = writeln!(out, "Warning: {w}");
    }
    for s in &r.sources {
        let _ = write!(
            out,
            "\n=== {} / {} {} [{:?}] matches={} ===\n",
            s.info.namespace, s.info.pod, s.info.container, s.status, s.match_count
        );
        for w in &s.warnings {
            let _ = writeln!(out, "  note: {w}");
        }
        for (i, block) in s.blocks.iter().enumerate() {
            if i > 0 {
                out.push_str("  ...\n");
            }
            for l in block {
                let time = l.timestamp.map(|t| t.to_rfc3339()).unwrap_or_default();
                let _ = writeln!(out, "{} {time} {}", if l.is_match { ">" } else { " " }, l.original);
            }
        }
    }
    out
}

/// Quotes a CSV field and stops spreadsheets from running it as a formula.
fn csv_field(v: &str) -> String {
    let guard = if v.starts_with(['=', '+', '-', '@', '\t', '\r']) { "'" } else { "" };
    format!("\"{guard}{}\"", v.replace('"', "\"\""))
}

pub fn csv(r: &SearchResults) -> String {
    let mut out = String::from("cluster,namespace,pod,display_name,container,node,line,timestamp,is_match,classification,severity,original\r\n");
    for s in &r.sources {
        for l in s.blocks.iter().flatten() {
            let d = l.detections.first();
            let row = [
                s.info.cluster.as_str(),
                &s.info.namespace,
                &s.info.pod,
                &s.info.display_name,
                &s.info.container,
                &s.info.node,
                &l.line_no.to_string(),
                &l.timestamp.map(|t| t.to_rfc3339()).unwrap_or_default(),
                if l.is_match { "yes" } else { "no" },
                d.map_or("", |d| &d.classification),
                d.map_or("", |d| &d.severity),
                &l.original,
            ];
            let _ = write!(out, "{}\r\n", row.map(csv_field).join(","));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn csv_cannot_run_formulas() {
        assert_eq!(super::csv_field("=HYPERLINK(\"x\")"), "\"'=HYPERLINK(\"\"x\"\")\"");
    }
}
