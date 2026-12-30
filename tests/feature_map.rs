#[path = "support/batch_basis.rs"]
mod batch_basis;

#[path = "support/command_basis.rs"]
mod command_basis;

use batch_basis::{BINDING, CONTRACT, RECEIPT, digest, evidence, fixture_command, start};
use serde_json::{Value, json};
use std::{
    fs,
    path::Path,
    process::{Command, Output},
};

fn command(root: &Path, contract: &Path, format: &str, destination: &Path) -> Command {
    let mut command = fixture_command(env!("CARGO_BIN_EXE_caac"));
    command
        .args(["map", "--contract"])
        .arg(contract)
        .arg("--root")
        .arg(root)
        .args(["--format", format, "--output"])
        .arg(destination);
    command
}

fn with_receipt<'a>(command: &'a mut Command, run: &Path) -> &'a mut Command {
    command
        .args(["--evidence-binding", BINDING, "--evidence-run"])
        .arg(run)
}

fn with_gate<'a>(command: &'a mut Command, manifest: &Path, run: &Path) -> &'a mut Command {
    command
        .arg("--gate-manifest")
        .arg(manifest)
        .arg("--gate-run")
        .arg(run)
}

fn rendered(command: &mut Command, path: &Path) -> String {
    let output = command.output().unwrap();
    assert!(output.status.success(), "{output:?}");
    fs::read_to_string(path).unwrap()
}

fn all_formats(dest: &Path, root: &Path, run: &Path, gate: &Path) -> [String; 3] {
    ["json", "md", "html"].map(|format| {
        let path = dest.join(format!("map.{format}"));
        let mut cmd = command(root, Path::new(CONTRACT), format, &path);
        with_receipt(&mut cmd, run);
        with_gate(&mut cmd, gate, run);
        rendered(&mut cmd, &path)
    })
}

fn clause(map: &Value, id: &str) -> Value {
    map["sections"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|section| section["clauses"].as_array().unwrap())
        .find(|entry| entry["id"] == id)
        .unwrap_or_else(|| panic!("{id} missing from {map}"))
        .clone()
}

fn input_error(output: Output, message: &str) {
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    assert!(output.stdout.is_empty(), "{output:?}");
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(stderr.contains(message), "{stderr}");
}

#[test]
fn verified_batch_renders_all_formats_from_the_same_revision() {
    let temp = tempfile::tempdir().unwrap();
    let (root, run, approval) = start(temp.path());
    let gate = temp.path().join("gate.json");
    fs::write(&gate, serde_json::to_vec(&approval).unwrap()).unwrap();
    let [canonical, markdown, html] = all_formats(temp.path(), &root, &run, &gate);
    let map: Value = serde_json::from_str(&canonical).unwrap();
    let batch = clause(&map, "BATCH-006");
    let contract_hash = digest(&root.join(CONTRACT));
    let gate_hash = digest(&gate);
    let receipt_hash = digest(&run.join(RECEIPT));
    assert_eq!(map["format"], "caac-feature-map-v1");
    assert_eq!(map["contract_sha256"], contract_hash);
    assert_eq!(map["summary"]["current_pass"], 1);
    assert_eq!(map["summary"]["stale"], 0);
    assert_eq!(map["summary"]["blocked"], 0);
    assert_eq!(batch["status"], "current-pass");
    assert_eq!(batch["cases"][0]["name"], "Continue after error");
    assert_eq!(batch["evidence"][0]["receipt_sha256"], receipt_hash);
    let cargo = &batch["evidence"][0];
    assert_eq!(cargo["check"], "cargo-test");
    assert_eq!(cargo["test_file"], "tests/batch.rs");
    assert_eq!(cargo["test"], "batch_006_continues_after_zero_divisor");
    assert_eq!(cargo["cargo_target"], "batch");
    assert_eq!(cargo["expected"], batch["cases"][0]["expected"]);
    assert!(cargo.get("observation").is_none());
    for text in [&markdown, &html] {
        assert!(text.contains("batch_006_continues_after_zero_divisor"));
        assert!(text.contains("No observation recorded."));
        assert!(!text.contains("Exit status only"));
        assert!(text.contains("without rerunning tests"));
    }
    assert_eq!(batch["gates"][0]["manifest_sha256"], gate_hash);
    assert_eq!(batch["gates"][0]["receipt_sha256"], receipt_hash);
    assert_eq!(batch["gates"][0]["overall"], "passed");
    assert!(
        markdown.contains("| BATCH-006 | current-pass |"),
        "{markdown}"
    );
    assert!(markdown.contains("```mermaid\nflowchart LR"), "{markdown}");
    assert_eq!(html.matches("id=\"BATCH-006\"").count(), 1);
    assert_eq!(html.matches("class=\"verification\" open").count(), 1);
    assert!(markdown.contains("- **Input** `[(1, 0), (9, 2)]`"));
    assert!(html.contains("data-status=\"current-pass\"><header><h3>BATCH-006</h3>"));
    assert!(
        html.contains("<meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'")
    );
    assert!(!html.contains("https://") && !html.contains(" src="));
    for fragment in [&contract_hash, &receipt_hash, &gate_hash] {
        assert!(
            markdown.contains(fragment) && html.contains(fragment),
            "{fragment}"
        );
    }

    let repeat = temp.path().join("repeat.json");
    let mut cmd = command(&root, Path::new(CONTRACT), "json", &repeat);
    with_gate(with_receipt(&mut cmd, &run), &gate, &run);
    assert_eq!(rendered(&mut cmd, &repeat), canonical);

    let second_gate = temp.path().join("second-gate.json");
    fs::copy(&gate, &second_gate).unwrap();
    let gate_only = temp.path().join("gate-only.json");
    let mut cmd = command(&root, Path::new(CONTRACT), "json", &gate_only);
    with_gate(with_gate(&mut cmd, &gate, &run), &second_gate, &run);
    let map: Value = serde_json::from_str(&rendered(&mut cmd, &gate_only)).unwrap();
    let batch = clause(&map, "BATCH-006");
    assert_eq!(batch["status"], "current-pass");
    assert_eq!(batch["evidence"], json!([]));
    assert_eq!(batch["gates"][0]["manifest"], gate.to_str().unwrap());
    assert_eq!(batch["gates"][1]["manifest"], second_gate.to_str().unwrap());
    assert_eq!(batch["gates"][0]["execution"]["test"], cargo["test"]);
}

fn command_maps(fixture: &command_basis::Fixture, run: &Path) -> [String; 3] {
    let dest = run.parent().unwrap();
    let gate = dest.join("gate.json");
    fixture.write_authority(run, &gate, &dest.join("request.json"));
    ["json", "md", "html"].map(|format| {
        let path = dest.join(format!("command.{format}"));
        let mut cmd = command(
            &fixture.root,
            Path::new(command_basis::CONTRACT),
            format,
            &path,
        );
        cmd.args([
            "--evidence-binding",
            command_basis::BINDING,
            "--evidence-run",
        ])
        .arg(run);
        with_gate(&mut cmd, &gate, run);
        rendered(&mut cmd, &path)
    })
}

#[test]
fn command_maps_show_the_checked_observation_and_hide_arguments() {
    let temporary = tempfile::tempdir().unwrap();
    let fixture = command_basis::Fixture::new(temporary.path());
    let run = temporary.path().join("run");
    let output = fixture.evidence("run", &run);
    assert!(output.status.success(), "{output:?}");
    let [canonical, markdown, html] = command_maps(&fixture, &run);
    let map: Value = serde_json::from_str(&canonical).unwrap();
    let clause = clause(&map, "PY-001");
    assert_eq!(clause["verified_cases"], 1);
    for record in [&clause["evidence"][0], &clause["gates"][0]["execution"]] {
        assert_eq!(record["check"], "json-observation");
        assert_eq!(record["program"], "python3");
        assert_eq!(record["test_file"], "test_case.py");
        assert_eq!(record["input"], "19 and 23");
        assert_eq!(
            record["observation"]["expected"],
            json!({"status":"ok", "total":42})
        );
        assert_eq!(
            record["observation"]["actual"],
            record["observation"]["expected"]
        );
        assert!(record.get("command").is_none());
    }
    for text in [&canonical, &markdown, &html] {
        assert!(!text.contains("CAAC_VALUE"));
        assert!(text.contains("receipt-only"));
    }
    for text in [&markdown, &html] {
        assert!(text.contains("python3") && text.contains("test_case.py"));
        assert!(text.contains("19 and 23"));
        assert!(text.contains("Expected") && text.contains("Actual"));
        assert!(!text.contains("No observation recorded."));
    }
    assert!(markdown.contains(r#""total": 42"#));
    assert!(html.contains("&quot;total&quot;: 42"));
}

#[test]
fn command_maps_distinguish_mutated_results_from_the_passing_baseline() {
    for (replacement, status, total, exit, clause_status) in [
        (
            "left + right + 1",
            "detected-regression",
            43,
            0,
            "current-pass",
        ),
        ("42", "false-green-test", 42, 1, "blocked"),
    ] {
        let temporary = tempfile::tempdir().unwrap();
        let mut fixture = command_basis::Fixture::new(temporary.path());
        fixture.binding["negative_control"] = json!({
            "file": command_basis::SOURCE,
            "find": "left + right",
            "replace": replacement
        });
        fs::write(
            fixture.root.join(command_basis::BINDING),
            serde_json::to_vec(&fixture.binding).unwrap(),
        )
        .unwrap();
        let run = temporary.path().join("run");
        let output = fixture.evidence("run", &run);
        assert_eq!(output.status.code(), Some(exit), "{output:?}");
        let [canonical, markdown, html] = command_maps(&fixture, &run);
        let map: Value = serde_json::from_str(&canonical).unwrap();
        let clause = clause(&map, "PY-001");
        assert_eq!(clause["status"], clause_status);
        for record in [&clause["evidence"][0], &clause["gates"][0]["execution"]] {
            assert_eq!(record["observation"]["actual"]["total"], 42);
            let control = &record["negative_control"];
            assert_eq!(control["status"], status);
            assert_eq!(control["file"], command_basis::SOURCE);
            assert_eq!(control["observation"]["actual"]["total"], total);
        }
        for (text, observed) in [
            (&markdown, format!(r#""total": {total}"#)),
            (&html, format!("&quot;total&quot;: {total}")),
        ] {
            for (label, value) in [
                ("Negative control", status),
                ("Mutated file", command_basis::SOURCE),
                ("Mutated result", observed.as_str()),
            ] {
                assert!(
                    text.lines()
                        .any(|line| line.contains(label) && line.contains(value)),
                    "Missing {label} {value} in {text}"
                );
            }
        }
    }
}

#[test]
fn failed_observations_are_visible_and_escaped() {
    let temporary = tempfile::tempdir().unwrap();
    let fixture = command_basis::Fixture::new(temporary.path());
    fs::write(
        fixture.root.join(command_basis::SOURCE),
        "def total(left, right):\n    return '<script>alert(1)</script>'\n",
    )
    .unwrap();
    let run = temporary.path().join("run");
    assert_eq!(fixture.evidence("run", &run).status.code(), Some(1));
    let [canonical, markdown, html] = command_maps(&fixture, &run);
    let map: Value = serde_json::from_str(&canonical).unwrap();
    let clause = clause(&map, "PY-001");
    assert_eq!(clause["status"], "blocked");
    let observed = &clause["evidence"][0]["observation"];
    assert_eq!(observed["expected"]["total"], 42);
    assert_eq!(observed["actual"]["total"], "<script>alert(1)</script>");
    assert!(html.contains("&lt;script&gt;alert(1)&lt;/script&gt;"));
    assert!(markdown.contains("&#60;script&#62;alert(1)&#60;/script&#62;"));
    assert!(!html.contains("<script>") && !markdown.contains("<script>"));
}

#[test]
fn exit_status_only_does_not_claim_an_observation_from_stdout() {
    let temporary = tempfile::tempdir().unwrap();
    let fixture = command_basis::Fixture::with_protection(
        temporary.path(),
        json!({"require_test_failure": true}),
    );
    let run = temporary.path().join("run");
    let output = fixture.evidence("run", &run);
    assert!(output.status.success(), "{output:?}");
    assert!(
        fs::read_to_string(run.join("test.stdout"))
            .unwrap()
            .contains("CAAC_OBSERVATION")
    );
    let [canonical, markdown, html] = command_maps(&fixture, &run);
    let map: Value = serde_json::from_str(&canonical).unwrap();
    let clause = clause(&map, "PY-001");
    assert_eq!(clause["status"], "current-pass");
    for record in [&clause["evidence"][0], &clause["gates"][0]["execution"]] {
        assert_eq!(record["check"], "exit-status-only");
        assert!(record.get("observation").is_none());
    }
    for text in [&markdown, &html] {
        assert!(text.contains("Exit status only. No observation recorded."));
    }
}

#[test]
fn an_unprotected_receipt_passes_an_evidence_pair_and_blocks_a_gate_pair() {
    let temporary = tempfile::tempdir().unwrap();
    let fixture = command_basis::Fixture::with_protection(temporary.path(), json!({}));
    let run = temporary.path().join("run");
    let output = fixture.evidence("run", &run);
    assert!(output.status.success(), "{output:?}");
    let [canonical, _, _] = command_maps(&fixture, &run);
    let map: Value = serde_json::from_str(&canonical).unwrap();
    let clause = clause(&map, "PY-001");
    assert_eq!(clause["evidence"][0]["status"], "current-pass");
    let gate = &clause["gates"][0];
    assert_eq!(gate["status"], "blocked");
    assert_eq!(
        gate["execution_evidence"]["diagnostics"][0]["code"],
        "unproven-selection"
    );
    assert_eq!(clause["status"], "blocked");
}

#[test]
fn a_gate_for_a_different_case_does_not_borrow_the_observation() {
    let temporary = tempfile::tempdir().unwrap();
    let dir = temporary.path();
    let fixture = command_basis::Fixture::new(dir);
    let run = dir.join("run");
    let output = fixture.evidence("run", &run);
    assert!(output.status.success(), "{output:?}");
    let gate = dir.join("gate.json");
    fixture.write_authority(&run, &gate, &dir.join("request.json"));
    let mut approval: Value = serde_json::from_slice(&fs::read(&gate).unwrap()).unwrap();
    approval["case"] = json!("Subtract");
    fs::write(&gate, serde_json::to_vec(&approval).unwrap()).unwrap();
    let path = dir.join("map.json");
    let mut cmd = command(
        &fixture.root,
        Path::new(command_basis::CONTRACT),
        "json",
        &path,
    );
    let json = rendered(with_gate(&mut cmd, &gate, &run), &path);
    let map: Value = serde_json::from_str(&json).unwrap();
    let clause = clause(&map, "PY-001");
    assert_eq!(clause["status"], "blocked");
    assert!(clause["gates"][0].get("execution").is_none());
    assert!(json.contains("evidence-case-mismatch"));
}

#[test]
fn draft_keeps_visible_open_decisions_and_unverified_clauses() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let contract = Path::new("draft.md");
    fs::write(
        root.join(contract),
        "# Draft\n\n## Behavior\n\nDEMO-001 | The service must record one result.\n\n\
         OPEN: Select a retry policy.\n\n```text\nOPEN: Hidden example.\n```\n\n\
         ## Notes (non-normative)\n\nDEMO-002 | The service must not run this example.\n",
    )
    .unwrap();
    for format in ["json", "md", "html"] {
        let path = root.join(format!("output.{format}"));
        let text = rendered(&mut command(root, contract, format, &path), &path);
        assert!(!text.contains("DEMO-002") && !text.contains("Hidden example."));
        assert!(text.contains("Select a retry policy."));
        assert!(text.contains("unverified"));
        if format == "json" {
            let map: Value = serde_json::from_str(&text).unwrap();
            assert_eq!(
                map["summary"],
                json!({
                    "total_clauses": 1, "current_pass": 0, "stale": 0, "blocked": 0,
                    "unverified": 1, "open_decisions": 1
                })
            );
            assert_eq!(map["open_decisions"][0]["section"], json!(["Behavior"]));
            assert_eq!(map["open_decisions"][0]["line"], 7);
            assert_eq!(clause(&map, "DEMO-001")["status"], "unverified");
        }
    }
}

#[test]
fn source_edit_marks_old_pass_stale_without_hiding_independent_gate_blocks() {
    let temp = tempfile::tempdir().unwrap();
    let (root, run, mut approval) = start(temp.path());
    let gate = temp.path().join("gate.json");
    fs::write(&gate, serde_json::to_vec(&approval).unwrap()).unwrap();
    let implementation = root.join("src/batch.rs");
    let mut source = fs::read(&implementation).unwrap();
    source.push(b'\n');
    fs::write(&implementation, source).unwrap();

    let [canonical, markdown, html] = all_formats(temp.path(), &root, &run, &gate);
    let map: Value = serde_json::from_str(&canonical).unwrap();
    let batch = clause(&map, "BATCH-006");
    assert_eq!(map["summary"]["current_pass"], 0);
    assert_eq!(map["summary"]["stale"], 1);
    assert_eq!(batch["status"], "stale");
    assert_eq!(batch["evidence"][0]["result"], "passed");
    assert_eq!(batch["evidence"][0]["freshness"], "stale");
    assert_eq!(batch["gates"][0]["overall"], "blocked");
    assert!(canonical.contains("\"evidence-stale\""));
    assert!(markdown.contains("| BATCH-006 | stale |"));
    assert!(!markdown.contains("| BATCH-006 | current-pass |"));
    assert!(html.contains("data-status=\"stale\"><header><h3>BATCH-006</h3>"));
    assert!(!html.contains("data-status=\"current-pass\"><header><h3>BATCH-006</h3>"));

    approval["review"]["verdict"] = json!("pending");
    fs::write(&gate, serde_json::to_vec(&approval).unwrap()).unwrap();
    let output = temp.path().join("blocked.json");
    let mut cmd = command(&root, Path::new(CONTRACT), "json", &output);
    with_gate(with_receipt(&mut cmd, &run), &gate, &run);
    let report = rendered(&mut cmd, &output);
    let map: Value = serde_json::from_str(&report).unwrap();
    assert_eq!(clause(&map, "BATCH-006")["status"], "blocked");
    assert!(report.contains("\"review-not-accepted\""));

    let source = fs::read_to_string(&implementation).unwrap();
    let mutant = source.replace(
        "ItemResult::Ok(numerator / denominator)",
        "ItemResult::Ok(numerator / denominator + 1)",
    );
    assert_ne!(source, mutant);
    fs::write(&implementation, mutant).unwrap();
    let failed_run = temp.path().join("failed-run");
    let failed = evidence("run", &root, &failed_run);
    assert_eq!(failed.status.code(), Some(1), "{failed:?}");
    let output = temp.path().join("failed.json");
    let mut cmd = command(&root, Path::new(CONTRACT), "json", &output);
    let report = rendered(with_receipt(&mut cmd, &failed_run), &output);
    let map: Value = serde_json::from_str(&report).unwrap();
    let batch = clause(&map, "BATCH-006");
    assert_eq!(batch["evidence"][0]["result"], "failed");
    assert_eq!(batch["status"], "blocked");
}

#[test]
fn html_escapes_contract_text_paths_and_open_decisions() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let name = Path::new("notes & 'draft'.md");
    fs::write(
        root.join(name),
        "# Draft\n\n## Behavior\n\nDEMO-001 | The service must show <script>alert(1)</script>.\n\n\
         OPEN: Review <img src=x onerror=alert(1)>.\n",
    )
    .unwrap();
    let path = root.join("map.html");
    let html = rendered(&mut command(root, name, "html", &path), &path);
    assert!(html.contains("&lt;script&gt;alert(1)&lt;/script&gt;"));
    assert!(html.contains("&lt;img src=x onerror=alert(1)&gt;"));
    assert!(html.contains("notes &amp; &#39;draft&#39;.md"));
    assert!(!html.contains("<script>") && !html.contains("<img "));
    assert_eq!(html.matches("<script ").count(), 1);
}

#[test]
fn invalid_selections_and_existing_destinations_leave_files_untouched() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let contract = Path::new("contract.md");
    fs::write(
        root.join(contract),
        "# Example\n\nA-001 | The app must stop.\n",
    )
    .unwrap();
    let output = root.join("output.json");
    for (args, message) in [
        (
            ["--evidence-binding", "evidence.json"],
            "Pair each --evidence-binding with one --evidence-run",
        ),
        (
            ["--gate-run", "."],
            "Pair each --gate-manifest with one --gate-run",
        ),
    ] {
        input_error(
            command(root, contract, "json", &output)
                .args(args)
                .output()
                .unwrap(),
            message,
        );
        assert!(!output.exists());
    }
    fs::write(&output, b"keep me\r\n").unwrap();
    input_error(
        command(root, contract, "json", &output).output().unwrap(),
        "Output already exists",
    );
    assert_eq!(fs::read(&output).unwrap(), b"keep me\r\n");
    #[cfg(unix)]
    {
        let link = root.join("link.json");
        let missing = root.join("missing.json");
        std::os::unix::fs::symlink(&missing, &link).unwrap();
        input_error(
            command(root, contract, "json", &link).output().unwrap(),
            "Output already exists",
        );
        assert_eq!(fs::read_link(link).unwrap(), missing);
        assert!(!missing.exists());
    }
}

#[test]
fn map_counts_only_the_selected_passing_case_once() {
    let temp = tempfile::tempdir().unwrap();
    let (root, _, _) = start(temp.path());
    let contract_path = root.join(CONTRACT);
    let contract = fs::read_to_string(&contract_path).unwrap();
    let heading = "\n\n## Review notes";
    assert!(contract.contains(heading));
    fs::write(
        &contract_path,
        contract.replacen(
            heading,
            "\n| Continue after a second zero divisor | `[(1, 0), (2, 0), (9, 2)]` | `Completed([Error(ZeroDivisor), Error(ZeroDivisor), Ok(4)])` | @BATCH-006 |\n\n## Review notes",
            1,
        ),
    )
    .unwrap();
    let run = temp.path().join("multi-case-run");
    let output = evidence("run", &root, &run);
    assert!(output.status.success(), "{output:?}");

    for format in ["json", "md", "html"] {
        let path = temp.path().join(format!("multi-case.{format}"));
        let mut cmd = command(&root, Path::new(CONTRACT), format, &path);
        with_receipt(&mut cmd, &run);
        with_receipt(&mut cmd, &run);
        let map = rendered(&mut cmd, &path);
        assert!(map.contains("receipt-only"));
        match format {
            "json" => {
                let value: Value = serde_json::from_str(&map).unwrap();
                let batch = clause(&value, "BATCH-006");
                assert_eq!(value["verification_mode"], "receipt-only");
                assert_eq!(batch["total_cases"], 2);
                assert_eq!(batch["verified_cases"], 1);
                assert_eq!(batch["evidence"][0]["verification_mode"], "receipt-only");
            }
            "md" => assert!(
                map.lines()
                    .any(|line| line.starts_with("| BATCH-006 |") && line.contains("| 1/2 |"))
            ),
            _ => assert!(map.contains("1/2 cases verified")),
        }
    }
}
