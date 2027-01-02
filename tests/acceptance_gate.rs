use serde_json::{Value, json};
use std::{fs, path::Path, process::Output};

#[path = "support/batch_basis.rs"]
mod batch_basis;
use batch_basis::{CONTRACT, RECEIPT, digest, evidence, fixture_command, manifest, start};

#[path = "support/command_basis.rs"]
mod command_basis;

const GATES: [&str; 4] = [
    "syntax_and_binding",
    "semantic_review",
    "execution_evidence",
    "owner_acceptance",
];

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

#[test]
fn batch_acceptance_checks_each_gate_against_a_real_receipt() {
    let temporary = tempfile::tempdir().unwrap();
    let (root, out, baseline) = start(temporary.path());
    let manifest_path = temporary.path().join("acceptance.json");
    let receipt = out.join(RECEIPT);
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
fn command_receipts_need_a_field_that_shows_which_test_ran() {
    let unchecked = json!({"require_test_failure":false,"negative_control":{
        "file":command_basis::SOURCE, "find":"return left + right", "replace":"raise ImportError()"
    }});
    let mut observed = unchecked.clone();
    observed["observation"] = json!("json");
    for (protection, blocked) in [
        (unchecked, &["execution_evidence"][..]),
        (observed, &[][..]),
        (json!({}), &["execution_evidence"][..]),
        (json!({"observation": "json"}), &[][..]),
        (json!({"require_test_failure": true}), &[][..]),
        (
            json!({"negative_control": {
                "file": command_basis::SOURCE,
                "find": "return left + right",
                "replace": "print('CAAC_TEST_FAILED')\n    raise SystemExit(1)"
            }}),
            &[][..],
        ),
    ] {
        let temporary = tempfile::tempdir().unwrap();
        let fixture = command_basis::Fixture::with_protection(temporary.path(), protection);
        let out = temporary.path().join("run");
        let run = fixture.evidence("run", &out);
        assert!(run.status.success(), "{run:?}");
        let manifest_path = temporary.path().join("acceptance.json");
        fixture.write_authority(&out, &manifest_path, &temporary.path().join("request.json"));
        let approval: Value = serde_json::from_slice(&fs::read(&manifest_path).unwrap()).unwrap();
        let check = || gate(&fixture.root, &out, &manifest_path, &approval);
        let report = expect(check(), blocked);
        if blocked.is_empty() {
            continue;
        }
        let diagnostics = &report["execution_evidence"]["diagnostics"];
        assert_eq!(diagnostics.as_array().unwrap().len(), 1, "{report}");
        assert_eq!(diagnostics[0]["code"], "unproven-selection");
        assert_eq!(diagnostics[0]["path"], command_basis::BINDING);
        let message = diagnostics[0]["message"].as_str().unwrap();
        for step in [
            "Add negative_control, observation, or require_test_failure: true",
            "run the evidence again",
            "record a new acceptance",
        ] {
            assert!(message.contains(step), "{message}");
        }

        let source = fixture.root.join(command_basis::SOURCE);
        let mut changed = fs::read(&source).unwrap();
        changed.push(b'\n');
        fs::write(source, changed).unwrap();
        let report = expect(check(), blocked);
        has_code(&report, "execution_evidence", "unproven-selection");
        has_code(&report, "execution_evidence", "evidence-stale");
    }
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
        (
            "/acceptance/allowed_targets",
            json!([]),
            "acceptance.allowed_targets",
        ),
        (
            "/acceptance/allowed_targets",
            json!(["../outside.rs"]),
            "repository-relative",
        ),
        (
            "/acceptance/allowed_targets",
            json!([root.join(CONTRACT)]),
            "repository-relative",
        ),
        (
            "/acceptance/accepted_scope",
            json!([]),
            "acceptance.accepted_scope",
        ),
        (
            "/acceptance/accepted_scope",
            json!(["edit-code", " \t"]),
            "acceptance.accepted_scope",
        ),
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
    for field in ["allowed_targets", "accepted_scope"] {
        let mut incomplete = baseline.clone();
        incomplete["acceptance"]
            .as_object_mut()
            .unwrap()
            .remove(field);
        let output = gate(root, root, &manifest_path, &incomplete);
        assert_eq!(output.status.code(), Some(2), "{output:?}");
        assert!(output.stdout.is_empty());
        assert!(
            String::from_utf8_lossy(&output.stderr).contains(&format!("missing field `{field}`"))
        );
    }
    #[cfg(unix)]
    {
        let outside = tempfile::tempdir().unwrap();
        std::os::unix::fs::symlink(outside.path(), root.join("linked-target")).unwrap();
        for target in ["linked-target", "linked-target/new-file"] {
            let mut linked = baseline.clone();
            linked["acceptance"]["allowed_targets"] = json!([target]);
            let output = gate(root, root, &manifest_path, &linked);
            assert_eq!(output.status.code(), Some(2), "{output:?}");
            assert!(output.stdout.is_empty());
            assert!(String::from_utf8_lossy(&output.stderr).contains("without symbolic links"));
        }
    }
    let mut unknown = baseline;
    unknown["review"]["unsupported"] = json!(true);
    let output = gate(root, root, &manifest_path, &unknown);
    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
    assert!(String::from_utf8_lossy(&output.stderr).contains("unknown field"));
}

#[test]
fn editing_approval_outside_checkout_keeps_evidence_current() {
    let temporary = tempfile::tempdir().unwrap();
    let (root, out, mut approval) = start(temporary.path());
    let manifest_path = temporary.path().join("acceptance.json");
    assert!(!manifest_path.exists());

    let freshness = |expected: &str| {
        let output = evidence("check", &root, &out);
        let report: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(report["freshness"], expected, "{output:?}");
        assert_eq!(output.status.code(), Some(i32::from(expected == "stale")));
        report
    };
    freshness("current");
    expect(gate(&root, &out, &manifest_path, &approval), &[]);
    freshness("current");
    let original_approval = fs::read(&manifest_path).unwrap();
    approval["scope"] = json!("Review copy of the same accepted batch case");
    expect(gate(&root, &out, &manifest_path, &approval), &[]);
    assert_ne!(fs::read(&manifest_path).unwrap(), original_approval);
    freshness("current");

    for name in [CONTRACT, "src/batch.rs"] {
        let path = root.join(name);
        let original = fs::read(&path).unwrap();
        let mut modified = original.clone();
        modified[0] ^= 1;
        fs::write(&path, modified).unwrap();
        let report = freshness("stale");
        assert_eq!(report["changed_paths"], json!([name]));
        fs::write(&path, original).unwrap();
        freshness("current");
    }
}
