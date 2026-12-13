#[path = "support/fixture_command.rs"]
mod fixture;

use fixture::fixture_command;
use std::{
    fs,
    path::{Path, PathBuf},
};

fn git(root: &Path, args: &[&str]) {
    let result = fixture_command("git")
        .current_dir(root)
        .args(args)
        .output()
        .unwrap();
    assert!(result.status.success(), "{result:?}");
}

fn checkout(parent: &Path, replacement: &str) -> PathBuf {
    let root = parent.join("echo");
    caac::init::create(&root, "Echo", "ECHO", false).unwrap();
    let contract = root.join("CONTRACT.md");
    let draft = fs::read_to_string(&contract).unwrap();
    fs::write(contract, draft.split_once("\nOPEN:").unwrap().0).unwrap();
    let test = root.join("tests/starter_test.py");
    let code = fs::read_to_string(&test)
        .unwrap()
        .replace("return request", replacement);
    fs::write(test, code).unwrap();
    git(&root, &["init", "-q", "--template="]);
    git(&root, &["add", "."]);
    git(
        &root,
        &[
            "-c",
            "commit.gpgsign=false",
            "-c",
            "core.hooksPath=.git/no-hooks",
            "-c",
            "user.name=Example",
            "-c",
            "user.email=test@example.invalid",
            "commit",
            "-qm",
            "Echo",
        ],
    );
    root
}

fn verify(root: &Path, exit: i32) -> String {
    let out = fixture_command(env!("CARGO_BIN_EXE_caac"))
        .arg("verify")
        .arg("--root")
        .arg(root)
        .env("TMPDIR", root.parent().unwrap())
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(exit), "{out:?}");
    String::from_utf8(out.stdout).unwrap()
}

#[test]
fn verify_guides_new_users_when_the_default_binding_is_missing() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    git(root, &["init", "-q", "--template="]);
    let cli = || fixture_command(env!("CARGO_BIN_EXE_caac"));
    let help = cli().args(["verify", "--help"]).output().unwrap();
    let usage = String::from_utf8(help.stdout).unwrap();
    assert!(help.status.success() && usage.contains("twice") && usage.contains("permissions"));
    let output = cli().current_dir(root).arg("verify").output().unwrap();
    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
    assert!(String::from_utf8_lossy(&output.stderr).contains("caac init --help"));
}

#[test]
fn verify_replays_and_maps_the_same_case_outside_the_checkout() {
    let temp = tempfile::tempdir().unwrap();
    let root = checkout(temp.path(), "return request");
    let result = verify(&root, 0);
    assert!(
        result.contains("PASS ECHO-001") && result.contains("reverified"),
        "{result}"
    );
    let map = Path::new(
        result
            .lines()
            .find_map(|line| line.strip_prefix("Map: "))
            .unwrap(),
    );
    assert!(!map.starts_with(&root));
    assert!(map.parent().unwrap().join("run/receipt.json").is_file());
    let html = fs::read_to_string(map).unwrap();
    assert!(html.contains("ECHO-001") && html.contains("1/1 cases verified"));
    fs::write(root.join("untracked"), "changed").unwrap();
    let dirty = verify(&root, 1);
    assert!(
        dirty.contains("dirty-checkout") && !dirty.contains("Map: "),
        "{dirty}"
    );
}

#[test]
fn failed_observation_explains_the_difference() {
    let temp = tempfile::tempdir().unwrap();
    let result = verify(&checkout(temp.path(), "return request.upper()"), 1);
    assert!(
        result.contains("Expected \"ping\". Observed \"PING\".") && !result.contains("Map: "),
        "{result}"
    );
}

#[test]
fn failed_replay_never_publishes_a_passing_map() {
    let temp = tempfile::tempdir().unwrap();
    let marker = temp.path().join("ran");
    let root = checkout(
        temp.path(),
        &format!(
            "from pathlib import Path\n    marker = Path({:?})\n    if marker.exists(): return 'different'\n    marker.touch()\n    return request",
            marker
        ),
    );
    let result = verify(&root, 1);
    assert!(marker.exists());
    assert!(
        result.contains("reverify-observation-mismatch") && !result.contains("Map: "),
        "{result}"
    );
    let dir = result
        .lines()
        .find_map(|line| line.strip_prefix("Results: "))
        .unwrap();
    assert!(!Path::new(dir).join("map.html").exists());
}
