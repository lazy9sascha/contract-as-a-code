use serde_json::{Value, json};
use std::{
    fs,
    path::Path,
    process::{Command, Output, Stdio},
};

#[path = "support/batch_basis.rs"]
mod batch_basis;
use batch_basis::{CONTRACT, digest, fixture_command, start};

#[path = "support/command_basis.rs"]
mod command_basis;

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

fn request() -> Value {
    json!({
        "format": "caac-admission-request-v1",
        "action_id": ACTION,
        "actor": "batch maintainer",
        "target_paths": ["src/batch.rs"],
        "requested_scope": ["edit-code"],
        "parent_scope": ["edit-code"]
    })
}

fn admit_args<'a>(
    action: &'a str,
    request: &'a Path,
    manifest: &'a Path,
    out: &'a Path,
) -> [&'a std::ffi::OsStr; 8] {
    [
        "admit".as_ref(),
        action.as_ref(),
        "--request".as_ref(),
        request.as_os_str(),
        "--manifest".as_ref(),
        manifest.as_os_str(),
        "--evidence-run".as_ref(),
        out.as_os_str(),
    ]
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
    let baseline = request();
    let check = |request: &Value, with_journal: bool| {
        fs::write(&request_path, serde_json::to_vec(request).unwrap()).unwrap();
        let mut command = caac();
        command.args(admit_args("check", &request_path, &approval_path, &out));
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
    approval["acceptance"]["status"] = json!("accepted");
    approval["acceptance"]["allowed_targets"] = json!(["src"]);
    fs::write(&approval_path, serde_json::to_vec(&approval).unwrap()).unwrap();
    blocked(&baseline, "out-of-scope-target");
    approval["acceptance"]["allowed_targets"] = json!(["src/batch.rs"]);
    approval["acceptance"]["accepted_scope"] = json!(["edit-tests"]);
    fs::write(&approval_path, serde_json::to_vec(&approval).unwrap()).unwrap();
    blocked(&baseline, "scope-expansion-denied");
    fs::write(&approval_path, approved_bytes).unwrap();

    for (key, value, code) in [
        (
            "target_paths",
            json!(["src/batch.rs", "Cargo.toml"]),
            "out-of-scope-target",
        ),
        (
            "requested_scope",
            json!(["edit-code", "edit-tests"]),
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
fn unprotected_command_receipt_is_not_an_accepted_basis() {
    let temporary = tempfile::tempdir().unwrap();
    let fixture = command_basis::Fixture::with_protection(temporary.path(), json!({}));
    let out = temporary.path().join("run");
    let run = fixture.evidence("run", &out);
    assert!(run.status.success(), "{run:?}");
    let manifest = temporary.path().join("acceptance.json");
    let request_path = temporary.path().join("request.json");
    let journal = temporary.path().join("journal.json");
    let effect = temporary.path().join("effect");
    fixture.write_authority(&out, &manifest, &request_path);
    for action in ["check", "enter", "exec"] {
        let mut command = caac();
        command
            .args(admit_args(action, &request_path, &manifest, &out))
            .arg("--root")
            .arg(&fixture.root)
            .arg("--journal")
            .arg(&journal);
        if action == "exec" {
            command
                .args(["--", "sh", "-c", r#"printf applied > "$1""#, "effect"])
                .arg(&effect);
        }
        expect(
            command.output().unwrap(),
            1,
            "blocked",
            Some("basis-not-accepted"),
        );
    }
    assert!(!effect.exists());
    assert!(!journal.exists());
}

#[test]
fn caller_cannot_add_owner_policy_to_an_admission_request() {
    let temp = tempfile::tempdir().unwrap();
    let (root, out, approval) = start(temp.path());
    let manifest = temp.path().join("acceptance.json");
    let request_path = temp.path().join("request.json");
    let journal = temp.path().join("journal.json");
    fs::write(&manifest, serde_json::to_vec(&approval).unwrap()).unwrap();
    for (field, value) in [
        ("allowed_targets", json!(["Cargo.toml"])),
        ("accepted_scope", json!(["release"])),
    ] {
        let mut request = request();
        request[field] = value;
        fs::write(&request_path, serde_json::to_vec(&request).unwrap()).unwrap();
        let output = caac()
            .args(admit_args("enter", &request_path, &manifest, &out))
            .arg("--root")
            .arg(&root)
            .arg("--journal")
            .arg(&journal)
            .output()
            .unwrap();
        input_error(output, &format!("unknown field `{field}`"));
    }
    assert!(!journal.exists());
}

#[test]
fn parent_scope_cannot_exceed_owner_policy_even_for_an_allowed_action() {
    let temp = tempfile::tempdir().unwrap();
    let (root, out, approval) = start(temp.path());
    let manifest = temp.path().join("acceptance.json");
    let request_path = temp.path().join("request.json");
    let journal = temp.path().join("journal.json");
    fs::write(&manifest, serde_json::to_vec(&approval).unwrap()).unwrap();
    let mut request = request();
    let enter = |request: &Value| {
        fs::write(&request_path, serde_json::to_vec(request).unwrap()).unwrap();
        caac()
            .args(admit_args("enter", &request_path, &manifest, &out))
            .arg("--root")
            .arg(&root)
            .arg("--journal")
            .arg(&journal)
            .output()
            .unwrap()
    };
    request["parent_scope"] = json!(["edit-code", "release"]);
    expect(
        enter(&request),
        1,
        "blocked",
        Some("scope-expansion-denied"),
    );
    assert!(!journal.exists());
    request["parent_scope"] = json!(["edit-code", "edit-tests"]);
    expect(enter(&request), 0, "admitted", None);
    assert!(journal.is_file());
}

#[test]
fn concurrent_enter_allows_only_the_recorded_caller_to_apply_an_effect() {
    let temp = tempfile::tempdir().unwrap();
    let (root, out, mut approval) = start(temp.path());
    let manifest = temp.path().join("acceptance.json");
    let request_path = temp.path().join("request.json");
    let journal = temp.path().join("journal.json");
    let effect = root.join("effect.txt");
    fs::create_dir_all(root.join(".git/info")).unwrap();
    fs::write(root.join(".git/info/exclude"), "effect.txt\n").unwrap();
    approval["acceptance"]["allowed_targets"] = json!(["effect.txt"]);
    let mut request = request();
    request["target_paths"] = json!(["effect.txt"]);
    fs::write(&manifest, serde_json::to_vec(&approval).unwrap()).unwrap();
    fs::write(&request_path, serde_json::to_vec(&request).unwrap()).unwrap();
    let args = admit_args("enter", &request_path, &manifest, &out);
    input_error(
        caac().args(args).arg("--root").arg(&root).output().unwrap(),
        "Provide --journal FILE to enter",
    );
    let start = || {
        fixture_command("sh")
            .args([
                "-c",
                r#"
                effect=$1
                journal=$2
                shift 2
                if "$@"; then
                    test -s "$journal" && printf 'applied\n' >> "$effect"
                else
                    exit "$?"
                fi
            "#,
                "effect-runner",
            ])
            .arg(&effect)
            .arg(&journal)
            .arg(env!("CARGO_BIN_EXE_caac"))
            .args(args)
            .arg("--root")
            .arg(&root)
            .arg("--journal")
            .arg(&journal)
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
    let admitted = expect(success, 0, "admitted", None);
    expect(rejected, 1, "blocked", Some("already-admitted"));
    assert_eq!(fs::read_to_string(effect).unwrap(), "applied\n");
    let record: Value = serde_json::from_slice(&fs::read(journal).unwrap()).unwrap();
    assert_eq!(
        record["entries"],
        json!([{
            "action_id": ACTION,
            "state": "admitted",
            "basis_sha256": admitted["basis_sha256"]
        }])
    );
    assert_eq!(admitted["basis_sha256"], digest(&manifest));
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

const MARKER: &str = "action-marker";
const APPEND_MARKER: &str = "printf 'applied\n' >> action-marker";

struct ExecFixture {
    temporary: tempfile::TempDir,
    root: std::path::PathBuf,
    out: std::path::PathBuf,
    manifest: std::path::PathBuf,
    request: std::path::PathBuf,
    journal: std::path::PathBuf,
}

impl ExecFixture {
    fn new() -> Self {
        let temporary = tempfile::tempdir().unwrap();
        let (root, out, mut approval) = start(temporary.path());
        let manifest = temporary.path().join("acceptance.json");
        let request_path = temporary.path().join("request.json");
        let journal = temporary.path().join("journal.json");
        let mut request = request();
        request["target_paths"] = json!([MARKER]);
        approval["acceptance"]["allowed_targets"] = json!([MARKER]);
        fs::write(&request_path, serde_json::to_vec(&request).unwrap()).unwrap();
        fs::write(&manifest, serde_json::to_vec(&approval).unwrap()).unwrap();
        Self {
            temporary,
            root,
            out,
            manifest,
            request: request_path,
            journal,
        }
    }

    fn set_request(&self, key: &str, value: Value) {
        let mut request: Value = serde_json::from_slice(&fs::read(&self.request).unwrap()).unwrap();
        request[key] = value;
        fs::write(&self.request, serde_json::to_vec(&request).unwrap()).unwrap();
    }

    fn command(&self) -> Command {
        let mut caac = caac();
        caac.current_dir(self.temporary.path())
            .args(admit_args("exec", &self.request, &self.manifest, &self.out))
            .arg("--root")
            .arg(&self.root)
            .arg("--journal")
            .arg(&self.journal);
        caac
    }

    fn exec(&self, child: &[&str]) -> Output {
        self.command().arg("--").args(child).output().unwrap()
    }

    fn entries(&self) -> Vec<Value> {
        let journal: Value = serde_json::from_slice(&fs::read(&self.journal).unwrap()).unwrap();
        journal["entries"].as_array().unwrap().clone()
    }

    fn marker(&self) -> std::path::PathBuf {
        self.root.join(MARKER)
    }
}

#[test]
fn exec_records_completion_before_reporting_success_and_blocks_a_retry() {
    let fixture = ExecFixture::new();
    let basis = digest(&fixture.manifest);
    let mut output = fixture.exec(&[
        "sh",
        "-c",
        r#"
            test "$CAAC_ACTION_ID" = "$1" &&
            test "$CAAC_BASIS_SHA256" = "$2" &&
            grep -q '"state": "admitted"' "$3" &&
            printf '%s\n' "$4" >> action-marker &&
            printf 'child output\n'
        "#,
        "effect",
        ACTION,
        &basis,
        fixture.journal.to_str().unwrap(),
        "--literal-argument",
    ]);
    assert_eq!(output.stderr, b"child output\n");
    output.stderr.clear();
    let report = expect(output, 0, "admitted", None);
    assert_eq!(report["execution"], "completed");
    assert_eq!(report["child_exit_code"], 0);
    assert_eq!(report["basis_sha256"], basis);
    assert_eq!(
        fixture.entries(),
        json!([
            {"action_id": ACTION, "state": "admitted", "basis_sha256": basis},
            {"action_id": ACTION, "state": "completed", "basis_sha256": basis}
        ])
        .as_array()
        .unwrap()
        .clone()
    );
    expect(
        fixture.exec(&["sh", "-c", APPEND_MARKER]),
        1,
        "blocked",
        Some("already-completed"),
    );
    assert_eq!(
        fs::read_to_string(fixture.marker()).unwrap(),
        "--literal-argument\n"
    );
}

#[test]
fn exec_does_not_spawn_for_stale_evidence_or_denied_inputs() {
    let fixture = ExecFixture::new();
    let command = ["sh", "-c", APPEND_MARKER];
    for invalid in [
        fixture.command().output().unwrap(),
        fixture.exec(&[]),
        fixture.exec(&[""]),
    ] {
        input_error(invalid, "COMMAND");
    }
    for name in [CONTRACT, "src/batch.rs"] {
        let file = fixture.root.join(name);
        let original = fs::read(&file).unwrap();
        let mut changed = original.clone();
        changed.push(b'\n');
        fs::write(&file, changed).unwrap();
        expect(
            fixture.exec(&command),
            1,
            "blocked",
            Some("basis-not-accepted"),
        );
        assert!(!fixture.marker().exists());
        fs::write(&file, original).unwrap();
    }
    fixture.set_request("target_paths", json!(["outside-policy"]));
    expect(
        fixture.exec(&command),
        1,
        "blocked",
        Some("out-of-scope-target"),
    );
    fixture.set_request("force_approve", json!(true));
    input_error(fixture.exec(&command), "unknown field");
    assert!(!fixture.marker().exists());
    assert!(!fixture.journal.exists());
}

#[test]
fn exec_requires_reconciliation_after_a_partial_effect_and_rejects_a_duplicate() {
    let fixture = ExecFixture::new();
    let command = ["sh", "-c", APPEND_MARKER];
    let report = expect(
        fixture.exec(&["sh", "-c", "printf 'applied\n' >> action-marker; exit 17"]),
        1,
        "admitted",
        None,
    );
    assert_eq!(report["execution"], "uncertain");
    assert_eq!(report["child_exit_code"], 17);
    let entries = fixture.entries();
    assert_eq!(entries[0]["state"], "admitted");
    assert_eq!(entries[1]["state"], "uncertain");
    assert!(entries[1]["note"].as_str().unwrap().contains("17"));
    expect(
        fixture.exec(&command),
        1,
        "blocked",
        Some("reconciliation-required"),
    );
    assert_eq!(fs::read_to_string(fixture.marker()).unwrap(), "applied\n");

    let basis = report["basis_sha256"].as_str().unwrap();
    expect(
        journal(&fixture.journal, ACTION, "completed", basis)
            .output()
            .unwrap(),
        0,
        "recorded",
        None,
    );
    expect(
        fixture.exec(&command),
        1,
        "blocked",
        Some("already-completed"),
    );
    assert_eq!(fixture.entries().last().unwrap()["state"], "completed");
    assert_eq!(fs::read_to_string(fixture.marker()).unwrap(), "applied\n");

    fs::remove_file(fixture.marker()).unwrap();
    fixture.set_request("action_id", json!("missing-executable"));
    let missing = fixture.temporary.path().join("missing-executable");
    let report = expect(
        fixture.exec(&[missing.to_str().unwrap()]),
        1,
        "admitted",
        None,
    );
    assert_eq!(report["execution"], "uncertain");
    assert!(report["child_exit_code"].is_null());
    assert!(
        fixture.entries().last().unwrap()["note"]
            .as_str()
            .unwrap()
            .contains("Could not start or wait")
    );

    #[cfg(unix)]
    {
        fixture.set_request("action_id", json!("signal-exit"));
        let report = expect(
            fixture.exec(&["sh", "-c", "kill -TERM $$"]),
            1,
            "admitted",
            None,
        );
        assert_eq!(report["execution"], "uncertain");
        assert!(report["child_exit_code"].is_null());
        assert!(
            fixture.entries().last().unwrap()["note"]
                .as_str()
                .unwrap()
                .contains("signal")
        );
        expect(
            fixture.exec(&command),
            1,
            "blocked",
            Some("reconciliation-required"),
        );
    }
    assert!(!fixture.marker().exists());
}

#[test]
fn concurrent_exec_invocations_apply_the_effect_once() {
    use std::time::{Duration, Instant};

    let fixture = ExecFixture::new();
    let release = fixture.temporary.path().join("finish-child");
    let first = fixture
        .command()
        .args([
            "--",
            "sh",
            "-c",
            r#"
            printf 'applied\n' >> action-marker
            attempts=0
            until test -f "$1"; do
                attempts=$((attempts + 1))
                test "$attempts" -lt 400 || exit 19
                sleep 0.05
            done
        "#,
            "effect",
        ])
        .arg(&release)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(12);
    while !fixture.marker().exists() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(20));
    }
    let first_applied = fixture.marker().exists();
    let competing = fixture.exec(&["sh", "-c", APPEND_MARKER]);
    fs::write(release, []).unwrap();
    let first_report = first.wait_with_output().unwrap();
    assert!(first_applied, "{first_report:?}");
    expect(competing, 1, "blocked", Some("already-admitted"));
    assert_eq!(
        expect(first_report, 0, "admitted", None)["execution"],
        "completed"
    );
    assert_eq!(fs::read_to_string(fixture.marker()).unwrap(), "applied\n");
    let entries = fixture.entries();
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0]["state"], "admitted");
    assert_eq!(entries[1]["state"], "completed");
}
