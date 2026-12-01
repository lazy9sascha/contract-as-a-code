use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;

use crate::markdown::{Kind, Line, table_cells};

pub(crate) const COMPACT_LAYOUT: &str = "Layout: compact.";

#[derive(Clone, Copy)]
pub enum LintLayout {
    Declared,
    Compact,
    Structured,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, schemars::JsonSchema)]
pub struct Diagnostic {
    pub path: String,
    pub line: usize,
    pub code: String,
    pub message: String,
}

pub fn check(paths: &[PathBuf]) -> Result<Vec<Diagnostic>, String> {
    analyze(paths, None)
}

pub fn lint(paths: &[PathBuf]) -> Result<Vec<Diagnostic>, String> {
    lint_with_layout(paths, LintLayout::Declared)
}

pub fn lint_with_layout(paths: &[PathBuf], layout: LintLayout) -> Result<Vec<Diagnostic>, String> {
    analyze(paths, Some(layout))
}

pub fn lint_documents<'a>(
    documents: impl IntoIterator<Item = (&'a str, &'a str)>,
) -> Vec<Diagnostic> {
    let mut analysis = Analysis::default();
    for (name, contents) in documents {
        analysis.inspect(
            name,
            &crate::markdown::project(contents),
            Some(LintLayout::Declared),
            |_, _, _, _, _| {},
        );
    }
    analysis.finish()
}

pub(crate) fn lint_projection(
    name: &str,
    projection: &crate::markdown::Projection,
    visit_case: impl FnMut(usize, &str, &str, &str, &str),
) -> Vec<Diagnostic> {
    let mut analysis = Analysis::default();
    analysis.inspect(name, projection, Some(LintLayout::Declared), visit_case);
    analysis.finish()
}

pub fn lint_required_case(
    path: &std::path::Path,
    clause: &str,
    clause_text: &str,
    case_name: &str,
    case_input: &str,
    case_expected: &str,
) -> Result<Vec<Diagnostic>, String> {
    let name = path.display().to_string();
    let contents = fs::read_to_string(path).map_err(|error| format!("{name}: {error}"))?;
    Ok(lint_required_case_text(
        &name,
        &contents,
        clause,
        clause_text,
        case_name,
        case_input,
        case_expected,
    ))
}

pub(crate) fn lint_required_case_text(
    name: &str,
    contents: &str,
    clause: &str,
    clause_text: &str,
    case_name: &str,
    case_input: &str,
    case_expected: &str,
) -> Vec<Diagnostic> {
    let projection = crate::markdown::project(contents);
    let declaration = projection.lines.iter().find_map(|line| {
        let (id, body) = parse_definition(&line.text)?;
        (id == clause).then_some((line.number, body.trim_end() == clause_text))
    });
    let mut case_line = None;
    let mut case_problem = None;
    let mut diagnostics =
        lint_projection(name, &projection, |line, case, input, expected, binding| {
            if case != case_name {
                return;
            }
            if let Some(first) = case_line {
                case_problem = Some((
                    line,
                    format!("Use one {case_name} case. The first row is at line {first}"),
                ));
                return;
            }
            case_line = Some(line);
            let bound = binding
                .split(',')
                .any(|entry| case_clause_reference(entry) == clause);
            let changed = [
                (input != case_input, "Input"),
                (expected != case_expected, "Expected result"),
                (!bound, "Clauses"),
            ]
            .into_iter()
            .filter_map(|(changed, column)| changed.then_some(column))
            .collect::<Vec<_>>();
            if !changed.is_empty() {
                case_problem = Some((
                    line,
                    format!(
                        "Review {} in the {case_name} case for {clause}",
                        changed.join(", ")
                    ),
                ));
            }
        });
    match declaration {
        None => report(
            &mut diagnostics,
            name,
            1,
            "required-clause",
            &format!("Add the visible clause {clause}"),
        ),
        Some((line, false)) => report(
            &mut diagnostics,
            name,
            line,
            "required-clause-text",
            &format!("Review the changed text of {clause} before binding the case"),
        ),
        Some((line, true)) if case_line.is_none() => report(
            &mut diagnostics,
            name,
            line,
            "required-case",
            &format!(
                "Bind one visible {case_name} case to {clause} with the declared input and expected result"
            ),
        ),
        Some(_) => {
            if let Some((line, problem)) = case_problem {
                report(&mut diagnostics, name, line, "required-case", &problem);
            }
        }
    }
    diagnostics
}

fn analyze(paths: &[PathBuf], layout: Option<LintLayout>) -> Result<Vec<Diagnostic>, String> {
    let mut analysis = Analysis::default();
    for path in paths {
        let path_text = path.display().to_string();
        let contents = fs::read_to_string(path).map_err(|error| format!("{path_text}: {error}"))?;
        analysis.inspect(
            &path_text,
            &crate::markdown::project(&contents),
            layout,
            |_, _, _, _, _| {},
        );
    }
    Ok(analysis.finish())
}

#[derive(Default)]
struct Analysis {
    diagnostics: Vec<Diagnostic>,
    definitions: HashMap<String, String>,
    references: Vec<(String, String, usize)>,
}

impl Analysis {
    fn inspect(
        &mut self,
        path_text: &str,
        projection: &crate::markdown::Projection,
        layout: Option<LintLayout>,
        visit_case: impl FnMut(usize, &str, &str, &str, &str),
    ) {
        let Self {
            diagnostics,
            definitions,
            references,
        } = self;
        let mut clause_count = 0;
        for issue in &projection.issues {
            report(
                diagnostics,
                path_text,
                issue.line,
                issue.code,
                issue.message,
            );
        }
        if let Some(layout) = layout {
            if matches!(layout, LintLayout::Compact)
                || matches!(layout, LintLayout::Declared)
                    && projection
                        .lines
                        .iter()
                        .take_while(|line| !matches!(line.kind, Kind::Heading { level: 2.., .. }))
                        .any(|line| line.text == COMPACT_LAYOUT)
            {
                check_compact_layout(projection, path_text, diagnostics);
            }
            check_cases(
                &projection.lines,
                path_text,
                diagnostics,
                references,
                visit_case,
            );
        }
        for record in &projection.lines {
            let line_number = record.number;
            let line = record.text.as_str();

            if let Some(decision) = line.strip_prefix("OPEN:") {
                let message = decision.trim();
                report(
                    diagnostics,
                    path_text,
                    line_number,
                    "open-decision",
                    if message.is_empty() {
                        "Unspecified decision"
                    } else {
                        message
                    },
                );
            }

            let mut body = line;
            if let Some((identifier, definition_body)) = parse_definition(line) {
                clause_count += 1;
                if let Some(first_location) = definitions.get(identifier) {
                    report(
                        diagnostics,
                        path_text,
                        line_number,
                        "duplicate-id",
                        &format!("{identifier} already defined at {first_location}"),
                    );
                } else {
                    definitions.insert(identifier.to_owned(), format!("{path_text}:{line_number}"));
                }
                body = definition_body;

                let marker = find_marker(body);
                let has_actor = marker.is_some_and(|(start, _)| !body[..start].trim().is_empty());
                let has_obligation = marker.is_some_and(|(_, end)| {
                    !body[end..]
                        .trim_matches(|character: char| {
                            character.is_whitespace() || character == '.'
                        })
                        .is_empty()
                });
                if !has_actor || !has_obligation {
                    report(
                        diagnostics,
                        path_text,
                        line_number,
                        "clause-shape",
                        "Expected actor, normative marker, and obligation",
                    );
                }
                if body.split_whitespace().count() > 20 {
                    report(
                        diagnostics,
                        path_text,
                        line_number,
                        "clause-length",
                        "Clause exceeds 20 whitespace-separated words",
                    );
                }
                if body.contains(';') {
                    report(
                        diagnostics,
                        path_text,
                        line_number,
                        "semicolon",
                        "Split the clause without a semicolon",
                    );
                }
            } else if looks_like_clause(line) {
                report(
                    diagnostics,
                    path_text,
                    line_number,
                    "clause-shape",
                    "Expected ID | sentence",
                );
            } else if has_unnumbered_obligation(&record.marker_text) {
                report(
                    diagnostics,
                    path_text,
                    line_number,
                    "unnumbered-obligation",
                    "Normative line needs a clause ID",
                );
            }

            references.extend(
                find_references(body)
                    .into_iter()
                    .map(|identifier| (identifier, path_text.to_owned(), line_number)),
            );
        }

        if clause_count == 0 {
            report(
                diagnostics,
                path_text,
                1,
                "no-clauses",
                "File contains no clause definitions",
            );
        }
    }

    fn finish(mut self) -> Vec<Diagnostic> {
        for (identifier, path, line_number) in self.references {
            if !self.definitions.contains_key(&identifier) {
                report(
                    &mut self.diagnostics,
                    &path,
                    line_number,
                    "unknown-id",
                    &format!("Undefined clause {identifier}"),
                );
            }
        }
        self.diagnostics
    }
}

fn check_compact_layout(
    projection: &crate::markdown::Projection,
    path: &str,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let mut saw_title = false;
    for heading in &projection.headings {
        let extra_title = heading.level == 1 && std::mem::replace(&mut saw_title, true);
        if heading.level > 2
            || extra_title
            || heading.level == 2 && numbered_group(heading.title.trim())
        {
            report(
                diagnostics,
                path,
                heading.line,
                "compact-layout",
                "Keep one title and flat topic headings. Use the structured layout for numbered groups.",
            );
        }
    }
    for &line in &projection.nested_ordered_lists {
        report(
            diagnostics,
            path,
            line,
            "compact-layout",
            "Use a flat list or a topic heading in a compact contract.",
        );
    }
}

fn numbered_group(title: &str) -> bool {
    let title = match title.split_once(char::is_whitespace) {
        Some((prefix, rest))
            if prefix.strip_suffix(['.', ')']).is_some_and(|digits| {
                !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit())
            }) =>
        {
            rest.trim_start()
        }
        _ => title,
    };
    if let Some(rest) = title.strip_prefix('제') {
        let number = rest.trim_start();
        let suffix = number.trim_start_matches(|ch: char| ch.is_ascii_digit());
        if suffix.len() < number.len()
            && suffix
                .trim_start()
                .starts_with(['편', '장', '절', '관', '조', '항', '호', '목'])
        {
            return true;
        }
    }
    let mut parts = title.split_whitespace();
    let Some(kind) = parts.next() else {
        return false;
    };
    if !matches!(
        kind.to_ascii_lowercase().as_str(),
        "part"
            | "chapter"
            | "section"
            | "subsection"
            | "article"
            | "paragraph"
            | "item"
            | "subitem"
    ) {
        return false;
    }
    let number = match parts.next() {
        Some(prefix) if prefix.eq_ignore_ascii_case("no.") => parts.next(),
        number => number,
    };
    number.is_some_and(|number| {
        let label = number.split([':', '–', '—']).next().unwrap_or_default();
        let number = label.trim_matches(['(', ')', '.']);
        number.starts_with(|ch: char| ch.is_ascii_digit())
            && number
                .bytes()
                .all(|byte| byte.is_ascii_digit() || byte == b'.')
            || !number.is_empty() && number.bytes().all(|byte| b"IVXLCDM".contains(&byte))
            || matches!(
                number,
                "i" | "ii" | "iii" | "iv" | "v" | "vi" | "vii" | "viii" | "ix" | "x"
            )
    })
}

pub(crate) fn is_case_section(title: &str) -> bool {
    matches!(title, "Contract cases" | "Acceptance cases" | "Cases")
}

pub(crate) fn case_clause_reference(entry: &str) -> &str {
    let entry = entry.trim();
    entry.strip_prefix('@').unwrap_or(entry)
}

fn check_cases(
    lines: &[Line],
    path: &str,
    diagnostics: &mut Vec<Diagnostic>,
    references: &mut Vec<(String, String, usize)>,
    mut visit_case: impl FnMut(usize, &str, &str, &str, &str),
) {
    let mut sections = 0;
    for (index, heading) in lines.iter().enumerate() {
        let Kind::Heading { level, title } = &heading.kind else {
            continue;
        };
        if !is_case_section(title) {
            continue;
        }
        sections += 1;
        let mut table = lines[index + 1..]
            .iter()
            .take_while(
                |line| !matches!(&line.kind, Kind::Heading { level: next, .. } if next <= level),
            )
            .filter(|line| line.text.starts_with('|'));
        let Some(header) = table.next() else {
            report(
                diagnostics,
                path,
                heading.number,
                "missing-case-table",
                "Add a case table with at least one case.",
            );
            continue;
        };
        let header_matches = table_cells(&header.text)
            .is_some_and(|cells| cells == ["Case", "Input", "Expected result", "Clauses"]);
        if !header_matches {
            report(
                diagnostics,
                path,
                header.number,
                "case-table-header",
                "Use | Case | Input | Expected result | Clauses |. Put initial conditions and inputs in Input.",
            );
            continue;
        }
        let divider = table.next();
        let divider_matches = divider
            .filter(|row| row.number == header.number + 1)
            .and_then(|row| table_cells(&row.text))
            .is_some_and(|cells| {
                cells.len() == 4
                    && cells.iter().all(|cell| {
                        let dashes = cell.strip_prefix(':').unwrap_or(cell);
                        let dashes = dashes.strip_suffix(':').unwrap_or(dashes);
                        dashes.len() >= 3 && dashes.bytes().all(|byte| byte == b'-')
                    })
            });
        if !divider_matches {
            report(
                diagnostics,
                path,
                divider.unwrap_or(header).number,
                "case-table-divider",
                "Add | --- | --- | --- | --- | after the case header.",
            );
            continue;
        }
        let mut previous = header.number + 1;
        for row in table {
            if row.number != previous + 1 {
                report(
                    diagnostics,
                    path,
                    row.number,
                    "case-table-layout",
                    "Keep the header, divider, and case rows on consecutive lines.",
                );
                break;
            }
            previous = row.number;
            let Some(cells) = table_cells(&row.text) else {
                report(
                    diagnostics,
                    path,
                    row.number,
                    "case-row",
                    "Give the case four pipe-delimited cells.",
                );
                continue;
            };
            let [case, input, expected, binding] = cells.as_slice() else {
                report(
                    diagnostics,
                    path,
                    row.number,
                    "case-row",
                    "Give the case four cells. Escape pipes inside a value.",
                );
                continue;
            };
            if [case, input, expected, binding]
                .into_iter()
                .any(|cell| cell.is_empty())
            {
                report(
                    diagnostics,
                    path,
                    row.number,
                    "case-row",
                    "Fill in the case name, input, expected result, and clauses.",
                );
                continue;
            }
            visit_case(row.number, case, input, expected, binding);
            for entry in binding.split(',').map(str::trim) {
                let id = case_clause_reference(entry);
                if !valid_id(id) {
                    report(
                        diagnostics,
                        path,
                        row.number,
                        "case-clause-id",
                        "List existing clause IDs separated by commas in the Clauses column.",
                    );
                    break;
                }
                if entry == id {
                    references.push((id.to_owned(), path.to_owned(), row.number));
                }
            }
        }
        if previous == header.number + 1 {
            report(
                diagnostics,
                path,
                header.number,
                "missing-case-table",
                "Add at least one case with a clause reference.",
            );
        }
    }
    if sections == 0 {
        report(
            diagnostics,
            path,
            1,
            "missing-case-table",
            "Add a Contract cases section with a case table.",
        );
    }
}

fn report(diagnostics: &mut Vec<Diagnostic>, path: &str, line: usize, code: &str, message: &str) {
    diagnostics.push(Diagnostic {
        path: path.to_owned(),
        line,
        code: code.to_owned(),
        message: message.to_owned(),
    });
}

pub(crate) fn parse_definition(line: &str) -> Option<(&str, &str)> {
    let (left, right) = line.split_once('|')?;
    let identifier = left.trim_end();
    if !valid_id(identifier) {
        return None;
    }
    Some((identifier, right.trim_start()))
}

pub(crate) fn valid_id(identifier: &str) -> bool {
    let mut parts = identifier.split('-').collect::<Vec<_>>();
    if parts.len() < 2 {
        return false;
    }
    let sequence = parts.pop().expect("at least two segments");
    if sequence.len() != 3 || !sequence.bytes().all(|byte| byte.is_ascii_digit()) {
        return false;
    }
    parts.iter().all(|part| {
        let mut bytes = part.bytes();
        matches!(bytes.next(), Some(b'A'..=b'Z'))
            && bytes.all(|byte| byte.is_ascii_uppercase() || byte.is_ascii_digit())
    })
}

pub(crate) fn looks_like_clause(line: &str) -> bool {
    if let Some((left, _)) = line.split_once('|') {
        let identifier = left.trim_end();
        if !identifier.is_empty()
            && matches!(identifier.as_bytes().first(), Some(b'A'..=b'Z'))
            && identifier
                .bytes()
                .all(|byte| byte.is_ascii_uppercase() || byte.is_ascii_digit() || byte == b'-')
        {
            return true;
        }
    }
    let Some(identifier) = line.split_whitespace().next() else {
        return false;
    };
    valid_id(identifier)
        && line[identifier.len()..]
            .chars()
            .next()
            .is_some_and(char::is_whitespace)
}

pub(crate) fn has_unnumbered_obligation(line: &str) -> bool {
    !line.starts_with('|') && find_marker(line).is_some()
}

fn find_marker(text: &str) -> Option<(usize, usize)> {
    let mut earliest = None;
    for (start, _) in text.char_indices() {
        for marker in ["must", "may"] {
            if !text[start..].starts_with(marker) {
                continue;
            }
            let end_word = start + marker.len();
            if !is_word_boundary(text, start) || !is_word_boundary(text, end_word) {
                continue;
            }
            let mut end = end_word;
            if marker == "must" {
                let whitespace_length = text[end..]
                    .chars()
                    .take_while(|character| character.is_whitespace())
                    .map(char::len_utf8)
                    .sum::<usize>();
                let not_start = end + whitespace_length;
                if whitespace_length > 0 && text[not_start..].starts_with("not") {
                    let not_end = not_start + 3;
                    if is_word_boundary(text, not_end) {
                        end = not_end;
                    }
                }
            }
            let found = (start, end);
            if earliest.is_none_or(|current: (usize, usize)| start < current.0) {
                earliest = Some(found);
            }
        }
    }
    earliest
}

fn is_word_boundary(text: &str, byte_index: usize) -> bool {
    let before = text[..byte_index]
        .chars()
        .next_back()
        .is_some_and(is_word_character);
    let after = text[byte_index..]
        .chars()
        .next()
        .is_some_and(is_word_character);
    before != after
}

fn is_word_character(character: char) -> bool {
    character.is_alphanumeric() || character == '_'
}

pub(crate) fn find_references(text: &str) -> Vec<String> {
    let mut references = Vec::new();
    for (start, character) in text.char_indices() {
        if character != '@' {
            continue;
        }
        if text[..start]
            .chars()
            .next_back()
            .is_some_and(is_word_character)
        {
            continue;
        }
        let tail = &text[start + 1..];
        let mut candidate_end = 0;
        for (offset, character) in tail.char_indices() {
            if !(character.is_ascii_uppercase() || character.is_ascii_digit() || character == '-') {
                break;
            }
            candidate_end = offset + character.len_utf8();
        }
        let candidate = &tail[..candidate_end];
        let mut best = None;
        for (end, _) in candidate
            .char_indices()
            .chain(std::iter::once((candidate.len(), '\0')))
        {
            if end == 0 || !valid_id(&candidate[..end]) {
                continue;
            }
            let following = &tail[end..];
            if !following.chars().next().is_some_and(is_word_character) {
                best = Some(candidate[..end].to_owned());
            }
        }
        if let Some(identifier) = best {
            references.push(identifier);
        }
    }
    references
}
