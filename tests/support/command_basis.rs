use super::fixture_command;
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
};

pub const BINDING: &str = "command-evidence.json";
pub const CONTRACT: &str = "CONTRACT.md";
pub const SOURCE: &str = "calculator.py";
const CLAUSE: &str = "The calculator must report the sum of its inputs.";
const EXPECTED: &str = r#"`{"status":"ok","total":42}`"#;

pub struct Fixture {
    pub root: PathBuf,
    pub binding: Value,
}

impl Fixture {
    #[allow(dead_code)]
    pub fn new(directory: &Path) -> Self {
        Self::with_protection(directory, json!({"observation": "json"}))
    }

    pub fn with_protection(directory: &Path, protection: Value) -> Self {
        let root = directory.join("source");
        fs::create_dir(&root).unwrap();
        fs::write(
            root.join(CONTRACT),
            format!("# Calculator\n\nPY-001 | {CLAUSE}\n\n## Contract cases\n\n| Case | Input | Expected result | Clauses |\n| --- | --- | --- | --- |\n| Add | 19 and 23 | {EXPECTED} | PY-001 |\n"),
        )
        .unwrap();
        fs::write(
            root.join(SOURCE),
            "def total(left, right):\n    return left + right\n",
        )
        .unwrap();
        fs::write(
            root.join("test_case.py"),
            r#"import json
import sys
from pathlib import Path
from calculator import total

assert sys.argv[1] == "literal $CAAC_VALUE ; *"
assert Path.cwd().resolve() != Path(sys.argv[2]).resolve()
Path("private-marker").write_text("private copy")
print("CAAC_OBSERVATION " + json.dumps({"status": "ok", "total": total(19, 23)}))
"#,
        )
        .unwrap();
        let mut binding = json!({
            "contract": CONTRACT,
            "clause": "PY-001",
            "clause_text": CLAUSE,
            "case": "Add",
            "input": "19 and 23",
            "expected": EXPECTED,
            "test_file": "test_case.py",
            "target": "command",
            "command": ["python3", "-B", "test_case.py", "literal $CAAC_VALUE ; *", root],
        });
        binding
            .as_object_mut()
            .unwrap()
            .extend(protection.as_object().unwrap().clone());
        write_json(&root.join(BINDING), &binding);
        for args in [&["init", "-q", "--template="][..], &["add", "."][..]] {
            let git = fixture_command("git")
                .current_dir(&root)
                .args(args)
                .output()
                .unwrap();
            assert!(git.status.success(), "{git:?}");
        }
        Self { root, binding }
    }

    pub fn caac(&self) -> Command {
        let mut command = fixture_command(env!("CARGO_BIN_EXE_caac"));
        command.current_dir(&self.root);
        command
    }

    pub fn evidence(&self, action: &str, out: &Path) -> Output {
        self.caac()
            .args(["evidence", action, BINDING, "--out"])
            .arg(out)
            .output()
            .unwrap()
    }

    pub fn write_authority(&self, out: &Path, manifest: &Path, request: &Path) {
        let contract_sha256 = hash(&self.root.join(CONTRACT));
        write_json(
            manifest,
            &json!({
                "format": "caac-acceptance-gate-v1",
                "contract": CONTRACT,
                "contract_sha256": contract_sha256,
                "scope": "Add the declared inputs",
                "clause": self.binding["clause"],
                "clause_text": self.binding["clause_text"],
                "case": self.binding["case"],
                "input": self.binding["input"],
                "expected": self.binding["expected"],
                "review": {"author": "Fixture author", "reviewer": "Fixture reviewer", "verdict": "accepted", "open_findings": 0, "contract_sha256": contract_sha256},
                "acceptance": {
                    "owner": "Fixture owner", "status": "accepted", "contract_sha256": contract_sha256,
                    "evidence_binding": BINDING, "evidence_receipt_sha256": hash(&out.join("receipt.json")),
                    "allowed_targets": [SOURCE], "accepted_scope": ["verify"]
                }
            }),
        );
        write_json(
            request,
            &json!({
                "format": "caac-admission-request-v1",
                "action_id": "check-python",
                "actor": "Fixture maintainer",
                "target_paths": [SOURCE],
                "requested_scope": ["verify"]
            }),
        );
    }
}

fn hash(path: &Path) -> String {
    caac::candidate::digest(&fs::read(path).unwrap())
}

fn write_json(path: &Path, value: &Value) {
    fs::write(path, serde_json::to_vec_pretty(value).unwrap()).unwrap();
}
