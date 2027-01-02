#[path = "support/batch_basis.rs"]
mod batch_basis;

use batch_basis::fixture_command;

#[path = "support/command_basis.rs"]
mod command_basis;

use command_basis::{BINDING, Fixture, SOURCE};
use serde_json::{Value, json};
use std::{fs, path::Path, process::Output};

fn fixture_git(root: &Path, args: &[&str]) {
    expect_exit(
        &fixture_command("git")
            .current_dir(root)
            .args(args)
            .output()
            .unwrap(),
        0,
    );
}

fn commit(root: &Path) {
    fixture_git(root, &["add", "."]);
    fixture_git(
        root,
        &[
            "-c",
            "user.name=Evidence Test",
            "-c",
            "user.email=evidence@example.invalid",
            "-c",
            "core.hooksPath=.git/no-hooks",
            "commit",
            "--no-gpg-sign",
            "-qm",
            "Pin test inputs",
        ],
    );
}

fn control(file: &str, find: &str, replace: &str) -> Value {
    json!({"file": file, "find": find, "replace": replace})
}

fn write_json(path: &Path, value: &Value) {
    fs::write(path, serde_json::to_vec(value).unwrap()).unwrap();
}

fn read_json(path: &Path) -> Value {
    serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
}

fn bind(fixture: &Fixture, control: Value) {
    let mut binding = fixture.binding.clone();
    binding["negative_control"] = control;
    write_json(&fixture.root.join(BINDING), &binding);
}

fn expect_exit(output: &Output, exit: i32) {
    assert_eq!(output.status.code(), Some(exit), "{output:?}");
}

fn report(output: Output, exit: i32) -> Value {
    expect_exit(&output, exit);
    serde_json::from_slice(&output.stdout).unwrap_or_else(|_| panic!("{output:?}"))
}

fn isolated(fixture: &Fixture, action: &str, out: &Path) -> Output {
    fixture
        .caac()
        .args(["evidence", action, BINDING, "--zero-trust", "--out"])
        .arg(out)
        .output()
        .unwrap()
}

#[cfg(unix)]
#[test]
fn signal_terminated_control_does_not_establish_a_regression() {
    let temporary = tempfile::tempdir().unwrap();
    let fixture = Fixture::new(temporary.path());
    fs::write(
        fixture.root.join("test_case.py"),
        r#"import os
import signal
from calculator import total

if total(19, 23) != 42:
    os.kill(os.getpid(), signal.SIGKILL)
print('CAAC_OBSERVATION {"status":"ok","total":42}')
"#,
    )
    .unwrap();
    bind(
        &fixture,
        control(SOURCE, "return left + right", "return left - right"),
    );
    let out = temporary.path().join("run");
    let run = fixture.evidence("run", &out);
    expect_exit(&run, 2);
    let message = String::from_utf8_lossy(&run.stderr);
    assert!(
        message.contains("did not complete the bound test"),
        "{run:?}"
    );
    assert!(
        message.contains("terminated without an exit code"),
        "{run:?}"
    );
    assert!(!out.join("receipt.json").exists());
}

#[test]
fn python_detects_the_mutation_and_replays_it_without_touching_the_checkout() {
    let temp = tempfile::tempdir().unwrap();
    let fixture = Fixture::new(temp.path());
    let source = fixture.root.join(SOURCE);
    let original = fs::read_to_string(&source).unwrap();
    let test_file = fixture.root.join("test_case.py");
    let test = fs::read_to_string(&test_file).unwrap().replace(
        "total(19, 23)",
        "42 if Path(sys.argv[2]).parent.joinpath('ignore-change').exists() else total(19, 23)",
    );
    fs::write(&test_file, &test).unwrap();
    bind(
        &fixture,
        control(SOURCE, "return left + right", "return left - right"),
    );
    commit(&fixture.root);

    let out = temp.path().join("run");
    let run = report(isolated(&fixture, "run", &out), 0);
    assert_eq!(run["result"], "passed");
    assert_eq!(run["negative_control"]["status"], "detected-regression");
    assert_eq!(run["negative_control"]["exit_status"], 0);
    assert_eq!(
        run["negative_control"]["observation"]["actual"]["total"],
        -4
    );
    let changed = original.replace("return left + right", "return left - right");
    assert_eq!(
        run["negative_control"]["mutated_sha256"],
        caac::candidate::digest(changed.as_bytes())
    );
    let receipt = out.join("receipt.json");
    let saved = fs::read(&receipt).unwrap();
    let saved_json = read_json(&receipt);
    assert_eq!(saved_json["negative_control"], run["negative_control"]);
    let logs = out.join("negative-control");
    for kind in ["stdout", "stderr"] {
        assert_eq!(
            run["negative_control"][format!("{kind}_sha256")],
            batch_basis::digest(&logs.join(format!("test.{kind}")))
        );
    }
    let checked = report(fixture.evidence("check", &out), 0);
    assert_eq!(checked["verification_mode"], "receipt-only");
    let replayed = report(isolated(&fixture, "check", &out), 0);
    assert_eq!(replayed["reverified"], true);

    fs::write(temp.path().join("ignore-change"), "").unwrap();
    let replayed = report(isolated(&fixture, "check", &out), 1);
    assert_eq!(replayed["code"], "false-green-test");
    assert_eq!(replayed["verdict"], "blocked");
    assert_eq!(replayed["reverified"], false);
    assert_eq!(replayed["negative_control"]["status"], "false-green-test");
    assert_eq!(fs::read(&receipt).unwrap(), saved);
    assert_eq!(fs::read_to_string(&source).unwrap(), original);
    assert_eq!(fs::read_to_string(&test_file).unwrap(), test);
    assert!(!fixture.root.join("private-marker").exists());
    let status = fixture_command("git")
        .current_dir(&fixture.root)
        .args(["status", "--porcelain", "--untracked-files=all"])
        .output()
        .unwrap();
    expect_exit(&status, 0);
    assert!(status.stdout.is_empty(), "{status:?}");

    let mut forged_digest = saved_json.clone();
    forged_digest["negative_control"]["mutated_sha256"] = json!("f".repeat(64));
    write_json(&receipt, &forged_digest);
    let invalid = fixture.evidence("check", &out);
    expect_exit(&invalid, 2);
    assert!(String::from_utf8_lossy(&invalid.stderr).contains("digest does not match"));

    let mut forged = saved_json;
    forged.as_object_mut().unwrap().remove("negative_control");
    write_json(&receipt, &forged);
    expect_exit(&fixture.evidence("check", &out), 2);
    forged["binding"]
        .as_object_mut()
        .unwrap()
        .remove("negative_control");
    write_json(&receipt, &forged);
    expect_exit(&fixture.evidence("check", &out), 2);

    fs::write(&receipt, saved).unwrap();
    fs::write(logs.join("test.stdout"), "changed log").unwrap();
    expect_exit(&fixture.evidence("check", &out), 2);
}

#[test]
fn hardcoded_python_observation_blocks_the_run_check_and_gate() {
    let temp = tempfile::tempdir().unwrap();
    let fixture = Fixture::new(temp.path());
    let test_file = fixture.root.join("test_case.py");
    let real_test = fs::read_to_string(&test_file).unwrap();
    let fake = real_test
        .replace("from calculator import total", "")
        .replace("total(19, 23)", "42");
    fs::write(&test_file, &fake).unwrap();
    bind(
        &fixture,
        control(SOURCE, "return left + right", "return left - right"),
    );

    let out = temp.path().join("false-green");
    for output in [
        fixture.evidence("run", &out),
        fixture.evidence("check", &out),
    ] {
        let blocked = report(output, 1);
        assert_eq!(blocked["code"], "false-green-test");
        assert_eq!(blocked["result"], "failed");
        assert_eq!(blocked["negative_control"]["status"], "false-green-test");
    }
    let manifest = temp.path().join("manifest.json");
    fixture.write_authority(&out, &manifest, &temp.path().join("request.json"));
    let gate = fixture
        .caac()
        .args(["gate", "check", "--manifest"])
        .arg(&manifest)
        .arg("--evidence-run")
        .arg(&out)
        .output()
        .unwrap();
    let gate = report(gate, 1);
    assert_eq!(gate["execution_evidence"]["status"], "blocked");

    fs::write(&test_file, fake.replace("\"total\": 42", "\"total\": 99")).unwrap();
    let failed_out = temp.path().join("baseline-failed");
    let baseline = report(fixture.evidence("run", &failed_out), 1);
    assert!(baseline.get("negative_control").is_none());
    assert!(!failed_out.join("negative-control").exists());
    assert_eq!(
        report(fixture.evidence("check", &failed_out), 1)["result"],
        "failed"
    );
}

#[test]
fn cargo_batch_test_detects_the_changed_division() {
    let temp = tempfile::tempdir().unwrap();
    let (root, _, _) = batch_basis::start(temp.path());
    let binding_path = root.join(batch_basis::BINDING);
    let mut binding = read_json(&binding_path);
    for flag in [true, false] {
        let mut invalid = binding.clone();
        invalid["require_test_failure"] = json!(flag);
        write_json(&binding_path, &invalid);
        let output = batch_basis::evidence("run", &root, &temp.path().join("invalid"));
        expect_exit(&output, 2);
        assert!(String::from_utf8_lossy(&output.stderr).contains("only with target command"));
    }
    binding["negative_control"] = control(
        "src/batch.rs",
        "ItemResult::Ok(numerator / denominator)",
        "ItemResult::Ok(numerator / denominator + 1)",
    );
    write_json(&binding_path, &binding);
    commit(&root);

    let out = temp.path().join("controlled-batch");
    let run = fixture_command(env!("CARGO_BIN_EXE_caac"))
        .current_dir(&root)
        .args([
            "evidence",
            "run",
            batch_basis::BINDING,
            "--zero-trust",
            "--out",
        ])
        .arg(&out)
        .output()
        .unwrap();
    let run = report(run, 0);
    assert_eq!(run["clause"], "BATCH-006");
    assert_eq!(run["negative_control"]["status"], "detected-regression");
    assert_eq!(run["negative_control"]["exit_status"], 101);
    let mutant_stdout = fs::read_to_string(out.join("negative-control/test.stdout")).unwrap();
    assert!(
        mutant_stdout.contains("test batch_006_continues_after_zero_divisor ... FAILED"),
        "{mutant_stdout}"
    );
    assert_eq!(
        report(batch_basis::evidence("check", &root, &out), 0)["result"],
        "passed"
    );
}

#[test]
fn invalid_mutations_are_rejected_before_the_baseline_runs() {
    let temp = tempfile::tempdir().unwrap();
    let fixture = Fixture::new(temp.path());
    let test_file = fixture.root.join("test_case.py");
    let mut test = fs::read_to_string(&test_file).unwrap();
    test.push_str("Path(sys.argv[2]).parent.joinpath('started').touch()\n");
    fs::write(test_file, test).unwrap();
    fs::write(fixture.root.join("overlap.txt"), "aaa").unwrap();
    fs::write(fixture.root.join("invalid-utf8"), [0xff]).unwrap();
    let mut cases = vec![
        (control(SOURCE, "no match", "x"), "exactly once"),
        (control(SOURCE, "\n", " "), "exactly once"),
        (control("overlap.txt", "aa", "b"), "exactly once"),
        (control(SOURCE, "", "x"), "nonempty"),
        (control(SOURCE, "left", "left"), "different replacement"),
        (
            control("../calculator.py", "left", "right"),
            "repository-relative",
        ),
        (
            control("missing.py", "left", "right"),
            "regular captured file",
        ),
        (control("invalid-utf8", "left", "right"), "UTF-8"),
        (
            json!({"file": SOURCE, "find":"left","replace":"right","extra":1}),
            "unknown field",
        ),
    ];
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(SOURCE, fixture.root.join("alias.py")).unwrap();
        cases.push((
            control("alias.py", "left", "right"),
            "regular captured file",
        ));
    }
    let out = temp.path().join("must-not-exist");
    for (control, expected) in cases {
        bind(&fixture, control);
        let output = fixture.evidence("run", &out);
        expect_exit(&output, 2);
        assert!(
            String::from_utf8_lossy(&output.stderr).contains(expected),
            "{output:?}"
        );
        assert!(!out.exists());
        assert!(!temp.path().join("started").exists());
    }
}

fn controlled(directory: &Path, mut binding: Value, test: &str) -> Fixture {
    binding["negative_control"] = control(SOURCE, "left + right", "left - right");
    let fixture = Fixture::with_protection(directory, binding);
    fs::write(fixture.root.join("test_case.py"), test).unwrap();
    fixture
}

fn expect_unproven(fixture: &Fixture, out: &Path) {
    let output = fixture.evidence("run", out);
    expect_exit(&output, 2);
    let message = String::from_utf8_lossy(&output.stderr);
    for remedy in [
        "observation",
        "CAAC_TEST_FAILED",
        "require_test_failure: false",
    ] {
        assert!(message.contains(remedy), "{message}");
    }
    assert!(!out.join("receipt.json").exists());
}

#[test]
fn exit_one_requires_proof_unless_the_binding_explicitly_opts_out() {
    for (binding, changed, detected) in [
        (json!({}), "pass", false),
        (json!({"require_test_failure":true}), "pass", false),
        (json!({"require_test_failure":false}), "pass", true),
        (json!({}), "print('CAAC_TEST_FAILED')", true),
        (
            json!({"require_test_failure":true}),
            "print('CAAC_TEST_FAILED')",
            true,
        ),
        (
            json!({}),
            "print('CAAC_TEST_FAILED\\nCAAC_TEST_FAILED')",
            false,
        ),
        (
            json!({"require_test_failure":true}),
            "print('CAAC_TEST_FAILED'); exit(2)",
            false,
        ),
        (json!({"observation":"json"}), "pass", false),
        (
            json!({"observation":"json"}),
            "print('CAAC_OBSERVATION {')",
            false,
        ),
        (
            json!({"observation":"json"}),
            "print('CAAC_OBSERVATION 0'); print('CAAC_OBSERVATION 1')",
            false,
        ),
        (json!({"observation":"json"}), "print(correct)", false),
        (
            json!({"observation":"json"}),
            "print('CAAC_OBSERVATION 0')",
            true,
        ),
        (
            json!({"observation":"json","require_test_failure":true}),
            "print('CAAC_OBSERVATION 0')",
            false,
        ),
    ] {
        let temp = tempfile::tempdir().unwrap();
        let test = format!(
            r#"from calculator import total
correct = 'CAAC_OBSERVATION {{"status":"ok","total":42}}'
if total(19, 23) != 42:
    {changed}
    raise SystemExit(1)
print(correct)
"#
        );
        let fixture = controlled(temp.path(), binding.clone(), &test);
        let out = temp.path().join("run");
        if !detected {
            expect_unproven(&fixture, &out);
            continue;
        }
        let run = report(fixture.evidence("run", &out), 0);
        let receipt = read_json(&out.join("receipt.json"));
        assert_eq!(
            receipt["binding"].get("require_test_failure"),
            binding.get("require_test_failure")
        );
        assert_eq!(run["negative_control"], receipt["negative_control"]);
        assert_eq!(run["negative_control"]["status"], "detected-regression");
        let checked = report(fixture.evidence("check", &out), 0);
        assert_eq!(checked["negative_control"], run["negative_control"]);
        if binding["require_test_failure"] == false {
            assert_eq!(run["negative_control"]["test_failure_checked"], false);
            commit(&fixture.root);
            let verify = fixture
                .caac()
                .args(["verify", BINDING])
                .env("TMPDIR", temp.path())
                .output()
                .unwrap();
            expect_exit(&verify, 0);
            let text = String::from_utf8(verify.stdout).unwrap();
            let warning = "CAAC did not check for a test failure";
            assert!(text.contains(warning), "{text}");
            let map = text
                .lines()
                .find_map(|line| line.strip_prefix("Map: "))
                .unwrap();
            assert!(fs::read_to_string(map).unwrap().contains(warning));
            let mut edited = receipt;
            edited["negative_control"]
                .as_object_mut()
                .unwrap()
                .remove("test_failure_checked");
            write_json(&out.join("receipt.json"), &edited);
            expect_exit(&fixture.evidence("check", &out), 2);
        }
    }
}

#[test]
fn check_rejects_an_old_unproven_receipt_even_when_log_digests_match() {
    let temp = tempfile::tempdir().unwrap();
    let fixture = controlled(
        temp.path(),
        json!({}),
        "from calculator import total\nif total(19, 23) != 42:\n    print('CAAC_TEST_FAILED')\n    raise SystemExit(1)\n",
    );
    commit(&fixture.root);
    let out = temp.path().join("run");
    report(fixture.evidence("run", &out), 0);
    let receipt = out.join("receipt.json");
    let mut old = read_json(&receipt);
    let stdout = out.join("negative-control/test.stdout");
    fs::write(&stdout, "ImportError\n").unwrap();
    old["negative_control"]["stdout_sha256"] = json!(batch_basis::digest(&stdout));
    write_json(&receipt, &old);
    for check in [
        fixture.evidence("check", &out),
        isolated(&fixture, "check", &out),
    ] {
        expect_exit(&check, 2);
        let error = String::from_utf8_lossy(&check.stderr);
        assert!(error.contains("Run the evidence again"), "{error}");
    }
}

fn pytest_output(blocks: &str, summary: &str) -> String {
    format!(
        "=================================== FAILURES ===================================\n{blocks}=========================== short test summary info ============================\n{summary}"
    )
}

fn pytest_title(title: &str) -> String {
    format!("___________________________________ {title} ___________________________________\n")
}

fn pytest_short_proof(test: &str) -> String {
    format!(
        "{}test_case.py:2: in {test}\nE   AssertionError\n",
        pytest_title(test)
    )
}

fn pytest_failure_output(summary: &str) -> String {
    pytest_output(&pytest_short_proof("test_a"), summary)
}

fn pytest_long_block(title: &str, frames: &[&str]) -> String {
    let mut block = pytest_title(title);
    for (index, frame) in frames.iter().enumerate() {
        if index > 0 {
            block.push_str("_ _ _ _ _ _ _ _\n");
        }
        block.push_str("    def ");
        block.push_str(frame);
        block.push_str(":\n>       raise AssertionError\nE   AssertionError\n");
    }
    block
}

fn pytest_short_block(title: &str, frames: &[&str]) -> String {
    let mut block = pytest_title(title);
    for (line, frame) in frames.iter().enumerate() {
        block.push_str(&format!("test_case.py:{}: in {frame}\n", line + 1));
    }
    block.push_str("E   AssertionError\n");
    block
}

fn pytest_long_chain() -> String {
    format!(
        "{}    def test_chain():\n>       try: inner()\n\ntest_case.py:9:\n_ _ _ _ _ _ _ _\n\n>   def inner(): raise ValueError()\nE   ValueError\n\nThe above exception was the direct cause of the following exception:\n\n    def test_chain():\n        try: inner()\n>       except ValueError as e: raise RuntimeError() from e\nE   RuntimeError\n",
        pytest_title("test_chain")
    )
}

fn pytest_short_chain() -> String {
    format!(
        "{}test_case.py:9: in test_chain\ntest_case.py:7: in inner\nE   ValueError\n\nThe above exception was the direct cause of the following exception:\ntest_case.py:10: in test_chain\nE   RuntimeError\n",
        pytest_title("test_chain")
    )
}

fn pytest_long_decorated() -> String {
    format!(
        "{}    @deco\n>   def test_wrapped(): assert 0\nE   assert 0\n",
        pytest_title("test_wrapped")
    )
}

fn pytest_exception_group_block(title: &str, frame: &str, nested_frame: Option<&str>) -> String {
    let mut block = format!(
        "{}  + Exception Group Traceback (most recent call last):\n  |   File \"test_case.py\", line 2, in {frame}\n  |     raise ExceptionGroup('eg', [ValueError('v')])\n  | ExceptionGroup: eg (1 sub-exception)\n  +-+---------------- 1 ----------------\n",
        pytest_title(title)
    );
    if let Some(nested_frame) = nested_frame {
        block.push_str(&format!(
            "    |   File \"x.py\", line 1, in {nested_frame}\n    |     raise ValueError('v')\n"
        ));
    }
    block.push_str("    | ValueError: v\n");
    block
}

#[test]
fn pytest_checks_only_the_last_summary_and_requires_exit_one_without_errors() {
    for (exit, output, detected) in [
        (1, "1 failed in 0.01s".to_string(), false),
        (
            1,
            pytest_failure_output("\x1b[31m1 failed\x1b[0m, 2 subtests passed in 0.01s"),
            true,
        ),
        (
            1,
            pytest_failure_output("1 failed, 2 subtests passed, 1 error in 0.01s"),
            false,
        ),
        (
            1,
            pytest_output(
                &format!("{}[XPASS(strict)] bug\n", pytest_title("test_xp")),
                "1 failed in 0.01s",
            ),
            false,
        ),
        (
            1,
            pytest_output(
                &format!("{}Unexpected success\n", pytest_title("U.test_unexp")),
                "1 failed in 0.01s",
            ),
            false,
        ),
        (
            1,
            pytest_output(
                &format!(
                    "{}[XPASS(strict)] bug\n{}",
                    pytest_title("test_xp"),
                    pytest_short_proof("test_b")
                ),
                "2 failed in 0.01s",
            ),
            true,
        ),
        (
            1,
            pytest_failure_output("==== 2 failed, 1 passed, 1 warning in 0.01s ===="),
            true,
        ),
        (
            1,
            pytest_failure_output("1 failed, 1 error in 0.01s"),
            false,
        ),
        (
            1,
            pytest_failure_output("1 failed, 2 errors in 0.01s"),
            false,
        ),
        (1, pytest_failure_output("1 error in 0.01s"), false),
        (1, pytest_failure_output("1 skipped in 0.01s"), false),
        (1, pytest_failure_output("0 failed in 0.01s"), false),
        (2, pytest_failure_output("1 failed in 0.01s"), false),
        (
            2,
            pytest_failure_output("1 error during collection in 0.01s"),
            false,
        ),
        (5, pytest_failure_output("no tests ran in 0.01s"), false),
        (1, "ImportError".to_string(), false),
    ] {
        let temp = tempfile::tempdir().unwrap();
        let fixture = controlled(
            temp.path(),
            json!({"command":["python3", "-m", "pytest", "-q", "test_case.py"]}),
            "",
        );
        let output = json!(output);
        let stub = format!(
            r#"from calculator import total
if total(19, 23) != 42:
    print('1 failed in 0.01s')
    print({output})
    raise SystemExit({exit})
print('1 passed in 0.01s')
"#
        );
        fs::write(fixture.root.join("pytest.py"), stub).unwrap();
        let out = temp.path().join("run");
        if detected {
            report(fixture.evidence("run", &out), 0);
            report(fixture.evidence("check", &out), 0);
        } else {
            expect_unproven(&fixture, &out);
        }
    }
}

#[test]
fn pytest_requires_the_traceback_to_reach_the_test_function() {
    for (blocks, detected) in [
        (pytest_long_block("S.test_a", &["setUp(self)"]), false),
        (pytest_long_block("T.test_a", &["tearDown(self)"]), false),
        (pytest_long_block("C.test_a", &["bad(self)"]), false),
        (
            pytest_long_block("S.test_a", &["setUp(self)", "test_a(self)"]),
            false,
        ),
        (pytest_long_chain(), true),
        (pytest_long_decorated(), true),
        (
            format!(
                "{}    @pytest.mark.parametrize('code', ['''\n        def helper():\n            pass\n    '''])\n    def test_a(code):\n>       assert False\nE   assert False\n",
                pytest_title("test_a")
            ),
            true,
        ),
        (
            format!(
                "{}    \t\t@decorate('''\n    def helper():\n    \t\t''')\n    \t\tdef test_a(self):\n>   \t\t\tassert False\nE   assert False\n",
                pytest_title("C.test_a")
            ),
            true,
        ),
        (
            format!(
                "{}result = 'start\ndef test_a():\nend'\n\n    def cleanup(self, result):\n>       raise RuntimeError()\nE   RuntimeError\n",
                pytest_title("C.test_a")
            ),
            false,
        ),
        (
            pytest_long_block("test_param[a.b c[d]]", &["test_param(v)"]),
            true,
        ),
        (pytest_short_block("S.test_a", &["setUp"]), false),
        (pytest_short_block("T.test_a", &["tearDown"]), false),
        (pytest_short_block("C.test_a", &["bad"]), false),
        (
            format!(
                "{}test_case.py:3: in <lambda>\n    def test_a(self): self.addCleanup(lambda: 1/0)\nE   ZeroDivisionError\n",
                pytest_title("C.test_a")
            ),
            false,
        ),
        (pytest_short_block("S.test_a", &["setUp", "test_a"]), false),
        (pytest_short_chain(), true),
        (pytest_short_block("test_wrapped", &["test_wrapped"]), true),
        (
            pytest_short_block("test_param[a.b c[d]]", &["test_param"]),
            true,
        ),
        (
            format!(
                "{}        def test_a(self):\n            text = '''\n    four spaces\n    '''\n>           assert False\nE   assert False\n",
                pytest_title("TestCase.test_a")
            ),
            true,
        ),
        (pytest_long_block("test_a", &["test_a[T]()"]), true),
        (pytest_long_block("test_a", &["test_a ()"]), true),
        (pytest_exception_group_block("test_a", "test_a", None), true),
        (
            format!(
                "{}        def setUp(self):\n            text = '''\n    four spaces\n    '''\n>           calculator.test_a()\nE   RuntimeError\n_ _ _ _ _ _ _ _\n    def test_a():\n>       raise RuntimeError()\nE   RuntimeError\n",
                pytest_title("C.test_a")
            ),
            false,
        ),
        (
            pytest_exception_group_block("C.test_a", "setUp", Some("test_a")),
            false,
        ),
        (
            pytest_exception_group_block("C.test_a", "cleanup", Some("test_a")),
            false,
        ),
        (
            format!(
                "{}Traceback (most recent call last):\n  File \"test_case.py\", line 5, in test_a\n    try: raise ValueError('a\\n=== sep ===\\nb')\nValueError: a\n=== sep ===\nb\n\nThe above exception was the direct cause of the following exception:\n\nTraceback (most recent call last):\n  File \"test_case.py\", line 9, in tearDown\n    raise RuntimeError('td') from self.saved\nRuntimeError: td\n",
                pytest_title("C.test_a")
            ),
            false,
        ),
        (
            format!(
                "{}[XPASS(strict)] bug\n----------------------------- Captured stdout call -----------------------------\n=== Report ===\n{}",
                pytest_title("test_xp"),
                pytest_short_proof("test_a")
            ),
            true,
        ),
        (
            format!(
                "{}[XPASS(strict)] bug\n----------------------------- Captured stdout call -----------------------------\n=========================== short test summary info ============================\n{}",
                pytest_title("test_xp"),
                pytest_short_proof("test_a")
            ),
            true,
        ),
        (
            format!(
                "{}test_case.py:2: in test_a\nE   AssertionError\n----------------------------- Captured stdout call -----------------------------\n=================================== FAILURES ===================================\n",
                pytest_title("test_a")
            ),
            true,
        ),
        (
            format!(
                "{}    def setUp(self):\n>       raise RuntimeError()\nE   RuntimeError\n=================================== XFAILURES ===================================\n{}",
                pytest_title("C.test_a"),
                pytest_short_proof("test_a")
            ),
            false,
        ),
    ] {
        let temp = tempfile::tempdir().unwrap();
        let fixture = controlled(
            temp.path(),
            json!({"command":["python3", "-m", "pytest", "-q", "test_case.py"]}),
            "",
        );
        let output = json!(pytest_output(&blocks, "1 failed in 0.01s"));
        let stub = format!(
            r#"from calculator import total
if total(19, 23) != 42:
    print({output})
    raise SystemExit(1)
print('1 passed in 0.01s')
"#
        );
        fs::write(fixture.root.join("pytest.py"), stub).unwrap();
        let out = temp.path().join("run");
        if detected {
            report(fixture.evidence("run", &out), 0);
            report(fixture.evidence("check", &out), 0);
        } else {
            expect_unproven(&fixture, &out);
        }
    }
}

#[test]
fn pytest_accepts_a_failures_section_that_reaches_the_count_line() {
    let temp = tempfile::tempdir().unwrap();
    let fixture = controlled(
        temp.path(),
        json!({"command":["python3", "-m", "pytest", "-q", "test_case.py"]}),
        "",
    );
    let output = json!(format!(
        "=================================== FAILURES ===================================\n{}1 failed in 0.01s",
        pytest_short_proof("test_a")
    ));
    let stub = format!(
        r#"from calculator import total
if total(19, 23) != 42:
    print({output})
    raise SystemExit(1)
print('1 passed in 0.01s')
"#
    );
    fs::write(fixture.root.join("pytest.py"), stub).unwrap();
    let out = temp.path().join("run");
    report(fixture.evidence("run", &out), 0);
    report(fixture.evidence("check", &out), 0);
}

#[test]
fn a_readable_python_baseline_with_no_pass_is_rejected_even_without_a_control() {
    for (module, script) in [
        (
            "pytest",
            "print('1 passed in 0.01s')\nprint('1 skipped in 0.01s')",
        ),
        ("pytest", "print('no tests ran in 0.01s')"),
        (
            "unittest",
            r#"import unittest
class Case(unittest.TestCase):
    @unittest.skip("skip")
    def test_skip(self): pass
    @unittest.expectedFailure
    def test_expected(self): self.fail()
"#,
        ),
    ] {
        let temp = tempfile::tempdir().unwrap();
        let fixture = Fixture::with_protection(
            temp.path(),
            json!({"command":["python3", "-m", module, "test_case"]}),
        );
        let file = if module == "pytest" {
            "pytest.py"
        } else {
            "test_case.py"
        };
        fs::write(fixture.root.join(file), script).unwrap();
        let out = temp.path().join("run");
        let run = report(fixture.evidence("run", &out), 2);
        assert!(
            run["reason"]
                .as_str()
                .unwrap()
                .contains("at least one passed test")
        );
        let receipt = out.join("receipt.json");
        let mut old = read_json(&receipt);
        old["result"] = json!("passed");
        old["reason"] = Value::Null;
        write_json(&receipt, &old);
        let check = fixture.evidence("check", &out);
        expect_exit(&check, 2);
        assert!(String::from_utf8_lossy(&check.stderr).contains("Run the evidence again"));
    }
}

#[test]
fn unittest_distinguishes_test_failures_and_exceptions_from_loader_and_fixture_errors() {
    for (changed, expected) in [
        ("raise ImportError('missing dependency')", 2),
        ("def load_tests(*args): raise RuntimeError()", 2),
        ("def setUpModule(): raise RuntimeError()", 2),
        ("Case.setUpClass = classmethod(lambda cls: 1 / 0)", 2),
        ("def tearDownModule(): raise RuntimeError()", 2),
        ("Case.tearDownClass = classmethod(lambda cls: 1 / 0)", 2),
        ("Case.setUp = lambda self: 1 / 0", 2),
        ("Case.tearDown = lambda self: 1 / 0", 2),
        (
            "Case.setUp = lambda self: self.addCleanup(lambda: 1 / 0)",
            2,
        ),
        ("Case.addClassCleanup(lambda: 1 / 0)", 2),
        ("unittest.addModuleCleanup(lambda: 1 / 0)", 2),
        (
            "Case.test_total = unittest.expectedFailure(Case.test_total)",
            2,
        ),
        ("Case.test_total = lambda self: 1 / 0", 2),
        (
            "Case.test_total = unittest.skip('skip')(Case.test_total)",
            1,
        ),
        ("del Case.test_total", 2),
        (
            "def test_total(self): self.fail('_FailedTest')\n    Case.test_total = test_total",
            0,
        ),
        (
            "def test_total(self): 1 / 0\n    Case.test_total = test_total",
            0,
        ),
    ] {
        let temp = tempfile::tempdir().unwrap();
        let test = format!(
            "import unittest\nfrom calculator import total\nclass Case(unittest.TestCase):\n    def test_total(self): pass\nif total(19, 23) != 42:\n    {changed}\n"
        );
        let fixture = controlled(
            temp.path(),
            json!({"command":["python3", "-B", "-munittest", "test_case"]}),
            &test,
        );
        let out = temp.path().join("run");
        let output = fixture.evidence("run", &out);
        if changed == "del Case.test_total" && output.status.code() == Some(1) {
            assert_eq!(report(output, 1)["code"], "false-green-test");
            continue;
        }
        expect_exit(&output, expected);
        if expected == 2 {
            assert!(!out.join("receipt.json").exists());
        } else {
            report(fixture.evidence("check", &out), expected);
        }
    }
}

#[test]
fn unittest_requires_the_method_in_the_final_traceback_outside_setup_and_teardown() {
    for changed in [
        "def test_case(): raise ImportError()\n    test_case()",
        "calculator.test_case()",
        "Case.setUp = setUp",
        "Case.tearDown = tearDown",
        "Case.asyncSetUp = asyncSetUp",
        "Case.asyncTearDown = asyncTearDown",
        "Case.tearDown = chained",
        r#"print('ERROR: sample (ctx)\nTraceback (most recent call last):\n  File "x.py", line 1, in sample', file=sys.stderr)
    Case.setUp = setUp"#,
    ] {
        let temp = tempfile::tempdir().unwrap();
        let test = format!(
            r#"import calculator, sys, unittest

def setUp(self): calculator.test_total()
def tearDown(self): calculator.test_total()
async def asyncSetUp(self): calculator.test_total()
async def asyncTearDown(self): calculator.test_total()
def chained(self): raise RuntimeError() from self.saved

class Case(unittest.IsolatedAsyncioTestCase):
    def test_total(self):
        try:
            raise ValueError()
        except ValueError as exc:
            self.saved = exc

if calculator.total(19, 23) != 42:
    {changed}
"#
        );
        let fixture = controlled(
            temp.path(),
            json!({"command":["python3","-B","-m","unittest","test_case"]}),
            &test,
        );
        fs::write(
            fixture.root.join(SOURCE),
            "def total(left, right): return left + right\n\
             def test_case(): raise ImportError()\n\
             def test_total(): raise RuntimeError()\n",
        )
        .unwrap();
        expect_unproven(&fixture, &temp.path().join("run"));
    }
}

#[test]
fn unittest_accepts_failures_inside_decorated_methods() {
    for decorator in [
        "@patch('calculator.total', wraps=calculator.total)",
        "@decorated",
    ] {
        let temp = tempfile::tempdir().unwrap();
        let test = format!(
            r#"import calculator, unittest
from functools import wraps
from unittest.mock import patch

def decorated(fn):
    @wraps(fn)
    def wrapper(self):
        fn(self)
    return wrapper

class Case(unittest.TestCase):
    {decorator}
    def test_total(self, mock=None):
        self.assertEqual(calculator.total(19, 23), 42)
"#
        );
        let fixture = controlled(
            temp.path(),
            json!({"command":["python3","-B","-m","unittest","test_case"]}),
            &test,
        );
        let out = temp.path().join("run");
        report(fixture.evidence("run", &out), 0);
        report(fixture.evidence("check", &out), 0);
    }
}

#[test]
#[ignore = "requires pytest installed for python3"]
fn real_pytest_distinguishes_setup_errors_from_test_body_failures() {
    for (test, expected) in [
        (
            r#"import unittest
from calculator import total

class Case(unittest.TestCase):
    def setUp(self):
        if total(19, 23) != 42:
            raise RuntimeError("setup")
    def test_total(self): pass
"#,
            2,
        ),
        (
            r#"import unittest
from calculator import total

class Case(unittest.TestCase):
    def test_total(self):
        self.assertEqual(total(19, 23), 42)
"#,
            0,
        ),
    ] {
        let temp = tempfile::tempdir().unwrap();
        let fixture = controlled(
            temp.path(),
            json!({"command":["python3", "-m", "pytest", "-q", "test_case.py"]}),
            test,
        );
        let out = temp.path().join("run");
        expect_exit(&fixture.evidence("run", &out), expected);
        if expected == 2 {
            assert!(!out.join("receipt.json").exists());
        } else {
            report(fixture.evidence("check", &out), expected);
        }
    }
}

#[test]
#[ignore = "requires python3 3.11+ with pytest 8.3+"]
fn real_pytest_covers_indented_frames_groups_and_section_boundaries() {
    for (args, test, expected) in [
        (
            vec![],
            r#"from calculator import total

class TestCalc:
    def test_a(self):
        text = """
hello
"""
        assert total(19, 23) == 42
"#,
            0,
        ),
        (
            vec![],
            r#"import pytest
from calculator import total

@pytest.mark.parametrize('code', ['''
    def helper():
        pass
'''])
def test_a(code):
    assert total(19, 23) == 42
"#,
            0,
        ),
        (
            vec![],
            r#"from calculator import total

def test_a():
    if total(19, 23) != 42:
        raise ExceptionGroup("eg", [ValueError("v"), KeyError("k")])
"#,
            0,
        ),
        (
            vec!["-rN"],
            r#"from calculator import total

def test_a():
    assert total(19, 23) == 42
"#,
            0,
        ),
        (
            vec![],
            r#"import pytest
from calculator import total

@pytest.mark.xfail(total(19, 23) != 42, strict=True, reason="bug")
def test_xp():
    print("=== Report ===")

def test_a():
    assert total(19, 23) == 42
"#,
            0,
        ),
        (
            vec![],
            r#"import unittest, helper

class Case(unittest.TestCase):
    def setUp(self):
        text = """
hello
"""
        helper.test_a()

    def test_a(self):
        pass
"#,
            2,
        ),
        (
            vec![],
            r#"import unittest
from calculator import total

class Case(unittest.TestCase):
    def setUp(self):
        if total(19, 23) != 42:
            raise ExceptionGroup("eg", [ValueError("v"), KeyError("k")])

    def test_a(self):
        pass
"#,
            2,
        ),
        (
            vec![],
            r#"import unittest, x
from calculator import total

class Case(unittest.TestCase):
    def cleanup(self):
        if hasattr(self, "saved"):
            raise ExceptionGroup("eg", [self.saved, RuntimeError("x")])

    def test_a(self):
        try:
            if total(19, 23) != 42:
                x.test_a()
        except ValueError as exc:
            self.saved = exc
        self.addCleanup(self.cleanup)
"#,
            2,
        ),
        (
            vec!["--tb=native"],
            r#"import unittest
from calculator import total

class Case(unittest.TestCase):
    def test_a(self):
        try:
            if total(19, 23) != 42:
                raise ValueError("a\n=== sep ===\nb")
        except ValueError as exc:
            self.saved = exc

    def tearDown(self):
        if hasattr(self, "saved"):
            raise RuntimeError("td") from self.saved
"#,
            2,
        ),
        (
            vec!["--xfail-tb", "--tb=native"],
            r#"import pytest
import unittest
from calculator import total

class Case(unittest.TestCase):
    def setUp(self):
        if total(19, 23) != 42:
            raise RuntimeError("setup")

    def test_b(self):
        pass

@pytest.mark.xfail(total(19, 23) != 42, strict=False, reason="bug")
def test_a():
    assert total(19, 23) == 42
"#,
            2,
        ),
    ] {
        let temp = tempfile::tempdir().unwrap();
        let mut command = vec!["python3", "-m", "pytest", "-q"];
        command.extend(args);
        command.push("test_case.py");
        let fixture = controlled(temp.path(), json!({"command": command}), test);
        if test.contains("import unittest, helper") {
            fs::write(
                fixture.root.join("helper.py"),
                "from calculator import total\n\ndef test_a():\n    if total(19, 23) != 42:\n        raise RuntimeError(\"helper\")\n",
            )
            .unwrap();
        }
        if test.contains("import unittest, x") {
            fs::write(
                fixture.root.join("x.py"),
                "def test_a(): raise ValueError(\"v\")\n",
            )
            .unwrap();
        }
        let out = temp.path().join("run");
        expect_exit(&fixture.evidence("run", &out), expected);
        if expected == 2 {
            assert!(!out.join("receipt.json").exists());
        } else {
            report(fixture.evidence("check", &out), expected);
        }
    }
}

#[test]
#[ignore = "requires pytest installed for python3"]
fn real_pytest_truncated_xpass_is_not_a_failure() {
    let temp = tempfile::tempdir().unwrap();
    let fixture = controlled(
        temp.path(),
        json!({"command":["python3","-m","pytest","-q","test_case.py"]}),
        r#"import pytest
from calculator import total

class TestCalculator:
    @pytest.mark.xfail(total(19, 23) != 42, strict=True, reason="bug")
    def test_add_integers_correctly(self): pass
"#,
    );
    let out = temp.path().join("run");
    let run = fixture
        .caac()
        .env("COLUMNS", "80")
        .args(["evidence", "run", BINDING, "--out"])
        .arg(&out)
        .output()
        .unwrap();
    let log = fs::read_to_string(out.join("negative-control/test.stdout")).unwrap();
    let failed = log
        .lines()
        .find(|line| line.starts_with("FAILED "))
        .unwrap();
    assert!(
        failed.contains("[XPASS") && !failed.contains("[XPASS(strict)]"),
        "{failed}"
    );
    expect_exit(&run, 2);
}

#[test]
#[ignore = "requires pytest installed for python3"]
fn real_pytest_rejects_collection_setup_skip_and_empty_selection() {
    for (changed, expected) in [
        ("raise ImportError('missing dependency')", 2),
        ("def test_invalid(unavailable): pass", 2),
        ("def setup_module(): raise RuntimeError()", 2),
        ("test_total = pytest.mark.skip(test_total)", 1),
        ("del test_total", 2),
        (
            "test_total = pytest.mark.xfail(strict=True)(lambda: None)",
            2,
        ),
        ("def test_total(): assert False", 0),
        ("def test_total(): raise RuntimeError()", 0),
    ] {
        let temp = tempfile::tempdir().unwrap();
        let test = format!(
            "import pytest\nfrom calculator import total\ndef test_total(): assert total(19, 23) == 42\nif total(19, 23) != 42:\n    {changed}\n"
        );
        let fixture = controlled(
            temp.path(),
            json!({"command":["python3", "-m", "pytest", "-q", "test_case.py"]}),
            &test,
        );
        let out = temp.path().join("run");
        expect_exit(&fixture.evidence("run", &out), expected);
        if expected == 2 {
            assert!(!out.join("receipt.json").exists());
        } else {
            report(fixture.evidence("check", &out), expected);
        }
    }
}

#[cfg(unix)]
#[test]
fn pytest_recognition_uses_the_executable_and_module_in_the_binding() {
    use std::os::unix::fs::PermissionsExt;

    for (command, recognized) in [
        (json!(["./pytest"]), true),
        (json!(["./py.test"]), true),
        (json!(["./python3", "-mpytest"]), true),
        (json!(["./python3", "-Bm", "pytest"]), true),
        (json!(["./uv", "run", "pytest"]), true),
        (json!(["./poetry", "run", "python", "-m", "pytest"]), true),
        (json!(["./uv", "run", "--no-project", "pytest"]), false),
        (json!(["./python", "-m", "pytest"]), true),
        (json!(["./python3.12", "-B", "-m", "pytest"]), true),
        (json!(["./python", "test_case.py", "-m", "pytest"]), false),
        (json!(["./other", "-m", "pytest"]), false),
    ] {
        let temp = tempfile::tempdir().unwrap();
        let fixture = controlled(temp.path(), json!({"command":command}), "");
        let executable = fixture.root.join(command[0].as_str().unwrap());
        fs::write(
            &executable,
            r#"#!/bin/sh
if grep -q 'left + right' calculator.py; then
    echo '1 passed in 0.01s'
else
    printf '%s\n' '=================================== FAILURES ===================================' '___________________________________ test_a ___________________________________' 'test_case.py:2: in test_a' 'E   AssertionError' '=========================== short test summary info ============================' '1 failed in 0.01s'
    exit 1
fi
"#,
        )
        .unwrap();
        fs::set_permissions(executable, fs::Permissions::from_mode(0o755)).unwrap();
        let out = temp.path().join("run");
        if recognized {
            report(fixture.evidence("run", &out), 0);
        } else {
            expect_unproven(&fixture, &out);
        }
    }
}

#[test]
fn an_unreadable_baseline_summary_leaves_the_exit_status_in_effect() {
    for summary in [
        "",
        "1 passed in 0.01s\ntrailing output",
        "1 passed in 0.01s\n1 job in progress",
        "1 passed, 1 subtests passed in 0.01s",
    ] {
        let temp = tempfile::tempdir().unwrap();
        let fixture =
            Fixture::with_protection(temp.path(), json!({"command":["python3","-mpytest"]}));
        fs::write(
            fixture.root.join("pytest.py"),
            format!("print({summary:?})"),
        )
        .unwrap();
        let out = temp.path().join("run");
        report(fixture.evidence("run", &out), 0);
        report(fixture.evidence("check", &out), 0);
    }
}

#[test]
fn a_different_observation_on_exit_zero_needs_no_failure_marker() {
    let temp = tempfile::tempdir().unwrap();
    let fixture = Fixture::with_protection(
        temp.path(),
        json!({
            "observation":"json","require_test_failure":true,
            "negative_control": control(SOURCE,"left + right","left - right")
        }),
    );
    let run = report(fixture.evidence("run", &temp.path().join("run")), 0);
    assert_eq!(run["negative_control"]["exit_status"], 0);
    assert_eq!(
        run["negative_control"]["observation"]["actual"]["total"],
        -4
    );
}

#[cfg(unix)]
#[test]
fn isolated_replay_reports_an_incomplete_control_and_its_reason() {
    let temp = tempfile::tempdir().unwrap();
    let fixture = controlled(
        temp.path(),
        json!({}),
        r#"import os, sys, signal
from pathlib import Path
from calculator import total
if total(19, 23) != 42:
    if Path(sys.argv[2]).parent.joinpath("kill").exists():
        os.kill(os.getpid(), signal.SIGKILL)
    print("CAAC_TEST_FAILED")
    sys.exit(1)
"#,
    );
    commit(&fixture.root);
    let out = temp.path().join("run");
    report(isolated(&fixture, "run", &out), 0);
    fs::write(temp.path().join("kill"), "").unwrap();
    let check = report(isolated(&fixture, "check", &out), 1);
    assert_eq!(check["code"], "reverify-failed");
    assert!(
        check["reason"]
            .as_str()
            .unwrap()
            .contains("terminated without an exit code")
    );
}
