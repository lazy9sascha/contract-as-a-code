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
    assert!(!directory.join(".github").exists());
    for fragment in [
        "CONTRACT.md",
        "caac-evidence.example.json",
        "caac lint",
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
fn custom_prefix_includes_ci_and_binds_a_real_cargo_test() {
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
    let workflow = fs::read_to_string(directory.join(".github/workflows/caac.yml")).unwrap();
    for step in [
        "pull_request:",
        "push:",
        "caac lint CONTRACT.md",
        "caac map --contract CONTRACT.md --format html",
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

    resolve_open_decision(&directory);
    checked(lint(&directory));
    fs::write(
        directory.join("Cargo.toml"),
        "[package]\nname = \"starter\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
    )
    .unwrap();
    fs::create_dir(directory.join("tests")).unwrap();
    fs::write(
        directory.join("tests/contract.rs"),
        "#[test]\nfn echo_request() {\n    assert_eq!(String::from(\"ping\"), \"ping\");\n}\n",
    )
    .unwrap();
    checked(
        fixture_command("cargo")
            .current_dir(&directory)
            .args(["generate-lockfile", "--offline"])
            .output()
            .unwrap(),
    );
    checked(
        fixture_command("git")
            .current_dir(&directory)
            .args(["init", "-q", "--template="])
            .output()
            .unwrap(),
    );
    let report = checked(
        caac(&directory)
            .args(["evidence", "run", "caac-evidence.example.json", "--out"])
            .arg(root.join("receipt"))
            .output()
            .unwrap(),
    );
    let report: Value = serde_json::from_str(&report).unwrap();
    assert_eq!(report["clause"], "PAY-001");
    assert_eq!(report["result"], "passed");
    assert_eq!(report["freshness"], "current");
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
