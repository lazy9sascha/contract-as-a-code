mod render;

use crate::{
    acceptance_gate,
    candidate::digest,
    checker::{self, Diagnostic},
    codegen::Case,
    execution_evidence::{self, CheckReport, ResultKind, VerificationMode},
    markdown::{self, Kind},
    output, source_intake,
};
use serde::Serialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
};

const CONTRACT_LIMIT: usize = 1024 * 1024;

pub enum Format {
    Html,
    Markdown,
    Json,
}

pub struct Selection<'a> {
    pub root: &'a Path,
    pub contract: &'a Path,
    pub evidence: Vec<(&'a Path, &'a Path)>,
    pub gates: Vec<(&'a Path, &'a Path)>,
}

#[derive(Serialize, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "kebab-case")]
enum Status {
    Unverified,
    CurrentPass,
    Stale,
    Blocked,
}

impl Status {
    fn slug(self) -> &'static str {
        match self {
            Self::Unverified => "unverified",
            Self::CurrentPass => "current-pass",
            Self::Stale => "stale",
            Self::Blocked => "blocked",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Unverified => "Unverified",
            Self::CurrentPass => "Current Pass",
            Self::Stale => "Stale",
            Self::Blocked => "Blocked",
        }
    }
}

#[derive(Default, Serialize)]
struct Summary {
    total_clauses: usize,
    current_pass: usize,
    stale: usize,
    blocked: usize,
    unverified: usize,
    open_decisions: usize,
}

#[derive(Serialize)]
struct Evidence {
    binding_path: String,
    run: String,
    case: String,
    status: Status,
    #[serde(flatten)]
    execution: Execution,
}

#[derive(Serialize)]
#[serde(rename_all = "kebab-case")]
enum Check {
    JsonObservation,
    CargoTest,
    ExitStatusOnly,
    Unavailable,
}

#[derive(Serialize)]
struct Execution {
    check: Check,
    #[serde(flatten)]
    recorded: Option<RecordedCase>,
    #[serde(flatten)]
    report: CheckReport,
}

#[derive(Serialize)]
struct RecordedCase {
    input: String,
    expected: String,
    test_file: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    program: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    cargo_target: Option<String>,
}

impl From<CheckReport> for Execution {
    fn from(mut report: CheckReport) -> Self {
        let binding = report.binding.take();
        let result = &mut report.report;
        let program = result.command.take().and_then(|argv| {
            Path::new(argv.first()?)
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
        });
        let check = match result.result {
            ResultKind::ExecutionError | ResultKind::NotRun => Check::Unavailable,
            _ if result.observation.is_some() => Check::JsonObservation,
            _ if result.test.is_some() => Check::CargoTest,
            _ if binding
                .as_ref()
                .is_some_and(|entry| entry.requires_observation()) =>
            {
                Check::Unavailable
            }
            _ => Check::ExitStatusOnly,
        };
        Self {
            check,
            recorded: binding.map(|entry| RecordedCase {
                input: entry.input,
                expected: entry.expected,
                test_file: entry.test_file,
                program,
                cargo_target: result.test.is_some().then_some(entry.target),
            }),
            report,
        }
    }
}

#[derive(Serialize)]
struct Gate {
    manifest: String,
    run: String,
    manifest_sha256: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    receipt_sha256: Option<String>,
    status: Status,
    #[serde(skip_serializing_if = "Option::is_none")]
    execution: Option<Execution>,
    #[serde(flatten)]
    report: acceptance_gate::Report,
}

#[derive(Serialize)]
struct Clause {
    id: String,
    sentence: String,
    line: usize,
    status: Status,
    cases: Vec<Case>,
    verified_cases: usize,
    total_cases: usize,
    evidence: Vec<Evidence>,
    gates: Vec<Gate>,
}

impl Clause {
    fn selected_statuses(&self) -> impl Iterator<Item = Status> {
        self.evidence
            .iter()
            .map(|entry| entry.status)
            .chain(self.gates.iter().map(|entry| entry.status))
    }
}

#[derive(Serialize)]
struct Section {
    headings: Vec<String>,
    clauses: Vec<Clause>,
}

#[derive(Serialize)]
struct Decision {
    section: Vec<String>,
    line: usize,
    text: String,
}

#[derive(Serialize)]
struct FeatureMap {
    format: &'static str,
    title: String,
    contract: String,
    contract_sha256: String,
    verification_mode: VerificationMode,
    summary: Summary,
    sections: Vec<Section>,
    open_decisions: Vec<Decision>,
    diagnostics: Vec<Diagnostic>,
}

impl FeatureMap {
    fn from_contract(name: String, bytes: &[u8]) -> Result<Self, String> {
        let text = std::str::from_utf8(bytes).map_err(|error| format!("{name}: {error}"))?;
        let projection = markdown::project(text);
        let mut cases = BTreeMap::<String, Vec<Case>>::new();
        let diagnostics =
            checker::lint_projection(&name, &projection, |_, case, input, expected, binding| {
                let case = Case {
                    name: case.into(),
                    input: input.into(),
                    expected: expected.into(),
                    clauses: binding
                        .split(',')
                        .map(checker::case_clause_reference)
                        .map(str::to_owned)
                        .collect(),
                };
                for id in &case.clauses {
                    cases.entry(id.clone()).or_default().push(case.clone());
                }
            });
        let mut title = None;
        let mut sections = Vec::<Section>::new();
        let mut open_decisions = Vec::new();
        let mut headings = Vec::<(usize, &str)>::new();
        let mut section_index = None;
        for record in &projection.lines {
            if let Kind::Heading { level, title: text } = &record.kind {
                headings.retain(|(parent, _)| parent < level);
                if *level == 1 && title.is_none() {
                    title = projection
                        .headings
                        .iter()
                        .find(|heading| heading.line == record.number)
                        .map(|heading| heading.title.clone());
                } else {
                    headings.push((*level, text));
                }
                section_index = None;
                continue;
            }
            let section_headings = || {
                headings
                    .iter()
                    .map(|(_, heading)| (*heading).to_owned())
                    .collect()
            };
            if let Some((id, sentence)) = checker::parse_definition(&record.text) {
                let index = *section_index.get_or_insert_with(|| {
                    sections.push(Section {
                        headings: section_headings(),
                        clauses: Vec::new(),
                    });
                    sections.len() - 1
                });
                let cases = cases.get(id).cloned().unwrap_or_default();
                sections[index].clauses.push(Clause {
                    id: id.into(),
                    sentence: sentence.into(),
                    line: record.number,
                    status: Status::Unverified,
                    total_cases: cases.len(),
                    verified_cases: 0,
                    cases,
                    evidence: Vec::new(),
                    gates: Vec::new(),
                });
            }
            if let Some(open) = record.text.strip_prefix("OPEN:") {
                open_decisions.push(Decision {
                    section: section_headings(),
                    line: record.number,
                    text: open.trim().into(),
                });
            }
        }
        Ok(Self {
            format: "caac-feature-map-v1",
            title: title
                .filter(|title| !title.is_empty())
                .unwrap_or_else(|| name.clone()),
            contract: name,
            contract_sha256: digest(bytes),
            verification_mode: VerificationMode::ReceiptOnly,
            summary: Summary::default(),
            sections,
            open_decisions,
            diagnostics: diagnostics
                .into_iter()
                .filter(|diagnostic| diagnostic.code != "open-decision")
                .collect(),
        })
    }

    fn clause(&mut self, contract: &str, id: &str) -> Result<&mut Clause, String> {
        if contract != self.contract {
            return Err(format!(
                "Select checks for {} instead of {contract}",
                self.contract
            ));
        }
        let mut matches = self
            .sections
            .iter_mut()
            .flat_map(|section| &mut section.clauses)
            .filter(|clause| clause.id == id);
        let clause = matches
            .next()
            .ok_or_else(|| format!("No visible clause {id} in {contract}"))?;
        if matches.next().is_some() {
            return Err(format!("More than one visible clause {id} in {contract}"));
        }
        Ok(clause)
    }

    fn add_evidence(&mut self, root: &Path, selected: &Path, run: &Path) -> Result<(), String> {
        let file = selected_file(root, selected)?;
        let path = file
            .strip_prefix(root)
            .ok()
            .and_then(Path::to_str)
            .ok_or_else(|| format!("Select an evidence binding inside {}", root.display()))?;
        execution_evidence::path_inside(path)?;
        let (binding, binding_sha256) = execution_evidence::read_binding(&file)?;
        if !run.is_dir() {
            return Err(format!(
                "Provide an evidence run directory: {}",
                run.display()
            ));
        }
        let report = execution_evidence::check(root, path, run)?;
        let basis = report.binding.as_ref().unwrap_or(&binding);
        if basis.contract != binding.contract || basis.clause != binding.clause {
            return Err(format!(
                "The receipt and current binding name different clauses: {path}"
            ));
        }
        let status = match (report.report.result, report.report.freshness) {
            (ResultKind::Failed | ResultKind::ExecutionError, _) => Status::Blocked,
            (_, "stale") => Status::Stale,
            (ResultKind::Passed, "current")
                if basis != &binding
                    || report.binding_sha256.as_deref() != Some(binding_sha256.as_str()) =>
            {
                Status::Blocked
            }
            (ResultKind::Passed, "current")
                if report.contract_sha256.as_deref() == Some(&self.contract_sha256) =>
            {
                Status::CurrentPass
            }
            (ResultKind::Passed, _) => Status::Stale,
            _ => Status::Unverified,
        };
        self.clause(&basis.contract, &basis.clause)?
            .evidence
            .push(Evidence {
                binding_path: path.into(),
                run: run.display().to_string(),
                case: basis.case.clone(),
                status,
                execution: report.into(),
            });
        Ok(())
    }

    fn add_gate(&mut self, root: &Path, manifest: &Path, run: &Path) -> Result<(), String> {
        let mut report = acceptance_gate::check(root, manifest, run)?;
        let status = gate_status(&report, &self.contract_sha256);
        let checked = report.checked_receipt.take();
        let receipt_sha256 = checked.as_ref().map(|receipt| receipt.sha256.clone());
        let execution = checked
            .filter(|_| {
                !report
                    .diagnostics()
                    .any(|item| item.code == "evidence-case-mismatch")
            })
            .map(|receipt| Execution::from(CheckReport::from(receipt)));
        self.clause(&report.contract, &report.clause)?
            .gates
            .push(Gate {
                manifest: manifest.display().to_string(),
                run: run.display().to_string(),
                manifest_sha256: report.manifest_sha256.clone(),
                receipt_sha256,
                execution,
                status,
                report,
            });
        Ok(())
    }

    fn summarize(&mut self) {
        self.summary.open_decisions = self.open_decisions.len();
        for clause in self
            .sections
            .iter_mut()
            .flat_map(|section| &mut section.clauses)
        {
            let status = clause
                .selected_statuses()
                .max()
                .unwrap_or(Status::Unverified);
            clause.status = status;
            clause.verified_cases = clause
                .cases
                .iter()
                .filter(|case| {
                    let evidence = clause.evidence.iter().filter_map(|entry| {
                        let binding = entry.execution.recorded.as_ref()?;
                        (entry.case == case.name
                            && binding.input == case.input
                            && binding.expected == case.expected)
                            .then_some(entry.status)
                    });
                    let gates = clause
                        .gates
                        .iter()
                        .filter(|entry| entry.report.case == case.name)
                        .map(|entry| entry.status);
                    evidence.chain(gates).max() == Some(Status::CurrentPass)
                })
                .map(|case| &case.name)
                .collect::<BTreeSet<_>>()
                .len();
            self.summary.total_clauses += 1;
            *match clause.status {
                Status::Unverified => &mut self.summary.unverified,
                Status::CurrentPass => &mut self.summary.current_pass,
                Status::Stale => &mut self.summary.stale,
                Status::Blocked => &mut self.summary.blocked,
            } += 1;
        }
    }
}

fn gate_status(report: &acceptance_gate::Report, contract_sha256: &str) -> Status {
    if report.exit_code() == 0 {
        return if report.contract_sha256 == contract_sha256 {
            Status::CurrentPass
        } else {
            Status::Stale
        };
    }
    let revision_changed = report.contract_sha256 != contract_sha256;
    let stale = report
        .diagnostics()
        .any(|item| item.code == "evidence-stale");
    if stale
        && report.diagnostics().all(|item| match item.code.as_str() {
            "evidence-stale" => true,
            "contract-revision-mismatch" | "required-clause-text" | "required-case" => {
                revision_changed
            }
            _ => false,
        })
    {
        Status::Stale
    } else {
        Status::Blocked
    }
}

fn selected_file(root: &Path, path: &Path) -> Result<PathBuf, String> {
    let joined = root.join(path);
    let name = joined
        .file_name()
        .ok_or_else(|| format!("Name a file: {}", path.display()))?;
    let parent = joined
        .parent()
        .ok_or_else(|| format!("Name a file with a parent: {}", path.display()))?
        .canonicalize()
        .map_err(|error| format!("{}: {error}", path.display()))?;
    Ok(parent.join(name))
}

pub fn write(selection: Selection<'_>, format: Format, destination: &Path) -> Result<(), String> {
    write_checked(selection, format, destination).map(|_| ())
}

pub(crate) fn write_checked(
    selection: Selection<'_>,
    format: Format,
    destination: &Path,
) -> Result<bool, String> {
    output::require_absent(destination)?;
    let root = selection
        .root
        .canonicalize()
        .map_err(|error| format!("{}: {error}", selection.root.display()))?;
    if !root.is_dir() {
        return Err(format!("Provide a root directory: {}", root.display()));
    }
    let file = selected_file(&root, selection.contract)?;
    let name = file
        .strip_prefix(&root)
        .unwrap_or(&file)
        .display()
        .to_string();
    let bytes = source_intake::read_regular(&file, CONTRACT_LIMIT)
        .map_err(|error| format!("{name}: {error}"))?;
    let mut map = FeatureMap::from_contract(name, &bytes)?;
    for (binding, run) in selection.evidence {
        map.add_evidence(&root, binding, run)?;
    }
    for (manifest, run) in selection.gates {
        map.add_gate(&root, manifest, run)?;
    }
    map.summarize();
    let text = match format {
        Format::Html => render::html(&map),
        Format::Markdown => render::markdown(&map),
        Format::Json => {
            serde_json::to_string_pretty(&map).map_err(|error| error.to_string())? + "\n"
        }
    };
    output::write_new(destination, text.as_bytes())?;
    Ok(map.summary.current_pass > 0
        && map
            .sections
            .iter()
            .flat_map(|section| &section.clauses)
            .flat_map(Clause::selected_statuses)
            .all(|status| status == Status::CurrentPass))
}
