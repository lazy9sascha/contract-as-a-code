#[path = "support/fixture_command.rs"]
mod fixture;

use fixture::fixture_command;
use serde_json::{Value, json};
use std::{
    fs,
    path::Path,
    process::{Command, Output},
};

fn caac(directory: &Path) -> Command {
    let mut command = fixture_command(env!("CARGO_BIN_EXE_caac"));
    command.current_dir(directory);
    command
}

fn checked(output: Output) -> String {
    assert!(output.status.success(), "{output:?}");
    String::from_utf8(output.stdout).unwrap()
}

fn rejected(output: Output) {
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    assert!(
        output.stdout.is_empty() && !output.stderr.is_empty(),
        "{output:?}"
    );
}

fn lint(directory: &Path) -> Output {
    caac(directory)
        .args(["lint", "--json", "CONTRACT.md"])
        .output()
        .unwrap()
}

fn resolve_open_decision(directory: &Path) {
    let contract_path = directory.join("CONTRACT.md");
    let contract = fs::read_to_string(&contract_path).unwrap();
    let resolved: String = contract
        .split_inclusive('\n')
        .filter(|line| !line.starts_with("OPEN:"))
        .collect();
    fs::write(contract_path, resolved).unwrap();
}

fn render_map(directory: &Path, format: &str, path: &Path) -> String {
    checked(
        caac(directory)
            .args([
                "map",
                "--contract",
                "CONTRACT.md",
                "--format",
                format,
                "--output",
            ])
            .arg(path)
            .output()
            .unwrap(),
    );
    fs::read_to_string(path).unwrap()
}

#[test]
fn default_project_lints_and_renders_with_one_open_decision() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let output = checked(
        caac(root)
            .args(["init", "payment", "--title", "Payment retry"])
            .output()
            .unwrap(),
    );
    let directory = root.join("payment");
    let contract = fs::read_to_string(directory.join("CONTRACT.md")).unwrap();
    assert!(contract.starts_with("# Payment retry\n"));
    assert!(contract.contains("Status: draft. Owner acceptance: pending."));
    for section in [
        "Scope",
        "Meaning of terms",
        "Core rules",
        "Contract cases",
        "Open decisions",
    ] {
        assert!(contract.contains(&format!("## {section}\n")));
    }
    assert!(directory.join("caac-evidence.example.json").is_file());
    assert!(directory.join("tests/starter_test.py").is_file());
    assert!(!directory.join(".github").exists());
    for fragment in [
        "CONTRACT.md",
        "caac-evidence.example.json",
        "caac lint",
        "caac evidence run",
        "caac map",
        "caac mcp",
    ] {
        assert!(output.contains(fragment), "{output}");
    }

    let draft_lint = lint(&directory);
    assert_eq!(draft_lint.status.code(), Some(1), "{draft_lint:?}");
    let report: Value = serde_json::from_slice(&draft_lint.stdout).unwrap();
    let diagnostics = report["diagnostics"].as_array().unwrap();
    assert_eq!(diagnostics.len(), 1, "{report}");
    assert_eq!(diagnostics[0]["code"], "open-decision");

    for format in ["json", "md", "html"] {
        let path = root.join(format!("draft.{format}"));
        let text = render_map(&directory, format, &path);
        assert!(text.contains("APP-001") && text.contains("unverified"));
        assert!(text.contains("Which project behavior replaces the starter example?"));
        if format == "json" {
            let map: Value = serde_json::from_str(&text).unwrap();
            assert_eq!(
                map["summary"],
                json!({
                    "total_clauses": 1, "current_pass": 0, "stale": 0, "blocked": 0,
                    "unverified": 1, "open_decisions": 1
                })
            );
        }
    }
    resolve_open_decision(&directory);
    checked(lint(&directory));
    for format in ["html", "md", "json"] {
        let text = render_map(&directory, format, &root.join(format!("resolved.{format}")));
        assert!(text.contains("APP-001"));
        assert!(!text.contains("Which project behavior replaces the starter example?"));
    }
}

#[test]
fn custom_prefix_includes_ci_and_binds_the_python_test() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let directory = root.join("payment");
    let title = "A retry must preserve *text* (non-normative)";
    let output = checked(
        caac(root)
            .args([
                "init",
                "payment",
                "--title",
                title,
                "--clause-prefix",
                "PAY",
                "--ci",
            ])
            .output()
            .unwrap(),
    );
    assert!(output.contains(".github/workflows/caac.yml"));
    let contract = fs::read_to_string(directory.join("CONTRACT.md")).unwrap();
    assert!(contract.contains("PAY-001 |"));
    let binding: Value =
        serde_json::from_slice(&fs::read(directory.join("caac-evidence.example.json")).unwrap())
            .unwrap();
    assert_eq!(binding["contract"], "CONTRACT.md");
    assert_eq!(binding["clause"], "PAY-001");
    assert_eq!(binding["target"], "command");
    assert_eq!(binding["test_file"], "tests/starter_test.py");
    assert_eq!(binding["observation"], "json");
    let workflow = fs::read_to_string(directory.join(".github/workflows/caac.yml")).unwrap();
    for step in [
        "pull_request:",
        "push:",
        "--rev fff8f4f9ca15fb645a21011255d11237f9d21eee caac",
        "caac lint CONTRACT.md",
        "caac evidence run caac-evidence.example.json",
        "--zero-trust",
        "caac map --contract CONTRACT.md --format html",
        "--evidence-binding caac-evidence.example.json --evidence-run",
        "actions/upload-artifact@",
    ] {
        assert!(workflow.contains(step), "{workflow}");
    }
    let preview: Value =
        serde_json::from_str(&render_map(&directory, "json", &root.join("map.json"))).unwrap();
    assert_eq!(preview["title"], title);
    assert_eq!(preview["summary"]["unverified"], 1);
    assert_eq!(preview["summary"]["open_decisions"], 1);
    assert_eq!(preview["diagnostics"], json!([]));

    let lint_step = workflow.find("caac lint CONTRACT.md").unwrap();
    let run_step = workflow.find("caac evidence run").unwrap();
    let map_step = workflow.find("caac map").unwrap();
    assert!(lint_step < run_step && run_step < map_step);
}

#[test]
fn init_to_verified_map_works_in_a_clean_new_checkout() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let directory = root.join("starter");
    checked(
        caac(root)
            .args(["init", "starter", "--title", "Runnable example", "--ci"])
            .output()
            .unwrap(),
    );
    resolve_open_decision(&directory);
    for args in [
        &["init", "-q", "--template="][..],
        &["add", "."][..],
        &[
            "-c",
            "user.name=Starter Test",
            "-c",
            "user.email=starter@example.invalid",
            "-c",
            "core.hooksPath=.git/no-hooks",
            "commit",
            "--no-gpg-sign",
            "-qm",
            "Keep the starter example",
        ][..],
    ] {
        checked(
            fixture_command("git")
                .current_dir(&directory)
                .args(args)
                .output()
                .unwrap(),
        );
    }
    checked(lint(&directory));
    let receipt = root.join("receipt");
    let report = checked(
        caac(&directory)
            .args([
                "evidence",
                "run",
                "caac-evidence.example.json",
                "--zero-trust",
                "--out",
            ])
            .arg(&receipt)
            .output()
            .unwrap(),
    );
    let report: Value = serde_json::from_str(&report).unwrap();
    assert_eq!(report["clause"], "APP-001");
    assert_eq!(report["result"], "passed");
    assert_eq!(report["freshness"], "current");
    assert_eq!(report["zero_trust"], true);
    assert_eq!(report["observation"]["actual"], "ping");

    let map = root.join("map.html");
    checked(
        caac(&directory)
            .args([
                "map",
                "--contract",
                "CONTRACT.md",
                "--format",
                "html",
                "--evidence-binding",
                "caac-evidence.example.json",
                "--evidence-run",
            ])
            .arg(&receipt)
            .arg("--output")
            .arg(&map)
            .output()
            .unwrap(),
    );
    let html = fs::read_to_string(map).unwrap();
    assert!(html.contains("1/1 cases verified"), "{html}");
    assert!(html.contains("receipt-only"));
}

#[test]
fn existing_output_paths_are_preserved() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let directory = root.join("existing");
    fs::create_dir(&directory).unwrap();
    fs::write(directory.join("marker"), b"directory data").unwrap();
    fs::write(root.join("file"), b"file data").unwrap();
    let init = |name| {
        caac(root)
            .args(["init", name, "--title", "Example", "--ci"])
            .output()
            .unwrap()
    };
    rejected(init("existing"));
    rejected(init("file"));
    assert_eq!(fs::read(root.join("file")).unwrap(), b"file data");
    assert_eq!(
        fs::read(directory.join("marker")).unwrap(),
        b"directory data"
    );
    assert_eq!(directory.read_dir().unwrap().count(), 1);
    #[cfg(unix)]
    {
        for (name, target) in [("link", &directory), ("dangling", &root.join("missing"))] {
            std::os::unix::fs::symlink(target, root.join(name)).unwrap();
            rejected(init(name));
            assert_eq!(fs::read_link(root.join(name)).unwrap(), *target);
        }
        assert_eq!(directory.read_dir().unwrap().count(), 1);
        assert!(!root.join("missing").exists());
    }

    let launch = || {
        caac(root)
            .args(["init", "raced", "--title", "Example", "--ci"])
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .unwrap()
    };
    let (first, second) = (launch(), launch());
    let mut codes = [first, second].map(|child| child.wait_with_output().unwrap().status.code());
    codes.sort();
    assert_eq!(codes, [Some(0), Some(2)]);
    assert!(root.join("raced/CONTRACT.md").is_file());
    assert!(root.join("raced/caac-evidence.example.json").is_file());
    assert!(root.join("raced/.github/workflows/caac.yml").is_file());
}

#[test]
fn invalid_inputs_leave_no_output() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    for (title, prefix) in [
        ("", "APP"),
        (" \t ", "APP"),
        ("First\nSecond", "APP"),
        ("Trailing newline\n", "APP"),
        ("First\u{2028}Second", "APP"),
        ("Valid title", "pay"),
        ("Valid title", "123"),
        ("Valid title", "A_B"),
        ("Valid title", ""),
        ("Valid title", "PAY--RETRY"),
        ("Valid title", "PAY-"),
    ] {
        rejected(
            caac(root)
                .args([
                    "init",
                    "parent/output",
                    "--title",
                    title,
                    "--clause-prefix",
                    prefix,
                ])
                .output()
                .unwrap(),
        );
        assert!(!root.join("parent").exists());
    }
    rejected(caac(root).args(["init", "output"]).output().unwrap());
    assert!(!root.join("output").exists());
    checked(
        caac(root)
            .args([
                "init",
                "output",
                "--title",
                "Valid title",
                "--clause-prefix",
                "ORDER-RETRY",
            ])
            .output()
            .unwrap(),
    );
    assert!(
        fs::read_to_string(root.join("output/CONTRACT.md"))
            .unwrap()
            .contains("ORDER-RETRY-001 |")
    );
}

fn git(root: &Path, args: &[&str]) {
    checked(
        fixture_command("git")
            .current_dir(root)
            .args(args)
            .output()
            .unwrap(),
    );
}

fn python_project(root: &Path) {
    git(root, &["init", "-q", "--template="]);
    fs::create_dir(root.join("tests")).unwrap();
    fs::write(
        root.join("calculator.py"),
        "def add(a, b):\n    return a + b\n",
    )
    .unwrap();
    fs::write(
        root.join("tests/test_sum.py"),
        "from calculator import add\nfrom pathlib import Path\nPath('ran').touch()\n\ndef test_sum():\n    assert add(19, 23) == 42\n",
    ).unwrap();
    git(root, &["add", "calculator.py", "tests/test_sum.py"]);
}

fn project_init(root: &Path, args: &[&str]) -> Output {
    caac(root)
        .args(["init", "--from-project", ".", "--title", "Calculator"])
        .args(args)
        .output()
        .unwrap()
}

#[test]
fn draft_ignores_nested_functions_and_non_test_classes() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    python_project(root);
    let test = root.join("tests/test_sum.py");
    let helpers = "class Helper:\n    def test_hidden(self): assert False\n\n\
                   class TestWithInit:\n    def __init__(self): pass\n    def test_skipped(self): pass\n\n\
                   def TestFactory():\n    def test_nested(): pass\n";
    fs::write(&test, helpers).unwrap();
    rejected(project_init(root, &[]));
    assert!(!root.join("CONTRACT.md").exists());
    fs::write(
        test,
        format!("{helpers}\ndef test_real():\n    assert True\n"),
    )
    .unwrap();
    checked(project_init(root, &[]));
    let contract = fs::read_to_string(root.join("CONTRACT.md")).unwrap();
    assert!(
        contract.contains("`test_real` at `tests/test_sum.py:12`"),
        "{contract}"
    );
}

#[test]
fn populated_submodules_block_the_draft_before_writing_either_file() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    python_project(root);
    git(
        root,
        &[
            "update-index",
            "--add",
            "--cacheinfo",
            "160000,1111111111111111111111111111111111111111,vendor",
        ],
    );
    let vendor = root.join("vendor");
    fs::create_dir(&vendor).unwrap();
    fs::write(vendor.join("file"), "present").unwrap();
    let result = project_init(root, &[]);
    assert!(String::from_utf8_lossy(&result.stderr).contains("populated Git submodule: vendor"));
    rejected(result);
    assert!(!root.join("CONTRACT.md").exists());
    assert!(!root.join("caac-evidence.example.json").exists());
    fs::remove_file(vendor.join("file")).unwrap();
    checked(project_init(root, &[]));
}

#[test]
fn tracked_python_test_binds_to_a_draft_without_execution() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    python_project(root);
    fs::write(
        root.join("tests/test_untracked.py"),
        "def test_other(): pass",
    )
    .unwrap();
    fs::write(root.join("private.py"), "untouched").unwrap();
    let output = checked(project_init(root, &["--clause-prefix", "SUM"]));
    for text in [
        "tests/test_sum.py",
        "No tests ran",
        "OPEN",
        "clean checkout",
        "caac verify",
        "outside the checkout",
    ] {
        assert!(output.contains(text), "{output}");
    }
    assert!(!root.join("ran").exists());
    assert!(!root.join("tests/starter_test.py").exists());
    assert!(!root.join(".github").exists());
    let contract = fs::read_to_string(root.join("CONTRACT.md")).unwrap();
    for text in [
        "# Calculator",
        "Owner acceptance: pending.",
        "`calculator.py`",
        "SUM-001",
        "`test_sum`",
        "tests/test_sum.py:6",
    ] {
        assert!(contract.contains(text), "{contract}");
    }
    for text in ["test_untracked", "private.py", "add(19, 23)", "responder"] {
        assert!(!contract.contains(text), "{contract}");
    }
    let binding: Value =
        serde_json::from_slice(&fs::read(root.join("caac-evidence.example.json")).unwrap())
            .unwrap();
    assert_eq!(binding["contract"], "CONTRACT.md");
    assert_eq!(binding["test_file"], "tests/test_sum.py");
    assert_eq!(binding["clause"], "SUM-001");
    assert_eq!(binding["target"], "command");
    assert_eq!(
        binding["command"],
        json!([
            "python3",
            "-B",
            "-c",
            include_str!("../src/init/pytest_runner.py"),
            "-q",
            "tests/test_sum.py"
        ])
    );
    assert!(binding.get("observation").is_none());
    let diagnostics = || {
        caac::checker::lint_required_case(
            &root.join("CONTRACT.md"),
            binding["clause"].as_str().unwrap(),
            binding["clause_text"].as_str().unwrap(),
            binding["case"].as_str().unwrap(),
            binding["input"].as_str().unwrap(),
            binding["expected"].as_str().unwrap(),
        )
        .unwrap()
    };
    let draft = diagnostics();
    assert_eq!(draft.len(), 1);
    assert_eq!(draft[0].code, "open-decision");
    resolve_open_decision(root);
    assert!(diagnostics().is_empty());
}

#[test]
fn generated_runner_requires_a_passing_call_from_the_selected_file_and_pytest_success() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    python_project(root);
    checked(project_init(root, &[]));
    let binding: Value =
        serde_json::from_slice(&fs::read(root.join("caac-evidence.example.json")).unwrap())
            .unwrap();
    let command: Vec<String> = serde_json::from_value(binding["command"].clone()).unwrap();
    fs::write(
        root.join("pytest.py"),
        r#"import os
from pathlib import Path
from types import SimpleNamespace

def main(args, plugins):
    assert args == ["-q", "tests/test_sum.py"]
    hook, = plugins
    hook.pytest_configure(SimpleNamespace(rootpath=Path.cwd()))
    report = SimpleNamespace(nodeid="tests/test_sum.py::test_sum", when="setup", passed=True)
    hook.pytest_runtest_logreport(report)
    outcome = os.environ["OUTCOME"]
    report.when = "call"
    report.passed = outcome not in ("skipped", "xfail")
    if outcome in ("xfail", "xpass"):
        report.wasxfail = ""
    if outcome == "unrelated":
        report.nodeid = "tests/test_other.py::test_sum"
    hook.pytest_runtest_logreport(report)
    return 1 if outcome == "suite_failed" else 0
"#,
    )
    .unwrap();
    for (outcome, code) in [
        ("skipped", 1),
        ("xfail", 1),
        ("xpass", 1),
        ("unrelated", 1),
        ("passed", 0),
        ("suite_failed", 1),
    ] {
        let output = Command::new(&command[0])
            .current_dir(root)
            .args(&command[1..])
            .env("OUTCOME", outcome)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(code), "{outcome}: {output:?}");
        if code == 1 && outcome != "suite_failed" {
            assert!(
                String::from_utf8_lossy(&output.stderr)
                    .contains("No tests passed in tests/test_sum.py"),
                "{output:?}"
            );
        }
    }
}

#[test]
fn src_layout_lists_the_tracked_source_without_changing_the_pytest_path() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    python_project(root);
    fs::create_dir(root.join("src")).unwrap();
    git(root, &["mv", "calculator.py", "src/calculator.py"]);
    checked(project_init(root, &[]));
    let binding: Value =
        serde_json::from_slice(&fs::read(root.join("caac-evidence.example.json")).unwrap())
            .unwrap();
    assert_eq!(
        binding["command"],
        json!([
            "python3",
            "-B",
            "-c",
            include_str!("../src/init/pytest_runner.py"),
            "-q",
            "tests/test_sum.py"
        ])
    );
    assert!(
        fs::read_to_string(root.join("CONTRACT.md"))
            .unwrap()
            .contains("src/calculator.py")
    );
}

#[test]
fn selecting_a_test_requires_one_unambiguous_tracked_file_and_a_git_root() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    rejected(project_init(root, &[]));
    python_project(root);
    rejected(project_init(&root.join("tests"), &[]));
    fs::write(
        root.join("tests/other_test.py"),
        "class TestThing:\n    def test_other(self): pass\n",
    )
    .unwrap();
    git(root, &["add", "tests/other_test.py"]);
    let ambiguous = project_init(root, &[]);
    let message = String::from_utf8_lossy(&ambiguous.stderr);
    assert!(
        message.contains("--test-file")
            && message.contains("tests/other_test.py")
            && message.contains("tests/test_sum.py")
    );
    rejected(ambiguous);
    for args in [
        &["--test-file", "../test_sum.py"][..],
        &["--test-file", "calculator.py"],
        &["--test-file", "tests/test_missing.py"],
        &["--ci"],
        &["starter"],
    ] {
        rejected(project_init(root, args));
    }
    rejected(
        caac(root)
            .args([
                "init",
                "starter",
                "--title",
                "Starter",
                "--test-file",
                "tests/test_sum.py",
            ])
            .output()
            .unwrap(),
    );
    assert!(!root.join("starter").exists());
    assert!(!root.join("tests/CONTRACT.md").exists());
    assert!(!root.join("CONTRACT.md").exists());
    assert!(!root.join("caac-evidence.example.json").exists());
    checked(project_init(root, &["--test-file", "tests/other_test.py"]));
    let contract = fs::read_to_string(root.join("CONTRACT.md")).unwrap();
    assert!(contract.contains("tests/other_test.py:2") && contract.contains("APP-001"));
    assert!(!contract.contains("tests/test_sum.py"));
}

#[test]
fn existing_project_outputs_are_never_replaced() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    python_project(root);
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(root, root.join("alias")).unwrap();
        rejected(
            caac(root)
                .args(["init", "--from-project", "alias/", "--title", "Alias"])
                .output()
                .unwrap(),
        );
        assert!(!root.join("CONTRACT.md").exists());
    }
    for (existing, other) in [
        ("CONTRACT.md", "caac-evidence.example.json"),
        ("caac-evidence.example.json", "CONTRACT.md"),
    ] {
        fs::write(root.join(existing), "original").unwrap();
        rejected(project_init(root, &[]));
        assert_eq!(fs::read_to_string(root.join(existing)).unwrap(), "original");
        assert!(!root.join(other).exists());
        fs::remove_file(root.join(existing)).unwrap();
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink("missing", root.join(existing)).unwrap();
            rejected(project_init(root, &[]));
            assert!(root.join(existing).is_symlink());
            assert!(!root.join("missing").exists());
            assert!(!root.join(other).exists());
            fs::remove_file(root.join(existing)).unwrap();
        }
    }
    fs::write(
        root.join("tests/test_sum.py"),
        "print('def test_fake(): pass')\n",
    )
    .unwrap();
    rejected(project_init(root, &[]));
    fs::remove_file(root.join("tests/test_sum.py")).unwrap();
    rejected(project_init(root, &[]));
    #[cfg(unix)]
    {
        fs::write(root.join("untracked.py"), "def test_other(): pass\n").unwrap();
        std::os::unix::fs::symlink("../untracked.py", root.join("tests/test_sum.py")).unwrap();
        rejected(project_init(root, &[]));
    }
    assert!(!root.join("CONTRACT.md").exists());
    assert!(!root.join("caac-evidence.example.json").exists());
}

#[test]
fn a_duplicate_src_module_preserves_the_root_and_configured_import_order() {
    for configured in [false, true] {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        python_project(root);
        fs::create_dir(root.join("src")).unwrap();
        fs::copy(root.join("calculator.py"), root.join("src/calculator.py")).unwrap();
        fs::write(root.join("calculator.py"), "def add(a, b): return 0\n").unwrap();
        if configured {
            fs::create_dir(root.join("lib")).unwrap();
            fs::rename(root.join("calculator.py"), root.join("lib/calculator.py")).unwrap();
            fs::write(root.join("pytest.ini"), "[pytest]\npythonpath = lib\n").unwrap();
        }
        git(root, &["add", "."]);
        checked(project_init(root, &[]));
        let binding: Value =
            serde_json::from_slice(&fs::read(root.join("caac-evidence.example.json")).unwrap())
                .unwrap();
        assert_eq!(
            binding["command"],
            json!([
                "python3",
                "-B",
                "-c",
                include_str!("../src/init/pytest_runner.py"),
                "-q",
                "tests/test_sum.py"
            ])
        );
    }
}
