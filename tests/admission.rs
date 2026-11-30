use serde_json::{Value, json};
use std::{
    fs,
    path::Path,
    process::{Command, Output, Stdio},
};

#[path = "support/batch_basis.rs"]
mod batch_basis;
use batch_basis::{CONTRACT, digest, fixture_command, start};

const ACTION: &str = "continue-189";

fn caac() -> Command {
    fixture_command(env!("CARGO_BIN_EXE_caac"))
}

fn expect(output: Output, exit: i32, decision: &str, code: Option<&str>) -> Value {
    assert_eq!(output.status.code(), Some(exit), "{output:?}");
    assert!(output.stderr.is_empty(), "{output:?}");
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["decision"], decision, "{report}");
    assert_eq!(report.get("code").and_then(Value::as_str), code, "{report}");
    report
}

fn input_error(output: Output, message: &str) {
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    assert!(output.stdout.is_empty(), "{output:?}");
    assert!(
        String::from_utf8_lossy(&output.stderr).contains(message),
        "{output:?}"
    );
}

fn journal(path: &Path, action: &str, state: &str, basis: &str) -> Command {
    let mut command = caac();
    command
        .args(["admit", "journal", "--journal"])
        .arg(path)
        .args([
            "--action-id",
            action,
            "--state",
            state,
            "--basis-sha256",
            basis,
        ]);
    command
}

#[test]
fn admission_checks_the_real_basis_target_scope_and_recovery_state() {
    let temporary = tempfile::tempdir().unwrap();
    let (root, out, mut approval) = start(temporary.path());
    let approval_path = temporary.path().join("acceptance.json");
    let request_path = temporary.path().join("request.json");
    let journal_path = temporary.path().join("journal.json");
    fs::write(&approval_path, serde_json::to_vec(&approval).unwrap()).unwrap();
    let basis = digest(&approval_path);
    let baseline = json!({
        "format": "caac-admission-request-v1",
        "action_id": ACTION,
        "actor": "batch maintainer",
        "target_paths": ["src/batch.rs"],
        "allowed_targets": ["src/batch.rs", "tests/batch.rs"],
        "requested_scope": ["edit-code"],
        "accepted_scope": ["edit-code", "edit-tests"],
        "parent_scope": ["edit-code"]
    });
    let check = |request: &Value, with_journal: bool| {
        fs::write(&request_path, serde_json::to_vec(request).unwrap()).unwrap();
        let mut command = caac();
        command
            .args(["admit", "check", "--request"])
            .arg(&request_path)
            .arg("--manifest")
            .arg(&approval_path)
            .arg("--evidence-run")
            .arg(&out);
        if with_journal {
            command
                .arg("--journal")
                .arg(&journal_path)
                .arg("--root")
                .arg(&root);
        } else {
            command.current_dir(&root);
        }
        command.output().unwrap()
    };

    let accepted = expect(check(&baseline, true), 0, "admitted", None);
    assert_eq!(accepted["basis_sha256"], basis);
    assert_eq!(accepted["action_id"], ACTION);
    assert_eq!(accepted["actor"], "batch maintainer");
    assert!(!journal_path.exists());
    expect(check(&baseline, false), 0, "admitted", None);

    let blocked = |request: &Value, code: &str| {
        expect(check(request, true), 1, "blocked", Some(code));
    };
    for name in [CONTRACT, "src/batch.rs"] {
        let path = root.join(name);
        let original = fs::read(&path).unwrap();
        let mut edited = original.clone();
        edited.push(b'\n');
        fs::write(&path, edited).unwrap();
        blocked(&baseline, "basis-not-accepted");
        fs::write(path, original).unwrap();
    }
    let approved_bytes = fs::read(&approval_path).unwrap();
    approval["acceptance"]["status"] = json!("pending");
    fs::write(&approval_path, serde_json::to_vec(&approval).unwrap()).unwrap();
    blocked(&baseline, "basis-not-accepted");
    fs::write(&approval_path, approved_bytes).unwrap();

    for (key, value, code) in [
        (
            "target_paths",
            json!(["src/batch.rs", "Cargo.toml"]),
            "out-of-scope-target",
        ),
        ("allowed_targets", json!(["src"]), "out-of-scope-target"),
        (
            "requested_scope",
            json!(["edit-code", "edit-tests"]),
            "scope-expansion-denied",
        ),
        (
            "accepted_scope",
            json!(["edit-tests"]),
            "scope-expansion-denied",
        ),
    ] {
        let mut request = baseline.clone();
        request[key] = value;
        blocked(&request, code);
    }

    for (key, value, message) in [
        (
            "target_paths",
            json!(["../outside.rs"]),
            "repository-relative",
        ),
        (
            "target_paths",
            json!([root.join(CONTRACT)]),
            "repository-relative",
        ),
        ("force_approve", json!(true), "unknown field"),
    ] {
        let mut request = baseline.clone();
        request[key] = value;
        input_error(check(&request, true), message);
    }
    #[cfg(unix)]
    {
        fs::create_dir_all(root.join(".git/info")).unwrap();
        fs::write(root.join(".git/info/exclude"), "linked-target\n").unwrap();
        std::os::unix::fs::symlink(temporary.path(), root.join("linked-target")).unwrap();
        let mut linked = baseline.clone();
        linked["target_paths"] = json!(["linked-target/new-file"]);
        linked["allowed_targets"] = json!(["linked-target/new-file"]);
        input_error(check(&linked, true), "without symbolic links");
    }
    assert!(!journal_path.exists());

    let record = |action, state| {
        expect(
            journal(&journal_path, action, state, &basis)
                .output()
                .unwrap(),
            0,
            "recorded",
            None,
        )
    };
    record(ACTION, "admitted");
    blocked(&baseline, "already-admitted");
    record(ACTION, "uncertain");
    blocked(&baseline, "reconciliation-required");
    record(ACTION, "completed");
    blocked(&baseline, "already-completed");

    let direct = "continue-direct";
    let mut request = baseline;
    request["action_id"] = json!(direct);
    request.as_object_mut().unwrap().remove("parent_scope");
    expect(check(&request, true), 0, "admitted", None);
    record(direct, "admitted");
    record(direct, "completed");
    blocked(&request, "already-completed");
}

#[test]
fn journal_serializes_writers_and_preserves_basis_and_history() {
    let temporary = tempfile::tempdir().unwrap();
    let path = temporary.path().join("journal.json");
    let basis = "a".repeat(64);
    let other = "b".repeat(64);
    let record = |state, hash| journal(&path, ACTION, state, hash).output().unwrap();
    expect(
        record("completed", &basis),
        1,
        "blocked",
        Some("invalid-journal-transition"),
    );
    assert!(!path.exists());

    let start = || {
        journal(&path, ACTION, "admitted", &basis)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap()
    };
    let first = start();
    let second = start();
    let mut attempts = [
        first.wait_with_output().unwrap(),
        second.wait_with_output().unwrap(),
    ];
    attempts.sort_by_key(|output| output.status.code());
    let [success, rejected] = attempts;
    expect(success, 0, "recorded", None);
    expect(rejected, 1, "blocked", Some("invalid-journal-transition"));

    let original = fs::read(&path).unwrap();
    expect(
        record("uncertain", &other),
        1,
        "blocked",
        Some("basis-revision-mismatch"),
    );
    assert_eq!(fs::read(&path).unwrap(), original);
    expect(
        journal(&path, ACTION, "uncertain", &basis)
            .args(["--note", "Determine whether the effect happened."])
            .output()
            .unwrap(),
        0,
        "recorded",
        None,
    );
    let uncertain = fs::read(&path).unwrap();
    expect(
        record("admitted", &basis),
        1,
        "blocked",
        Some("invalid-journal-transition"),
    );
    assert_eq!(fs::read(&path).unwrap(), uncertain);
    expect(record("completed", &basis), 0, "recorded", None);
    let complete = fs::read(&path).unwrap();
    expect(
        record("admitted", &basis),
        1,
        "blocked",
        Some("invalid-journal-transition"),
    );
    assert_eq!(fs::read(&path).unwrap(), complete);

    let mut contents: Value = serde_json::from_slice(&complete).unwrap();
    assert_eq!(contents["format"], "caac-admission-journal-v1");
    let entries = contents["entries"].as_array().unwrap();
    assert_eq!(entries.len(), 3);
    assert_eq!(entries[1]["note"], "Determine whether the effect happened.");
    assert_eq!(entries[2]["state"], "completed");
    assert!(entries.iter().all(|entry| entry["basis_sha256"] == basis));

    contents["entries"][0]["force_approve"] = json!(true);
    let invalid = serde_json::to_vec(&contents).unwrap();
    fs::write(&path, &invalid).unwrap();
    input_error(record("admitted", &basis), "unknown field");
    assert_eq!(fs::read(&path).unwrap(), invalid);
}
