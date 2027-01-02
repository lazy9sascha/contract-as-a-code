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
    git(&directory, &["init", "-q", "--template="]);
    commit_project(&directory);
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

fn commit_project(root: &Path) {
    git(root, &["add", "."]);
    git(
        root,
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
            "Bind the project test",
        ],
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

fn project_with_pytest_stub(root: &Path) -> Value {
    python_project(root);
    checked(project_init(root, &[]));
    fs::write(
        root.join("pytest.py"),
        r#"from pathlib import Path
from types import SimpleNamespace

def hookimpl(**kwargs):
    def decorate(function):
        return function
    return decorate

def main(args, plugins):
    assert args == ["-q", "tests/test_sum.py"]
    hook, = plugins
    hook.pytest_configure(SimpleNamespace(rootpath=Path.cwd()))
    outcome = Path("outcome.txt").read_text()
    print(outcome)
    if outcome == "collection_error":
        return 2
    report = SimpleNamespace(
        nodeid="tests/test_sum.py::test_sum", when="setup", passed=True, failed=False, longrepr=None
    )
    if outcome == "setup_failure":
        report.failed, report.passed = True, False
    hook.pytest_runtest_logreport(report)
    if report.failed:
        return 1
    report.when = "call"
    report.failed = outcome in ("failed", "unrelated_failure", "strict_xpass", "setup_in_call")
    report.passed = not report.failed and outcome not in ("skipped", "xfail")
    if outcome in ("failed", "unrelated_failure"):
        report.caac_test_body = True
    if outcome == "strict_xpass":
        report.longrepr = "[XPASS(strict)] known issue"
    elif report.failed:
        report.longrepr = "AssertionError: assert 5 == 42"
    if outcome in ("xfail", "xpass"):
        report.wasxfail = ""
    if outcome in ("unrelated", "unrelated_failure"):
        report.nodeid = "tests/test_other.py::test_sum"
    hook.pytest_runtest_logreport(report)
    return 1 if report.failed or outcome == "suite_failed" else 0
"#,
    )
    .unwrap();
    serde_json::from_slice(&fs::read(root.join("caac-evidence.example.json")).unwrap()).unwrap()
}

#[test]
fn generated_runner_requires_a_passing_call_from_the_selected_file_and_pytest_success() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let binding = project_with_pytest_stub(root);
    let command: Vec<String> = serde_json::from_value(binding["command"].clone()).unwrap();
    for (outcome, code) in [
        ("skipped", 1),
        ("xfail", 1),
        ("xpass", 1),
        ("unrelated", 1),
        ("passed", 0),
        ("suite_failed", 1),
    ] {
        fs::write(root.join("outcome.txt"), outcome).unwrap();
        let output = Command::new(&command[0])
            .current_dir(root)
            .args(&command[1..])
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
fn pytest_negative_control_requires_a_failed_call_in_the_selected_file() {
    for (outcome, exit) in [
        ("collection_error", 2),
        ("setup_failure", 2),
        ("setup_in_call", 2),
        ("skipped", 2),
        ("strict_xpass", 2),
        ("unrelated_failure", 2),
        ("failed", 0),
    ] {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("project");
        fs::create_dir(&root).unwrap();
        let mut binding = project_with_pytest_stub(&root);
        resolve_open_decision(&root);
        fs::write(root.join("outcome.txt"), "passed").unwrap();
        binding["negative_control"] = json!({
            "file": "outcome.txt", "find": "passed", "replace": outcome
        });
        fs::write(
            root.join("caac-evidence.example.json"),
            serde_json::to_vec(&binding).unwrap(),
        )
        .unwrap();
        commit_project(&root);
        let output = caac(&root)
            .arg("verify")
            .env("TMPDIR", temp.path())
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(exit), "{outcome}: {output:?}");
        let stdout = String::from_utf8(output.stdout).unwrap();
        let results = stdout
            .lines()
            .find_map(|line| line.strip_prefix("Results: "))
            .map(Path::new)
            .unwrap();
        let log = fs::read_to_string(results.join("run/negative-control/test.stdout")).unwrap();
        assert_eq!(log.lines().next(), Some(outcome));
        let map = results.join("map.html");
        let receipt = results.join("run/receipt.json");
        if exit == 2 {
            let error = String::from_utf8(output.stderr).unwrap();
            assert!(error.contains("Negative control"), "{outcome}: {error}");
            assert!(
                !stdout.contains("PASS") && !stdout.contains("Map: "),
                "{stdout}"
            );
            assert!(!map.exists());
            assert!(!receipt.exists());
            continue;
        }
        assert!(
            fs::read_to_string(map)
                .unwrap()
                .contains("1/1 cases verified")
        );
        let receipt: Value = serde_json::from_slice(&fs::read(receipt).unwrap()).unwrap();
        assert_eq!(receipt["negative_control"]["status"], "detected-regression");
    }
}

#[test]
#[ignore = "put a python3 that imports pytest on PATH"]
fn generated_runner_marks_only_failures_from_the_test_body() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    python_project(root);
    checked(project_init(root, &[]));
    let binding: Value =
        serde_json::from_slice(&fs::read(root.join("caac-evidence.example.json")).unwrap())
            .unwrap();
    let command: Vec<String> = serde_json::from_value(binding["command"].clone()).unwrap();
    for (name, source, expect_marker) in [
        (
            "setup_error",
            r#"import unittest

class SetupTests(unittest.TestCase):
    def setUp(self):
        raise RuntimeError("setup")

    def test_body(self):
        pass
"#,
            false,
        ),
        (
            "teardown_error",
            r#"import unittest

class TearDownTests(unittest.TestCase):
    def tearDown(self):
        raise RuntimeError("teardown")

    def test_body(self):
        pass
"#,
            false,
        ),
        (
            "cleanup_error",
            r#"import unittest

class CleanupTests(unittest.TestCase):
    def cleanup(self):
        raise RuntimeError("cleanup")

    def test_body(self):
        self.addCleanup(self.cleanup)
"#,
            false,
        ),
        (
            "teardown_helper_error",
            r#"import unittest

class TearDownHelperTests(unittest.TestCase):
    def helper(self):
        self.assertTrue(False)

    def tearDown(self):
        self.helper()

    def test_body(self):
        pass
"#,
            false,
        ),
        (
            "cleanup_helper_error",
            r#"import unittest

class CleanupHelperTests(unittest.TestCase):
    def helper(self):
        self.assertTrue(False)

    def cleanup(self):
        self.helper()

    def test_body(self):
        self.addCleanup(self.cleanup)
"#,
            false,
        ),
        (
            "unknown_patch",
            r#"from unittest import mock

@mock.patch("pathlib.no_such_name")
def test_unknown_patch(_mock):
    pass
"#,
            false,
        ),
        (
            "strict_xpass",
            r#"import pytest

@pytest.mark.xfail(strict=True)
def test_strict_xpass():
    pass
"#,
            false,
        ),
        (
            "unexpected_success",
            r#"import unittest

class UnexpectedTests(unittest.TestCase):
    @unittest.expectedFailure
    def test_unexpected(self):
        pass
"#,
            false,
        ),
        (
            "function_assertion",
            r#"def test_function():
    assert False
"#,
            true,
        ),
        (
            "testcase_assertion",
            r#"import unittest

class BodyTests(unittest.TestCase):
    def test_body(self):
        self.assertTrue(False)
"#,
            true,
        ),
        (
            "patch_assertion",
            r#"from unittest import mock

@mock.patch("pathlib.Path.cwd")
def test_patch(_cwd):
    assert False
"#,
            true,
        ),
        (
            "wraps_assertion",
            r#"import functools

def decorate(function):
    @functools.wraps(function)
    def wrapper(*args, **kwargs):
        return function(*args, **kwargs)
    return wrapper

@decorate
def test_decorated():
    assert False
"#,
            true,
        ),
        (
            "subtest_assertion",
            r#"import unittest

class Subtests(unittest.TestCase):
    def test_subtest(self):
        with self.subTest(case=1):
            self.assertTrue(False)
"#,
            true,
        ),
        (
            "subtest_helper_assertion",
            r#"import unittest

class HelperSubtests(unittest.TestCase):
    def check(self):
        with self.subTest(case=1):
            self.assertTrue(False)

    def test_subtest_helper(self):
        self.check()
"#,
            true,
        ),
        (
            "async_testcase_assertion",
            r#"import unittest

class AsyncTests(unittest.IsolatedAsyncioTestCase):
    async def test_async_body(self):
        self.assertTrue(False)
"#,
            true,
        ),
    ] {
        fs::write(root.join("tests/test_sum.py"), source).unwrap();
        let output = Command::new(&command[0])
            .current_dir(root)
            .args(&command[1..])
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(1), "{name}: {output:?}");
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert_eq!(
            stdout.contains("CAAC_TEST_FAILED"),
            expect_marker,
            "{name}: {output:?}"
        );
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

fn draft_of(test_source: &str) -> (tempfile::TempDir, Output) {
    let temp = tempfile::tempdir().unwrap();
    python_project(temp.path());
    fs::write(temp.path().join("tests/test_sum.py"), test_source).unwrap();
    let output = project_init(temp.path(), &[]);
    (temp, output)
}

fn assert_drafts(test_source: &str, method: &str) {
    let (temp, output) = draft_of(test_source);
    checked(output);
    let contract = fs::read_to_string(temp.path().join("CONTRACT.md")).unwrap();
    assert!(
        contract.contains(&format!("`{method}` at `tests/test_sum.py:")),
        "{test_source}\n{contract}"
    );
}

fn assert_refuses(test_source: &str, expected: &[&str]) {
    let (temp, output) = draft_of(test_source);
    let message = String::from_utf8_lossy(&output.stderr).into_owned();
    for text in expected {
        assert!(message.contains(text), "{test_source}\n{message}");
    }
    rejected(output);
    assert!(!temp.path().join("CONTRACT.md").exists());
}

#[test]
fn draft_accepts_a_bare_test_case_base() {
    assert_drafts(
        "from unittest import TestCase\n\nclass RejectionTests(TestCase):\n    def test_rejects(self): self.assertTrue(True)\n",
        "test_rejects",
    );
}

#[test]
fn draft_accepts_a_qualified_test_case_base() {
    assert_drafts(
        "import unittest\n\nclass RejectionTests(unittest.TestCase):\n    def test_rejects(self): pass\n",
        "test_rejects",
    );
}

#[test]
fn draft_accepts_a_bare_asyncio_test_case_base() {
    assert_drafts(
        "from unittest import IsolatedAsyncioTestCase\n\nclass RetryTests(IsolatedAsyncioTestCase):\n    async def test_retries(self): pass\n",
        "test_retries",
    );
}

#[test]
fn draft_accepts_a_qualified_asyncio_test_case_base() {
    assert_drafts(
        "import unittest\n\nclass RetryTests(unittest.IsolatedAsyncioTestCase):\n    async def test_retries(self): pass\n",
        "test_retries",
    );
}

#[test]
fn draft_accepts_names_that_the_file_binds_to_unittest() {
    for source in [
        "from unittest import TestCase as Base\n\nclass Cases(Base):\n    def test_a(self): pass\n",
        "import unittest as ut\n\nclass Cases(ut.TestCase):\n    def test_a(self): pass\n",
        "from unittest import *\n\nclass Cases(TestCase):\n    def test_a(self): pass\n",
        "import unittest.mock\n\nclass Cases(unittest.TestCase):\n    def test_a(self): pass\n",
        "from helpers import Mixin\nimport unittest\n\n@unittest.skipIf(False, '')\nclass Cases(Mixin, unittest.TestCase):\n    def test_a(self): pass\n",
    ] {
        assert_drafts(source, "test_a");
    }
}

#[test]
fn draft_accepts_a_class_chain_in_the_selected_file() {
    assert_drafts(
        "import unittest\n\nclass Base(unittest.TestCase):\n    pass\n\nclass Middle(Base):\n    pass\n\nclass RejectionTests(Middle):\n    def test_rejects(self): pass\n",
        "test_rejects",
    );
}

#[test]
fn draft_accepts_a_test_case_with_init() {
    for class in ["RejectionTests", "TestRejections"] {
        assert_drafts(
            &format!(
                "import unittest\n\nclass {class}(unittest.TestCase):\n    def __init__(self, *args):\n        super().__init__(*args)\n    def test_rejects(self): pass\n"
            ),
            "test_rejects",
        );
    }
}

#[test]
fn draft_refuses_a_base_from_another_module_and_names_the_class_and_reason() {
    for (source, reason) in [
        (
            "from helpers import BaseCase\n\nclass RejectionTests(BaseCase):\n    def test_a(self): pass\n",
            "`BaseCase` comes from module `helpers`",
        ),
        (
            "from django.test import TestCase\n\nclass RejectionTests(TestCase):\n    def test_a(self): pass\n",
            "`TestCase` comes from module `django.test`",
        ),
        (
            "import helpers\n\nclass RejectionTests(helpers.TestCase):\n    def test_a(self): pass\n",
            "`helpers.TestCase` comes from module `helpers`",
        ),
        (
            "from .base import BaseCase\n\nclass Local(BaseCase):\n    pass\n\nclass RejectionTests(Local):\n    def test_a(self): pass\n",
            "`BaseCase` comes from module `.base`",
        ),
        (
            "from helpers import *\n\nclass RejectionTests(TestCase):\n    def test_a(self): pass\n",
            "`from helpers import *`",
        ),
        (
            "try:\n    from helpers import TestCase\nexcept ImportError:\n    from unittest import TestCase\n\nclass RejectionTests(TestCase):\n    def test_a(self): pass\n",
            "conditional code binds the name `TestCase`",
        ),
    ] {
        assert_refuses(source, &["class `RejectionTests`", reason]);
    }
}

#[test]
fn draft_refuses_classes_that_do_not_derive_from_test_case() {
    for source in [
        "class Base:\n    pass\n\nclass RejectionTests(Base):\n    def test_a(self): pass\n",
        "class TestCase:\n    pass\n\nclass RejectionTests(TestCase):\n    def test_a(self): pass\n",
        "import unittest\n\nclass Outer(unittest.TestCase):\n    class Inner:\n        def test_a(self): pass\n",
    ] {
        assert_refuses(source, &["No eligible declaration"]);
    }
}

#[test]
#[ignore = "put a python3 that imports pytest on PATH"]
fn real_pytest_collects_each_drafted_unittest_class() {
    for source in [
        "from unittest import TestCase\n\nclass RejectionTests(TestCase):\n    def test_a(self): self.assertTrue(True)\n",
        "import unittest\n\nclass RejectionTests(unittest.TestCase):\n    def test_a(self): self.assertTrue(True)\n",
        "from unittest import IsolatedAsyncioTestCase\n\nclass RetryTests(IsolatedAsyncioTestCase):\n    async def test_a(self): self.assertTrue(True)\n",
        "import unittest\n\nclass RetryTests(unittest.IsolatedAsyncioTestCase):\n    async def test_a(self): self.assertTrue(True)\n",
        "import unittest\n\nclass Base(unittest.TestCase):\n    pass\n\nclass RejectionTests(Base):\n    def test_a(self): self.assertTrue(True)\n",
        "import unittest\n\nclass RejectionTests(unittest.TestCase):\n    def __init__(self, *args):\n        super().__init__(*args)\n    def test_a(self): self.assertTrue(True)\n",
    ] {
        let (temp, output) = draft_of(source);
        checked(output);
        resolve_open_decision(temp.path());
        commit_project(temp.path());
        let report = checked(caac(temp.path()).arg("verify").output().unwrap());
        assert!(report.contains("PASS"), "{source}\n{report}");
    }
}

fn move_calculator_to_src(root: &Path) {
    fs::create_dir(root.join("src")).unwrap();
    git(root, &["mv", "calculator.py", "src/calculator.py"]);
}

fn drafted_output(root: &Path) -> String {
    let output = checked(project_init(root, &[]));
    fs::remove_file(root.join("CONTRACT.md")).unwrap();
    fs::remove_file(root.join("caac-evidence.example.json")).unwrap();
    output
}

const SRC_HINT: &str = "add src to pytest's pythonpath";

#[test]
fn src_hint_appears_only_for_a_src_directory_without_a_tracked_pythonpath() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    python_project(root);
    assert!(!drafted_output(root).contains("PYTHONPATH"));
    move_calculator_to_src(root);
    let output = drafted_output(root);
    assert!(
        output.contains("CAAC clears PYTHONPATH") && output.contains(SRC_HINT),
        "{output}"
    );

    fs::write(root.join("pytest.ini"), "[pytest]\npythonpath = src\n").unwrap();
    assert!(drafted_output(root).contains(SRC_HINT), "untracked setting");
    for (name, settings) in [
        ("pytest.ini", "[pytest]\npythonpath = src\n"),
        (".pytest.ini", "[pytest]\npythonpath=src\n"),
        ("pytest.toml", "[pytest]\npythonpath = [\"src\"]\n"),
        (
            "pyproject.toml",
            "[tool.pytest.ini_options]\npythonpath = [\"src\"]\n",
        ),
        ("tox.ini", "[pytest]\npythonpath = src\n"),
        ("setup.cfg", "[tool:pytest]\npythonpath = src\n"),
        (
            "pyproject.toml",
            "[tool.pytest.ini_options]\n\"pythonpath\" = [\"src\"]\n",
        ),
        (
            "pyproject.toml",
            "tool.pytest.ini_options.pythonpath = [\"src\"]\n",
        ),
    ] {
        fs::write(root.join(name), settings).unwrap();
        git(root, &["add", name]);
        let output = drafted_output(root);
        assert!(!output.contains("PYTHONPATH"), "{name}: {output}");
        git(root, &["rm", "-qf", name]);
    }
    for (name, settings) in [
        ("pytest.ini", "[pytest]\naddopts = -q\n"),
        (
            "pyproject.toml",
            "[tool.other]\nmypy_pythonpath = \"src\"\n",
        ),
    ] {
        fs::write(root.join(name), settings).unwrap();
        git(root, &["add", name]);
        let output = drafted_output(root);
        assert!(output.contains(SRC_HINT), "{name}: {output}");
        git(root, &["rm", "-qf", name]);
    }
}

#[test]
#[ignore = "put a python3 that imports pytest on PATH"]
fn real_pytest_needs_the_hinted_setting_for_a_src_layout() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("project");
    fs::create_dir(&root).unwrap();
    python_project(&root);
    move_calculator_to_src(&root);
    assert!(checked(project_init(&root, &[])).contains(SRC_HINT));
    resolve_open_decision(&root);
    commit_project(&root);
    let verify = || {
        caac(&root)
            .arg("verify")
            .env("TMPDIR", temp.path())
            .output()
            .unwrap()
    };
    let failed = verify();
    assert!(!failed.status.success(), "{failed:?}");
    let stdout = String::from_utf8_lossy(&failed.stdout);
    let results = stdout
        .lines()
        .find_map(|line| line.strip_prefix("Results: "))
        .map(Path::new)
        .unwrap();
    let log = fs::read_to_string(results.join("run/test.stdout")).unwrap();
    assert!(log.contains("ModuleNotFoundError"), "{log}");
    fs::write(root.join("pytest.ini"), "[pytest]\npythonpath = src\n").unwrap();
    commit_project(&root);
    checked(verify());
}

#[test]
fn draft_keeps_the_choice_of_the_earlier_rules_before_a_unittest_class() {
    let earlier =
        "from unittest import TestCase\n\nclass Cases(TestCase):\n    def test_new(self): pass\n\n";
    for later in [
        "def test_old(): pass\n",
        "class TestPlain:\n    def test_old(self): pass\n",
    ] {
        assert_drafts(&format!("{earlier}{later}"), "test_old");
    }
}

#[test]
fn draft_skips_a_disabled_class_and_keeps_its_lineage() {
    let base = "from unittest import TestCase\n\nclass Base(TestCase):\n    __test__ = False\n    def test_base(self): pass\n\n";
    assert_refuses(base, &["class `Base`", "sets `__test__ = False`"]);
    assert_drafts(
        &format!("{base}class Cases(Base):\n    __test__ = True\n    def test_real(self): pass\n"),
        "test_real",
    );
    assert_drafts(
        "class TestPlain:\n    __test__ = False\n    def test_old(self): pass\n",
        "test_old",
    );
}

#[test]
fn draft_refuses_a_class_name_that_the_file_deletes_or_replaces() {
    let import = "from unittest import TestCase\n";
    let class = "class Cases(TestCase):\n    def test_a(self): pass\n";
    for source in [
        format!("{import}{class}del Cases\n"),
        format!("{import}{class}Cases = None\n"),
        format!("{import}{class}Cases, other = None, None\n"),
        format!("{import}{class}def Cases(): pass\n"),
        format!("{import}{class}from helpers import Cases\n"),
    ] {
        assert_refuses(&source, &["class `Cases`", "deletes or replaces"]);
    }
    assert_refuses(
        &format!("{import}del TestCase\n{class}"),
        &["class `Cases`", "deletes the name `TestCase`"],
    );
    assert_drafts(&format!("{import}{class}Cases: type\n"), "test_a");
}

#[test]
fn draft_refuses_a_class_or_a_base_name_from_conditional_code() {
    let class = "class Cases(TestCase):\n    def test_a(self): pass\n";
    assert_refuses(
        "from unittest import TestCase\nif False:\n    class Cases(TestCase):\n        def test_a(self): pass\n",
        &["class `Cases`", "the class is in conditional code"],
    );
    for source in [
        format!("if False:\n    from unittest import TestCase\n{class}"),
        format!("try:\n    from unittest import TestCase\nexcept ImportError:\n    pass\n{class}"),
    ] {
        assert_refuses(
            &source,
            &[
                "class `Cases`",
                "conditional code binds the name `TestCase`",
            ],
        );
    }
}

#[test]
fn src_hint_gives_the_ini_form_and_the_toml_form() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    python_project(root);
    move_calculator_to_src(root);
    let output = drafted_output(root);
    for text in [
        "the settings file that pytest already uses",
        "INI files:  pythonpath = src\n",
        "TOML files: pythonpath = [\"src\"]\n",
    ] {
        assert!(output.contains(text), "{output}");
    }
    assert!(!output.contains("replaces"), "{output}");
}
