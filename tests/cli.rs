use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use tempfile::tempdir;

#[path = "support/fixture_command.rs"]
mod fixture;

const VALID: &str = "RULE-001 | The processor must return the result.\n";

fn caac() -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_caac"));
    command.current_dir(env!("CARGO_MANIFEST_DIR"));
    command
}

fn write_file(directory: &Path, name: &str, contents: &[u8]) -> PathBuf {
    let path = directory.join(name);
    fs::write(&path, contents).expect("write test input");
    path
}

fn run_check(paths: &[PathBuf]) -> Output {
    let mut command = caac();
    command.arg("check").arg("--json");
    command.args(paths);
    command.output().expect("run caac check")
}

fn json_output(output: &Output) -> Value {
    serde_json::from_slice(&output.stdout).unwrap_or_else(|error| {
        panic!(
            "stdout was not JSON ({error}); stdout: {}; stderr: {}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        )
    })
}

fn diagnostic_codes(value: &Value) -> Vec<String> {
    value["diagnostics"]
        .as_array()
        .expect("diagnostics array")
        .iter()
        .map(|diagnostic| {
            diagnostic["code"]
                .as_str()
                .expect("diagnostic code")
                .to_owned()
        })
        .collect()
}

fn assert_code(value: &Value, expected: &str) {
    assert!(
        diagnostic_codes(value).iter().any(|code| code == expected),
        "expected diagnostic {expected:?} in {value}"
    );
}

const CORE_COMMANDS: &[&str] = &[
    "demo", "init", "verify", "lint", "evidence", "gate", "admit", "map", "impact", "mcp",
];

fn help_output(args: &[&str]) -> String {
    let output = caac().args(args).output().expect("run help");
    assert!(
        output.status.success() && output.stderr.is_empty(),
        "{output:?}"
    );
    String::from_utf8(output.stdout).expect("decode help")
}

fn command_names(section: &str) -> Vec<&str> {
    section
        .lines()
        .filter_map(|line| {
            let row = line.strip_prefix("  ")?;
            let (name, description) = row.split_once(' ').expect("command and description");
            assert!(
                !description.trim().is_empty(),
                "missing description for {name}"
            );
            Some(name)
        })
        .collect()
}

#[test]
fn root_help_lists_the_core_commands_and_points_to_full_help() {
    let help = help_output(&["--help"]);
    assert_eq!(command_names(&help), CORE_COMMANDS);
    assert!(help.lines().count() <= 25);
    assert!(
        help.trim_end()
            .ends_with("Run 'caac --help-all' to list authoring, collection, and legacy commands.")
    );
    for alias in ["-h", "help"] {
        assert_eq!(help_output(&[alias]), help);
    }
    let output = caac()
        .arg("unknown-command")
        .output()
        .expect("run unknown command");
    assert_eq!(output.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&output.stderr).ends_with(&help));
}

#[test]
fn full_help_lists_each_command_once_in_its_group() {
    let help = help_output(&["--help-all"]);
    assert_eq!(help_output(&["help", "--all"]), help);
    let (core, rest) = help
        .split_once("Authoring & Collection:")
        .expect("authoring group");
    let (authoring, legacy) = rest.split_once("Legacy:").expect("legacy group");
    assert_eq!(
        command_names(core.split_once("Core:").unwrap().1),
        CORE_COMMANDS
    );
    assert_eq!(
        command_names(authoring),
        [
            "scratch",
            "plugin",
            "migration",
            "discover",
            "collect",
            "baseline",
            "review-packet",
            "review-findings",
            "review-check",
            "candidate",
            "compare-observations"
        ]
    );
    assert_eq!(
        command_names(legacy),
        [
            "check",
            "watch",
            "interview",
            "resume",
            "run",
            "gen",
            "md",
            "parse",
            "extract",
            "sync",
            "pattern"
        ]
    );
}

#[test]
fn map_and_init_help_show_their_usage() {
    for (command, prefix) in [
        ("map", "caac map --contract FILE"),
        ("init", "caac init OUTPUT_DIR --title TITLE"),
    ] {
        for flag in ["--help", "-h"] {
            let help = caac()
                .args([command, flag])
                .output()
                .expect("run command help");
            assert!(help.status.success() && help.stderr.is_empty(), "{help:?}");
            assert!(String::from_utf8_lossy(&help.stdout).contains(prefix));
        }
    }
}

#[test]
fn all_authoring_modes_create_reviewable_drafts_without_running_sources() {
    let temporary = tempdir().expect("temporary directory");
    let source = write_file(temporary.path(), "source.bin", b"opaque\0source\n");
    let original = fs::read(&source).expect("read source before authoring");
    let expected_hash = Sha256::digest(&original)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>();

    for mode in ["scratch", "plugin", "migration"] {
        let destination = temporary.path().join(mode);
        let mut command = caac();
        command
            .arg(mode)
            .arg(&destination)
            .arg("--title")
            .arg("Delivery");
        if mode != "scratch" {
            command.arg("--source").arg(&source);
        }

        let output = command.output().expect("run authoring mode");
        assert!(
            output.status.success(),
            "{mode} failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );

        let contract = destination.join("CONTRACT.md");
        let text = fs::read_to_string(&contract).expect("read generated contract");
        assert!(text.contains("Owner acceptance: pending"));
        assert!(!text.contains("Proposed scope size:"));
        let checked = run_check(std::slice::from_ref(&contract));
        assert_eq!(checked.status.code(), Some(1));
        assert_code(&json_output(&checked), "open-decision");

        let baseline_path = destination.join("baseline.json");
        if mode == "scratch" {
            assert!(!baseline_path.exists());
            assert!(text.contains("Layout: compact."));
            assert!(text.contains("## Behavior"));
            assert!(!text.contains("## Results and failures"));
        } else {
            let baseline: Value =
                serde_json::from_slice(&fs::read(&baseline_path).expect("read source baseline"))
                    .expect("parse source baseline");
            assert_eq!(baseline["files"].as_array().unwrap().len(), 1);
            assert_eq!(baseline["files"][0]["sha256"], expected_hash);
            let recorded_path = baseline["files"][0]["path"]
                .as_str()
                .expect("recorded source path");
            assert_eq!(
                destination.join(recorded_path).canonicalize().unwrap(),
                source.canonicalize().unwrap()
            );
            assert_eq!(baseline["execution"], "not-run");
            assert!(text.contains("## Observed behavior"));
        }

        if mode == "migration" {
            assert!(text.contains("## Keep, change, or remove"));
            assert!(text.contains("## Cutover and rollback"));
        }

        assert_eq!(fs::read(&source).unwrap(), original);
    }
}

#[test]
fn authoring_records_explicit_scope_size_in_each_markdown_scaffold() {
    let temporary = tempdir().unwrap();
    let source = write_file(temporary.path(), "selected.rs", b"fn run() {}\n");
    for (mode, args, size) in [
        ("scratch", &["--size", "XS"][..], "XS"),
        ("plugin", &["--size=S"][..], "S"),
        ("migration", &["--size", "M"][..], "M"),
    ] {
        let destination = temporary.path().join(mode);
        let mut command = caac();
        command.arg(mode).arg(&destination).args(["--title", "Run"]);
        if mode != "scratch" {
            command.arg("--source").arg(&source);
        }
        let result = command.args(args).output().unwrap();
        assert_eq!(result.status.code(), Some(0), "{result:?}");
        let draft = fs::read_to_string(destination.join("CONTRACT.md")).unwrap();
        assert!(draft.contains(&format!("\nProposed scope size: {size}.\n")));
        assert!(draft.contains("Owner acceptance: pending."));
        assert_eq!(
            destination.join("baseline.json").exists(),
            mode != "scratch"
        );
    }
}

#[test]
fn authoring_rejects_invalid_and_unsupported_sizes_before_creating_output() {
    let temporary = tempdir().unwrap();
    let source = write_file(temporary.path(), "selected.rs", b"fn run() {}\n");
    let parent = temporary.path().join("missing-parent");
    let destination = parent.join("draft");
    for mode in ["scratch", "plugin", "migration"] {
        for (args, diagnostic) in [
            (&["--size", "L"][..], "Unsupported --size value"),
            (&["--size=XL"][..], "Unsupported --size value"),
            (&["--size", "unknown"][..], "Unsupported --size value"),
            (&["--size"][..], "--size requires a value"),
            (&["--size="][..], "--size requires a value"),
            (&["--size=S", "--size", "M"][..], "Specify --size only once"),
        ] {
            let mut command = caac();
            command.arg(mode).arg(&destination).args(["--title", "Run"]);
            if mode != "scratch" {
                command.arg("--source").arg(&source);
            }
            let result = command.args(args).output().unwrap();
            assert_eq!(result.status.code(), Some(2), "{result:?}");
            assert!(String::from_utf8_lossy(&result.stderr).contains(diagnostic));
            assert!(result.stdout.is_empty());
            assert!(!parent.exists());
        }
    }
}

#[test]
fn authoring_refuses_existing_output_without_changing_it() {
    let temporary = tempdir().unwrap();
    let destination = temporary.path().join("existing");
    fs::create_dir(&destination).unwrap();
    let marker = write_file(&destination, "CONTRACT.md", b"user work");

    let output = caac()
        .arg("scratch")
        .arg(&destination)
        .arg("--title")
        .arg("Test")
        .output()
        .unwrap();

    assert_eq!(output.status.code(), Some(2));
    assert_eq!(fs::read(&marker).unwrap(), b"user work");
}

#[test]
fn invalid_authoring_requests_do_not_create_output() {
    let temporary = tempdir().unwrap();
    let source = write_file(temporary.path(), "source.bin", b"source");
    let missing = temporary.path().join("missing.bin");

    let requests: Vec<Vec<String>> = vec![
        vec![
            "scratch".into(),
            temporary.path().join("empty-title").display().to_string(),
            "--title".into(),
            "".into(),
        ],
        vec![
            "scratch".into(),
            temporary
                .path()
                .join("line-break-title")
                .display()
                .to_string(),
            "--title".into(),
            "a\nb".into(),
        ],
        vec![
            "scratch".into(),
            temporary.path().join("unicode-nel").display().to_string(),
            "--title".into(),
            "a\u{0085}b".into(),
        ],
        vec![
            "scratch".into(),
            temporary.path().join("unicode-ls").display().to_string(),
            "--title".into(),
            "a\u{2028}b".into(),
        ],
        vec![
            "scratch".into(),
            temporary.path().join("unicode-ps").display().to_string(),
            "--title".into(),
            "a\u{2029}b".into(),
        ],
        vec![
            "plugin".into(),
            temporary.path().join("no-source").display().to_string(),
            "--title".into(),
            "Title".into(),
        ],
        vec![
            "plugin".into(),
            temporary
                .path()
                .join("missing-source")
                .display()
                .to_string(),
            "--title".into(),
            "Title".into(),
            "--source".into(),
            missing.display().to_string(),
        ],
        vec![
            "scratch".into(),
            temporary
                .path()
                .join("scratch-source")
                .display()
                .to_string(),
            "--title".into(),
            "Title".into(),
            "--source".into(),
            source.display().to_string(),
        ],
        vec![
            "unknown".into(),
            temporary.path().join("unknown-mode").display().to_string(),
            "--title".into(),
            "Title".into(),
        ],
    ];

    let output_paths = [
        "empty-title",
        "line-break-title",
        "unicode-nel",
        "unicode-ls",
        "unicode-ps",
        "no-source",
        "missing-source",
        "scratch-source",
        "unknown-mode",
    ];

    for (arguments, output_name) in requests.iter().zip(output_paths) {
        let mut command = caac();
        command.args(arguments);
        let output = command.output().expect("run invalid authoring request");
        assert_eq!(output.status.code(), Some(2), "arguments: {arguments:?}");
        assert!(
            !temporary.path().join(output_name).exists(),
            "invalid request created {output_name}"
        );
    }
}

#[test]
fn duplicate_source_arguments_are_recorded_once() {
    let temporary = tempdir().unwrap();
    let source = write_file(temporary.path(), "source.bin", b"source");
    let destination = temporary.path().join("plugin");

    let output = caac()
        .arg("plugin")
        .arg(&destination)
        .arg("--title")
        .arg("Test")
        .arg("--source")
        .arg(&source)
        .arg("--source")
        .arg(&source)
        .output()
        .unwrap();

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let baseline: Value =
        serde_json::from_slice(&fs::read(destination.join("baseline.json")).unwrap()).unwrap();
    assert_eq!(baseline["files"].as_array().unwrap().len(), 1);
}

#[cfg(unix)]
#[test]
fn baseline_source_paths_resolve_from_the_actual_symlinked_destination() {
    use std::os::unix::fs::symlink;

    let temporary = tempdir().unwrap();
    let root = temporary.path();
    let physical = root.join("physical");
    let nested = physical.join("nested");
    fs::create_dir_all(&nested).unwrap();
    let alias = root.join("alias");
    symlink(&nested, &alias).unwrap();

    let source = write_file(
        root,
        "source.bin",
        b"source through a symlinked destination",
    );
    let destination = alias.join("..").join("output");
    let output = caac()
        .arg("plugin")
        .arg(&destination)
        .arg("--title")
        .arg("Test")
        .arg("--source")
        .arg(&source)
        .output()
        .unwrap();

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let actual_destination = destination.canonicalize().unwrap();
    assert_eq!(
        actual_destination,
        physical.join("output").canonicalize().unwrap()
    );

    let baseline: Value =
        serde_json::from_slice(&fs::read(actual_destination.join("baseline.json")).unwrap())
            .unwrap();
    let recorded_path = baseline["files"][0]["path"].as_str().unwrap();
    assert_eq!(
        actual_destination
            .join(recorded_path)
            .canonicalize()
            .unwrap(),
        source.canonicalize().unwrap()
    );
}

#[test]
fn valid_check_reports_pending_semantic_review_and_locations() {
    let temporary = tempdir().unwrap();
    let valid = write_file(temporary.path(), "valid.md", VALID.as_bytes());
    let output = run_check(std::slice::from_ref(&valid));

    assert_eq!(output.status.code(), Some(0));
    let report = json_output(&output);
    assert_eq!(report["syntax"], "passed");
    assert_eq!(report["semantic_review"], "pending");
    assert_eq!(report["diagnostics"], json!([]));

    let reference = write_file(
        temporary.path(),
        "reference.md",
        format!("{VALID}See @RULE-999.\n").as_bytes(),
    );
    let output = run_check(std::slice::from_ref(&reference));
    let report = json_output(&output);
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(
        report["diagnostics"][0]["path"],
        reference.display().to_string()
    );
    assert_eq!(report["diagnostics"][0]["line"], 2);
    assert_eq!(report["diagnostics"][0]["code"], "unknown-id");
}

#[test]
fn conflicting_duplicate_ids_across_files_are_reported() {
    let temporary = tempdir().unwrap();
    let first = write_file(temporary.path(), "first.md", VALID.as_bytes());
    let second = write_file(
        temporary.path(),
        "second.md",
        b"RULE-001 | The processor must not return the result.\n",
    );
    let output = run_check(&[first, second]);

    assert_eq!(output.status.code(), Some(1));
    assert_code(&json_output(&output), "duplicate-id");
}

#[test]
fn code_and_comments_cannot_define_clause_ids() {
    let temporary = tempdir().unwrap();
    let hidden_clauses = [
        format!("<!-- {VALID} -->"),
        format!("```text\n{VALID}```"),
        format!("~~~\n{VALID}~~~"),
    ];

    for (index, hidden) in hidden_clauses.iter().enumerate() {
        let content = format!("{hidden}\nSee @RULE-001.\n");
        let path = write_file(
            temporary.path(),
            &format!("hidden-{index}.md"),
            content.as_bytes(),
        );
        let output = run_check(&[path]);
        let report = json_output(&output);
        assert_code(&report, "no-clauses");
        assert_code(&report, "unknown-id");
    }
}

#[test]
fn nonnormative_section_ends_at_peer_heading() {
    let temporary = tempdir().unwrap();
    let path = write_file(
        temporary.path(),
        "exclusion.md",
        concat!(
            "RULE-001 | The processor must return the result.\n",
            "\n",
            "## Notes (non-normative)\n",
            "You must guess.\n",
            "### Detail\n",
            "You must guess.\n",
            "## Clauses\n",
            "You must not guess.\n",
        )
        .as_bytes(),
    );
    let output = run_check(&[path]);
    let report = json_output(&output);

    assert_eq!(output.status.code(), Some(1));
    let diagnostics = report["diagnostics"].as_array().unwrap();
    assert_eq!(diagnostics.len(), 1);
    assert_eq!(diagnostics[0]["line"], 8);
    assert_eq!(diagnostics[0]["code"], "unnumbered-obligation");
}

#[test]
fn only_explicit_at_sign_tokens_are_references() {
    let temporary = tempdir().unwrap();
    for (index, text) in [
        format!("{VALID}Digest: SHA-256.\n"),
        format!("{VALID}`must` states an obligation.\n"),
    ]
    .iter()
    .enumerate()
    {
        let path = write_file(
            temporary.path(),
            &format!("prose-{index}.md"),
            text.as_bytes(),
        );
        let output = run_check(&[path]);
        assert_eq!(output.status.code(), Some(0));
        assert_eq!(json_output(&output)["diagnostics"], json!([]));
    }
}

#[test]
fn malformed_clauses_and_open_decisions_are_reported() {
    let temporary = tempdir().unwrap();
    let cases = [
        ("RULE-001 |\n", "clause-shape"),
        (
            "RULE-001 | The processor returns a result.\n",
            "clause-shape",
        ),
        ("RULE-001 | must return a result.\n", "clause-shape"),
        ("RULE-001 | The processor must.\n", "clause-shape"),
        ("RULE-001 | The processor must   not.\n", "clause-shape"),
        ("RULE-001 | The processor must\t not.\n", "clause-shape"),
        ("RULE-001 | The processor must\t.\n", "clause-shape"),
        (
            "RULE-01 | The processor must return a result.\n",
            "clause-shape",
        ),
        (
            "RULE-001 The processor must return a result.\n",
            "clause-shape",
        ),
        (
            "RULE-001 | The processor must return a result; it must continue.\n",
            "semicolon",
        ),
        (
            "RULE-001 | The processor must return the result.\nThe processor must invent a result.\n",
            "unnumbered-obligation",
        ),
        (
            "RULE-001 | The processor must return the result.\nOPEN: Choose an outcome.\n",
            "open-decision",
        ),
        (
            "RULE-001 | The processor must return the result.\n```\n",
            "unclosed-fence",
        ),
        (
            "RULE-001 | The processor must return the result.\n<!--\n",
            "unclosed-comment",
        ),
    ];

    for (index, (text, expected_code)) in cases.iter().enumerate() {
        let path = write_file(
            temporary.path(),
            &format!("case-{index}.md"),
            text.as_bytes(),
        );
        let output = run_check(&[path]);
        assert_eq!(output.status.code(), Some(1), "case {index}: {text}");
        assert_code(&json_output(&output), expected_code);
    }

    let twenty_one_words = format!(
        "RULE-001 | The processor must {}.\n",
        "word ".repeat(18).trim_end()
    );
    let path = write_file(
        temporary.path(),
        "twenty-one-words.md",
        twenty_one_words.as_bytes(),
    );
    let output = run_check(&[path]);
    assert_eq!(output.status.code(), Some(1));
    assert_code(&json_output(&output), "clause-length");
}

#[test]
fn exactly_twenty_clause_words_are_valid() {
    let temporary = tempdir().unwrap();
    let twenty_words = format!(
        "RULE-001 | The processor must {}.\n",
        "word ".repeat(17).trim_end()
    );
    let path = write_file(temporary.path(), "twenty-words.md", twenty_words.as_bytes());
    let output = run_check(&[path]);
    let report = json_output(&output);

    assert_eq!(output.status.code(), Some(0));
    assert!(
        !diagnostic_codes(&report)
            .iter()
            .any(|code| code == "clause-length")
    );
}

#[test]
fn repository_contracts_pass_the_declared_syntax_check() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let output = run_check(&[
        root.join("CONTRACT.md"),
        root.join("contracts/tooling.md"),
        root.join("examples/batch-division.md"),
    ]);

    assert_eq!(
        output.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&output.stdout)
    );
    assert_eq!(json_output(&output)["diagnostics"], json!([]));
}

#[test]
fn checker_cli_uses_zero_one_and_two_exit_codes_and_json_reports() {
    let temporary = tempdir().unwrap();
    let path = write_file(temporary.path(), "contract.md", VALID.as_bytes());
    let good = run_check(std::slice::from_ref(&path));
    assert_eq!(good.status.code(), Some(0));
    assert_eq!(json_output(&good)["syntax"], "passed");

    fs::write(&path, format!("{VALID}OPEN: unresolved\n")).unwrap();
    let bad = run_check(std::slice::from_ref(&path));
    assert_eq!(bad.status.code(), Some(1));
    assert_eq!(json_output(&bad)["syntax"], "failed");

    let missing = temporary.path().join("missing.md");
    let unreadable = run_check(&[missing]);
    assert_eq!(unreadable.status.code(), Some(2));
    assert!(json_output(&unreadable)["error"].is_string());

    let no_files = caac().arg("check").arg("--json").output().unwrap();
    assert_eq!(no_files.status.code(), Some(2));
}

#[test]
fn lint_requires_explicit_case_inputs_and_existing_clause_bindings() {
    let dir = tempdir().unwrap();
    let header = "| Case | Input | Expected result | Clauses |";
    let divider = "| --- | --- | --- | --- |";
    let row = "| Replay | Same input | Same result | RULE-001, @RULE-001 |";
    let valid_table = format!("{header}\n{divider}\n{row}");
    let cases = [
        (valid_table.clone(), 0, None),
        (
            valid_table.replace("| Input |", "| Action |"),
            1,
            Some(("case-table-header", 4)),
        ),
        (
            valid_table.replace("Same input", ""),
            1,
            Some(("case-row", 6)),
        ),
        (
            valid_table.replace("RULE-001, @RULE-001", "RULE-999"),
            1,
            Some(("unknown-id", 6)),
        ),
        (
            valid_table.replace("RULE-001, @RULE-001", "See RULE-001"),
            1,
            Some(("case-clause-id", 6)),
        ),
        (
            valid_table.replace(divider, &format!("\n{divider}")),
            1,
            Some(("case-table-divider", 6)),
        ),
        (
            format!("```markdown\n{valid_table}\n```"),
            1,
            Some(("missing-case-table", 3)),
        ),
    ];
    for (index, (table, exit, finding)) in cases.into_iter().enumerate() {
        let draft = format!("{VALID}\n## Acceptance cases\n{table}\n");
        let path = write_file(
            dir.path(),
            &format!("contract-{index}.md"),
            draft.as_bytes(),
        );
        let syntax = run_check(std::slice::from_ref(&path));
        assert_eq!(syntax.status.code(), Some(0), "{draft}");
        let output = caac().args(["lint", "--json"]).arg(&path).output().unwrap();
        assert_eq!(output.status.code(), Some(exit), "{draft}");
        let report = json_output(&output);
        assert_eq!(report["semantic_review"], "pending");
        if let Some((code, line)) = finding {
            assert_eq!(report["lint"], "failed");
            assert_eq!(report["diagnostics"][0]["code"], code);
            assert_eq!(report["diagnostics"][0]["line"], line);
            assert_eq!(report["diagnostics"][0]["path"], path.to_str().unwrap());
        } else {
            assert_eq!(report["lint"], "passed");
            assert_eq!(report["diagnostics"], json!([]));
        }
    }
}

#[test]
fn required_case_uses_the_visible_contract() {
    let directory = tempdir().unwrap();
    let visible = "OTHER-001 | The queue must keep its item.\n\n## Cases\n\n| Case | Input | Expected result | Clauses |\n| --- | --- | --- | --- |\n| Other | Item | Kept | @OTHER-001 |\n";
    let masked = format!(
        "---\n{VALID}\n## Contract cases\n| Continue | Failure then item | Retained | @RULE-001 |\n---\n\n{visible}"
    );
    let ordinary = format!("{VALID}\n{visible}");
    let changed = ordinary.replace("must return", "must keep");
    for (index, (contract, diagnostic)) in [
        (masked, "required-clause"),
        (ordinary, "required-case"),
        (changed, "required-clause-text"),
    ]
    .into_iter()
    .enumerate()
    {
        let path = write_file(
            directory.path(),
            &format!("binding-{index}.md"),
            contract.as_bytes(),
        );
        let ordinary_check = caac().args(["lint", "--json"]).arg(&path).output().unwrap();
        assert_eq!(ordinary_check.status.code(), Some(0), "{contract}");
        let binding_check = caac()
            .args([
                "lint",
                "--json",
                "--require-case",
                "RULE-001",
                "The processor must return the result.",
                "Continue",
                "Failure then item",
                "Retained",
                "--",
            ])
            .arg(path)
            .output()
            .unwrap();
        assert_eq!(binding_check.status.code(), Some(1));
        assert_code(&json_output(&binding_check), diagnostic);
    }
}

#[test]
fn review_check_keeps_the_reviewed_expectation_and_artifact_revision() {
    let dir = tempdir().unwrap();
    let clause = "The queue must return the original with the duplicate flag set.";
    let input = "Send the same keyed message twice.";
    let expected = "The same message ID and duplicate=true on replay.";
    let text = format!(
        "QUEUE-001 | {clause}\n\n## Cases\n\n| Case | Input | Expected result | Clauses |\n| --- | --- | --- | --- |\n| Replay | {input} | {expected} | @QUEUE-001 |\n"
    );
    let design = b"Replay returns the existing message with duplicate=true.\n";
    let design_digest: String = Sha256::digest(design)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    let contract_path = write_file(dir.path(), "CONTRACT.md", text.as_bytes());
    let design_path = write_file(dir.path(), "design.md", design);
    let mut manifest = json!({
        "format": "caac-case-review-v1",
        "contract": "CONTRACT.md",
        "case": {
            "clause": "QUEUE-001",
            "clause_text": clause,
            "name": "Replay",
            "input": input,
            "expected": expected,
        },
        "artifacts": [{"path": "design.md", "sha256": design_digest}],
    });
    let manifest_path = write_file(
        dir.path(),
        "review.json",
        &serde_json::to_vec(&manifest).unwrap(),
    );
    let review = || {
        caac()
            .arg("review-check")
            .arg(&manifest_path)
            .arg("--root")
            .arg(dir.path())
            .output()
            .unwrap()
    };

    let pass = review();
    assert_eq!(pass.status.code(), Some(0), "{pass:?}");
    assert_eq!(json_output(&pass)["review_check"], "passed");
    assert_eq!(json_output(&pass)["semantic_review"], "pending");
    assert_eq!(json_output(&pass)["owner_acceptance"], "pending");

    fs::write(
        &contract_path,
        text.replace(expected, "The same message ID."),
    )
    .unwrap();
    let lint = caac().arg("lint").arg(&contract_path).output().unwrap();
    assert_eq!(lint.status.code(), Some(0));
    let weak = review();
    assert_eq!(weak.status.code(), Some(1));
    assert_code(&json_output(&weak), "required-case");
    assert_eq!(json_output(&weak)["diagnostics"][0]["line"], 7);
    assert!(
        json_output(&weak)["diagnostics"][0]["message"]
            .as_str()
            .unwrap()
            .contains("Expected result")
    );

    fs::write(&contract_path, text).unwrap();
    fs::write(design_path, b"Replay returns without the flag.").unwrap();
    let stale = review();
    assert_eq!(stale.status.code(), Some(1));
    assert_code(&json_output(&stale), "reviewed-artifact-changed");
    assert_eq!(json_output(&stale)["diagnostics"][0]["path"], "design.md");

    manifest["artifacts"][0]["path"] = json!("../design.md");
    fs::write(&manifest_path, serde_json::to_vec(&manifest).unwrap()).unwrap();
    let invalid = review();
    assert_eq!(invalid.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&invalid.stderr).contains("below the review root"));
}

#[test]
fn compact_lint_checks_the_declared_layout_or_explicit_profile() {
    let directory = tempdir().unwrap();
    let flat = format!(
        "# Article 1 summary\n\nLayout: compact.\n\n## Sending\n\n{VALID}\n## Cases\n\n| Case | Input | Expected result | Clauses |\n| --- | --- | --- | --- |\n| Send | Request | Result | @RULE-001 |\n"
    );
    let file = write_file(directory.path(), "compact.md", flat.as_bytes());
    let lint = |options: &[&str]| {
        caac()
            .args(["lint", "--json"])
            .args(options)
            .arg(&file)
            .output()
            .unwrap()
    };
    assert_eq!(lint(&[]).status.code(), Some(0));
    fs::write(
        &file,
        flat.replace("## Sending", "## Item mix\n\n## Section 2FA"),
    )
    .unwrap();
    assert_eq!(lint(&[]).status.code(), Some(0));

    let nested = flat.replace("## Sending", "## Article 1\n\n### 제 1 항");
    fs::write(&file, &nested).unwrap();
    let marked = lint(&[]);
    assert_eq!(marked.status.code(), Some(1));
    let diagnostics = json_output(&marked);
    let lines: Vec<_> = diagnostics["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|row| row["code"] == "compact-layout")
        .map(|row| row["line"].as_u64().unwrap())
        .collect();
    assert_eq!(lines, [5, 7]);
    assert_eq!(lint(&["--profile", "structured"]).status.code(), Some(0));

    let visible_guide = flat.replace(
        "## Sending",
        "## Article No. &#49;\n\n## Guide (non-normative)\n\n### Detail\n\n## Sending",
    );
    fs::write(&file, visible_guide).unwrap();
    let guide = lint(&[]);
    assert_eq!(guide.status.code(), Some(1));
    let guide = json_output(&guide);
    let lines: Vec<_> = guide["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|row| row["code"] == "compact-layout")
        .map(|row| row["line"].as_u64().unwrap())
        .collect();
    assert_eq!(lines, [5, 9]);

    let outline = flat.replace("## Sending", "## Sending\n\n1. Send\n   1. Retry");
    fs::write(&file, outline).unwrap();
    assert_code(&json_output(&lint(&[])), "compact-layout");

    fs::write(&file, nested.replace("Layout: compact.\n\n", "")).unwrap();
    assert_eq!(lint(&[]).status.code(), Some(0));
    assert_eq!(lint(&["--profile", "compact"]).status.code(), Some(1));
}

#[test]
fn candidate_view_renders_verified_content_without_repeating_raw_json() {
    let directory = tempdir().unwrap();
    let path = directory.path().join("package");
    let apply = caac()
        .args([
            "candidate",
            "apply",
            "--base",
            "examples/candidate/itoa/draft.json",
            "--answers",
            "examples/candidate/itoa/answers.json",
            "--output",
        ])
        .arg(&path)
        .output()
        .unwrap();
    assert_eq!(apply.status.code(), Some(0), "{apply:?}");
    let view = || {
        caac()
            .args(["candidate", "view", "--candidate"])
            .arg(path.join("candidate.json"))
            .arg("--provenance")
            .arg(path.join("provenance.json"))
            .arg("--review")
            .arg(path.join("review.md"))
            .output()
            .unwrap()
    };
    let output = view();
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let markdown = String::from_utf8(output.stdout).unwrap();
    assert_eq!(markdown.matches("rule-format-128").count(), 1);
    assert!(markdown.contains("Formatting the unsigned 64-bit integer 128"));
    assert!(markdown.contains("Which other integer inputs should this draft cover?"));
    assert!(!markdown.contains("```json"));

    fs::write(path.join("review.md"), "# Changed review").unwrap();
    let invalid = view();
    assert_eq!(invalid.status.code(), Some(2));
    assert!(invalid.stdout.is_empty());
}

#[test]
fn check_honors_the_option_terminator_for_a_file_named_help() {
    let temporary = tempdir().unwrap();
    let path = write_file(temporary.path(), "--help", VALID.as_bytes());
    let output = Command::new(env!("CARGO_BIN_EXE_caac"))
        .current_dir(temporary.path())
        .args(["check", "--json", "--", "--help"])
        .output()
        .unwrap();

    assert_eq!(output.status.code(), Some(0));
    let report = json_output(&output);
    assert_eq!(report["syntax"], "passed");
    assert_eq!(report["diagnostics"], json!([]));
    assert!(path.exists());
}

#[test]
fn invalid_utf8_is_a_cli_input_error() {
    let temporary = tempdir().unwrap();
    let path = write_file(temporary.path(), "invalid-utf8.md", &[0xff]);
    let output = run_check(&[path]);

    assert_eq!(output.status.code(), Some(2));
    assert!(json_output(&output)["error"].is_string());
}

#[test]
fn evidence_options_allow_permutation_and_reject_invalid_arguments() {
    let temp = tempfile::tempdir().unwrap();
    let workspace = temp.path();
    let status = fixture::fixture_command("git")
        .args(["init", "-q", "--template="])
        .current_dir(workspace)
        .status()
        .unwrap();
    assert!(status.success());
    let out = workspace.join("missing-run");
    let root = workspace.to_str().unwrap();
    let out = out.to_str().unwrap();
    for args in [
        vec![
            "--root",
            root,
            "check",
            "--zero-trust",
            "--out",
            out,
            "case.json",
        ],
        vec![
            "check",
            "case.json",
            "--out",
            out,
            "--root",
            root,
            "--zero-trust",
        ],
        vec![
            "--zero-trust",
            "--out",
            out,
            "check",
            "case.json",
            "--root",
            root,
        ],
    ] {
        let output = caac().arg("evidence").args(args).output().unwrap();
        assert_eq!(output.status.code(), Some(1), "{output:?}");
        let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(report["zero_trust"], true);
        assert_eq!(report["verification_mode"], "receipt-only");
    }
    for args in [
        vec!["check", "case.json"],
        vec!["check", "case.json", "--out"],
        vec!["review", "case.json", "--out", out],
        vec![
            "check",
            "case.json",
            "--out",
            out,
            "--zero-trust",
            "--zero-trust",
        ],
        vec!["check", "case.json", "--out", out, "--unknown"],
    ] {
        let output = caac().arg("evidence").args(args).output().unwrap();
        assert_eq!(output.status.code(), Some(2), "{output:?}");
        assert!(output.stdout.is_empty());
    }
    let help = caac().args(["evidence", "--help"]).output().unwrap();
    assert!(help.status.success(), "{help:?}");
    assert!(String::from_utf8_lossy(&help.stdout).contains("--zero-trust"));
}
