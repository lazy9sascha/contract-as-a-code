#[path = "support/fixture_command.rs"]
mod fixture;

use fixture::fixture_command;
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Output,
};

const BINDING: &str = "case.json";
const CODE: &str = "unproven-selection";
const SCRIPT: &str = r#"import sys
from pathlib import Path
with Path(sys.argv[1]).open("a") as marker:
    marker.write("run\n")
if Path("answer.py").read_text() != "ANSWER = 42\n":
    print("CAAC_TEST_FAILED")
    sys.exit(1)
print("CAAC_OBSERVATION 42")
"#;

struct Checkout {
    _temporary: tempfile::TempDir,
    scratch: PathBuf,
    root: PathBuf,
    marker: PathBuf,
}

impl Checkout {
    fn new(overrides: Value) -> Self {
        let temporary = tempfile::tempdir().unwrap();
        let scratch = temporary.path().to_owned();
        let root = scratch.join("checkout");
        let marker = scratch.join("marker");
        fs::create_dir(&root).unwrap();
        let clause = "The answer must be 42.";
        fs::write(
            root.join("CONTRACT.md"),
            format!(
                "# Answer\n\nANS-001 | {clause}\n\n## Cases\n\n| Case | Input | Expected result | Clauses |\n| --- | --- | --- | --- |\n| Read answer | No input | `42` | @ANS-001 |\n"
            ),
        )
        .unwrap();
        fs::write(root.join("answer.py"), "ANSWER = 42\n").unwrap();
        fs::write(root.join("test.py"), SCRIPT).unwrap();
        let mut binding = json!({
            "contract": "CONTRACT.md",
            "clause": "ANS-001",
            "clause_text": clause,
            "case": "Read answer",
            "input": "No input",
            "expected": "`42`",
            "test_file": "test.py",
            "target": "command",
            "command": ["python3", "-B", "test.py", marker]
        });
        binding
            .as_object_mut()
            .unwrap()
            .extend(overrides.as_object().unwrap().clone());
        fs::write(root.join(BINDING), binding.to_string()).unwrap();
        let checkout = Self {
            _temporary: temporary,
            scratch,
            root,
            marker,
        };
        checkout.git(&["init", "-q", "--template="]);
        checkout.commit();
        checkout
    }

    fn commit(&self) {
        self.git(&["add", "."]);
        self.git(&[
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
        ]);
    }

    fn git(&self, args: &[&str]) {
        let output = fixture_command("git")
            .current_dir(&self.root)
            .args(args)
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
    }

    fn evidence(&self, action: &str, out: &Path, options: &[&str]) -> Output {
        fixture_command(env!("CARGO_BIN_EXE_caac"))
            .args(["evidence", action, BINDING, "--out"])
            .arg(out)
            .arg("--root")
            .arg(&self.root)
            .args(options)
            .output()
            .unwrap()
    }

    fn verify(&self) -> Output {
        fixture_command(env!("CARGO_BIN_EXE_caac"))
            .args(["verify", BINDING, "--root"])
            .arg(&self.root)
            .env("TMPDIR", &self.scratch)
            .output()
            .unwrap()
    }

    fn runs(&self) -> usize {
        fs::read_to_string(&self.marker)
            .map(|text| text.lines().count())
            .unwrap_or(0)
    }
}

fn report(output: Output, code: i32) -> Value {
    assert_eq!(output.status.code(), Some(code), "{output:?}");
    serde_json::from_slice(&output.stdout).unwrap_or_else(|_| panic!("{output:?}"))
}

fn assert_blocked(report: &Value) {
    assert_eq!(report["code"], CODE, "{report}");
    assert_eq!(report["verdict"], "blocked", "{report}");
    assert_eq!(report["zero_trust"], true, "{report}");
    let reason = report["reason"].as_str().unwrap();
    assert!(
        reason.contains("negative_control") && reason.contains("observation"),
        "{reason}"
    );
}

#[test]
fn zero_trust_run_blocks_an_unprotected_binding_before_it_executes() {
    for protection in [json!({}), json!({"require_test_failure": false})] {
        let checkout = Checkout::new(protection);
        let out = checkout.scratch.join("run");
        let blocked = report(checkout.evidence("run", &out, &["--zero-trust"]), 1);
        assert_blocked(&blocked);
        assert_eq!(blocked["result"], "not-run");
        assert_eq!(checkout.runs(), 0);
        assert!(!out.exists());
    }
}

#[test]
fn each_protection_lets_a_zero_trust_run_and_check_pass() {
    for protection in [
        json!({"negative_control": {"file": "answer.py", "find": "42", "replace": "41"}}),
        json!({"observation": "json"}),
        json!({"require_test_failure": true}),
    ] {
        let checkout = Checkout::new(protection.clone());
        let out = checkout.scratch.join("run");
        let run = report(checkout.evidence("run", &out, &["--zero-trust"]), 0);
        assert_eq!(run["verdict"], "pass", "{protection} {run}");
        let checked = report(checkout.evidence("check", &out, &["--zero-trust"]), 0);
        assert_eq!(checked["reverified"], true, "{protection} {checked}");
        assert!(checkout.runs() > 0);
    }
}

#[test]
fn a_run_without_zero_trust_keeps_its_result_and_zero_trust_check_blocks_it() {
    let checkout = Checkout::new(json!({}));
    let out = checkout.scratch.join("run");
    let run = report(checkout.evidence("run", &out, &[]), 0);
    assert_eq!(run["verdict"], "pass");
    assert!(run.get("code").is_none());
    let saved = fs::read(out.join("receipt.json")).unwrap();

    let checked = report(checkout.evidence("check", &out, &[]), 0);
    assert_eq!(checked["verdict"], "pass");

    let blocked = report(checkout.evidence("check", &out, &["--zero-trust"]), 1);
    assert_blocked(&blocked);
    assert_eq!(blocked["result"], "passed");
    assert_eq!(blocked["reverified"], false);
    assert_eq!(blocked["verification_mode"], "receipt-only");
    assert_eq!(checkout.runs(), 1);
    assert_eq!(fs::read(out.join("receipt.json")).unwrap(), saved);

    fs::write(checkout.root.join("answer.py"), "ANSWER = 41\n").unwrap();
    checkout.git(&["add", "answer.py"]);
    let dirty = report(checkout.evidence("check", &out, &["--zero-trust"]), 1);
    assert_eq!(dirty["code"], "dirty-checkout");
    assert_eq!(checkout.runs(), 1);
}

#[test]
fn zero_trust_check_keeps_the_report_of_a_missing_command() {
    let checkout = Checkout::new(json!({"command": ["caac-fixture-missing-executable"]}));
    let out = checkout.scratch.join("run");
    let run = report(checkout.evidence("run", &out, &[]), 2);
    let checked = report(checkout.evidence("check", &out, &["--zero-trust"]), 2);
    assert_eq!(checked["result"], "execution-error");
    assert_eq!(checked["reason"], run["reason"]);
    assert!(
        checked["reason"].as_str().unwrap().contains("Cannot run"),
        "{checked}"
    );
    assert!(checked.get("code").is_none(), "{checked}");
}

#[test]
fn zero_trust_check_keeps_the_report_of_a_failed_lint() {
    let checkout = Checkout::new(json!({"case": "Unknown"}));
    let out = checkout.scratch.join("run");
    let run = report(checkout.evidence("run", &out, &[]), 1);
    let checked = report(checkout.evidence("check", &out, &["--zero-trust"]), 1);
    assert_eq!(checked["result"], "not-run");
    assert_eq!(checked["reason"], run["reason"]);
    assert!(
        checked["reason"].as_str().unwrap().contains("lint.json"),
        "{checked}"
    );
    assert!(checked.get("code").is_none(), "{checked}");
    assert_eq!(checkout.runs(), 0);
}

#[test]
fn zero_trust_check_reports_a_stale_receipt_after_protection_is_added() {
    let checkout = Checkout::new(json!({}));
    let out = checkout.scratch.join("run");
    report(checkout.evidence("run", &out, &[]), 0);
    let path = checkout.root.join(BINDING);
    let mut binding: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    binding["observation"] = json!("json");
    fs::write(&path, binding.to_string()).unwrap();
    checkout.commit();
    let checked = report(checkout.evidence("check", &out, &["--zero-trust"]), 1);
    assert_eq!(checked["freshness"], "stale");
    assert_eq!(checked["changed_paths"], json!([BINDING]));
    assert!(checked.get("code").is_none(), "{checked}");
    assert_eq!(checkout.runs(), 1);
}

#[test]
fn a_dirty_checkout_and_an_invalid_binding_take_priority() {
    let checkout = Checkout::new(json!({}));
    let out = checkout.scratch.join("run");
    fs::write(checkout.root.join("untracked"), "changed").unwrap();
    let dirty = report(checkout.evidence("run", &out, &["--zero-trust"]), 1);
    assert_eq!(dirty["code"], "dirty-checkout");

    let checkout = Checkout::new(json!({"require_test_failure": false, "test": "name"}));
    let out = checkout.scratch.join("run");
    let invalid = checkout.evidence("run", &out, &["--zero-trust"]);
    assert_eq!(invalid.status.code(), Some(2), "{invalid:?}");
    assert!(String::from_utf8_lossy(&invalid.stderr).contains("Omit test"));
    assert_eq!(checkout.runs(), 0);
    assert!(!out.exists());
}

#[test]
fn verify_shows_why_it_blocks_an_unprotected_binding() {
    let checkout = Checkout::new(json!({}));
    let output = checkout.verify();
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    let message = String::from_utf8_lossy(&output.stdout);
    assert!(
        message.contains("Run blocked. [unproven-selection]")
            && message.contains("negative_control")
            && message.contains("observation"),
        "{message}"
    );
    assert!(!message.contains("Results: "), "{message}");
    assert_eq!(checkout.runs(), 0);
}
