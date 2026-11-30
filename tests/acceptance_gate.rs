use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Output,
};

#[path = "support/fixture_command.rs"]
mod commands;
use commands::fixture_command;

const CONTRACT: &str = "examples/batch-division.md";
const BINDING: &str = "batch-gate-evidence.json";
const RECEIPT: &str = "receipt.json";
const GATES: [&str; 4] = [
    "syntax_and_binding",
    "semantic_review",
    "execution_evidence",
    "owner_acceptance",
];

fn write(root: &Path, name: &str, content: impl AsRef<[u8]>) -> PathBuf {
    let path = root.join(name);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, content).unwrap();
    path
}

fn binding() -> Value {
    json!({
        "contract": CONTRACT,
        "clause": "BATCH-006",
        "clause_text": "`BatchProcessor` must continue with the next item after an `Error` result.",
        "case": "Continue after error",
        "input": "`[(1, 0), (9, 2)]`",
        "expected": "`Completed([Error(ZeroDivisor), Ok(4)])`",
        "test_file": "tests/batch.rs",
        "target": "batch",
        "test": "batch_006_continues_after_zero_divisor"
    })
}

fn digest(path: &Path) -> String {
    Sha256::digest(fs::read(path).unwrap())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn manifest(contract_sha256: &str, receipt_sha256: &str) -> Value {
    let binding = binding();
    json!({
        "format": "caac-acceptance-gate-v1",
        "contract": binding["contract"],
        "contract_sha256": contract_sha256,
        "scope": "Only the batch continuation case",
        "clause": binding["clause"],
        "clause_text": binding["clause_text"],
        "case": binding["case"],
        "input": binding["input"],
        "expected": binding["expected"],
        "review": {"author": "Mina", "reviewer": "Hana", "verdict": "accepted", "open_findings": 0, "contract_sha256": contract_sha256},
        "acceptance": {"owner": "Project owner", "status": "accepted", "contract_sha256": contract_sha256, "evidence_binding": BINDING, "evidence_receipt_sha256": receipt_sha256}
    })
}

fn gate(root: &Path, out: &Path, manifest_path: &Path, manifest: &Value) -> Output {
    fs::write(manifest_path, serde_json::to_vec_pretty(manifest).unwrap()).unwrap();
    fixture_command(env!("CARGO_BIN_EXE_caac"))
        .args(["gate", "check", "--manifest"])
        .arg(manifest_path)
        .arg("--evidence-run")
        .arg(out)
        .arg("--root")
        .arg(root)
        .output()
        .unwrap()
}

fn expect(output: Output, blocked: &[&str]) -> Value {
    assert_eq!(
        output.status.code(),
        Some(i32::from(!blocked.is_empty())),
        "{output:?}"
    );
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(
        report["overall"],
        if blocked.is_empty() {
            "passed"
        } else {
            "blocked"
        }
    );
    for name in GATES {
        let gate = &report[name];
        let is_blocked = blocked.contains(&name);
        assert_eq!(
            gate["status"],
            if is_blocked { "blocked" } else { "passed" },
            "{report}"
        );
        assert_eq!(
            gate["diagnostics"].as_array().unwrap().is_empty(),
            !is_blocked,
            "{report}"
        );
    }
    report
}

fn has_code(report: &Value, gate: &str, code: &str) {
    assert!(
        report[gate]["diagnostics"]
            .as_array()
            .unwrap()
            .iter()
            .any(|diagnostic| diagnostic["code"] == code),
        "{report}"
    );
}

fn prepare_batch(root: &Path) {
    write(
        root,
        "Cargo.toml",
        "[package]\nname = \"caac\"\nversion = \"0.11.0\"\nedition = \"2024\"\n\n[dependencies]\nserde_json = \"=1.0.154\"\n",
    );
    write(root, "src/lib.rs", "pub mod batch;\n");
    write(root, "src/batch.rs", include_bytes!("../src/batch.rs"));
    write(root, "tests/batch.rs", include_bytes!("batch.rs"));
    write(
        root,
        CONTRACT,
        include_bytes!("../examples/batch-division.md"),
    );
    write(
        root,
        "examples/batch-006-evidence.json",
        include_bytes!("../examples/batch-006-evidence.json"),
    );
    write(
        root,
        "examples/div-002-evidence.json",
        include_bytes!("../examples/div-002-evidence.json"),
    );
    write(root, BINDING, serde_json::to_vec(&binding()).unwrap());
    let lockfile = fixture_command("cargo")
        .current_dir(root)
        .args(["generate-lockfile", "--offline"])
        .output()
        .unwrap();
    assert!(lockfile.status.success(), "{lockfile:?}");
    for args in [&["init", "-q", "--template="][..], &["add", "."][..]] {
        let git = fixture_command("git")
            .current_dir(root)
            .args(args)
            .output()
            .unwrap();
        assert!(git.status.success(), "{git:?}");
    }
}

#[test]
fn batch_acceptance_checks_each_gate_against_a_real_receipt() {
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path().join("source");
    let out = temporary.path().join("run");
    let manifest_path = temporary.path().join("acceptance.json");
    prepare_batch(&root);
    let run = fixture_command(env!("CARGO_BIN_EXE_caac"))
        .args(["evidence", "run", BINDING, "--out"])
        .arg(&out)
        .arg("--root")
        .arg(&root)
        .output()
        .unwrap();
    assert!(run.status.success(), "{run:?}");
    let receipt = out.join(RECEIPT);
    let baseline = manifest(&digest(&root.join(CONTRACT)), &digest(&receipt));
    let check = |manifest: &Value| gate(&root, &out, &manifest_path, manifest);
    expect(check(&baseline), &[]);

    for (name, blocked) in [
        (CONTRACT, &["syntax_and_binding", "execution_evidence"][..]),
        ("src/batch.rs", &["execution_evidence"][..]),
    ] {
        let file = root.join(name);
        let original = fs::read(&file).unwrap();
        let mut edited = original.clone();
        edited.push(b'\n');
        fs::write(&file, edited).unwrap();
        let report = expect(check(&baseline), blocked);
        if name == CONTRACT {
            has_code(&report, "syntax_and_binding", "contract-revision-mismatch");
        }
        has_code(&report, "execution_evidence", "evidence-stale");
        fs::write(&file, original).unwrap();
    }

    for (section, field, value, failed, code) in [
        (
            "review",
            "reviewer",
            json!(" \tMiNA  "),
            "semantic_review",
            "same-author-reviewer",
        ),
        (
            "review",
            "verdict",
            json!("pending"),
            "semantic_review",
            "review-not-accepted",
        ),
        (
            "review",
            "open_findings",
            json!(1),
            "semantic_review",
            "review-open-findings",
        ),
        (
            "review",
            "contract_sha256",
            json!("1".repeat(64)),
            "semantic_review",
            "review-revision-mismatch",
        ),
        (
            "acceptance",
            "evidence_receipt_sha256",
            json!("2".repeat(64)),
            "execution_evidence",
            "evidence-receipt-mismatch",
        ),
        (
            "acceptance",
            "status",
            json!("pending"),
            "owner_acceptance",
            "owner-not-accepted",
        ),
        (
            "acceptance",
            "contract_sha256",
            json!("3".repeat(64)),
            "owner_acceptance",
            "acceptance-revision-mismatch",
        ),
    ] {
        let mut changed = baseline.clone();
        changed[section][field] = value;
        let report = expect(check(&changed), &[failed]);
        has_code(&report, failed, code);
    }

    let original = fs::read(&receipt).unwrap();
    let mut edited = original.clone();
    edited.push(b'\n');
    fs::write(&receipt, edited).unwrap();
    let changed = expect(check(&baseline), &["execution_evidence"]);
    has_code(&changed, "execution_evidence", "evidence-receipt-mismatch");
    fs::remove_file(&receipt).unwrap();
    let missing = expect(check(&baseline), &["execution_evidence"]);
    has_code(&missing, "execution_evidence", "evidence-receipt-missing");
    fs::write(&receipt, &original).unwrap();

    let mut recorded: Value = serde_json::from_slice(&original).unwrap();
    recorded["binding"]["case"] = json!("A different case");
    fs::write(&receipt, serde_json::to_vec(&recorded).unwrap()).unwrap();
    let mut selected = baseline.clone();
    selected["acceptance"]["evidence_receipt_sha256"] = json!(digest(&receipt));
    let report = expect(check(&selected), &["execution_evidence"]);
    has_code(&report, "execution_evidence", "evidence-case-mismatch");
    fs::write(&receipt, original).unwrap();

    let file = root.join(CONTRACT);
    let original = fs::read_to_string(&file).unwrap();
    fs::write(
        &file,
        format!("{original}\nOPEN: Resolve this decision before acceptance.\n"),
    )
    .unwrap();
    let revision = digest(&file);
    let mut with_open_decision = baseline.clone();
    with_open_decision["contract_sha256"] = json!(revision);
    with_open_decision["review"]["contract_sha256"] = json!(revision);
    with_open_decision["acceptance"]["contract_sha256"] = json!(revision);
    let report = expect(
        check(&with_open_decision),
        &["syntax_and_binding", "execution_evidence"],
    );
    has_code(&report, "syntax_and_binding", "open-decision");
    fs::write(&file, original).unwrap();
    expect(check(&baseline), &[]);
}

#[test]
fn acceptance_input_errors_exit_two_without_a_gate_report() {
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path();
    let manifest_path = root.join("acceptance.json");
    let baseline = manifest(&"0".repeat(64), &"1".repeat(64));
    for (pointer, value, diagnostic) in [
        ("/scope", json!(" \t"), "nonblank scope"),
        ("/contract_sha256", json!("ABC"), "lowercase SHA-256"),
        ("/contract", json!("../outside.md"), "repository-relative"),
        ("/contract", json!("unavailable.md"), "unavailable.md"),
    ] {
        let mut changed = baseline.clone();
        *changed.pointer_mut(pointer).unwrap() = value;
        let output = gate(root, root, &manifest_path, &changed);
        assert_eq!(output.status.code(), Some(2), "{output:?}");
        assert!(output.stdout.is_empty());
        assert!(
            String::from_utf8_lossy(&output.stderr).contains(diagnostic),
            "{output:?}"
        );
    }
    let mut unknown = baseline;
    unknown["review"]["unsupported"] = json!(true);
    let output = gate(root, root, &manifest_path, &unknown);
    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
    assert!(String::from_utf8_lossy(&output.stderr).contains("unknown field"));
}
