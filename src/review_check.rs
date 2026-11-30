use crate::{candidate::digest, checker, source_intake::read_regular};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::{Component, Path};

const FORMAT: &str = "caac-case-review-v1";
const FILE_LIMIT: usize = 1024 * 1024;
const ARTIFACT_LIMIT: usize = 32;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    format: String,
    contract: String,
    case: Case,
    artifacts: Vec<Artifact>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Case {
    clause: String,
    clause_text: String,
    name: String,
    input: String,
    expected: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Artifact {
    path: String,
    sha256: String,
}

#[derive(Serialize)]
pub struct Report {
    pub review_check: &'static str,
    pub semantic_review: &'static str,
    pub owner_acceptance: &'static str,
    pub clause: String,
    pub case: String,
    pub manifest_sha256: String,
    pub contract_sha256: String,
    pub diagnostics: Vec<checker::Diagnostic>,
}

pub fn check(root: &Path, path: &Path) -> Result<Report, String> {
    let bytes =
        read_regular(path, FILE_LIMIT).map_err(|error| format!("{}: {error}", path.display()))?;
    let manifest: Manifest = serde_json::from_slice(&bytes)
        .map_err(|error| format!("Invalid review manifest: {error}"))?;
    if manifest.format != FORMAT {
        return Err(format!("Use review manifest format {FORMAT}"));
    }
    let Case {
        clause,
        clause_text,
        name,
        input,
        expected,
    } = manifest.case;
    if !checker::valid_id(&clause)
        || [&clause_text, &name, &input, &expected]
            .iter()
            .any(|field| field.trim().is_empty())
    {
        return Err("Provide a valid clause ID and nonblank clause text, case name, input, and expected result".into());
    }
    if !(1..=ARTIFACT_LIMIT).contains(&manifest.artifacts.len()) {
        return Err(format!("Select one to {ARTIFACT_LIMIT} reviewed artifacts"));
    }
    let mut selected = HashSet::from([Path::new(&manifest.contract)]);
    for artifact in &manifest.artifacts {
        if !selected.insert(Path::new(&artifact.path)) {
            return Err(format!("Duplicate reviewed path: {}", artifact.path));
        }
        if artifact.sha256.len() != 64
            || !artifact
                .sha256
                .bytes()
                .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
        {
            return Err(format!(
                "Use a lowercase SHA-256 digest for {}",
                artifact.path
            ));
        }
    }
    let root = root
        .canonicalize()
        .map_err(|error| format!("{}: {error}", root.display()))?;
    if !root.is_dir() {
        return Err(format!(
            "Expected a review root directory: {}",
            root.display()
        ));
    }
    let contract = read_selected(&root, &manifest.contract)?;
    let text = std::str::from_utf8(&contract)
        .map_err(|error| format!("{}: {error}", manifest.contract))?;
    let mut diagnostics = checker::lint_required_case_text(
        &manifest.contract,
        text,
        &clause,
        &clause_text,
        &name,
        &input,
        &expected,
    );
    for artifact in manifest.artifacts {
        let observed = digest(&read_selected(&root, &artifact.path)?);
        if observed != artifact.sha256 {
            diagnostics.push(checker::Diagnostic {
                path: artifact.path,
                line: 1,
                code: "reviewed-artifact-changed".into(),
                message: format!(
                    "Review this file again. Expected SHA-256 {}, found {observed}",
                    artifact.sha256,
                ),
            });
        }
    }
    Ok(Report {
        review_check: if diagnostics.is_empty() {
            "passed"
        } else {
            "failed"
        },
        semantic_review: "pending",
        owner_acceptance: "pending",
        clause,
        case: name,
        manifest_sha256: digest(&bytes),
        contract_sha256: digest(&contract),
        diagnostics,
    })
}

fn read_selected(root: &Path, selected: &str) -> Result<Vec<u8>, String> {
    let path = Path::new(selected);
    if selected.is_empty()
        || !path
            .components()
            .all(|part| matches!(part, Component::Normal(_)))
    {
        return Err(format!("Use a path below the review root: {selected}"));
    }
    let parent = root
        .join(path.parent().expect("relative path has a parent"))
        .canonicalize()
        .map_err(|error| format!("{selected}: {error}"))?;
    if !parent.starts_with(root) {
        return Err(format!("Reviewed path leaves the review root: {selected}"));
    }
    read_regular(
        &parent.join(path.file_name().expect("relative path has a name")),
        FILE_LIMIT,
    )
    .map_err(|error| format!("{selected}: {error}"))
}
