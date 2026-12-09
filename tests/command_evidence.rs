#[path = "support/fixture_command.rs"]
mod commands;
use commands::fixture_command;

#[path = "support/command_basis.rs"]
mod command_basis;
use command_basis::{BINDING, CONTRACT, Fixture, SOURCE};
use serde_json::{Value, json};
use std::{fs, path::Path, process::Output};

fn report(output: Output, exit: i32) -> Value {
    assert_eq!(output.status.code(), Some(exit), "{output:?}");
    serde_json::from_slice(&output.stdout).unwrap_or_else(|_| panic!("{output:?}"))
}

fn receipt(out: &Path) -> Value {
    serde_json::from_slice(&fs::read(out.join("receipt.json")).unwrap()).unwrap()
}

fn assert_receipt_check_matches_run(mut checked: Value, run: Value) {
    assert_eq!(
        checked.as_object_mut().unwrap().remove("verification_mode"),
        Some(json!("receipt-only"))
    );
    assert_eq!(checked, run);
}

#[test]
fn python_observation_is_current_in_evidence_map_gate_and_admission() {
    let temporary = tempfile::tempdir().unwrap();
    let directory = temporary.path();
    let fixture = Fixture::new(directory);
    let out = directory.join("run");
    let run = report(fixture.evidence("run", &out), 0);
    assert_eq!(run["result"], "passed");
    assert_eq!(run["freshness"], "current");
    assert_eq!(run["target"], "command");
    assert_eq!(run["command"], fixture.binding["command"]);
    let saved = receipt(&out);
    assert_eq!(saved["format"], "caac-command-evidence-v1");
    assert_eq!(saved["binding"], fixture.binding);
    assert_eq!(saved["test"]["exit_status"], 0);
    for kind in ["stdout", "stderr"] {
        assert_eq!(
            saved["test"][format!("{kind}_sha256")]
                .as_str()
                .unwrap()
                .len(),
            64
        );
        assert!(out.join(format!("test.{kind}")).is_file());
    }
    assert_eq!(
        saved["observation"]["actual"],
        json!({"status":"ok","total":42})
    );
    assert!(saved["revisions"][SOURCE]["sha256"].is_string());
    assert!(saved["revisions"]["test_case.py"]["sha256"].is_string());
    assert!(
        !saved["revisions"]
            .as_object()
            .unwrap()
            .contains_key("Cargo.toml")
    );
    assert!(!fixture.root.join("private-marker").exists());
    assert_receipt_check_matches_run(report(fixture.evidence("check", &out), 0), run);

    let manifest = directory.join("approval.json");
    let request = directory.join("request.json");
    fixture.write_authority(&out, &manifest, &request);
    let gate = fixture
        .caac()
        .args(["gate", "check", "--manifest"])
        .arg(&manifest)
        .arg("--evidence-run")
        .arg(&out)
        .output()
        .unwrap();
    assert_eq!(report(gate, 0)["overall"], "passed");

    let html = directory.join("feature-map.html");
    let map = fixture
        .caac()
        .args([
            "map",
            "--contract",
            CONTRACT,
            "--format",
            "html",
            "--output",
        ])
        .arg(&html)
        .args(["--evidence-binding", BINDING, "--evidence-run"])
        .arg(&out)
        .arg("--gate-manifest")
        .arg(&manifest)
        .arg("--gate-run")
        .arg(&out)
        .output()
        .unwrap();
    assert!(map.status.success(), "{map:?}");
    assert!(
        fs::read_to_string(&html)
            .unwrap()
            .contains("data-status=\"current-pass\"><header><h3>PY-001</h3>")
    );

    for action in ["check", "enter", "exec"] {
        let journal = directory.join(format!("{action}-journal.json"));
        let mut command = fixture.caac();
        command
            .args(["admit", action, "--request"])
            .arg(&request)
            .arg("--manifest")
            .arg(&manifest)
            .arg("--evidence-run")
            .arg(&out)
            .arg("--journal")
            .arg(&journal);
        if action == "exec" {
            command.args(["--", "python3", "-c", "assert 19 + 23 == 42"]);
        }
        let admission = report(command.output().unwrap(), 0);
        assert_eq!(admission["decision"], "admitted");
        if action == "exec" {
            assert_eq!(admission["execution"], "completed");
        }
    }
}

#[test]
fn zero_exit_with_a_different_observation_fails_and_captures_both_values() {
    let temporary = tempfile::tempdir().unwrap();
    let fixture = Fixture::new(temporary.path());
    fs::write(
        fixture.root.join(SOURCE),
        "def total(left, right):\n    return left + right + 1\n",
    )
    .unwrap();
    let out = temporary.path().join("run");
    let failure = report(fixture.evidence("run", &out), 1);
    assert_eq!(failure["result"], "failed");
    let saved = receipt(&out);
    assert_eq!(saved["test"]["exit_status"], 0);
    assert_eq!(
        saved["observation"]["expected"],
        json!({"status":"ok","total":42})
    );
    assert_eq!(
        saved["observation"]["actual"],
        json!({"status":"ok","total":43})
    );
    assert_receipt_check_matches_run(report(fixture.evidence("check", &out), 1), failure);
    fs::write(out.join("test.stdout"), b"changed log\n").unwrap();
    let tampered = fixture.evidence("check", &out);
    assert_eq!(tampered.status.code(), Some(2), "{tampered:?}");
}

#[test]
fn adjacent_large_integers_are_distinct_in_an_observation() {
    let temporary = tempfile::tempdir().unwrap();
    let fixture = Fixture::new(temporary.path());
    let expected = "18446744073709551616";
    let different = "18446744073709551617";
    let contract = fixture.root.join(CONTRACT);
    let text = fs::read_to_string(&contract)
        .unwrap()
        .replace("42", expected);
    fs::write(contract, text).unwrap();
    let mut binding = fixture.binding.clone();
    binding["expected"] = json!(
        fixture.binding["expected"]
            .as_str()
            .unwrap()
            .replace("42", expected)
    );
    fs::write(
        fixture.root.join(BINDING),
        serde_json::to_vec(&binding).unwrap(),
    )
    .unwrap();

    for (actual, exit, verdict) in [(different, 1, "blocked"), (expected, 0, "pass")] {
        fs::write(
            fixture.root.join("test_case.py"),
            format!(r#"print('CAAC_OBSERVATION {{"total":{actual},"status":"ok"}}')"#),
        )
        .unwrap();
        let out = temporary.path().join(actual);
        let run = report(fixture.evidence("run", &out), exit);
        assert_eq!(run["verdict"], verdict);
        assert_receipt_check_matches_run(report(fixture.evidence("check", &out), exit), run);
        let saved = fs::read_to_string(out.join("receipt.json")).unwrap();
        assert!(saved.contains(expected), "{saved}");
        assert!(saved.contains(actual), "{saved}");
    }
}

#[test]
fn one_byte_python_edit_blocks_a_previous_pass() {
    let temporary = tempfile::tempdir().unwrap();
    let fixture = Fixture::new(temporary.path());
    let out = temporary.path().join("run");
    report(fixture.evidence("run", &out), 0);
    let path = fixture.root.join(SOURCE);
    let mut bytes = fs::read(&path).unwrap();
    bytes.push(b'\n');
    fs::write(path, bytes).unwrap();
    let checked = report(fixture.evidence("check", &out), 1);
    assert_eq!(checked["result"], "passed");
    assert_eq!(checked["freshness"], "stale");
    assert_eq!(checked["verdict"], "blocked");
    assert_eq!(checked["changed_paths"], json!([SOURCE]));
}

#[test]
fn nonzero_execution_fails_and_invalid_command_bindings_exit_two() {
    let temporary = tempfile::tempdir().unwrap();
    let fixture = Fixture::new(temporary.path());
    let path = fixture.root.join(BINDING);
    let write_binding =
        |binding: &Value| fs::write(&path, serde_json::to_vec(binding).unwrap()).unwrap();
    let mut binding = fixture.binding.clone();
    binding["command"] = json!(["python3", "-c", "raise SystemExit(17)"]);
    write_binding(&binding);
    let out = temporary.path().join("nonzero");
    assert_eq!(report(fixture.evidence("run", &out), 1)["result"], "failed");
    assert_eq!(receipt(&out)["test"]["exit_status"], 17);
    assert_eq!(
        report(fixture.evidence("check", &out), 1)["result"],
        "failed"
    );

    for (label, field, value) in [
        ("empty", "command", json!([])),
        ("null-command", "command", Value::Null),
        ("escape", "test_file", json!("../test_case.py")),
        ("with-test", "test", json!("ignored")),
        ("null-test", "test", Value::Null),
        ("cargo-with-command", "target", json!("integration")),
        ("unknown", "unexpected", json!(true)),
    ] {
        let mut binding = fixture.binding.clone();
        binding[field] = value;
        write_binding(&binding);
        let out = temporary.path().join(label);
        let invalid = fixture.evidence("run", &out);
        assert_eq!(invalid.status.code(), Some(2), "{label}: {invalid:?}");
        assert!(!out.exists());
    }
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink("test_case.py", fixture.root.join("linked.py")).unwrap();
        let mut binding = fixture.binding.clone();
        binding["test_file"] = json!("linked.py");
        write_binding(&binding);
        let out = temporary.path().join("linked");
        let linked = fixture.evidence("run", &out);
        assert_eq!(linked.status.code(), Some(2), "{linked:?}");
        assert!(String::from_utf8_lossy(&linked.stderr).contains("must be a regular file"));
        assert!(!out.exists());
    }
    let mut missing = fixture.binding.clone();
    missing["command"] = json!(["caac-fixture-missing-executable"]);
    write_binding(&missing);
    let out = temporary.path().join("missing-executable");
    let unavailable = report(fixture.evidence("run", &out), 2);
    assert_eq!(unavailable["result"], "execution-error");
    assert!(
        unavailable["reason"]
            .as_str()
            .unwrap()
            .contains("Cannot run")
    );

    let mut no_output = fixture.binding.clone();
    no_output["command"] = json!(["python3", "-c", "pass"]);
    write_binding(&no_output);
    let out = temporary.path().join("missing-observation");
    assert_eq!(
        report(fixture.evidence("run", &out), 2)["result"],
        "execution-error"
    );
    no_output.as_object_mut().unwrap().remove("observation");
    write_binding(&no_output);
    let out = temporary.path().join("exit-only");
    assert_eq!(report(fixture.evidence("run", &out), 0)["result"], "passed");
}
