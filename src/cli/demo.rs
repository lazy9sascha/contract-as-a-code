use caac::{
    execution_evidence::{Action, execute_with_isolation},
    init, output,
};
use clap::Command;
use serde_json::{Value, json};
use std::{env, error::Error, fs, path::Path, process};

const TEST: &str = "tests/starter_test.py";
const ECHO: &str = "return request";
const CONSTANT: &str = r#"return "ping""#;

type DemoResult = Result<(), Box<dyn Error>>;

pub(super) fn run(args: &[String]) -> i32 {
    let command = Command::new("demo")
        .bin_name("caac demo")
        .about("See why a passing test can miss a broken echo function.")
        .after_help("Uses git and python3 on PATH in a temporary repository.");
    if let Err(code) = super::parse_clap(command, args) {
        return code;
    }
    match demonstrate() {
        Ok(()) => 0,
        Err(error) => {
            eprintln!("ERROR: caac demo could not finish. {error}");
            2
        }
    }
}

fn demonstrate() -> DemoResult {
    let temp = output::private_tempdir("caac-demo-")?;
    let root = temp.path().join("echo");
    init::create(&root, "Echo", "ECHO", false)?;
    let contract = root.join(init::CONTRACT_FILE);
    let draft = fs::read_to_string(&contract)?;
    let (cases, _) = draft
        .split_once("\n## Open decisions")
        .ok_or("Missing starter decision")?;
    fs::write(&contract, cases)?;
    git(&root, &["init", "-q", "--template="])?;
    commit(&root)?;

    println!("ECHO-001 | Return the request unchanged.");
    let original = temp.path().join("original");
    verify(&root, &original, Expected::Pass)?;
    println!(r#"1. PASS     "ping" returned "ping". The receipt is current."#);

    let test = root.join(TEST);
    let source = fs::read_to_string(&test)?;
    fs::write(&test, source.replace(ECHO, CONSTANT))?;
    commit(&root)?;
    verify(&root, &original, Expected::Stale)?;
    println!("2. BLOCKED  Editing {TEST} made that receipt stale.");
    verify(&root, &temp.path().join("constant"), Expected::Pass)?;
    println!("3. PASS     `{CONSTANT}` passes the only test. It ignores every request.");

    fs::write(test, source)?;
    let file = root.join(init::EVIDENCE_FILE);
    let mut binding: Value = serde_json::from_slice(&fs::read(&file)?)?;
    binding["negative_control"] = json!({"file": TEST, "find": ECHO, "replace": CONSTANT});
    fs::write(&file, serde_json::to_vec(&binding)?)?;
    commit(&root)?;
    println!("CAAC restores `{ECHO}` and repeats the edit in a copy as a negative control.");
    verify(&root, &temp.path().join("ping"), Expected::FalseGreen)?;
    println!(r#"4. BLOCKED  false-green-test. Both versions returned "ping" for "ping"."#);

    let case = "Echo a different request";
    let input = "`pong`";
    let expected = "`\"pong\"`";
    fs::write(
        &contract,
        format!("{cases}| {case} | {input} | {expected} | ECHO-001 |\n"),
    )?;
    binding["case"] = json!(case);
    binding["input"] = json!(input);
    binding["expected"] = json!(expected);
    binding["command"] = json!(["python3", "-B", TEST, "pong"]);
    fs::write(file, serde_json::to_vec(&binding)?)?;
    commit(&root)?;
    verify(&root, &temp.path().join("pong"), Expected::Detected)?;
    println!(
        r#"5. PASS     detected-regression. "pong" returned "pong" here and "ping" in the copy."#
    );
    temp.close()?;
    println!(
        "If you used cargo run, install CAAC from its checkout with `cargo install --locked --path .`."
    );
    println!(
        r#"In your Python project's Git root, try `caac init --from-project . --title "My project"`."#
    );
    Ok(())
}

enum Expected {
    Pass,
    Stale,
    FalseGreen,
    Detected,
}

fn verify(root: &Path, out: &Path, expected: Expected) -> DemoResult {
    let action = match expected {
        Expected::Stale => Action::Check,
        _ => Action::Run,
    };
    let report = execute_with_isolation(action, root, init::EVIDENCE_FILE, out, true)?;
    let code = report.exit_code();
    let report = serde_json::to_value(report)?;
    let control = &report["negative_control"];
    let current = |input: &str| {
        report["freshness"] == "current"
            && report["observation"] == json!({"expected": input, "actual": input})
    };
    let constant = |status: &str| {
        control["status"] == status
            && control["exit_status"] == 0
            && control["observation"]["actual"] == "ping"
    };
    let verified = match expected {
        Expected::Pass => code == 0 && current("ping") && control.is_null(),
        Expected::Stale => {
            code == 1 && report["freshness"] == "stale" && report["changed_paths"] == json!([TEST])
        }
        Expected::FalseGreen => {
            code == 1
                && current("ping")
                && report["code"] == "false-green-test"
                && constant("false-green-test")
        }
        Expected::Detected => code == 0 && current("pong") && constant("detected-regression"),
    };
    if !verified {
        let reason = report["reason"].as_str().unwrap_or("Unexpected evidence");
        return Err(format!("{reason} (exit {code}, result {})", report["result"]).into());
    }
    Ok(())
}

fn commit(root: &Path) -> DemoResult {
    git(root, &["add", "."])?;
    git(
        root,
        &[
            "-c",
            "user.name=CAAC Demo",
            "-c",
            "user.email=demo@example.invalid",
            "commit",
            "-qm",
            "Record echo inputs",
        ],
    )
}

fn git(root: &Path, args: &[&str]) -> DemoResult {
    let output = process::Command::new("git")
        .current_dir(root)
        .env_clear()
        .envs(env::var_os("PATH").map(|path| ("PATH", path)))
        .env("HOME", root)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .args(args)
        .output()
        .map_err(|error| format!("Cannot run git. {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "git {} failed. {}",
            args[0],
            String::from_utf8_lossy(&output.stderr)
        )
        .into());
    }
    Ok(())
}
