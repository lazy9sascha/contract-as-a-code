use super::{Clause, FeatureMap, Status};
use crate::checker::Diagnostic;
use std::{collections::BTreeSet, fmt::Write};

fn section_name(headings: &[String]) -> String {
    if headings.is_empty() {
        "Clauses".into()
    } else {
        headings.join(" / ")
    }
}

fn html_text(text: &str) -> String {
    let mut escaped = String::new();
    for character in text.chars() {
        escaped.push_str(match character {
            '&' => "&amp;",
            '<' => "&lt;",
            '>' => "&gt;",
            '"' => "&quot;",
            '\'' => "&#39;",
            _ => {
                escaped.push(character);
                continue;
            }
        });
    }
    escaped
}

fn markdown_text(text: &str) -> String {
    let mut escaped = String::new();
    for character in text.chars() {
        match character {
            '\n' | '\r' => escaped.push(' '),
            '&' | '<' | '>' | '"' | '\'' | '|' | '`' | '\\' | '[' | ']' | '*' | '_' | '~' | '#'
            | '!' => write!(escaped, "&#{};", u32::from(character)).unwrap(),
            _ => escaped.push(character),
        }
    }
    escaped
}

fn receipts(clause: &Clause) -> String {
    let hashes = clause
        .evidence
        .iter()
        .filter_map(|entry| entry.report.receipt_sha256.as_deref())
        .chain(
            clause
                .gates
                .iter()
                .filter_map(|entry| entry.receipt_sha256.as_deref()),
        )
        .collect::<BTreeSet<_>>();
    hashes.into_iter().collect::<Vec<_>>().join(" · ")
}

pub(super) fn markdown(map: &FeatureMap) -> String {
    let counts = &map.summary;
    let mut page = format!(
        "# {} · Feature map\n\nContract {} · SHA-256 {}\n\nVerification mode `{}`\n\n\
         | Clauses | Current pass | Stale | Blocked | Unverified | Open decisions |\n\
         | ---: | ---: | ---: | ---: | ---: | ---: |\n\
         | {} | {} | {} | {} | {} | {} |\n\n",
        markdown_text(&map.title),
        markdown_text(&map.contract),
        map.contract_sha256,
        map.verification_mode.label(),
        counts.total_clauses,
        counts.current_pass,
        counts.stale,
        counts.blocked,
        counts.unverified,
        counts.open_decisions
    );
    let mut diagnostics = map.diagnostics.iter().collect::<Vec<_>>();
    for section in &map.sections {
        writeln!(
            page,
            "## {}\n\n| Clause | Status | Sentence | Cases | Verified cases | Receipt SHA-256 | Gate SHA-256 |\n\
             | --- | --- | --- | --- | --- | --- | --- |",
            markdown_text(&section_name(&section.headings))
        )
        .unwrap();
        for clause in &section.clauses {
            let cases = clause
                .cases
                .iter()
                .map(|case| markdown_text(&case.name))
                .collect::<Vec<_>>();
            let gates = clause
                .gates
                .iter()
                .map(|entry| entry.manifest_sha256.as_str())
                .collect::<Vec<_>>();
            writeln!(
                page,
                "| {} | {} | {} | {} | {}/{} | {} | {} |",
                clause.id,
                clause.status.slug(),
                markdown_text(&clause.sentence),
                cases.join(" · "),
                clause.verified_cases,
                clause.total_cases,
                receipts(clause),
                gates.join(" · ")
            )
            .unwrap();
            diagnostics.extend(
                clause
                    .gates
                    .iter()
                    .flat_map(|entry| entry.report.diagnostics()),
            );
        }
        page.push('\n');
    }
    if !map.open_decisions.is_empty() {
        page.push_str("## Open decisions\n\n");
        for decision in &map.open_decisions {
            writeln!(
                page,
                "- Line {} · {}",
                decision.line,
                markdown_text(&decision.text)
            )
            .unwrap();
        }
        page.push('\n');
    }
    if !diagnostics.is_empty() {
        page.push_str("## Diagnostics\n\n");
        for item in diagnostics {
            writeln!(
                page,
                "- {} · {} line {} · {}",
                item.code,
                markdown_text(&item.path),
                item.line,
                markdown_text(&item.message)
            )
            .unwrap();
        }
        page.push('\n');
    }
    writeln!(
        page,
        "```mermaid\nflowchart LR\n    Contract[\"Read contract\"] --> Check[\"Check selected evidence and gates\"]\n\
         \x20   Check --> Pass[\"Current pass ({})\"]\n    Check --> Stale[\"Stale ({})\"]\n\
         \x20   Check --> Blocked[\"Blocked ({})\"]\n    Check --> Unverified[\"Unverified ({})\"]\n\
         \x20   Contract --> Open[\"Open decisions ({})\"]\n```",
        counts.current_pass, counts.stale, counts.blocked, counts.unverified, counts.open_decisions
    )
    .unwrap();
    page
}

const STYLE: &str = include_str!("style.css");
const FILTERS: &str = include_str!("filters.js");

pub(super) fn html(map: &FeatureMap) -> String {
    let title = html_text(&map.title);
    let counts = &map.summary;
    let mut page = format!(
        "<!doctype html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n\
         <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n\
         <meta name=\"color-scheme\" content=\"light dark\">\n\
         <meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'; style-src 'unsafe-inline'; script-src 'unsafe-inline'; base-uri 'none'\">\n\
         <title>{title} · Feature map</title>\n<style>{STYLE}</style>\n</head>\n<body>\n\
         <main>\n<header class=\"page-header\">\n<p class=\"eyebrow\">CAAC · Feature map</p>\n\
         <h1>{title}</h1>\n<dl class=\"revision\"><div><dt>Contract</dt><dd><code>{}</code></dd></div>\n\
         <div><dt>SHA-256</dt><dd><code>{}</code></dd></div>\n\
         <div><dt>Verification mode</dt><dd><code>{}</code></dd></div></dl>\n</header>\n\
         <dl class=\"scoreboard\" aria-label=\"Verification summary\">\n",
        html_text(&map.contract),
        map.contract_sha256,
        map.verification_mode.label()
    );
    for (label, key, count) in [
        ("Clauses", "total", counts.total_clauses),
        ("Current Pass", "current-pass", counts.current_pass),
        ("Stale", "stale", counts.stale),
        ("Blocked", "blocked", counts.blocked),
        ("Unverified", "unverified", counts.unverified),
        ("Open Decisions", "open", counts.open_decisions),
    ] {
        writeln!(
            page,
            "<div data-status=\"{key}\"><dt>{label}</dt><dd>{count}</dd></div>"
        )
        .unwrap();
    }
    page.push_str("</dl>\n<div class=\"filters\" aria-label=\"Filter entries\" role=\"group\">\n");
    for (key, label) in [
        ("all", "All"),
        ("current-pass", "Current Pass"),
        ("stale", "Stale"),
        ("blocked", "Blocked"),
        ("unverified", "Unverified"),
        ("open", "Open"),
    ] {
        writeln!(
            page,
            "<button type=\"button\" data-filter=\"{key}\" aria-pressed=\"{}\">{label}</button>",
            key == "all"
        )
        .unwrap();
    }
    page.push_str(
        "</div>\n<p id=\"empty\" role=\"status\" hidden>No entries match this filter.</p>\n",
    );
    for section in &map.sections {
        writeln!(
            page,
            "<section data-group>\n<h2>{}</h2>\n<div class=\"cards\">",
            html_text(&section_name(&section.headings))
        )
        .unwrap();
        for clause in &section.clauses {
            html_clause(&mut page, clause);
        }
        page.push_str("</div>\n</section>\n");
    }
    if !map.open_decisions.is_empty() {
        page.push_str("<section data-group>\n<h2>Open decisions</h2>\n<div class=\"cards\">\n");
        for decision in &map.open_decisions {
            writeln!(
                page,
                "<article class=\"card\" data-entry data-status=\"open\"><header><h3>Line {}</h3>\n\
                 <span class=\"badge\">Open</span></header><p>{}</p><small>{}</small></article>",
                decision.line,
                html_text(&decision.text),
                html_text(&section_name(&decision.section))
            )
            .unwrap();
        }
        page.push_str("</div>\n</section>\n");
    }
    if !map.diagnostics.is_empty() {
        page.push_str("<details class=\"diagnostics\"><summary>Contract diagnostics</summary>\n");
        html_diagnostics(&mut page, map.diagnostics.iter());
        page.push_str("</details>\n");
    }
    writeln!(
        page,
        "</main>\n<script type=\"module\">{FILTERS}</script>\n</body>\n</html>"
    )
    .unwrap();
    page
}

fn html_clause(page: &mut String, clause: &Clause) {
    writeln!(
        page,
        "<article class=\"card\" data-entry data-status=\"{}\"><header><h3>{}</h3>\n\
         <span class=\"badge\">{}</span></header><p class=\"sentence\">{}</p>\n\
         <p>{}/{} cases verified</p>",
        clause.status.slug(),
        clause.id,
        clause.status.label(),
        html_text(&clause.sentence),
        clause.verified_cases,
        clause.total_cases
    )
    .unwrap();
    for case in &clause.cases {
        writeln!(
            page,
            "<details class=\"case\"><summary>{}</summary><dl>\n\
             <dt>Input</dt><dd>{}</dd><dt>Expected</dt><dd>{}</dd></dl></details>",
            html_text(&case.name),
            html_text(&case.input),
            html_text(&case.expected)
        )
        .unwrap();
    }
    for entry in &clause.evidence {
        html_check(
            page,
            "Evidence",
            &entry.case,
            entry.status,
            &entry.binding_path,
            &entry.run,
        );
        html_hash(
            page,
            "Receipt SHA-256",
            entry.report.receipt_sha256.as_deref(),
        );
        if let Some(reason) = &entry.report.report.reason {
            writeln!(page, "<p>{}</p>", html_text(reason)).unwrap();
        }
        let paths = &entry.report.report.changed_paths;
        if !paths.is_empty() {
            writeln!(
                page,
                "<p>Changed paths · {}</p>",
                html_text(&paths.join(", "))
            )
            .unwrap();
        }
        page.push_str("</details>\n");
    }
    for entry in &clause.gates {
        html_check(
            page,
            "Gate",
            &entry.report.case,
            entry.status,
            &entry.manifest,
            &entry.run,
        );
        html_hash(page, "Manifest SHA-256", Some(&entry.manifest_sha256));
        html_hash(page, "Receipt SHA-256", entry.receipt_sha256.as_deref());
        html_diagnostics(page, entry.report.diagnostics());
        page.push_str("</details>\n");
    }
    page.push_str("</article>\n");
}

fn html_check(page: &mut String, label: &str, case: &str, status: Status, file: &str, run: &str) {
    writeln!(
        page,
        "<details class=\"verification\"><summary>{label} · {} · {}</summary>\n\
         <p>File <code>{}</code><br>Run <code>{}</code></p>",
        html_text(case),
        status.label(),
        html_text(file),
        html_text(run)
    )
    .unwrap();
}

fn html_hash(page: &mut String, label: &str, hash: Option<&str>) {
    if let Some(hash) = hash {
        writeln!(page, "<p>{label}<br><code>{}</code></p>", html_text(hash)).unwrap();
    }
}

fn html_diagnostics<'a>(page: &mut String, items: impl IntoIterator<Item = &'a Diagnostic>) {
    for item in items {
        writeln!(
            page,
            "<p><code>{}</code> · {} line {}<br>{}</p>",
            html_text(&item.code),
            html_text(&item.path),
            item.line,
            html_text(&item.message)
        )
        .unwrap();
    }
}
