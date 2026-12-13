use std::{fs, path::Path, process::Command};

fn demo(directory: &Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_caac"));
    command
        .current_dir(directory)
        .env("TMPDIR", directory)
        .env("TEMP", directory)
        .env("TMP", directory)
        .arg("demo");
    command
}

#[test]
fn demo_catches_the_constant_response_and_leaves_the_callers_files_alone() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let contract = root.join("CONTRACT.md");
    let binding = root.join("caac-evidence.example.json");
    fs::write(&contract, "user contract").unwrap();
    fs::write(&binding, "user binding").unwrap();
    let output = demo(root)
        .env("GIT_DIR", root.join("other-repository"))
        .env("GIT_INDEX_FILE", &contract)
        .env("GIT_CONFIG_GLOBAL", &binding)
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    assert!(output.stderr.is_empty(), "{output:?}");
    let text = String::from_utf8(output.stdout).unwrap();
    let mut lines = text.lines();
    for expected in [
        &["ECHO-001", "unchanged"][..],
        &["PASS", "ping", "current"],
        &["BLOCKED", "tests/starter_test.py", "stale"],
        &["PASS", "ping", "every request"],
        &["BLOCKED", "false-green-test", "ping"],
        &["PASS", "detected-regression", "pong", "ping"],
        &["caac init --from-project . --title"],
    ] {
        assert!(
            lines.any(|line| expected.iter().all(|word| line.contains(word))),
            "Missing {expected:?} in {text}"
        );
    }
    assert_eq!(fs::read_to_string(contract).unwrap(), "user contract");
    assert_eq!(fs::read_to_string(binding).unwrap(), "user binding");
    assert_eq!(root.read_dir().unwrap().count(), 2);
}

#[test]
fn help_and_bad_arguments_do_not_start_the_demo() {
    let temp = tempfile::tempdir().unwrap();
    for arg in ["-h", "--help", "--root", "binding.json"] {
        let output = demo(temp.path()).env("PATH", "").arg(arg).output().unwrap();
        if matches!(arg, "-h" | "--help") {
            assert!(output.status.success(), "{output:?}");
            let help = String::from_utf8(output.stdout).unwrap();
            assert!(help.contains("Usage: caac demo"));
            assert!(help.contains("git") && help.contains("python3"));
        } else {
            assert_eq!(output.status.code(), Some(2), "{output:?}");
            assert!(String::from_utf8_lossy(&output.stderr).contains("Usage: caac demo"));
        }
    }
    assert_eq!(temp.path().read_dir().unwrap().count(), 0);
}

#[test]
fn missing_git_stops_the_demo_and_cleans_up() {
    let temp = tempfile::tempdir().unwrap();
    let output = demo(temp.path()).env("PATH", "").output().unwrap();
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    assert!(String::from_utf8_lossy(&output.stderr).contains("Cannot run git"));
    assert!(output.stdout.is_empty());
    assert_eq!(temp.path().read_dir().unwrap().count(), 0);
}

#[cfg(unix)]
#[test]
fn missing_python_cannot_produce_a_passing_demo() {
    let temp = tempfile::tempdir().unwrap();
    let git = std::env::split_paths(&std::env::var_os("PATH").unwrap())
        .map(|dir| dir.join("git"))
        .find(|path| path.is_file())
        .unwrap();
    std::os::unix::fs::symlink(git, temp.path().join("git")).unwrap();
    let output = demo(temp.path()).env("PATH", temp.path()).output().unwrap();
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("Cannot run python3"),
        "{output:?}"
    );
    assert!(!String::from_utf8_lossy(&output.stdout).contains("PASS"));
    assert_eq!(temp.path().read_dir().unwrap().count(), 1);
}
