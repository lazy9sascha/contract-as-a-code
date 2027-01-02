use crate::{
    candidate::digest, checker, execution_evidence, execution_evidence::path_inside,
    source_intake::read_regular,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeSet,
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
};

const FORMAT: &str = "caac-acceptance-gate-v1";
const FILE_LIMIT: usize = 1024 * 1024;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    format: String,
    contract: String,
    contract_sha256: String,
    scope: String,
    clause: String,
    clause_text: String,
    case: String,
    input: String,
    expected: String,
    review: Review,
    acceptance: Acceptance,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Review {
    author: String,
    reviewer: String,
    verdict: String,
    open_findings: usize,
    contract_sha256: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Acceptance {
    owner: String,
    status: String,
    contract_sha256: String,
    evidence_binding: String,
    evidence_receipt_sha256: String,
    allowed_targets: BTreeSet<String>,
    accepted_scope: BTreeSet<String>,
}

impl Acceptance {
    fn validate_policy(&self, root: &Path) -> Result<(), String> {
        if self.allowed_targets.is_empty() {
            return Err("Provide at least one acceptance.allowed_targets path.".into());
        }
        if self.accepted_scope.is_empty()
            || self
                .accepted_scope
                .iter()
                .any(|scope| scope.trim().is_empty())
        {
            return Err("Provide nonblank acceptance.accepted_scope entries.".into());
        }
        for target in &self.allowed_targets {
            let mut path = root.to_path_buf();
            for component in path_inside(target)?.components() {
                path.push(component);
                match fs::symlink_metadata(&path) {
                    Ok(metadata) if metadata.file_type().is_symlink() => {
                        return Err(format!(
                            "Use an allowed target without symbolic links: {target}"
                        ));
                    }
                    Ok(_) => {}
                    Err(error) if error.kind() == ErrorKind::NotFound => break,
                    Err(error) => return Err(format!("{}: {error}", path.display())),
                }
            }
        }
        Ok(())
    }
}

pub(crate) struct AcceptedPolicy {
    pub(crate) manifest_sha256: String,
    pub(crate) allowed_targets: BTreeSet<String>,
    pub(crate) accepted_scope: BTreeSet<String>,
}

#[derive(Serialize)]
struct Gate {
    status: &'static str,
    diagnostics: Vec<checker::Diagnostic>,
}

impl Gate {
    fn new(diagnostics: Vec<checker::Diagnostic>) -> Self {
        let status = if diagnostics.is_empty() {
            "passed"
        } else {
            "blocked"
        };
        Self {
            status,
            diagnostics,
        }
    }
}

#[derive(Serialize)]
pub struct Report {
    #[serde(skip)]
    pub(crate) accepted_policy: Option<AcceptedPolicy>,
    #[serde(skip)]
    pub(crate) manifest_sha256: String,
    #[serde(skip)]
    pub(crate) checked_receipt: Option<execution_evidence::CheckedReceipt>,
    overall: &'static str,
    pub(crate) verification_mode: execution_evidence::VerificationMode,
    pub(crate) contract: String,
    pub(crate) contract_sha256: String,
    scope: String,
    pub(crate) clause: String,
    pub(crate) case: String,
    syntax_and_binding: Gate,
    semantic_review: Gate,
    execution_evidence: Gate,
    owner_acceptance: Gate,
}

pub(crate) fn valid_sha256(hash: &str) -> bool {
    hash.len() == 64
        && hash
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

impl Report {
    pub fn exit_code(&self) -> i32 {
        i32::from(self.overall != "passed")
    }

    pub(crate) fn diagnostics(&self) -> impl Iterator<Item = &checker::Diagnostic> {
        [
            &self.syntax_and_binding,
            &self.semantic_review,
            &self.execution_evidence,
            &self.owner_acceptance,
        ]
        .into_iter()
        .flat_map(|gate| &gate.diagnostics)
    }
}

fn diagnostic(path: &str, code: &str, message: impl Into<String>) -> checker::Diagnostic {
    checker::Diagnostic {
        path: path.into(),
        line: 1,
        code: code.into(),
        message: message.into(),
    }
}

fn checkout_file(root: &Path, selected: &str) -> Result<PathBuf, String> {
    let file = root.join(path_inside(selected)?);
    let parent = file.parent().expect("checkout file has a parent");
    let resolved = parent
        .canonicalize()
        .map_err(|error| format!("{selected}: {error}"))?;
    if resolved != parent {
        return Err(format!(
            "Use a checkout path without linked directories: {selected}"
        ));
    }
    Ok(file)
}

impl Manifest {
    fn validate(&self) -> Result<(), String> {
        if self.format != FORMAT {
            return Err(format!("Use acceptance manifest format {FORMAT}"));
        }
        if !checker::valid_id(&self.clause)
            || [
                &self.scope,
                &self.clause_text,
                &self.case,
                &self.input,
                &self.expected,
            ]
            .iter()
            .any(|field| field.trim().is_empty())
        {
            return Err("Provide a valid clause ID and nonblank scope, clause text, case, input, and expected result".into());
        }
        for (field, hash) in [
            ("contract_sha256", &self.contract_sha256),
            ("review.contract_sha256", &self.review.contract_sha256),
            (
                "acceptance.contract_sha256",
                &self.acceptance.contract_sha256,
            ),
            (
                "acceptance.evidence_receipt_sha256",
                &self.acceptance.evidence_receipt_sha256,
            ),
        ] {
            if !valid_sha256(hash) {
                return Err(format!("Use a lowercase SHA-256 digest for {field}"));
            }
        }
        Ok(())
    }

    fn syntax_and_binding(&self, root: &Path) -> Result<Gate, String> {
        let path = checkout_file(root, &self.contract)?;
        let bytes = read_regular(&path, FILE_LIMIT)
            .map_err(|error| format!("{}: {error}", self.contract))?;
        let text =
            std::str::from_utf8(&bytes).map_err(|error| format!("{}: {error}", self.contract))?;
        let mut diagnostics = checker::lint_required_case_text(
            &self.contract,
            text,
            &self.clause,
            &self.clause_text,
            &self.case,
            &self.input,
            &self.expected,
        );
        if digest(&bytes) != self.contract_sha256 {
            diagnostics.push(diagnostic(
                &self.contract,
                "contract-revision-mismatch",
                "Select the current contract revision and obtain review and acceptance for it.",
            ));
        }
        Ok(Gate::new(diagnostics))
    }

    fn semantic_review(&self, path: &str) -> Gate {
        let review = &self.review;
        let mut diagnostics = Vec::new();
        if review.contract_sha256 != self.contract_sha256 {
            diagnostics.push(diagnostic(
                path,
                "review-revision-mismatch",
                "Record the review of the selected contract revision.",
            ));
        }
        let author = review.author.trim();
        let reviewer = review.reviewer.trim();
        if author.is_empty() || reviewer.is_empty() {
            diagnostics.push(diagnostic(
                path,
                "review-identity-missing",
                "Name both the author and the reviewer.",
            ));
        } else if author.to_lowercase() == reviewer.to_lowercase() {
            diagnostics.push(diagnostic(
                path,
                "same-author-reviewer",
                "Use a reviewer distinct from the author.",
            ));
        }
        if review.verdict != "accepted" {
            diagnostics.push(diagnostic(
                path,
                "review-not-accepted",
                "Obtain an accepted semantic review.",
            ));
        }
        if review.open_findings != 0 {
            diagnostics.push(diagnostic(
                path,
                "review-open-findings",
                "Resolve all review findings before acceptance.",
            ));
        }
        Gate::new(diagnostics)
    }

    fn execution_evidence(
        &self,
        root: &Path,
        out: &Path,
    ) -> Result<(Gate, Option<execution_evidence::CheckedReceipt>), String> {
        let name = &self.acceptance.evidence_binding;
        let (binding, binding_sha256) =
            execution_evidence::read_binding(&checkout_file(root, name)?)?;
        let receipt_path = out.join("receipt.json");
        let receipt_path = receipt_path.to_string_lossy();
        let checked = match execution_evidence::check_receipt(root, name, out) {
            Ok(Some(checked)) => checked,
            Ok(None) => {
                return Ok((
                    Gate::new(vec![diagnostic(
                        &receipt_path,
                        "evidence-receipt-missing",
                        "Run the selected case and record its receipt.",
                    )]),
                    None,
                ));
            }
            Err(execution_evidence::CheckError::WrongBinding) => {
                return Ok((
                    Gate::new(vec![diagnostic(
                        name,
                        "evidence-binding-mismatch",
                        "Select a receipt created for this evidence binding.",
                    )]),
                    None,
                ));
            }
            Err(execution_evidence::CheckError::Input(error)) => return Err(error),
        };
        let mut diagnostics = Vec::new();
        if checked.sha256 != self.acceptance.evidence_receipt_sha256 {
            diagnostics.push(diagnostic(
                &receipt_path,
                "evidence-receipt-mismatch",
                "Select the exact execution receipt named in the acceptance record.",
            ));
        }
        if checked.report.binding_mismatched()
            || checked.binding != binding
            || checked.binding_sha256.as_deref() != Some(binding_sha256.as_str())
        {
            diagnostics.push(diagnostic(
                name,
                "evidence-binding-mismatch",
                "Replay the current evidence binding before acceptance.",
            ));
        }
        let bound = &checked.binding;
        if bound.contract != self.contract
            || bound.clause != self.clause
            || bound.clause_text != self.clause_text
            || bound.case != self.case
            || bound.input != self.input
            || bound.expected != self.expected
            || checked.contract_sha256.as_deref() != Some(self.contract_sha256.as_str())
        {
            diagnostics.push(diagnostic(
                &receipt_path,
                "evidence-case-mismatch",
                "Run the case bound to the selected clause and exact contract revision.",
            ));
        }
        if checked.report.is_stale() {
            diagnostics.push(diagnostic(
                &receipt_path,
                "evidence-stale",
                "Inputs changed after capture. Run the case on the current checkout.",
            ));
        }
        if !bound.proves_selection() {
            diagnostics.push(diagnostic(
                name,
                "unproven-selection",
                "CAAC cannot show which test this command ran. Add negative_control, observation, or require_test_failure: true to the binding. A control with require_test_failure: false needs an observation. Then run the evidence again and record a new acceptance.",
            ));
        }
        if !checked.report.test_passed() {
            diagnostics.push(diagnostic(
                &receipt_path,
                "evidence-not-passed",
                "Obtain a passing execution receipt for the case.",
            ));
        }
        Ok((Gate::new(diagnostics), Some(checked)))
    }

    fn owner_acceptance(&self, path: &str) -> Gate {
        let owner = &self.acceptance;
        let mut diagnostics = Vec::new();
        if owner.owner.trim().is_empty() {
            diagnostics.push(diagnostic(
                path,
                "owner-missing",
                "Name the owner who accepts the contract revision.",
            ));
        }
        if owner.status != "accepted" {
            diagnostics.push(diagnostic(
                path,
                "owner-not-accepted",
                "Record owner acceptance for this revision.",
            ));
        }
        if owner.contract_sha256 != self.contract_sha256 {
            diagnostics.push(diagnostic(
                path,
                "acceptance-revision-mismatch",
                "Record owner acceptance for the selected contract revision.",
            ));
        }
        Gate::new(diagnostics)
    }
}

pub fn check(root: &Path, manifest_path: &Path, out: &Path) -> Result<Report, String> {
    let selected = manifest_path.to_string_lossy();
    let bytes =
        read_regular(manifest_path, FILE_LIMIT).map_err(|error| format!("{selected}: {error}"))?;
    let manifest: Manifest = serde_json::from_slice(&bytes)
        .map_err(|error| format!("Invalid acceptance manifest: {error}"))?;
    manifest.validate()?;
    let root = root
        .canonicalize()
        .map_err(|error| format!("{}: {error}", root.display()))?;
    if !root.is_dir() {
        return Err(format!("Provide a checkout directory: {}", root.display()));
    }
    manifest.acceptance.validate_policy(&root)?;
    if !out.is_dir() {
        return Err(format!(
            "Provide a readable evidence directory: {}",
            out.display()
        ));
    }
    let syntax_and_binding = manifest.syntax_and_binding(&root)?;
    let semantic_review = manifest.semantic_review(&selected);
    let (execution_evidence, checked_receipt) = manifest.execution_evidence(&root, out)?;
    let owner_acceptance = manifest.owner_acceptance(&selected);
    let accepted = [
        &syntax_and_binding,
        &semantic_review,
        &execution_evidence,
        &owner_acceptance,
    ]
    .iter()
    .all(|gate| gate.status == "passed");
    let manifest_sha256 = digest(&bytes);
    Ok(Report {
        accepted_policy: accepted.then(|| AcceptedPolicy {
            manifest_sha256: manifest_sha256.clone(),
            allowed_targets: manifest.acceptance.allowed_targets,
            accepted_scope: manifest.acceptance.accepted_scope,
        }),
        manifest_sha256,
        checked_receipt,
        overall: if accepted { "passed" } else { "blocked" },
        verification_mode: execution_evidence::VerificationMode::ReceiptOnly,
        contract: manifest.contract,
        contract_sha256: manifest.contract_sha256,
        scope: manifest.scope,
        clause: manifest.clause,
        case: manifest.case,
        syntax_and_binding,
        semantic_review,
        execution_evidence,
        owner_acceptance,
    })
}
