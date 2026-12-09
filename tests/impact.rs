use serde_json::{Value, json};
use std::{fs, path::Path, process::Output};

#[path = "support/fixture_command.rs"]
mod commands;
use commands::fixture_command;

fn git(root: &Path, args: &[&str]) {
    let result = fixture_command("git")
        .current_dir(root)
        .args([
            "-c",
            "user.name=Fixture",
            "-c",
            "user.email=fixture@example.com",
            "-c",
            "commit.gpgsign=false",
        ])
        .args(args)
        .output()
        .unwrap();
    assert!(result.status.success(), "{result:?}");
}

fn checkout() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let mut binding: Value =
        serde_json::from_str(include_str!("../examples/pigeonmq-conflict/binding.json")).unwrap();
    binding["contract"] = json!("contract.md");
    binding["test_file"] = json!("test.rs");
    binding["negative_control"] = json!({"file":"control.rs","find":"true","replace":"false"});
    fs::write(root.join("binding.json"), binding.to_string()).unwrap();
    for path in ["contract.md", "test.rs", "control.rs", "source.rs"] {
        fs::write(root.join(path), "initial").unwrap();
    }
    fs::write(root.join(".gitignore"), "ignored\n").unwrap();
    git(root, &["init", "-q"]);
    git(root, &["add", "."]);
    git(root, &["commit", "-qm", "baseline"]);
    dir
}

fn cli(root: &Path, args: &[&str]) -> Output {
    fixture_command(env!("CARGO_BIN_EXE_caac"))
        .current_dir(root)
        .arg("impact")
        .args(args)
        .output()
        .unwrap()
}

fn report(root: &Path, extra: &[&str]) -> Value {
    let mut args = vec!["--binding", "binding.json", "--base", "HEAD"];
    args.extend(extra);
    let out = cli(root, &args);
    assert!(out.status.success(), "{out:?}");
    serde_json::from_slice(&out.stdout).unwrap()
}

#[test]
fn unchanged_checkout_ignores_excluded_files() {
    let dir = checkout();
    fs::write(dir.path().join("ignored"), "").unwrap();
    let actual = report(dir.path(), &[]);
    assert_eq!(actual["format"], "caac-impact-v1");
    assert_eq!(actual["head"], "working-tree");
    assert_eq!(actual["changed_files"], json!([]));
    assert_eq!(actual["affected_bindings"][0]["status"], "unchanged");
}

#[test]
fn staged_unstaged_and_deleted_bound_files_are_direct() {
    let dir = checkout();
    let root = dir.path();
    fs::write(root.join("test.rs"), "edited").unwrap();
    git(root, &["add", "test.rs"]);
    fs::write(root.join("contract.md"), "edited").unwrap();
    fs::remove_file(root.join("control.rs")).unwrap();
    let actual = report(root, &[]);
    assert_eq!(
        actual["affected_bindings"][0]["matched_paths"],
        json!(["contract.md", "control.rs", "test.rs"])
    );
    assert_eq!(actual["affected_bindings"][0]["status"], "direct-impact");
    assert_eq!(actual["unmapped_changed_files"], json!([]));
}

#[test]
fn other_tracked_and_untracked_paths_affect_the_snapshot() {
    let dir = checkout();
    for path in ["source.rs", "new file"] {
        fs::write(dir.path().join(path), "edited").unwrap();
    }
    let actual = report(dir.path(), &[]);
    assert_eq!(actual["affected_bindings"][0]["status"], "snapshot-impact");
    assert_eq!(actual["affected_bindings"][0]["matched_paths"], json!([]));
    assert_eq!(
        actual["unmapped_changed_files"],
        json!(["new file", "source.rs"])
    );
}

#[test]
fn revision_pair_excludes_worktree_edits() {
    let dir = checkout();
    let root = dir.path();
    fs::write(root.join("contract.md"), "committed").unwrap();
    git(root, &["add", "contract.md"]);
    git(root, &["commit", "-qm", "change contract"]);
    fs::write(root.join("test.rs"), "edited").unwrap();
    let out = cli(
        root,
        &[
            "--binding",
            "binding.json",
            "--base",
            "HEAD~1",
            "--head",
            "HEAD",
        ],
    );
    assert!(out.status.success(), "{out:?}");
    let actual: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(actual["head"], "HEAD");
    assert_eq!(actual["changed_files"], json!(["contract.md"]));
    assert_eq!(
        actual["affected_bindings"][0]["matched_paths"],
        json!(["contract.md"])
    );
}

#[test]
fn markdown_reports_binding_and_summary() {
    let dir = checkout();
    let out = cli(
        dir.path(),
        &[
            "--binding",
            "binding.json",
            "--base",
            "HEAD",
            "--format",
            "md",
        ],
    );
    assert!(out.status.success());
    let md = String::from_utf8(out.stdout).unwrap();
    for text in [
        "| Binding | Contract |",
        "| unchanged |",
        "```mermaid",
        "flowchart LR",
    ] {
        assert!(md.contains(text), "{md}");
    }
}

#[test]
fn invalid_refs_and_binding_paths_are_input_errors() {
    let dir = checkout();
    for (base, binding) in [
        ("missing", "binding.json"),
        ("HEAD", "absent.json"),
        ("HEAD", "../binding.json"),
    ] {
        let out = cli(dir.path(), &["--base", base, "--binding", binding]);
        assert_eq!(out.status.code(), Some(2));
        assert!(!out.stderr.is_empty());
    }
}
