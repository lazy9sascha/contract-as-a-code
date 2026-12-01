use crate::{checker, output};
use serde_json::json;
use std::path::Path;

pub const DEFAULT_PREFIX: &str = "APP";

const CONTRACT_FILE: &str = "CONTRACT.md";
const EVIDENCE_FILE: &str = "caac-evidence.example.json";
const STARTER_TEST: &str = "tests/starter_test.py";
const CI_FILE: &str = ".github/workflows/caac.yml";
const CLAUSE: &str = "The example responder must return the request text unchanged.";
const CASE: &str = "Echo a request";
const REQUEST: &str = "ping";

pub fn create(
    destination: &Path,
    title: &str,
    prefix: &str,
    ci: bool,
) -> Result<Vec<&'static str>, String> {
    if title.trim().is_empty()
        || title
            .chars()
            .any(|ch| ch.is_control() || matches!(ch, '\u{2028}' | '\u{2029}'))
    {
        return Err("Provide a nonblank title on one line".into());
    }
    if !prefix
        .split('-')
        .all(|group| !group.is_empty() && group.bytes().all(|byte| byte.is_ascii_uppercase()))
    {
        return Err("Use uppercase letters for each group in --clause-prefix, for example PAY or ORDER-RETRY".into());
    }

    let id = format!("{prefix}-001");
    let title = heading_text(title.trim());
    let input = format!("`{REQUEST}`");
    let expected = format!("`{}`", json!(REQUEST));
    let contract = format!(
        "# {title}\n\nRevision: draft-1. Status: draft. Owner acceptance: pending.\n\n\
         ## Scope\n\nThis draft contains a starter example for review. Replace it with behavior from your project.\n\n\
         ## Meaning of terms\n\nA request is a text value supplied to the example responder.\n\n\
         ## Core rules\n\n{id} | {CLAUSE}\n\n\
         ## Contract cases\n\n| Case | Input | Expected result | Clauses |\n| --- | --- | --- | --- |\n\
         | {CASE} | {input} | {expected} | {id} |\n\n\
         ## Open decisions\n\nOPEN: Which project behavior replaces the starter example?\n"
    );
    let binding = json!({
        "contract": CONTRACT_FILE,
        "clause": id,
        "clause_text": CLAUSE,
        "case": CASE,
        "input": input,
        "expected": expected,
        "test_file": STARTER_TEST,
        "target": "command",
        "command": ["python3", "-B", STARTER_TEST, REQUEST],
        "observation": "json"
    });
    let evidence =
        serde_json::to_string_pretty(&binding).map_err(|error| error.to_string())? + "\n";
    let mut files = vec![
        (CONTRACT_FILE, contract.as_bytes()),
        (EVIDENCE_FILE, evidence.as_bytes()),
        (STARTER_TEST, include_bytes!("init/starter_test.py")),
    ];
    if ci {
        files.push((CI_FILE, include_bytes!("init/ci.yml")));
    }
    output::write_new_directory(destination, &files)?;
    Ok(files.into_iter().map(|(name, _)| name).collect())
}

fn heading_text(title: &str) -> String {
    use std::fmt::Write;

    let contains_obligation = checker::has_unnumbered_obligation(&format!("# {title}"));
    let mut escaped = String::new();
    for ch in title.chars() {
        if matches!(
            ch,
            '\\' | '`' | '*' | '_' | '[' | ']' | '<' | '>' | '&' | '#' | '@' | '(' | ')'
        ) || contains_obligation && ch.is_ascii_alphabetic()
        {
            write!(escaped, "&#{};", u32::from(ch)).unwrap();
        } else {
            escaped.push(ch);
        }
    }
    escaped
}
