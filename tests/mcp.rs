use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

#[path = "support/batch_basis.rs"]
mod batch_basis;
use batch_basis::{BINDING, CONTRACT, RECEIPT, digest, evidence, fixture_command, start};

#[path = "support/command_basis.rs"]
mod command_basis;

const BIN: &str = env!("CARGO_BIN_EXE_caac");
const MAIN: &str = "BOX-001 | Queue must retain the request.\n\n## Cases\n\n| Case | Input | Expected result | Clauses |\n| --- | --- | --- | --- |\n| Save | Request | Retained | @BOX-001 |\n";

struct Session {
    child: Child,
    input: ChildStdin,
    output: Receiver<Value>,
    id: u64,
}

impl Session {
    fn open() -> Self {
        Self::open_in(&std::env::current_dir().unwrap())
    }

    fn open_in(root: &Path) -> Self {
        let mut child = fixture_command(BIN)
            .arg("mcp")
            .current_dir(root)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let input = child.stdin.take().unwrap();
        let stdout = child.stdout.take().unwrap();
        let (sender, output) = channel();
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines() {
                let message =
                    serde_json::from_str(&line.unwrap()).expect("MCP stdout was not JSON");
                if sender.send(message).is_err() {
                    break;
                }
            }
        });
        let mut session = Self {
            child,
            input,
            output,
            id: 0,
        };
        let welcome = session.request(
            "initialize",
            json!({
                "protocolVersion": "2025-11-25",
                "capabilities": {},
                "clientInfo": {"name": "caac-tests", "version": "1"}
            }),
        );
        assert_eq!(
            welcome["result"]["protocolVersion"], "2025-11-25",
            "{welcome}"
        );
        assert!(
            welcome["result"]["capabilities"]["tools"].is_object(),
            "{welcome}"
        );
        session.send(json!({"jsonrpc": "2.0", "method": "notifications/initialized"}));
        session
    }

    fn send(&mut self, message: Value) {
        writeln!(self.input, "{message}").unwrap();
        self.input.flush().unwrap();
    }

    fn request(&mut self, method: &str, params: Value) -> Value {
        self.id += 1;
        self.send(json!({"jsonrpc": "2.0", "id": self.id, "method": method, "params": params}));
        let reply = self
            .output
            .recv_timeout(Duration::from_secs(20))
            .expect("MCP response");
        assert_eq!(reply["id"], self.id, "{reply}");
        reply
    }

    fn lint(&mut self, arguments: Value) -> Value {
        self.call("caac_lint", arguments)
    }

    fn call(&mut self, name: &str, arguments: Value) -> Value {
        let reply = self.request("tools/call", json!({"name": name, "arguments": arguments}));
        assert!(reply.get("error").is_none(), "{reply}");
        reply["result"].clone()
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn payload(result: &Value) -> &Value {
    assert_eq!(result["isError"], false, "{result}");
    let payload = &result["structuredContent"];
    let text = result["content"][0]["text"].as_str().unwrap();
    assert_eq!(serde_json::from_str::<Value>(text).unwrap(), *payload);
    payload
}

#[test]
fn mcp_lint_matches_cli_and_preserves_the_declared_scope() {
    let work = tempfile::tempdir().unwrap();
    let mut session = Session::open();
    let tools = session.request("tools/list", json!({}));
    let tools = tools["result"]["tools"].as_array().unwrap();
    let expected: [(&str, &[&str], &[&str]); 5] = [
        ("caac_lint", &["documents", "scope"], &[]),
        ("caac_evidence_check", &["binding", "out"], &["root"]),
        ("caac_gate_check", &["evidence_run", "manifest"], &["root"]),
        (
            "caac_admit_check",
            &["evidence_run", "manifest", "request"],
            &["journal", "root"],
        ),
        ("caac_impact", &["base", "bindings"], &["head", "root"]),
    ];
    assert_eq!(tools.len(), expected.len());
    for (tool, (name, required, optional)) in tools.iter().zip(expected) {
        assert_eq!(tool["name"], name);
        assert_eq!(tool["annotations"]["readOnlyHint"], true);
        let schema = &tool["inputSchema"];
        assert_eq!(schema["additionalProperties"], false);
        let mut required_fields: Vec<_> = schema["required"]
            .as_array()
            .unwrap()
            .iter()
            .map(|field| field.as_str().unwrap())
            .collect();
        required_fields.sort_unstable();
        assert_eq!(required_fields, required);
        let properties = schema["properties"].as_object().unwrap();
        let mut fields = required.iter().chain(optional).copied().collect::<Vec<_>>();
        fields.sort_unstable();
        assert_eq!(
            properties.keys().map(String::as_str).collect::<Vec<_>>(),
            fields
        );
        for name in optional {
            assert_eq!(
                schema["properties"][name]["type"],
                json!(["string", "null"])
            );
        }
    }
    assert!(tools[0]["inputSchema"]["properties"]["scope"].is_object());
    assert_eq!(
        tools[0]["inputSchema"]["properties"]["documents"]["type"],
        "array"
    );
    assert!(tools[0]["outputSchema"]["properties"]["diagnostics"].is_object());
    let other = MAIN.replace("BOX-001", "ACK-001");
    for (scope, reference, expected) in [("complete", "ACK-001", 0), ("partial", "BOX-999", 1)] {
        let first = MAIN.replace("@BOX-001", &format!("@{reference}"));
        let mut docs = Vec::new();
        let mut hashes = Vec::new();
        for (name, text) in [("queue.md", first.as_str()), ("ack.md", other.as_str())] {
            std::fs::write(work.path().join(name), text).unwrap();
            docs.push(json!({"name": name, "markdown": text}));
            let sha256: String = Sha256::digest(text)
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect();
            hashes.push(json!({"name": name, "sha256": sha256}));
        }
        let cli = Command::new(BIN)
            .args(["lint", "--json", "queue.md", "ack.md"])
            .current_dir(work.path())
            .output()
            .unwrap();
        assert_eq!(cli.status.code(), Some(expected));
        let mut cli: Value = serde_json::from_slice(&cli.stdout).unwrap();
        cli["scope"] = json!(scope);
        cli["documents"] = json!(hashes);
        assert_eq!(cli["semantic_review"], "pending");
        let result = session.lint(json!({"scope": scope, "documents": docs}));
        assert_eq!(payload(&result), &cli);
    }
    let missing = session.request(
        "tools/call",
        json!({"name": "missing_tool", "arguments": {}}),
    );
    assert!(missing.get("error").is_some(), "{missing}");
}

#[test]
fn mcp_lint_enforces_limits_and_recovers_after_rejected_invocations() {
    let mut session = Session::open();
    let oversized = "é".repeat(128 * 1024 + 1);
    let doc = json!({"name": "a", "markdown": MAIN});
    for arguments in [
        json!({}),
        json!({"scope": "all", "documents": [doc]}),
        json!({"scope": "partial", "documents": []}),
        json!({"scope": "partial", "documents": [doc, doc]}),
        json!({"scope": "partial", "documents": [{"name": " ", "markdown": MAIN}]}),
        json!({"scope": "partial", "documents": [{"name": "字".repeat(129), "markdown": MAIN}]}),
        json!({"scope": "partial", "documents": [{"name": "a", "markdown": oversized}]}),
        json!({"scope": "partial", "documents": [{"name": "a", "markdown": MAIN, "path": "unused"}]}),
    ] {
        let rejected = session.lint(arguments);
        assert_eq!(rejected["isError"], true, "{rejected}");
        assert!(rejected["structuredContent"].is_null(), "{rejected}");
    }
    let bad = MAIN.replace("@BOX-001", "@BOX-999");
    let result = session.lint(
        json!({"scope": "unknown", "documents": [{"name": "../opaque.md", "markdown": bad}]}),
    );
    let result = payload(&result);
    assert_eq!(result["scope"], "unknown");
    assert_eq!(result["lint"], "failed");
    assert_eq!(result["diagnostics"][0]["path"], "../opaque.md");
    assert_eq!(session.request("ping", json!({}))["result"], json!({}));
}

#[test]
fn mcp_lint_accepts_the_maximum_escaped_selection() {
    let mut session = Session::open();
    let docs: Vec<_> = (1..=8)
        .map(|index| {
            let prefix = MAIN.replace("BOX-001", &format!("BOX-{index:03}")) + "\n<!--";
            let suffix = "-->\n";
            let markdown =
                prefix.clone() + &"\u{1}".repeat(256 * 1024 - prefix.len() - suffix.len()) + suffix;
            json!({"name": format!("{index}.md"), "markdown": markdown})
        })
        .collect();
    let result = session.lint(json!({"scope": "partial", "documents": docs}));
    let result = payload(&result);
    assert_eq!(result["lint"], "passed", "{result}");
    assert_eq!(result["documents"].as_array().unwrap().len(), 8);
}

fn cli_report(root: &Path, args: &[&str], exit_code: i32) -> Value {
    let output = fixture_command(BIN)
        .current_dir(root)
        .args(args)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(exit_code), "{output:?}");
    assert!(output.stderr.is_empty(), "{output:?}");
    serde_json::from_slice(&output.stdout).unwrap()
}

#[test]
fn mcp_verification_matches_cli_and_preserves_the_journal() {
    let temporary = tempfile::tempdir().unwrap();
    let (root, out, approval) = start(temporary.path());
    let manifest = temporary.path().join("acceptance.json");
    let request = temporary.path().join("request.json");
    let journal = temporary.path().join("journal.json");
    let lock = journal.with_extension("json.lock");
    fs::write(&manifest, serde_json::to_vec(&approval).unwrap()).unwrap();
    fs::write(
        &request,
        serde_json::to_vec(&json!({
            "format":"caac-admission-request-v1", "action_id":"review-1",
            "actor":"maintainer", "target_paths":["src/batch.rs"], "requested_scope":["edit-code"]
        }))
        .unwrap(),
    )
    .unwrap();
    let checks = [
        (
            "caac_evidence_check",
            json!({"binding": BINDING, "out": out}),
        ),
        (
            "caac_gate_check",
            json!({"root": root, "manifest": manifest, "evidence_run": out}),
        ),
        (
            "caac_admit_check",
            json!({
                "root": null, "manifest": manifest, "request": request, "evidence_run": out,
                "journal": journal
            }),
        ),
    ];
    let mut session = Session::open_in(&root);
    let gate_args = [
        "gate",
        "check",
        "--manifest",
        manifest.to_str().unwrap(),
        "--evidence-run",
        out.to_str().unwrap(),
    ];
    let admit_args = [
        "--request",
        request.to_str().unwrap(),
        "--manifest",
        manifest.to_str().unwrap(),
        "--evidence-run",
        out.to_str().unwrap(),
        "--journal",
        journal.to_str().unwrap(),
    ];
    let hashes = [
        ("receipt_sha256", digest(&out.join(RECEIPT))),
        ("contract_sha256", digest(&root.join(CONTRACT))),
        ("binding_sha256", digest(&root.join(BINDING))),
    ];
    let mut check = |exit| {
        let [evidence_report, gate, admission] = checks
            .each_ref()
            .map(|(name, args)| payload(&session.call(name, args.clone())).clone());
        for report in [&evidence_report, &gate, &admission] {
            assert_eq!(report["verification_mode"], "receipt-only");
        }
        let mut evidence_fields = evidence_report.clone();
        for (field, expected) in &hashes {
            let value = evidence_fields
                .as_object_mut()
                .unwrap()
                .remove(*field)
                .unwrap();
            assert_eq!(&value, expected);
        }
        let cli = evidence("check", &root, &out);
        assert_eq!(cli.status.code(), Some(exit));
        assert_eq!(
            evidence_fields,
            serde_json::from_slice::<Value>(&cli.stdout).unwrap()
        );
        assert_eq!(gate, cli_report(&root, &gate_args, exit));
        assert_eq!(
            admission,
            cli_report(
                &root,
                &[&["admit", "check"][..], &admit_args].concat(),
                exit
            )
        );
        [evidence_report, gate, admission]
    };

    let [evidence_report, gate, admission] = check(0);
    assert_eq!(evidence_report["result"], "passed");
    assert_eq!(evidence_report["freshness"], "current");
    assert_eq!(evidence_report["clause"], "BATCH-006");
    assert_eq!(gate["overall"], "passed");
    for name in [
        "syntax_and_binding",
        "semantic_review",
        "execution_evidence",
        "owner_acceptance",
    ] {
        assert_eq!(gate[name]["status"], "passed");
    }
    assert_eq!(admission["decision"], "admitted");
    assert!(!journal.exists());
    assert!(!lock.exists());

    for name in [CONTRACT, "src/batch.rs"] {
        let path = root.join(name);
        let original = fs::read(&path).unwrap();
        let mut changed = original.clone();
        changed.push(b'\n');
        fs::write(&path, changed).unwrap();
        let [evidence_report, gate, admission] = check(1);
        assert_eq!(evidence_report["result"], "passed");
        assert_eq!(evidence_report["freshness"], "stale");
        assert_eq!(evidence_report["verdict"], "blocked");
        assert_eq!(evidence_report["changed_paths"], json!([name]));
        assert_eq!(gate["overall"], "blocked");
        let diagnostics = gate["execution_evidence"]["diagnostics"]
            .as_array()
            .unwrap();
        assert!(
            diagnostics
                .iter()
                .any(|diagnostic| diagnostic["code"] == "evidence-stale")
        );
        assert_eq!(admission["decision"], "blocked");
        assert_eq!(admission["code"], "basis-not-accepted");
        assert!(!journal.exists());
        assert!(!lock.exists());
        fs::write(path, original).unwrap();
    }

    cli_report(&root, &[&["admit", "enter"][..], &admit_args].concat(), 0);
    let saved = fs::read(&journal).unwrap();
    let modified = fs::metadata(&journal).unwrap().modified().unwrap();
    let result = session.call(checks[2].0, checks[2].1.clone());
    assert_eq!(payload(&result)["code"], "already-admitted");
    assert_eq!(fs::read(&journal).unwrap(), saved);
    assert_eq!(
        fs::metadata(&journal).unwrap().modified().unwrap(),
        modified
    );
}

#[test]
fn mcp_reads_a_python_receipt_through_evidence_gate_and_admission_tools() {
    let temporary = tempfile::tempdir().unwrap();
    let fixture = command_basis::Fixture::new(temporary.path());
    let run = temporary.path().join("run");
    let output = fixture.evidence("run", &run);
    assert!(output.status.success(), "{output:?}");
    let manifest = temporary.path().join("approval.json");
    let request = temporary.path().join("request.json");
    let journal = temporary.path().join("journal.json");
    fixture.write_authority(&run, &manifest, &request);
    let mut session = Session::open_in(&fixture.root);
    let evidence = session.call(
        "caac_evidence_check",
        json!({"binding":command_basis::BINDING,"out":run}),
    );
    assert_eq!(payload(&evidence)["command"], fixture.binding["command"]);
    assert_eq!(payload(&evidence)["verdict"], "pass");
    let gate = session.call(
        "caac_gate_check",
        json!({"manifest":manifest,"evidence_run":run}),
    );
    assert_eq!(payload(&gate)["overall"], "passed");
    let admit = session.call(
        "caac_admit_check",
        json!({"request":request,"manifest":manifest,"evidence_run":run,"journal":journal}),
    );
    assert_eq!(payload(&admit)["decision"], "admitted");
    assert!(!journal.exists());
}

#[test]
fn mcp_gate_and_admission_tools_block_an_unprotected_command_receipt() {
    let temporary = tempfile::tempdir().unwrap();
    let fixture = command_basis::Fixture::with_protection(temporary.path(), json!({}));
    let run = temporary.path().join("run");
    let output = fixture.evidence("run", &run);
    assert!(output.status.success(), "{output:?}");
    let manifest = temporary.path().join("approval.json");
    let request = temporary.path().join("request.json");
    fixture.write_authority(&run, &manifest, &request);
    let mut session = Session::open_in(&fixture.root);
    let gate = session.call(
        "caac_gate_check",
        json!({"manifest":manifest,"evidence_run":run}),
    );
    assert_eq!(payload(&gate)["overall"], "blocked");
    assert_eq!(
        payload(&gate)["execution_evidence"]["diagnostics"][0]["code"],
        "unproven-selection"
    );
    let admit = session.call(
        "caac_admit_check",
        json!({"request":request,"manifest":manifest,"evidence_run":run}),
    );
    assert_eq!(payload(&admit)["code"], "basis-not-accepted");
}

#[test]
fn evidence_tools_reject_mismatched_receipt_without_a_negative_control() {
    let temporary = tempfile::tempdir().unwrap();
    let fixture = command_basis::Fixture::new(temporary.path());
    let run = temporary.path().join("run");
    let output = fixture.evidence("run", &run);
    assert!(output.status.success(), "{output:?}");
    let path = run.join("receipt.json");
    let original: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    assert!(original.get("negative_control").is_none());
    let mut session = Session::open_in(&fixture.root);
    let arguments = json!({"binding":command_basis::BINDING,"out":run});
    assert_eq!(
        payload(&session.call("caac_evidence_check", arguments.clone()))["verdict"],
        "pass"
    );

    for (field, other) in [("clause", "PY-002"), ("case", "Subtract")] {
        let mut mismatched = original.clone();
        mismatched["binding"][field] = json!(other);
        fs::write(&path, serde_json::to_vec(&mismatched).unwrap()).unwrap();
        let checked = fixture.evidence("check", &run);
        assert_eq!(checked.status.code(), Some(2), "{checked:?}");
        let message = "Receipt does not match the checkout's evidence binding";
        assert!(String::from_utf8_lossy(&checked.stderr).contains(message));
        let result = session.call("caac_evidence_check", arguments.clone());
        assert_eq!(result["isError"], true, "{result}");
        assert!(result["structuredContent"].is_null(), "{result}");
        assert!(
            result["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains(message)
        );
    }

    let manifest = temporary.path().join("approval.json");
    fixture.write_authority(&run, &manifest, &temporary.path().join("request.json"));
    let approved = session.call(
        "caac_gate_check",
        json!({"manifest":manifest,"evidence_run":run}),
    );
    assert_eq!(payload(&approved)["overall"], "blocked");
    let output_path = temporary.path().join("map.json");
    let output = fixture
        .caac()
        .args([
            "map",
            "--contract",
            command_basis::CONTRACT,
            "--format",
            "json",
            "--output",
        ])
        .arg(&output_path)
        .args([
            "--evidence-binding",
            command_basis::BINDING,
            "--evidence-run",
        ])
        .arg(&run)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    assert!(!output_path.exists());
}

#[test]
fn mcp_verification_rejects_unknown_fields_and_invalid_paths() {
    let temporary = tempfile::tempdir().unwrap();
    let mut session = Session::open();
    let root = temporary.path();
    let absent = root.join("absent.json");
    for (name, args) in [
        (
            "caac_evidence_check",
            json!({"root": root, "binding":"../outside.json", "out":root}),
        ),
        (
            "caac_gate_check",
            json!({"root": root, "manifest": absent, "evidence_run":root}),
        ),
        (
            "caac_admit_check",
            json!({"root": root, "request":absent, "manifest":absent, "evidence_run":root}),
        ),
    ] {
        let mut unknown = args.clone();
        unknown["force_approve"] = json!(true);
        let result = session.call(name, unknown);
        assert_eq!(result["isError"], true, "{result}");
        assert!(result["structuredContent"].is_null(), "{result}");
        assert!(
            result["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains("unknown field")
        );
        let result = session.call(name, args);
        assert_eq!(result["isError"], true, "{result}");
        assert!(result["structuredContent"].is_null(), "{result}");
    }
    assert_eq!(session.request("ping", json!({}))["result"], json!({}));
    assert!(fs::read_dir(root).unwrap().next().is_none());
}

#[test]
fn mcp_impact_matches_cli_for_a_revision_pair() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let binding = "examples/pigeonmq-conflict/binding.json";
    let result = Session::open().call(
        "caac_impact",
        json!({"root":root,"base":"HEAD","head":"HEAD","bindings":[binding]}),
    );
    let expected = cli_report(
        root,
        &[
            "impact",
            "--base",
            "HEAD",
            "--head",
            "HEAD",
            "--binding",
            binding,
        ],
        0,
    );
    assert_eq!(payload(&result), &expected);
    assert_eq!(expected["affected_bindings"][0]["status"], "unchanged");
}
