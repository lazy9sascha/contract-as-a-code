mod project;
mod src_layout;
mod unittest_classes;

pub use project::from_project;

use crate::{checker, output};
use serde_json::json;
use std::path::Path;

pub const DEFAULT_PREFIX: &str = "APP";

pub const CONTRACT_FILE: &str = "CONTRACT.md";
pub const EVIDENCE_FILE: &str = "caac-evidence.example.json";
const STARTER_TEST: &str = "tests/starter_test.py";
const CI_FILE: &str = ".github/workflows/caac.yml";
const REQUEST: &str = "ping";

fn validate(title: &str, prefix: &str) -> Result<(), String> {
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

    Ok(())
}

enum TestCheck {
    JsonObservation,
    PytestCall,
}

struct Draft<'a> {
    scope: &'a str,
    terms: &'a str,
    clause: &'a str,
    case: &'a str,
    input: &'a str,
    expected: &'a str,
    decision: &'a str,
    test_file: &'a str,
    command: &'a [&'a str],
    check: TestCheck,
}

fn render(title: &str, prefix: &str, draft: Draft<'_>) -> Result<(String, String), String> {
    let id = format!("{prefix}-001");
    let title = heading_text(title.trim());
    let Draft {
        scope,
        terms,
        clause,
        case,
        input,
        expected,
        decision,
        test_file,
        command,
        check,
    } = draft;
    let contract = format!(
        "# {title}\n\nRevision: draft-1. Status: draft. Owner acceptance: pending.\n\n\
         ## Scope\n\n{scope}\n\n\
         ## Meaning of terms\n\n{terms}\n\n\
         ## Core rules\n\n{id} | {clause}\n\n\
         ## Contract cases\n\n| Case | Input | Expected result | Clauses |\n| --- | --- | --- | --- |\n\
         | {case} | {input} | {expected} | {id} |\n\n\
         ## Open decisions\n\nOPEN: {decision}\n"
    );
    let mut binding = json!({
        "contract": CONTRACT_FILE,
        "clause": id,
        "clause_text": clause,
        "case": case,
        "input": input,
        "expected": expected,
        "test_file": test_file,
        "target": "command",
        "command": command
    });
    match check {
        TestCheck::JsonObservation => binding["observation"] = json!("json"),
        TestCheck::PytestCall => binding["require_test_failure"] = json!(true),
    }
    let evidence =
        serde_json::to_string_pretty(&binding).map_err(|error| error.to_string())? + "\n";
    Ok((contract, evidence))
}

pub fn create(
    destination: &Path,
    title: &str,
    prefix: &str,
    ci: bool,
) -> Result<Vec<&'static str>, String> {
    validate(title, prefix)?;
    let draft = Draft {
        scope: "This draft contains a starter example for review. Replace it with behavior from your project.",
        terms: "A request is a text value supplied to the example responder.",
        clause: "The example responder must return the request text unchanged.",
        case: "Echo a request",
        input: &format!("`{REQUEST}`"),
        expected: &format!("`{}`", json!(REQUEST)),
        decision: "Which project behavior replaces the starter example?",
        test_file: STARTER_TEST,
        command: &["python3", "-B", STARTER_TEST, REQUEST],
        check: TestCheck::JsonObservation,
    };
    let (contract, evidence) = render(title, prefix, draft)?;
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
