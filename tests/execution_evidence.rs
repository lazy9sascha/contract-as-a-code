use serde_json::{Value, json};
use std::{
    fs,
    path::Path,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

fn fixture_command(program: &str) -> Command {
    let environment = Command::new("git")
        .args(["rev-parse", "--local-env-vars"])
        .output()
        .unwrap();
    assert!(environment.status.success());

    let mut command = Command::new(program);
    for variable in std::str::from_utf8(&environment.stdout).unwrap().lines() {
        command.env_remove(variable);
    }
    command
}

fn fixture(root: &Path) {
    fs::create_dir_all(root.join("src")).unwrap();
    fs::create_dir(root.join("tests")).unwrap();
    fs::write(
        root.join("Cargo.toml"),
        "[package]\nname = \"pilot\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    )
    .unwrap();
    fs::write(
        root.join("Cargo.lock"),
        "version = 4\n\n[[package]]\nname = \"pilot\"\nversion = \"0.1.0\"\n",
    )
    .unwrap();
    fs::write(
        root.join("src/lib.rs"),
        "pub fn accepts() -> bool { true }\n",
    )
    .unwrap();
    fs::write(
        root.join("tests/case.rs"),
        r#"#[test]
fn accepts_input() {
    let mut themes = std::fs::read_dir("assets/themes").unwrap();
    assert!(themes.next().is_none());
    let name = std::env::var_os("CAAC_EVIDENCE_TEST_MARKER").unwrap();
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(std::env::temp_dir().join(name))
        .unwrap();
    if let Some(gate) = std::env::var_os("CAAC_EVIDENCE_TEST_GATE") {
        let gate = std::path::PathBuf::from(gate);
        std::fs::write(gate.join("started"), "").unwrap();
        let limit = std::time::Instant::now() + std::time::Duration::from_secs(30);
        while !gate.join("resume").exists() {
            assert!(std::time::Instant::now() < limit);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }
    assert!(pilot::accepts());
}
"#,
    )
    .unwrap();
    fs::write(
        root.join("contract.md"),
        "# Pilot\n\nLayout: compact.\n\n## Scope\n\nOne acceptance check.\n\n## Guarantees\n\nPILOT-001 | The pilot must accept the input.\n\n## Cases\n\n| Case | Input | Expected result | Clauses |\n| --- | --- | --- | --- |\n| Accept input | Input value | Accepted | @PILOT-001 |\n",
    )
    .unwrap();
    fs::write(root.join("evidence.json"), json!({
        "contract":"contract.md","clause":"PILOT-001","clause_text":"The pilot must accept the input.",
        "case":"Accept input","input":"Input value","expected":"Accepted",
        "test_file":"tests/case.rs","target":"case","test":"accepts_input",
    }).to_string()).unwrap();
    assert!(
        fixture_command("git")
            .args(["init", "-q", "--template="])
            .current_dir(root)
            .status()
            .unwrap()
            .success()
    );
    assert!(
        fixture_command("git")
            .args(["add", "."])
            .current_dir(root)
            .status()
            .unwrap()
            .success()
    );
    fs::create_dir_all(root.join("assets/themes")).unwrap();
    set_theme_revision(root, '1');
}

fn set_theme_revision(root: &Path, digit: char) {
    let revision = digit.to_string().repeat(40);
    assert!(
        fixture_command("git")
            .args([
                "update-index",
                "--add",
                "--cacheinfo",
                &format!("160000,{revision},assets/themes")
            ])
            .current_dir(root)
            .status()
            .unwrap()
            .success()
    );
}

fn evidence(root: &Path, out: &Path, action: &str) -> Command {
    let mut command = fixture_command(env!("CARGO_BIN_EXE_caac"));
    command
        .args(["evidence", action, "evidence.json", "--out"])
        .arg(out)
        .arg("--root")
        .arg(root)
        .env(
            "CAAC_EVIDENCE_TEST_MARKER",
            root.parent().unwrap().file_name().unwrap(),
        );
    command
}

fn expect(output: std::process::Output, exit: i32, signs: [&str; 3]) -> Value {
    assert_eq!(output.status.code(), Some(exit), "{output:?}");
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["result"], signs[0]);
    assert_eq!(report["freshness"], signs[1]);
    assert_eq!(report["verdict"], signs[2]);
    report
}

#[test]
fn cargo_evidence_only_passes_for_current_inputs() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("source");
    let out = temp.path().join("initial");
    fixture(&root);
    expect(
        evidence(&root, &out, "check").output().unwrap(),
        1,
        ["not-run", "unavailable", "blocked"],
    );
    expect(
        evidence(&root, &out, "run").output().unwrap(),
        0,
        ["passed", "current", "pass"],
    );
    expect(
        evidence(&root, &out, "check").output().unwrap(),
        0,
        ["passed", "current", "pass"],
    );
    set_theme_revision(&root, '2');
    let report = expect(
        evidence(&root, &out, "check").output().unwrap(),
        1,
        ["passed", "stale", "blocked"],
    );
    assert_eq!(report["changed_paths"], json!(["assets/themes"]));
    set_theme_revision(&root, '1');
    fs::write(root.join("assets/themes/theme.json"), "{}").unwrap();
    let populated = evidence(&root, &out, "check").output().unwrap();
    assert_eq!(populated.status.code(), Some(2));
    assert!(
        String::from_utf8_lossy(&populated.stderr)
            .contains("populated Git submodule: assets/themes")
    );
    fs::remove_file(root.join("assets/themes/theme.json")).unwrap();

    for relative in ["contract.md", "tests/case.rs"] {
        let file = root.join(relative);
        let original = fs::read(&file).unwrap();
        let mut changed = original.clone();
        changed.push(b'\n');
        fs::write(&file, changed).unwrap();
        let report = expect(
            evidence(&root, &out, "check").output().unwrap(),
            1,
            ["passed", "stale", "blocked"],
        );
        assert_eq!(report["changed_paths"], json!([relative]));
        fs::write(file, original).unwrap();
    }

    let late = temp.path().join("late");
    let process = evidence(&root, &late, "run")
        .env("CAAC_EVIDENCE_TEST_GATE", temp.path())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(30);
    while !temp.path().join("started").exists() {
        assert!(Instant::now() < deadline, "The bound test did not start");
        thread::sleep(Duration::from_millis(10));
    }
    fs::write(
        root.join("src/lib.rs"),
        "pub fn accepts() -> bool { false }\n",
    )
    .unwrap();
    fs::write(temp.path().join("resume"), "").unwrap();
    let report = expect(
        process.wait_with_output().unwrap(),
        1,
        ["passed", "stale", "blocked"],
    );
    assert_eq!(report["changed_paths"], json!(["src/lib.rs"]));
    expect(
        evidence(&root, &temp.path().join("rerun"), "run")
            .output()
            .unwrap(),
        1,
        ["failed", "current", "blocked"],
    );

    let binding_file = root.join("evidence.json");
    let mut binding: Value = serde_json::from_slice(&fs::read(&binding_file).unwrap()).unwrap();
    binding["test"] = json!("test_does_not_exist");
    fs::write(binding_file, binding.to_string()).unwrap();
    expect(
        evidence(&root, &temp.path().join("missing-test"), "run")
            .output()
            .unwrap(),
        2,
        ["execution-error", "current", "blocked"],
    );
}

#[test]
fn successful_test_cannot_override_the_contract_observation() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("source");
    fixture(&root);
    let test = root.join("tests/case.rs");
    let source = fs::read_to_string(&test).unwrap();
    fs::write(
        &test,
        source.replace(
            "    assert!(pilot::accepts());",
            "    println!(\"CAAC_OBSERVATION {}\", pilot::accepts());\n    assert!(pilot::accepts());",
        ),
    )
    .unwrap();
    let contract = root.join("contract.md");
    let markdown = fs::read_to_string(&contract).unwrap();
    let binding_file = root.join("evidence.json");
    let mut binding: Value = serde_json::from_slice(&fs::read(&binding_file).unwrap()).unwrap();
    binding["observation"] = json!("json");

    for (expected, exit, signs) in [
        (false, 1, ["failed", "current", "blocked"]),
        (true, 0, ["passed", "current", "pass"]),
    ] {
        let inline = format!("`{expected}`");
        fs::write(
            &contract,
            markdown.replace("| Accepted |", &format!("| {inline} |")),
        )
        .unwrap();
        binding["expected"] = json!(inline);
        fs::write(&binding_file, binding.to_string()).unwrap();
        let out = temp.path().join(expected.to_string());
        for action in ["run", "check"] {
            let report = expect(evidence(&root, &out, action).output().unwrap(), exit, signs);
            assert_eq!(
                report["observation"],
                json!({"expected":expected,"actual":true})
            );
        }
        let receipt: Value =
            serde_json::from_slice(&fs::read(out.join("receipt.json")).unwrap()).unwrap();
        assert_eq!(receipt["test"]["exit_status"], 0);
        let mut edited = receipt;
        edited["observation"]["actual"] = json!(false);
        fs::write(out.join("receipt.json"), edited.to_string()).unwrap();
        let check = evidence(&root, &out, "check").output().unwrap();
        assert_eq!(check.status.code(), Some(2));
    }
}
