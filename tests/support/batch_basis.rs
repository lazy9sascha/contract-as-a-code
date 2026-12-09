use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Output,
};

#[path = "fixture_command.rs"]
mod commands;
pub use commands::fixture_command;

pub const CONTRACT: &str = "examples/batch-division.md";
pub const BINDING: &str = "batch-gate-evidence.json";
pub const RECEIPT: &str = "receipt.json";

fn write(root: &Path, name: &str, content: impl AsRef<[u8]>) -> PathBuf {
    let path = root.join(name);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, content).unwrap();
    path
}

fn binding() -> Value {
    json!({
        "contract": CONTRACT,
        "clause": "BATCH-006",
        "clause_text": "`BatchProcessor` must continue with the next item after an `Error` result.",
        "case": "Continue after error",
        "input": "`[(1, 0), (9, 2)]`",
        "expected": "`Completed([Error(ZeroDivisor), Ok(4)])`",
        "test_file": "tests/batch.rs",
        "target": "batch",
        "test": "batch_006_continues_after_zero_divisor"
    })
}

pub fn digest(path: &Path) -> String {
    Sha256::digest(fs::read(path).unwrap())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

pub fn manifest(contract_sha256: &str, receipt_sha256: &str) -> Value {
    let binding = binding();
    json!({
        "format": "caac-acceptance-gate-v1",
        "contract": binding["contract"],
        "contract_sha256": contract_sha256,
        "scope": "Only the batch continuation case",
        "clause": binding["clause"],
        "clause_text": binding["clause_text"],
        "case": binding["case"],
        "input": binding["input"],
        "expected": binding["expected"],
        "review": {"author": "Mina", "reviewer": "Hana", "verdict": "accepted", "open_findings": 0, "contract_sha256": contract_sha256},
        "acceptance": {
            "owner": "Project owner", "status": "accepted",
            "contract_sha256": contract_sha256, "evidence_binding": BINDING,
            "evidence_receipt_sha256": receipt_sha256,
            "allowed_targets": ["src/batch.rs", "tests/batch.rs"],
            "accepted_scope": ["edit-code", "edit-tests"]
        }
    })
}

fn prepare_batch(root: &Path) {
    let serde_json = include_str!("../../Cargo.toml")
        .lines()
        .find(|line| {
            line.split_once('=')
                .is_some_and(|(name, _)| name.trim() == "serde_json")
        })
        .expect("serde_json dependency in the repository manifest");
    write(
        root,
        "Cargo.toml",
        format!(
            "[package]\nname = \"caac\"\nversion = \"0.11.0\"\nedition = \"2024\"\n\n[dependencies]\n{serde_json}\n"
        ),
    );
    write(root, "src/lib.rs", "pub mod batch;\n");
    write(root, "src/batch.rs", include_bytes!("../../src/batch.rs"));
    write(root, "tests/batch.rs", include_bytes!("../batch.rs"));
    write(
        root,
        CONTRACT,
        include_bytes!("../../examples/batch-division.md"),
    );
    write(
        root,
        "examples/batch-006-evidence.json",
        include_bytes!("../../examples/batch-006-evidence.json"),
    );
    write(
        root,
        "examples/div-002-evidence.json",
        include_bytes!("../../examples/div-002-evidence.json"),
    );
    write(root, BINDING, serde_json::to_vec(&binding()).unwrap());
    let lockfile = fixture_command("cargo")
        .current_dir(root)
        .args(["generate-lockfile", "--offline"])
        .output()
        .unwrap();
    assert!(lockfile.status.success(), "{lockfile:?}");
    for args in [&["init", "-q", "--template="][..], &["add", "."][..]] {
        let git = fixture_command("git")
            .current_dir(root)
            .args(args)
            .output()
            .unwrap();
        assert!(git.status.success(), "{git:?}");
    }
}

pub fn evidence(action: &str, root: &Path, out: &Path) -> Output {
    fixture_command(env!("CARGO_BIN_EXE_caac"))
        .args(["evidence", action, BINDING, "--out"])
        .arg(out)
        .arg("--root")
        .arg(root)
        .output()
        .unwrap()
}

pub fn start(temporary: &Path) -> (PathBuf, PathBuf, Value) {
    let root = temporary.join("source");
    let out = temporary.join("run");
    prepare_batch(&root);
    let run = evidence("run", &root, &out);
    assert!(run.status.success(), "{run:?}");
    let baseline = manifest(&digest(&root.join(CONTRACT)), &digest(&out.join(RECEIPT)));
    (root, out, baseline)
}
