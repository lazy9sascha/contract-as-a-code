#[path = "support/batch_basis.rs"]
mod batch_basis;

use batch_basis::fixture_command;
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
};

const BINDING: &str = "case.json";

fn git(root: &Path, args: &[&str]) {
    let out = fixture_command("git")
        .current_dir(root)
        .args(args)
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
}

fn commit(root: &Path) {
    git(root, &["add", "."]);
    git(
        root,
        &[
            "-c",
            "user.name=Evidence tests",
            "-c",
            "user.email=evidence@example.invalid",
            "-c",
            "commit.gpgsign=false",
            "-c",
            "core.hooksPath=.git/no-hooks",
            "commit",
            "-qm",
            "Track evidence inputs",
        ],
    );
}

fn python_checkout(parent: &Path, script: &str, args: &[&Path], expected: Value) -> PathBuf {
    let root = parent.join("checkout");
    fs::create_dir(&root).unwrap();
    let clause = "The test must report the expected observation.";
    let expected = format!("`{expected}`");
    fs::write(
        root.join("CONTRACT.md"),
        format!(
            "# Observation\n\nOBS-001 | {clause}\n\n## Cases\n\n| Case | Input | Expected result | Clauses |\n| --- | --- | --- | --- |\n| Record observation | Test input | {expected} | @OBS-001 |\n"
        ),
    )
    .unwrap();
    fs::write(root.join("test.py"), script).unwrap();
    let mut command = vec![json!("python3"), json!("-B"), json!("test.py")];
    command.extend(args.iter().map(|path| json!(path)));
    fs::write(
        root.join(BINDING),
        json!({
            "contract": "CONTRACT.md",
            "clause": "OBS-001",
            "clause_text": clause,
            "case": "Record observation",
            "input": "Test input",
            "expected": expected,
            "test_file": "test.py",
            "target": "command",
            "command": command,
            "observation": "json"
        })
        .to_string(),
    )
    .unwrap();
    git(&root, &["init", "-q", "--template="]);
    commit(&root);
    root
}

fn evidence(root: &Path, out: &Path, action: &str, binding: &str) -> Command {
    let mut command = fixture_command(env!("CARGO_BIN_EXE_caac"));
    command
        .args(["evidence", action, binding, "--out"])
        .arg(out)
        .arg("--root")
        .arg(root);
    command
}

fn isolated(root: &Path, out: &Path, action: &str, binding: &str) -> Output {
    evidence(root, out, action, binding)
        .arg("--zero-trust")
        .output()
        .unwrap()
}

fn report(output: Output, code: i32) -> Value {
    assert_eq!(output.status.code(), Some(code), "{output:?}");
    serde_json::from_slice(&output.stdout).unwrap_or_else(|_| panic!("{output:?}"))
}

#[test]
fn command_execution_gets_a_fresh_environment_without_host_secrets() {
    let scratch = tempfile::tempdir().unwrap();
    let scratch = scratch.path();
    let host_home = scratch.join("host-home");
    fs::create_dir(&host_home).unwrap();
    fs::write(
        host_home.join(".gitconfig"),
        b"[user]\nname = Host Identity\n",
    )
    .unwrap();
    let homes = scratch.join("homes");
    let expected = json!({
        "secret": null, "different_home": true, "empty_home": true, "empty_temp": true,
        "cargo_home": null, "rustup_home": null, "git_dir": null, "git_nosystem": "1"
    });
    let root = python_checkout(
        scratch,
        r#"import json, os, sys
from pathlib import Path
home = Path(os.environ["HOME"])
temp = Path(os.environ["TMPDIR"])
print("CAAC_OBSERVATION " + json.dumps({
    "secret": os.environ.get("CAAC_SECRET_TOKEN"),
    "different_home": home.resolve() != Path(sys.argv[1]).resolve(),
    "empty_home": not any(home.iterdir()),
    "empty_temp": not any(temp.iterdir()),
    "cargo_home": os.environ.get("CARGO_HOME"),
    "rustup_home": os.environ.get("RUSTUP_HOME"),
    "git_dir": os.environ.get("GIT_DIR"),
    "git_nosystem": os.environ.get("GIT_CONFIG_NOSYSTEM"),
}))
with Path(sys.argv[2]).open("a") as history:
    history.write(str(home) + "\n")
"#,
        &[&host_home, &homes],
        expected.clone(),
    );
    let out = scratch.join("run");
    for action in ["run", "check"] {
        let output = evidence(&root, &out, action, BINDING)
            .arg("--zero-trust")
            .env("CAAC_SECRET_TOKEN", "leaked-123")
            .env("HOME", &host_home)
            .env("GIT_DIR", scratch.join("wrong-git-dir"))
            .env("CARGO_HOME", &host_home)
            .env("RUSTUP_HOME", &host_home)
            .output()
            .unwrap();
        let result = report(output, 0);
        assert_eq!(result["observation"]["actual"], expected);
        assert_eq!(result["zero_trust"], true);
    }
    let receipt: Value =
        serde_json::from_slice(&fs::read(out.join("receipt.json")).unwrap()).unwrap();
    assert_eq!(
        receipt["zero_trust"],
        json!({"env_isolated": true, "clean_checkout_required": true})
    );
    let homes = fs::read_to_string(&homes).unwrap();
    let homes: Vec<_> = homes.lines().collect();
    assert_eq!(homes.len(), 2);
    assert_ne!(homes[0], homes[1]);
    assert!(homes.iter().all(|home| !Path::new(home).exists()));
}

#[test]
fn dirty_checkouts_block_both_actions_before_publishing_a_run() {
    let scratch = tempfile::tempdir().unwrap();
    let scratch = scratch.path();
    let root = python_checkout(
        scratch,
        "print('CAAC_OBSERVATION true')\n",
        &[],
        json!(true),
    );
    let out = scratch.join("run");
    assert_eq!(
        report(isolated(&root, &out, "run", BINDING), 0)["result"],
        "passed"
    );
    assert_eq!(
        report(isolated(&root, &out, "check", BINDING), 0)["reverified"],
        true
    );
    git(&root, &["config", "status.showUntrackedFiles", "no"]);
    let new = root.join("untracked");
    let refused = scratch.join("refused");
    fs::write(&new, "untracked").unwrap();
    for state in ["untracked", "staged", "modified"] {
        match state {
            "staged" => git(&root, &["add", "untracked"]),
            "modified" => {
                git(&root, &["rm", "-f", "untracked"]);
                fs::write(
                    root.join("test.py"),
                    "raise AssertionError('must not run')\n",
                )
                .unwrap();
            }
            _ => {}
        }
        for (action, out) in [("run", &refused), ("check", &out)] {
            let result = report(isolated(&root, out, action, BINDING), 1);
            assert_eq!(result["code"], "dirty-checkout", "{state} {result}");
            assert_eq!(result["result"], "not-run");
        }
        assert!(!refused.exists());
    }
}

#[test]
fn check_replays_once_and_blocks_a_changed_observation_or_failed_test() {
    let scratch = tempfile::tempdir().unwrap();
    let scratch = scratch.path();
    let input = scratch.join("external-input");
    let history = scratch.join("history");
    fs::write(&input, "42").unwrap();
    let root = python_checkout(
        scratch,
        r#"import sys
from pathlib import Path
with Path(sys.argv[2]).open("a") as history:
    history.write("run\n")
value = Path(sys.argv[1]).read_text()
if value == "fail":
    sys.exit(7)
print("CAAC_OBSERVATION " + value)
"#,
        &[&input, &history],
        json!(42),
    );
    let out = scratch.join("run");
    let legacy_run = report(evidence(&root, &out, "run", BINDING).output().unwrap(), 0);
    assert!(legacy_run.get("zero_trust").is_none());
    let names = ["receipt.json", "test.stdout", "test.stderr"];
    let stored = names.map(|name| fs::read(out.join(name)).unwrap());
    let verified = report(isolated(&root, &out, "check", BINDING), 0);
    assert_eq!(verified["zero_trust"], true);
    assert_eq!(verified["reverified"], true);
    assert_eq!(verified["verification_mode"], "reverified");
    assert_eq!(
        verified["isolation_policy"],
        json!({
            "env_cleared": true, "private_home_and_tmpdir": true, "clean_checkout_required": true,
            "os_sandbox": false, "network_sandbox": false, "permission_isolation": false
        })
    );
    assert_eq!(fs::read_to_string(&history).unwrap(), "run\nrun\n");

    fs::write(&input, "41").unwrap();
    let mismatch = report(isolated(&root, &out, "check", BINDING), 1);
    assert_eq!(mismatch["code"], "reverify-observation-mismatch");
    assert_eq!(mismatch["reverified"], false);
    assert_eq!(mismatch["verification_mode"], "reverified");
    assert_eq!(mismatch["result"], "passed");
    assert_eq!(mismatch["freshness"], "current");
    assert_eq!(mismatch["verdict"], "blocked");
    assert_eq!(fs::read_to_string(&history).unwrap(), "run\nrun\nrun\n");
    let legacy = report(evidence(&root, &out, "check", BINDING).output().unwrap(), 0);
    assert!(legacy.get("reverified").is_none());
    assert_eq!(legacy["verification_mode"], "receipt-only");
    assert_eq!(fs::read_to_string(&history).unwrap(), "run\nrun\nrun\n");

    fs::write(&input, "fail").unwrap();
    let failed = report(isolated(&root, &out, "check", BINDING), 1);
    assert_eq!(failed["code"], "reverify-failed");
    assert_eq!(failed["reverified"], false);
    assert_eq!(
        fs::read_to_string(&history).unwrap(),
        "run\nrun\nrun\nrun\n"
    );
    assert_eq!(names.map(|name| fs::read(out.join(name)).unwrap()), stored);

    let different_binding = scratch.join("different-binding");
    fs::create_dir(&different_binding).unwrap();
    for (name, bytes) in names.into_iter().zip(stored) {
        fs::write(different_binding.join(name), bytes).unwrap();
    }
    let path = different_binding.join("receipt.json");
    let mut receipt: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    receipt["binding"]["command"][1] = json!("-u");
    fs::write(path, receipt.to_string()).unwrap();
    let substituted = isolated(&root, &different_binding, "check", BINDING);
    assert_eq!(substituted.status.code(), Some(2), "{substituted:?}");
    assert!(
        String::from_utf8_lossy(&substituted.stderr)
            .contains("does not match the checkout's evidence binding")
    );
    assert_eq!(
        fs::read_to_string(&history).unwrap(),
        "run\nrun\nrun\nrun\n"
    );
}

#[test]
fn batch_006_passes_isolated_cargo_execution_and_replay() {
    let scratch = tempfile::tempdir().unwrap();
    let (root, _, _) = batch_basis::start(scratch.path());
    commit(&root);
    let out = scratch.path().join("isolated");
    let run = report(isolated(&root, &out, "run", batch_basis::BINDING), 0);
    assert_eq!(run["clause"], "BATCH-006");
    assert_eq!(run["test"], "batch_006_continues_after_zero_divisor");
    assert_eq!(run["zero_trust"], true);
    let check = report(isolated(&root, &out, "check", batch_basis::BINDING), 0);
    assert_eq!(check["reverified"], true);
    assert_eq!(check["result"], "passed");
    assert_eq!(check["freshness"], "current");
}
