use super::{Check, Clause, Execution, FeatureMap, Status};
use crate::{acceptance_gate, checker::Diagnostic};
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

const MODE_DETAIL: &str = "The map checks saved receipts without rerunning tests. A current pass can cover only some cases.";

fn markdown_value(text: &str) -> String {
    if text.contains(['<', '>', '\n', '\r', '`']) {
        markdown_text(text)
    } else {
        format!("`{text}`")
    }
}

fn case_value(text: &str) -> &str {
    text.strip_prefix('`')
        .and_then(|inner| inner.strip_suffix('`'))
        .filter(|inner| !inner.is_empty() && !inner.contains('`'))
        .unwrap_or(text)
}

struct Record<'a> {
    label: &'static str,
    case: &'a str,
    status: Status,
    execution: Option<&'a Execution>,
    files: Vec<(&'static str, &'a str)>,
    gate: Option<&'a acceptance_gate::Report>,
}

fn records(clause: &Clause) -> impl Iterator<Item = Record<'_>> {
    let evidence = clause.evidence.iter().map(|entry| {
        let mut files = vec![
            ("Binding", entry.binding_path.as_str()),
            ("Run", &entry.run),
        ];
        if let Some(hash) = &entry.execution.report.receipt_sha256 {
            files.push(("Receipt SHA-256", hash));
        }
        Record {
            label: "Evidence",
            case: &entry.case,
            status: entry.status,
            execution: Some(&entry.execution),
            files,
            gate: None,
        }
    });
    let gates = clause.gates.iter().map(|entry| {
        let mut files = vec![
            ("Manifest", entry.manifest.as_str()),
            ("Run", &entry.run),
            ("Manifest SHA-256", &entry.manifest_sha256),
        ];
        if let Some(hash) = &entry.receipt_sha256 {
            files.push(("Receipt SHA-256", hash));
        }
        Record {
            label: "Gate",
            case: &entry.report.case,
            status: entry.status,
            execution: entry.execution.as_ref(),
            files,
            gate: Some(&entry.report),
        }
    });
    evidence.chain(gates)
}

fn execution_fields(execution: Option<&Execution>) -> Vec<(&'static str, &str)> {
    let Some(execution) = execution else {
        return vec![("Evidence", "No matching receipt.")];
    };
    let report = &execution.report.report;
    let mut fields = Vec::new();
    if let Some(case) = &execution.recorded {
        if let Some(test) = report.test.as_deref() {
            fields.push(("Cargo test", test));
        }
        if let Some(target) = case.cargo_target.as_deref() {
            fields.push(("Cargo target", target));
        }
        if let Some(program) = case.program.as_deref() {
            fields.push(("Command (arguments hidden)", program));
        }
        fields.push(("Test file", &case.test_file));
        fields.push(("Input", case_value(&case.input)));
        if let Some(observation) = &report.observation {
            fields.push(("Expected", observation.expected.get()));
            fields.push(("Actual", observation.actual.get()));
        } else {
            fields.push(("Expected", case_value(&case.expected)));
            let actual = match execution.check {
                Check::ExitStatusOnly => "Exit status only. No observation recorded.",
                _ => "No observation recorded.",
            };
            fields.push(("Actual", actual));
        }
    }
    if let Some(control) = &report.negative_control {
        fields.push(("Negative control", control.status_label()));
        if let Some(warning) = control.warning() {
            fields.push(("Test failure", warning));
        }
        fields.push(("Mutated file", &control.file));
        if let Some(observation) = &control.observation {
            fields.push(("Mutated result", observation.actual.get()));
        }
    }
    if let Some(reason) = report.reason.as_deref() {
        fields.push(("Reason", reason));
    }
    fields
}

fn receipts(clause: &Clause) -> String {
    let hashes = clause
        .evidence
        .iter()
        .filter_map(|entry| entry.execution.report.receipt_sha256.as_deref())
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
        "# {} · Feature map\n\nContract {} · SHA-256 {}\n\nVerification mode `{}`. {MODE_DETAIL}\n\n\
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
        for clause in &section.clauses {
            for record in records(clause) {
                writeln!(
                    page,
                    "### {} · {} · {} · {}\n",
                    clause.id,
                    markdown_text(record.case),
                    record.label,
                    record.status.slug(),
                )
                .unwrap();
                for (label, value) in execution_fields(record.execution)
                    .into_iter()
                    .chain(record.files)
                {
                    writeln!(page, "- **{label}** {}", markdown_value(value)).unwrap();
                }
                page.push('\n');
            }
        }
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
         <div><dt>Verification mode</dt><dd><code>{}</code> · {MODE_DETAIL}</dd></div></dl>\n</header>\n\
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
    let mut anchors = BTreeSet::new();
    for section in &map.sections {
        writeln!(
            page,
            "<section data-group>\n<h2>{}</h2>\n<div class=\"cards\">",
            html_text(&section_name(&section.headings))
        )
        .unwrap();
        for clause in &section.clauses {
            let anchor = if anchors.insert(&clause.id) {
                clause.id.clone()
            } else {
                format!("{}-line-{}", clause.id, clause.line)
            };
            html_clause(&mut page, clause, &anchor);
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

fn html_clause(page: &mut String, clause: &Clause, anchor: &str) {
    writeln!(
        page,
        "<article class=\"card\" id=\"{anchor}\" data-entry data-status=\"{}\"><header><h3>{}</h3>\n\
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
            html_text(case_value(&case.input)),
            html_text(case_value(&case.expected))
        )
        .unwrap();
    }
    let mut shown = BTreeSet::new();
    for record in records(clause) {
        let receipt = record
            .execution
            .and_then(|run| run.report.receipt_sha256.as_deref());
        let open = match receipt {
            Some(hash) if !shown.insert(hash) && record.status == Status::CurrentPass => "",
            _ => " open",
        };
        writeln!(
            page,
            "<details class=\"verification\"{open}><summary>{} · {} · {}</summary>",
            record.label,
            html_text(record.case),
            record.status.label()
        )
        .unwrap();
        html_fields(page, execution_fields(record.execution));
        if let Some(execution) = record.execution {
            let paths = &execution.report.report.changed_paths;
            if !paths.is_empty() {
                writeln!(
                    page,
                    "<p>Changed paths · {}</p>",
                    html_text(&paths.join(", "))
                )
                .unwrap();
            }
        }
        if let Some(gate) = record.gate {
            html_diagnostics(page, gate.diagnostics());
        }
        page.push_str("<details><summary>Files and hashes</summary>");
        html_fields(page, record.files);
        page.push_str("</details></details>\n");
    }
    page.push_str("</article>\n");
}

fn html_fields(page: &mut String, fields: Vec<(&str, &str)>) {
    page.push_str("<dl>");
    for (label, value) in fields {
        writeln!(
            page,
            "<dt>{label}</dt><dd><code>{}</code></dd>",
            html_text(value)
        )
        .unwrap();
    }
    page.push_str("</dl>\n");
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
