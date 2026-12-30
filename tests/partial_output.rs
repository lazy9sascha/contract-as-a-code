#![cfg(unix)]

#[path = "support/fixture_command.rs"]
mod fixture;

use fixture::fixture_command;
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Child, Command, Output, Stdio},
    sync::Barrier,
    time::{Duration, Instant},
};

const LIMIT_SCRIPT: &str = r#"trap '' XFSZ; ulimit -f "$1"; shift; exec "$@""#;
const UNIT_PROBE_SCRIPT: &str =
    r#"trap '' XFSZ; ulimit -f 1; : > "$1"; printf %0512d 0 >> "$1"; printf %0512d 0 >> "$1""#;
const KILL_SCRIPT: &str = r#"kill -9 "$1""#;
const SCHEMA: &str =
    r#"{"name":"Example","operations":[{"name":"value","params":"","returns":"i64"}]}"#;
const CONCURRENT_PROCESSES: usize = 8;
const APPLY_ROUNDS: usize = 120;
const SYNC_ROUNDS: usize = 120;

fn caac(directory: &Path) -> Command {
    let mut command = fixture_command(env!("CARGO_BIN_EXE_caac"));
    command.current_dir(directory);
    command
}

fn run<I, S>(directory: &Path, arguments: I) -> Output
where
    I: IntoIterator<Item = S>,
    S: AsRef<std::ffi::OsStr>,
{
    caac(directory).args(arguments).output().unwrap()
}

fn run_with_file_limit<I, S>(directory: &Path, units: u64, arguments: I) -> Output
where
    I: IntoIterator<Item = S>,
    S: AsRef<std::ffi::OsStr>,
{
    fixture_command("sh")
        .current_dir(directory)
        .arg("-c")
        .arg(LIMIT_SCRIPT)
        .arg("sh")
        .arg(units.to_string())
        .arg(env!("CARGO_BIN_EXE_caac"))
        .args(arguments)
        .output()
        .unwrap()
}

/// The byte size of one `ulimit -f` unit is 512 for a POSIX shell and 1024 for bash.
fn file_size_unit(directory: &Path) -> u64 {
    let probe = directory.join("ulimit-unit-probe");
    let output = fixture_command("sh")
        .current_dir(directory)
        .arg("-c")
        .arg(UNIT_PROBE_SCRIPT)
        .arg("sh")
        .arg(&probe)
        .output()
        .unwrap();
    let length = fs::metadata(&probe).unwrap().len();
    fs::remove_file(&probe).unwrap();
    assert!(matches!(length, 512 | 1024), "{output:?}");
    length
}

fn limit_units(unit: u64, largest_earlier: u64, stopped: u64) -> u64 {
    let units = largest_earlier.div_ceil(unit);
    assert!(
        units * unit < stopped,
        "unit {unit} cannot stop a {stopped} byte write after a {largest_earlier} byte write"
    );
    units
}

fn git(directory: &Path, arguments: &[&str]) {
    let status = fixture_command("git")
        .current_dir(directory)
        .args(arguments)
        .status()
        .unwrap();
    assert!(status.success(), "git {arguments:?}");
}

fn names(directory: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(directory)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

fn staged_temporaries(directory: &Path) -> Vec<String> {
    names(directory)
        .into_iter()
        .filter(|name| name.starts_with(".caac-"))
        .collect()
}

fn length(path: &Path) -> u64 {
    fs::metadata(path).unwrap().len()
}

fn digest(root: &Path, name: &str) -> String {
    caac::candidate::digest(&fs::read(root.join(name)).unwrap())
}

fn candidate_inputs(root: &Path) {
    fs::write(
        root.join("base"),
        include_bytes!("../examples/candidate/draft.json"),
    )
    .unwrap();
    fs::write(
        root.join("answers"),
        include_bytes!("../examples/candidate/answers.json"),
    )
    .unwrap();
}

fn apply_arguments(output: &str) -> [&str; 8] {
    [
        "candidate",
        "apply",
        "--base",
        "base",
        "--answers",
        "answers",
        "--output",
        output,
    ]
}

fn revise_arguments(output: &str) -> [&str; 12] {
    [
        "candidate",
        "revise",
        "--candidate",
        "source/candidate.json",
        "--provenance",
        "source/provenance.json",
        "--review",
        "source/review.md",
        "--proposal",
        "proposal/proposal.json",
        "--output",
        output,
    ]
}

fn verify_arguments(output: &str) -> Vec<String> {
    [
        "candidate".to_owned(),
        "verify".to_owned(),
        "--candidate".to_owned(),
        format!("{output}/candidate.json"),
        "--provenance".to_owned(),
        format!("{output}/provenance.json"),
        "--review".to_owned(),
        format!("{output}/review.md"),
    ]
    .to_vec()
}

fn revision_inputs(root: &Path) {
    candidate_inputs(root);
    assert!(run(root, apply_arguments("source")).status.success());
    let review = fs::read_to_string(root.join("source/review.md")).unwrap();
    let edited = review.replace(
        "Echo returns the supplied integer.",
        "Echo returns the explicitly proposed integer.",
    );
    assert_ne!(edited, review);
    fs::write(root.join("edited"), edited).unwrap();
    assert!(run(root, compare_arguments("proposal")).status.success());
}

fn compare_arguments(output: &str) -> [&str; 12] {
    [
        "candidate",
        "compare-review",
        "--candidate",
        "source/candidate.json",
        "--provenance",
        "source/provenance.json",
        "--review",
        "source/review.md",
        "--edited",
        "edited",
        "--output",
        output,
    ]
}

fn selections(root: &Path) -> [String; 4] {
    [
        "--contract".to_owned(),
        root.join("doc").to_str().unwrap().to_owned(),
        "--baseline".to_owned(),
        root.join("intake/baseline.json")
            .to_str()
            .unwrap()
            .to_owned(),
    ]
}

fn handoff_inputs(root: &Path) {
    fs::write(
        root.join("doc"),
        "Echo returns a value. \u{acc4}\u{c57d}\r\n",
    )
    .unwrap();
    fs::write(
        root.join("lib.rs"),
        "pub fn echo(value: i32) -> i32 { value }\n",
    )
    .unwrap();
    assert!(
        run(
            root,
            [
                "plugin",
                "intake",
                "--title",
                "Synthetic",
                "--source",
                "lib.rs"
            ]
        )
        .status
        .success()
    );
    let selected = selections(root);
    let mut collect = vec!["collect".to_owned()];
    collect.extend_from_slice(&selected);
    collect.extend(["--output".to_owned(), "collection".to_owned()]);
    assert!(run(root, &collect).status.success());
    let mut packet = vec![
        "review-packet".to_owned(),
        "--collection".to_owned(),
        "collection".to_owned(),
    ];
    packet.extend_from_slice(&selected);
    packet.extend(["--output".to_owned(), "packet".to_owned()]);
    assert!(run(root, &packet).status.success());
    candidate_inputs(root);
    assert!(run(root, apply_arguments("initial")).status.success());
    fs::copy(root.join("initial/candidate.json"), root.join("base")).unwrap();

    let packet: Value = serde_json::from_slice(&fs::read(root.join("packet")).unwrap()).unwrap();
    let evidence = packet["evidence"].as_array().unwrap();
    let document = evidence
        .iter()
        .find(|entry| entry["kind"] == "document")
        .unwrap();
    let source = evidence
        .iter()
        .find(|entry| entry["kind"] == "source-file")
        .unwrap();
    let findings = json!({
        "format": "caac-review-findings-v1",
        "expected_collection_sha256": digest(root, "collection"),
        "expected_packet_sha256": digest(root, "packet"),
        "expected_base_sha256": digest(root, "base"),
        "findings": [{
            "id": "review-echo",
            "claim_kind": "aligned",
            "claim": "x".repeat(16000),
            "inference_limits": "x".repeat(16000),
            "citations": [
                {
                    "evidence_id": document["id"],
                    "start_byte": 0,
                    "end_byte": document["end_byte"],
                    "excerpt": fs::read_to_string(root.join("doc")).unwrap(),
                },
                {
                    "evidence_id": source["id"],
                    "start_byte": 0,
                    "end_byte": source["end_byte"],
                    "excerpt": fs::read_to_string(root.join("lib.rs")).unwrap(),
                },
            ],
            "handoff": {
                "decision_id": "decision-scope",
                "proposal_text": "Review the limited static evidence before resolving scope.",
                "entity_refs": ["operation-echo"],
            },
        }],
    });
    fs::write(
        root.join("findings"),
        serde_json::to_vec_pretty(&findings).unwrap(),
    )
    .unwrap();
}

fn findings_arguments(root: &Path, output: &str) -> Vec<String> {
    let mut arguments = vec![
        "review-findings".to_owned(),
        "--collection".to_owned(),
        "collection".to_owned(),
        "--packet".to_owned(),
        "packet".to_owned(),
        "--findings".to_owned(),
        "findings".to_owned(),
        "--base".to_owned(),
        "base".to_owned(),
    ];
    arguments.extend_from_slice(&selections(root));
    arguments.extend(["--output".to_owned(), output.to_owned()]);
    arguments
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
        "from calculator import add\n\ndef test_sum():\n    assert add(19, 23) == 42\n",
    )
    .unwrap();
    git(root, &["add", "calculator.py", "tests/test_sum.py"]);
}

fn evidence_source(root: &Path, marker: &Path) -> PathBuf {
    let source = root.join("source");
    fs::create_dir(&source).unwrap();
    fs::write(
        source.join("CONTRACT.md"),
        "# Calculator\n\nPY-001 | The calculator must report the sum of its inputs.\n\n\
         ## Contract cases\n\n| Case | Input | Expected result | Clauses |\n\
         | --- | --- | --- | --- |\n\
         | Add | 19 and 23 | `{\"status\":\"ok\",\"total\":42}` | PY-001 |\n",
    )
    .unwrap();
    fs::write(
        source.join("test_case.sh"),
        "printf '%s\\n' \"$$\" > \"$1\"\nexec sleep 30\n",
    )
    .unwrap();
    let binding = json!({
        "contract": "CONTRACT.md",
        "clause": "PY-001",
        "clause_text": "The calculator must report the sum of its inputs.",
        "case": "Add",
        "input": "19 and 23",
        "expected": "`{\"status\":\"ok\",\"total\":42}`",
        "test_file": "test_case.sh",
        "target": "command",
        "command": ["/bin/sh", "test_case.sh", marker.to_str().unwrap()],
    });
    fs::write(
        source.join("command-evidence.json"),
        serde_json::to_vec_pretty(&binding).unwrap(),
    )
    .unwrap();
    git(&source, &["init", "-q", "--template="]);
    git(&source, &["add", "."]);
    source
}

fn evidence_arguments(action: &str, out: &Path) -> Vec<String> {
    vec![
        "evidence".to_owned(),
        action.to_owned(),
        "command-evidence.json".to_owned(),
        "--out".to_owned(),
        out.to_str().unwrap().to_owned(),
    ]
}

fn marker_process_id(marker: &Path) -> Option<u32> {
    let text = fs::read_to_string(marker).ok()?;
    let digits = text.strip_suffix('\n')?;
    if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    digits.parse::<u32>().ok().filter(|pid| *pid > 1)
}

fn stop_process(pid: u32) {
    let _ = Command::new("sh")
        .arg("-c")
        .arg(KILL_SCRIPT)
        .arg("sh")
        .arg(pid.to_string())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

struct StoppedProcess {
    child: Child,
    marker: PathBuf,
}

impl Drop for StoppedProcess {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        if let Some(pid) = marker_process_id(&self.marker) {
            stop_process(pid);
        }
    }
}

fn wait_for(mut condition: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !condition() {
        assert!(
            Instant::now() < deadline,
            "timed out waiting for the command"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

struct ConcurrentRun {
    commands: Vec<Command>,
}

impl ConcurrentRun {
    fn new(root: &Path, arguments: &[&str]) -> Self {
        let commands = (0..CONCURRENT_PROCESSES)
            .map(|_| {
                let mut command = caac(root);
                command
                    .args(arguments)
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null());
                command
            })
            .collect();
        Self { commands }
    }

    fn round(&mut self, directory: &Path) -> Vec<Child> {
        let barrier = Barrier::new(CONCURRENT_PROCESSES);
        std::thread::scope(|scope| {
            let handles: Vec<_> = self
                .commands
                .iter_mut()
                .map(|command| {
                    let barrier = &barrier;
                    scope.spawn(move || {
                        command.current_dir(directory);
                        barrier.wait();
                        command.spawn().unwrap()
                    })
                })
                .collect();
            handles
                .into_iter()
                .map(|handle| handle.join().unwrap())
                .collect()
        })
    }
}

fn exclusive_codes() -> Vec<Option<i32>> {
    let mut codes = vec![Some(2); CONCURRENT_PROCESSES];
    codes[0] = Some(0);
    codes
}

fn exit_codes(mut children: Vec<Child>) -> Vec<Option<i32>> {
    let mut codes: Vec<Option<i32>> = children
        .iter_mut()
        .map(|child| child.wait().unwrap().code())
        .collect();
    codes.sort();
    codes
}

fn assert_unpublished(root: &Path, output: &str) {
    assert_eq!(
        root.join(output).symlink_metadata().unwrap_err().kind(),
        std::io::ErrorKind::NotFound
    );
    assert!(staged_temporaries(root).is_empty(), "{:?}", names(root));
}

#[test]
fn published_directory_uses_normal_permissions() {
    use std::os::unix::fs::PermissionsExt;
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    fs::create_dir(root.join("ordinary")).unwrap();
    let result = run(root, ["scratch", "draft", "--title", "Test"]);
    assert!(result.status.success(), "{result:?}");
    let mode = |name: &str| fs::metadata(root.join(name)).unwrap().permissions().mode();
    assert_eq!(mode("draft"), mode("ordinary"));
    fs::write(root.join("lib.rs"), "pub fn example() {}").unwrap();
    assert_eq!(mode("draft/CONTRACT.md"), mode("lib.rs"));
    for command in ["migration", "plugin"] {
        let result = run(
            root,
            [command, command, "--title", "Test", "--source", "lib.rs"],
        );
        assert!(result.status.success(), "{result:?}");
        for name in ["CONTRACT.md", "baseline.json"] {
            assert_eq!(mode(&format!("{command}/{name}")), mode("lib.rs"));
        }
    }
    candidate_inputs(root);
    assert!(run(root, apply_arguments("out")).status.success());
    for name in names(&root.join("out")) {
        assert_eq!(mode(&format!("out/{name}")) & 0o777, 0o600);
    }
}

#[test]
fn scratch_and_migration_allow_retry_after_write_failure() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    fs::write(root.join("lib.rs"), "pub fn example() {}").unwrap();
    for args in [
        vec!["scratch", "draft", "--title", "Example"],
        vec![
            "migration",
            "plan",
            "--title",
            "Example",
            "--source",
            "lib.rs",
        ],
    ] {
        let stopped = run_with_file_limit(root, 0, &args);
        assert_eq!(stopped.status.code(), Some(2), "{stopped:?}");
        assert_unpublished(root, args[1]);
        let second = run(root, &args);
        assert!(second.status.success(), "{second:?}");
    }
}

#[test]
fn candidate_compare_review_allows_retry_after_write_failure() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    revision_inputs(root);
    let args = compare_arguments("comparison");
    let stopped = run_with_file_limit(root, 0, args);
    assert_eq!(stopped.status.code(), Some(2), "{stopped:?}");
    assert_unpublished(root, "comparison");
    let second = run(root, args);
    assert!(second.status.success(), "{second:?}");
    assert_eq!(names(&root.join("comparison")), ["proposal.json"]);
}

#[test]
fn candidate_commands_require_existing_parents() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    revision_inputs(root);
    for args in [
        apply_arguments("missing/out").to_vec(),
        revise_arguments("missing/out").to_vec(),
        compare_arguments("missing/out").to_vec(),
    ] {
        let stopped = run(root, args);
        assert_eq!(stopped.status.code(), Some(2), "{stopped:?}");
        assert!(String::from_utf8_lossy(&stopped.stderr).contains("missing/out"));
        assert_unpublished(root, "missing");
    }
}

#[test]
fn plugin_allows_retry_after_baseline_write_failure() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let source: String = (0..20)
        .map(|index| format!("pub fn echo_{index}(value: i32) -> i32 {{ value + {index} }}\n"))
        .collect();
    fs::write(root.join("lib.rs"), source).unwrap();

    let reference = run(
        root,
        [
            "plugin",
            "reference",
            "--title",
            "Synthetic",
            "--source",
            "lib.rs",
        ],
    );
    assert!(reference.status.success(), "{reference:?}");
    let contract = fs::read(root.join("reference/CONTRACT.md")).unwrap();
    let baseline = fs::read(root.join("reference/baseline.json")).unwrap();
    assert!(
        baseline.len() > contract.len() + 1024,
        "the baseline must exceed the contract by more than 1024 bytes"
    );

    let units = limit_units(
        file_size_unit(root),
        contract.len() as u64,
        baseline.len() as u64,
    );
    let stopped = run_with_file_limit(
        root,
        units,
        [
            "plugin",
            "intake",
            "--title",
            "Synthetic",
            "--source",
            "lib.rs",
        ],
    );

    assert_eq!(stopped.status.code(), Some(2), "{stopped:?}");
    assert_unpublished(root, "intake");

    let second = run(
        root,
        [
            "plugin",
            "intake",
            "--title",
            "Synthetic",
            "--source",
            "lib.rs",
        ],
    );
    assert!(second.status.success(), "{second:?}");
    assert_eq!(
        fs::read(root.join("intake/baseline.json")).unwrap(),
        baseline
    );
}

#[test]
fn review_findings_allows_retry_when_the_receipt_write_fails() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    handoff_inputs(root);

    let reference = run(root, findings_arguments(root, "reference"));
    assert!(reference.status.success(), "{reference:?}");
    let answers = fs::read(root.join("reference/answers.json")).unwrap();
    let receipt = fs::read(root.join("reference/receipt.json")).unwrap();

    let units = limit_units(
        file_size_unit(root),
        answers.len() as u64,
        receipt.len() as u64,
    );
    let stopped = run_with_file_limit(root, units, findings_arguments(root, "handoff"));

    assert_eq!(stopped.status.code(), Some(2), "{stopped:?}");
    assert_unpublished(root, "handoff");

    let second = run(root, findings_arguments(root, "handoff"));
    assert!(second.status.success(), "{second:?}");
    assert_eq!(
        fs::read(root.join("handoff/receipt.json")).unwrap(),
        receipt
    );
}

#[test]
fn candidate_apply_allows_retry_when_the_review_write_fails() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    candidate_inputs(root);

    let reference = run(root, apply_arguments("reference"));
    assert!(reference.status.success(), "{reference:?}");
    let candidate = fs::read(root.join("reference/candidate.json")).unwrap();
    let review = fs::read(root.join("reference/review.md")).unwrap();

    let units = limit_units(
        file_size_unit(root),
        candidate.len() as u64,
        review.len() as u64,
    );
    let stopped = run_with_file_limit(root, units, apply_arguments("out"));

    assert_eq!(stopped.status.code(), Some(2), "{stopped:?}");
    assert_unpublished(root, "out");

    let second = run(root, apply_arguments("out"));
    assert!(second.status.success(), "{second:?}");
    assert!(run(root, verify_arguments("out")).status.success());
}

#[test]
fn candidate_revise_allows_retry_when_the_review_write_fails() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    revision_inputs(root);

    let reference = run(root, revise_arguments("reference"));
    assert!(reference.status.success(), "{reference:?}");
    let candidate = fs::read(root.join("reference/candidate.json")).unwrap();
    let review = fs::read(root.join("reference/review.md")).unwrap();

    let units = limit_units(
        file_size_unit(root),
        candidate.len() as u64,
        review.len() as u64,
    );
    let stopped = run_with_file_limit(root, units, revise_arguments("revised"));

    assert_eq!(stopped.status.code(), Some(2), "{stopped:?}");
    assert_unpublished(root, "revised");

    let second = run(root, revise_arguments("revised"));
    assert!(second.status.success(), "{second:?}");
    assert!(run(root, verify_arguments("revised")).status.success());
}

#[test]
fn init_from_project_leaves_no_output_when_the_evidence_write_fails() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let measured = root.join("measured");
    let project = root.join("project");
    for directory in [&measured, &project] {
        fs::create_dir(directory).unwrap();
        python_project(directory);
    }

    let reference = run(
        &measured,
        ["init", "--from-project", ".", "--title", "Calculator"],
    );
    assert!(reference.status.success(), "{reference:?}");
    let contract = fs::read(measured.join("CONTRACT.md")).unwrap();
    let evidence = fs::read(measured.join("caac-evidence.example.json")).unwrap();

    let units = limit_units(
        file_size_unit(root),
        contract.len() as u64,
        evidence.len() as u64,
    );
    let stopped = run_with_file_limit(
        &project,
        units,
        ["init", "--from-project", ".", "--title", "Calculator"],
    );

    assert_eq!(stopped.status.code(), Some(2), "{stopped:?}");
    assert_unpublished(&project, "CONTRACT.md");
    assert!(!project.join("caac-evidence.example.json").exists());

    let second = run(
        &project,
        ["init", "--from-project", ".", "--title", "Calculator"],
    );
    assert!(second.status.success(), "{second:?}");
    assert_eq!(fs::read(project.join("CONTRACT.md")).unwrap(), contract);
    assert_eq!(
        fs::read(project.join("caac-evidence.example.json")).unwrap(),
        evidence
    );
}

#[test]
fn init_directory_publishes_nothing_when_the_last_staged_write_fails() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let measured = root.join("measured");
    fs::create_dir(&measured).unwrap();

    let reference = run(
        &measured,
        ["init", "payment", "--title", "Payment retry", "--ci"],
    );
    assert!(reference.status.success(), "{reference:?}");
    let contract = length(&measured.join("payment/CONTRACT.md"));
    let binding = length(&measured.join("payment/caac-evidence.example.json"));
    let starter = length(&measured.join("payment/tests/starter_test.py"));
    let workflow = length(&measured.join("payment/.github/workflows/caac.yml"));
    let largest_earlier = contract.max(binding).max(starter);
    assert!(largest_earlier < workflow);

    let units = limit_units(file_size_unit(root), largest_earlier, workflow);
    let stopped = run_with_file_limit(
        root,
        units,
        ["init", "payment", "--title", "Payment retry", "--ci"],
    );

    assert_eq!(stopped.status.code(), Some(2), "{stopped:?}");
    assert!(!root.join("payment").exists());
    assert_eq!(names(root), ["measured"]);

    let second = run(
        root,
        ["init", "payment", "--title", "Payment retry", "--ci"],
    );
    assert!(second.status.success(), "{second:?}");
    assert_eq!(
        names(&root.join("payment")),
        [
            ".github",
            "CONTRACT.md",
            "caac-evidence.example.json",
            "tests"
        ]
    );
}

#[test]
fn sync_rolls_back_and_allows_retry_when_the_document_write_fails() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    fs::write(root.join("schema.json"), SCHEMA).unwrap();
    let measured = root.join("measured");
    fs::create_dir(&measured).unwrap();
    fs::write(measured.join("schema.json"), SCHEMA).unwrap();

    let reference = run(
        &measured,
        [
            "sync",
            "schema.json",
            "--code",
            "code.rs",
            "--docs",
            "docs.md",
        ],
    );
    assert!(reference.status.success(), "{reference:?}");
    let code = fs::read(measured.join("code.rs")).unwrap();

    let missing = root.join("missing");
    std::os::unix::fs::symlink(&missing, root.join("documents")).unwrap();
    let arguments = [
        "sync",
        "schema.json",
        "--code",
        "generated/code.rs",
        "--docs",
        "documents/docs.md",
    ];

    let stopped = run(root, arguments);
    assert_eq!(stopped.status.code(), Some(2), "{stopped:?}");
    assert_unpublished(&root.join("generated"), "code.rs");
    assert!(staged_temporaries(root).is_empty());
    assert!(!String::from_utf8_lossy(&stopped.stdout).contains("Synced:"));
    assert!(!missing.exists());
    fs::create_dir(&missing).unwrap();
    let second = run(root, arguments);
    assert!(second.status.success(), "{second:?}");
    assert_eq!(
        String::from_utf8_lossy(&second.stdout)
            .matches("Synced:")
            .count(),
        2
    );
    assert_eq!(fs::read(root.join("generated/code.rs")).unwrap(), code);
    assert_eq!(
        fs::read(missing.join("docs.md")).unwrap(),
        fs::read(measured.join("docs.md")).unwrap()
    );
}

#[test]
fn evidence_run_leaves_an_empty_directory_when_it_stops_before_the_receipt() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let marker = root.join("marker");
    let out = root.join("out");
    let temporary = root.join("temporary");
    fs::create_dir(&temporary).unwrap();
    let source = evidence_source(root, &marker);

    let mut stopped_process = StoppedProcess {
        child: caac(&source)
            .args(evidence_arguments("run", &out))
            .env("TMPDIR", &temporary)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap(),
        marker: marker.clone(),
    };
    wait_for(|| marker_process_id(&marker).is_some());
    let Some(script) = marker_process_id(&marker) else {
        panic!("the marker must hold one process id greater than 1");
    };
    stopped_process.child.kill().unwrap();
    let stopped = stopped_process.child.wait().unwrap();
    assert_eq!(stopped.code(), None, "{stopped:?}");
    stop_process(script);
    fs::remove_file(&marker).unwrap();

    assert!(out.is_dir());
    assert!(names(&out).is_empty(), "{:?}", names(&out));

    let checked = run(&source, evidence_arguments("check", &out));
    assert_eq!(checked.status.code(), Some(1), "{checked:?}");
    let report: Value = serde_json::from_slice(&checked.stdout).unwrap();
    assert_eq!(report["result"], "not-run");
    assert_eq!(report["freshness"], "unavailable");
    assert_eq!(report["verdict"], "blocked");
    assert_eq!(report["reason"], "No execution receipt has been published");

    let second = run(&source, evidence_arguments("run", &out));
    assert_eq!(second.status.code(), Some(2), "{second:?}");
    assert!(names(&out).is_empty(), "{:?}", names(&out));
}

#[test]
fn candidate_verify_rejects_a_partial_apply_and_a_partial_revise() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    revision_inputs(root);
    assert!(run(root, revise_arguments("revised")).status.success());
    for output in ["source", "revised"] {
        for name in ["review.md", "provenance.json"] {
            fs::remove_file(root.join(output).join(name)).unwrap();
        }
        let verified = run(root, verify_arguments(output));
        assert_eq!(verified.status.code(), Some(2), "{verified:?}");
    }
}

#[test]
fn concurrent_candidate_apply_publishes_one_complete_directory() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    candidate_inputs(root);

    let reference = run(root, apply_arguments("reference"));
    assert!(reference.status.success(), "{reference:?}");
    let expected = names(&root.join("reference"));

    let rounds = root.join("rounds");
    fs::create_dir(&rounds).unwrap();
    let mut runner = ConcurrentRun::new(root, &apply_arguments("out"));
    for round in 0..APPLY_ROUNDS {
        let directory = rounds.join(format!("round-{round}"));
        fs::create_dir(&directory).unwrap();
        for name in ["base", "answers"] {
            fs::copy(root.join(name), directory.join(name)).unwrap();
        }
        let codes = exit_codes(runner.round(&directory));
        assert_eq!(codes, exclusive_codes(), "round {round}");
        assert!(staged_temporaries(&directory).is_empty());
        assert_eq!(names(&directory.join("out")), expected, "round {round}");
        for name in &expected {
            assert_eq!(
                fs::read(directory.join("out").join(name)).unwrap(),
                fs::read(root.join("reference").join(name)).unwrap(),
                "round {round} file {name}"
            );
        }
        let verified = run(&directory, verify_arguments("out"));
        assert!(verified.status.success(), "round {round}: {verified:?}");
    }
}

#[test]
fn concurrent_sync_publishes_only_complete_files() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    fs::write(root.join("schema.json"), SCHEMA).unwrap();
    let measured = root.join("measured");
    fs::create_dir(&measured).unwrap();
    fs::write(measured.join("schema.json"), SCHEMA).unwrap();

    let reference = run(
        &measured,
        [
            "sync",
            "schema.json",
            "--code",
            "code.rs",
            "--docs",
            "docs.md",
        ],
    );
    assert!(reference.status.success(), "{reference:?}");
    let code = fs::read(measured.join("code.rs")).unwrap();
    let docs = fs::read(measured.join("docs.md")).unwrap();

    let rounds = root.join("rounds");
    fs::create_dir(&rounds).unwrap();
    let mut runner = ConcurrentRun::new(
        root,
        &[
            "sync",
            "schema.json",
            "--code",
            "code.rs",
            "--docs",
            "docs.md",
        ],
    );
    for round in 0..SYNC_ROUNDS {
        let directory = rounds.join(format!("round-{round}"));
        fs::create_dir(&directory).unwrap();
        fs::write(directory.join("schema.json"), SCHEMA).unwrap();
        let codes = exit_codes(runner.round(&directory));
        assert_eq!(codes, exclusive_codes(), "round {round}");
        assert_eq!(
            fs::read(directory.join("code.rs")).unwrap(),
            code,
            "round {round}"
        );
        assert_eq!(
            fs::read(directory.join("docs.md")).unwrap(),
            docs,
            "round {round}"
        );
        assert!(
            staged_temporaries(&directory).is_empty(),
            "round {round}: {:?}",
            names(&directory)
        );
    }
}
