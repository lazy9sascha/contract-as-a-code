mod negative_control;
mod python_runner;

use crate::{
    candidate::digest, checker, observation_compare::json_values_match, source_intake::read_regular,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, value::RawValue};
use std::{
    collections::{BTreeMap, BTreeSet},
    env, fs, io,
    path::{Component, Path, PathBuf},
    process::{Command, Output, Stdio},
};

const CARGO_FORMAT: &str = "caac-cargo-evidence-v1";
const COMMAND_FORMAT: &str = "caac-command-evidence-v1";
const FILE_LIMIT: usize = 128 * 1024 * 1024;
const OBSERVATION_PREFIX: &[u8] = b"CAAC_OBSERVATION ";
const BINDING_MISMATCH: &str =
    "Receipt does not match the checkout's evidence binding. Run the evidence again.";
const BINDING_MISMATCH_CODE: &str = "evidence-binding-mismatch";

pub enum Action {
    Run,
    Check,
}

#[derive(Clone, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Binding {
    pub(crate) contract: String,
    pub(crate) clause: String,
    pub(crate) clause_text: String,
    pub(crate) case: String,
    pub(crate) input: String,
    pub(crate) expected: String,
    pub(crate) test_file: String,
    pub(crate) target: String,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    test: Option<String>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    command: Option<Vec<String>>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    require_test_failure: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    observation: Option<ObservationFormat>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    negative_control: Option<negative_control::Spec>,
}

fn present<'de, D: serde::Deserializer<'de>, T: Deserialize<'de>>(
    deserializer: D,
) -> Result<Option<T>, D::Error> {
    T::deserialize(deserializer).map(Some)
}

enum Runner<'a> {
    Cargo {
        target: &'a str,
        test: &'a str,
    },
    Command {
        program: &'a str,
        args: &'a [String],
    },
}

impl Runner<'_> {
    fn format(&self) -> &'static str {
        match self {
            Self::Cargo { .. } => CARGO_FORMAT,
            Self::Command { .. } => COMMAND_FORMAT,
        }
    }
}

impl Binding {
    pub(crate) fn requires_observation(&self) -> bool {
        self.observation.is_some()
    }

    pub(crate) fn detects_empty_selection(&self) -> bool {
        self.target != "command"
            || self.negative_control.is_some()
            || self.observation.is_some()
            || self.require_test_failure == Some(true)
    }

    fn unchecked_control(&self) -> bool {
        self.target == "command"
            && self.negative_control.is_some()
            && self.require_test_failure == Some(false)
    }

    pub(crate) fn bound_paths(&self) -> impl Iterator<Item = &str> {
        [self.contract.as_str(), self.test_file.as_str()]
            .into_iter()
            .chain(self.negative_control.iter().map(|spec| spec.file.as_str()))
    }

    fn runner(&self) -> Result<Runner<'_>, String> {
        if self.target == "command" {
            if self.test.is_some() {
                return Err("Omit test when target is command".into());
            }
            let Some([program, args @ ..]) = self.command.as_deref() else {
                return Err("Provide a nonempty command argument list".into());
            };
            if program.trim().is_empty()
                || std::iter::once(program)
                    .chain(args)
                    .any(|arg| arg.contains('\0'))
            {
                return Err("Provide an executable and arguments without NUL bytes".into());
            }
            return Ok(Runner::Command { program, args });
        }
        if self.require_test_failure == Some(true) {
            return Err("Use require_test_failure only with target command".into());
        }
        if self.command.is_some() {
            return Err("Use target command for a command argument list".into());
        }
        let test = self
            .test
            .as_deref()
            .filter(|name| !name.trim().is_empty() && !name.starts_with('-'));
        match test {
            Some(test)
                if !self.target.is_empty()
                    && self
                        .target
                        .bytes()
                        .all(|byte| byte.is_ascii_alphanumeric() || b"-_".contains(&byte)) =>
            {
                Ok(Runner::Cargo {
                    target: &self.target,
                    test,
                })
            }
            _ => Err("Select a named Cargo integration test and target".into()),
        }
    }

    fn validate_paths(&self) -> Result<(), String> {
        path_inside(&self.contract)?;
        path_inside(&self.test_file)?;
        if let Some(spec) = &self.negative_control {
            spec.validate()?;
        }
        Ok(())
    }
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum ObservationFormat {
    Json,
}

#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Observation {
    pub(crate) expected: Box<RawValue>,
    pub(crate) actual: Box<RawValue>,
}

impl Observation {
    fn matches(&self, other: &Self) -> Result<bool, String> {
        Ok(json_values_match(&self.expected, &other.expected)?
            && json_values_match(&self.actual, &other.actual)?)
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum ResultKind {
    Passed,
    Failed,
    NotRun,
    ExecutionError,
}

#[derive(Serialize, Deserialize, PartialEq, Eq)]
struct FileRevision {
    sha256: String,
    executable: bool,
    symlink: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    gitlink: Option<String>,
}

type Snapshot = BTreeMap<String, FileRevision>;

#[derive(Clone, Serialize, Deserialize)]
struct TestRecord {
    #[serde(skip_serializing_if = "Option::is_none")]
    executable_sha256: Option<String>,
    stdout_sha256: String,
    stderr_sha256: String,
    exit_status: Option<i32>,
}

#[derive(Serialize, Deserialize)]
struct Receipt {
    format: String,
    binding_path: String,
    binding: Binding,
    revisions: Snapshot,
    result: ResultKind,
    reason: Option<String>,
    test: Option<TestRecord>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    observation: Option<Observation>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    zero_trust: Option<ZeroTrustRecord>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    negative_control: Option<negative_control::Record>,
}

#[derive(Serialize, Deserialize)]
struct ZeroTrustRecord {
    env_isolated: bool,
    clean_checkout_required: bool,
}

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum VerificationMode {
    ReceiptOnly,
    Reverified,
}

impl VerificationMode {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::ReceiptOnly => "receipt-only",
            Self::Reverified => "reverified",
        }
    }
}

#[derive(Serialize)]
struct IsolationPolicy {
    env_cleared: bool,
    private_home_and_tmpdir: bool,
    clean_checkout_required: bool,
    os_sandbox: bool,
    network_sandbox: bool,
    permission_isolation: bool,
}

#[derive(Serialize)]
pub struct Report {
    clause: Option<String>,
    pub(crate) test: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    target: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) command: Option<Vec<String>>,
    pub(crate) result: ResultKind,
    pub(crate) freshness: &'static str,
    verdict: &'static str,
    pub(crate) changed_paths: Vec<String>,
    pub(crate) reason: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) observation: Option<Observation>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) code: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    zero_trust: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    reverified: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) verification_mode: Option<VerificationMode>,
    #[serde(skip_serializing_if = "Option::is_none")]
    isolation_policy: Option<IsolationPolicy>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) negative_control: Option<negative_control::Record>,
}

impl Report {
    pub fn exit_code(&self) -> i32 {
        if self.code.is_some() {
            return 1;
        }
        match (self.verdict, self.result) {
            ("pass", _) => 0,
            (_, ResultKind::ExecutionError) => 2,
            _ => 1,
        }
    }

    pub(crate) fn is_stale(&self) -> bool {
        self.freshness == "stale"
    }

    pub(crate) fn test_passed(&self) -> bool {
        self.result == ResultKind::Passed
    }

    pub(crate) fn binding_mismatched(&self) -> bool {
        self.code == Some(BINDING_MISMATCH_CODE)
    }

    fn not_run(reason: &str) -> Self {
        Self {
            clause: None,
            test: None,
            target: None,
            command: None,
            result: ResultKind::NotRun,
            freshness: "unavailable",
            verdict: "blocked",
            changed_paths: Vec::new(),
            reason: Some(reason.into()),
            observation: None,
            code: None,
            zero_trust: None,
            reverified: None,
            verification_mode: None,
            isolation_policy: None,
            negative_control: None,
        }
    }

    fn block(&mut self, code: &'static str, reason: impl Into<String>) {
        self.verdict = "blocked";
        self.code = Some(code);
        self.reason = Some(reason.into());
    }

    fn use_isolation(&mut self) {
        self.zero_trust = Some(true);
        self.isolation_policy = Some(IsolationPolicy {
            env_cleared: true,
            private_home_and_tmpdir: true,
            clean_checkout_required: true,
            os_sandbox: false,
            network_sandbox: false,
            permission_isolation: false,
        });
    }

    fn dirty(&mut self) {
        self.use_isolation();
        self.block(
            "dirty-checkout",
            "Use a clean Git checkout with no staged, modified, or untracked files.",
        );
    }

    fn unproven_selection(&mut self) {
        self.use_isolation();
        self.block(
            "unproven-selection",
            "CAAC cannot show which test this command ran. Add negative_control or observation to the binding.",
        );
    }
}

pub(crate) struct CheckedReceipt {
    pub(crate) report: Report,
    pub(crate) sha256: String,
    pub(crate) binding: Binding,
    pub(crate) contract_sha256: Option<String>,
    pub(crate) binding_sha256: Option<String>,
}

pub(crate) enum CheckError {
    WrongBinding,
    Input(String),
}

impl From<String> for CheckError {
    fn from(error: String) -> Self {
        Self::Input(error)
    }
}

pub(crate) fn path_inside(path: &str) -> Result<&Path, String> {
    let name = Path::new(path);
    if path.is_empty()
        || path
            .split('/')
            .any(|part| matches!(part, "" | "." | ".." | ".git"))
        || !name
            .components()
            .all(|part| matches!(part, Component::Normal(_)))
        || path.contains('\\')
    {
        return Err(format!("Use a repository-relative file path: {path}"));
    }
    Ok(name)
}

fn command_output(command: &mut Command) -> Result<Output, String> {
    command
        .stdin(Stdio::null())
        .output()
        .map_err(|error| error.to_string())
}

struct ChildEnvironment {
    temp: PathBuf,
    home: Option<PathBuf>,
}

impl ChildEnvironment {
    fn new(private: &Path, zero_trust: bool) -> Result<Self, String> {
        let temp = private.join("temp");
        let home = zero_trust.then(|| private.join("home"));
        for directory in std::iter::once(&temp).chain(home.iter()) {
            fs::create_dir(directory).map_err(|error| error.to_string())?;
        }
        Ok(Self { temp, home })
    }

    fn apply(&self, command: &mut Command) {
        if let Some(home) = &self.home {
            command
                .env_clear()
                .envs(env::var_os("PATH").map(|path| ("PATH", path)))
                .env("TMPDIR", &self.temp)
                .env("HOME", home)
                .env("GIT_CONFIG_NOSYSTEM", "1");
        } else {
            command
                .env("TMPDIR", &self.temp)
                .env("TMP", &self.temp)
                .env("TEMP", &self.temp);
        }
    }

    fn apply_cargo(&self, command: &mut Command) -> Result<(), String> {
        self.apply(command);
        if self.home.is_some() {
            for (name, default) in [("CARGO_HOME", ".cargo"), ("RUSTUP_HOME", ".rustup")] {
                let path = env::var_os(name)
                    .filter(|value| !value.is_empty())
                    .map(PathBuf::from)
                    .or_else(|| {
                        env::home_dir()
                            .map(|home| home.join(default))
                            .filter(|path| path.is_dir())
                    });
                if let Some(path) = path {
                    command.env(
                        name,
                        std::path::absolute(path).map_err(|error| error.to_string())?,
                    );
                }
            }
        }
        Ok(())
    }
}

fn git(
    root: &Path,
    args: &[&str],
    isolation: Option<&ChildEnvironment>,
) -> Result<Vec<u8>, String> {
    let mut command = Command::new("git");
    command.current_dir(root);
    if let Some(environment) = isolation {
        environment.apply(&mut command);
        command.args([
            "--no-optional-locks",
            "-c",
            "core.fsmonitor=false",
            "-c",
            "core.untrackedCache=false",
        ]);
    }
    let output = command_output(command.args(args))?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).trim().to_owned());
    }
    Ok(output.stdout)
}

fn executable(meta: &fs::Metadata) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        meta.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        let _ = meta;
        false
    }
}

fn link_target(root: &Path, source: &Path) -> Result<PathBuf, String> {
    let target = fs::read_link(source).map_err(|error| error.to_string())?;
    let resolved = source.canonicalize().map_err(|error| error.to_string())?;
    if target.is_absolute()
        || !resolved.starts_with(root)
        || resolved.starts_with(root.join(".git"))
    {
        return Err(format!(
            "Link must stay inside the checkout: {}",
            source.display()
        ));
    }
    Ok(target)
}

fn stage_link(target: &Path, destination: &Path) -> Result<(), String> {
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(target, destination).map_err(|error| error.to_string())
    }
    #[cfg(not(unix))]
    {
        let _ = target;
        Err(format!(
            "Cannot stage a symbolic link on this platform: {}",
            destination.display()
        ))
    }
}

fn index_gitlinks(
    root: &Path,
    isolation: Option<&ChildEnvironment>,
) -> Result<BTreeMap<String, String>, String> {
    let data = git(root, &["ls-files", "--stage", "-z"], isolation)?;
    let data = std::str::from_utf8(&data).map_err(|_| "Evidence paths must use UTF-8")?;
    parse_gitlinks(data)
}

pub(crate) fn check_submodules(root: &Path, index: &str) -> Result<(), String> {
    for (name, commit) in parse_gitlinks(index)? {
        capture_gitlink(&root.join(&name), None, &name, &commit)?;
    }
    Ok(())
}

fn parse_gitlinks(data: &str) -> Result<BTreeMap<String, String>, String> {
    let mut links = BTreeMap::new();
    for entry in data.split_terminator('\0') {
        let (metadata, name) = entry.split_once('\t').ok_or("Invalid Git index entry")?;
        let mut fields = metadata.split_whitespace();
        if let (Some("160000"), Some(commit), Some(stage)) =
            (fields.next(), fields.next(), fields.next())
        {
            if stage != "0" {
                return Err(format!("Resolve the submodule index conflict at {name}"));
            }
            links.insert(name.to_owned(), commit.to_owned());
        }
    }
    Ok(links)
}

fn capture_gitlink(
    source: &Path,
    staged: Option<&Path>,
    name: &str,
    commit: &str,
) -> Result<FileRevision, String> {
    let state = match fs::symlink_metadata(source) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => "absent",
        Err(error) => return Err(format!("{name}: {error}")),
        Ok(meta) => {
            if !meta.is_dir()
                || source.canonicalize().ok().as_deref() != Some(source)
                || fs::read_dir(source)
                    .map_err(|error| format!("{name}: {error}"))?
                    .next()
                    .is_some()
            {
                return Err(format!(
                    "Evidence cannot capture a populated Git submodule: {name}"
                ));
            }
            if let Some(staged) = staged {
                fs::create_dir_all(staged).map_err(|error| format!("{name}: {error}"))?;
            }
            "empty"
        }
    };
    Ok(FileRevision {
        sha256: digest(format!("gitlink {commit} {state}").as_bytes()),
        executable: false,
        symlink: false,
        gitlink: Some(commit.to_owned()),
    })
}

fn snapshot(
    root: &Path,
    destination: Option<&Path>,
    isolation: Option<&ChildEnvironment>,
) -> Result<Snapshot, String> {
    let gitlinks = index_gitlinks(root, isolation)?;
    let files = git(
        root,
        &[
            "ls-files",
            "-z",
            "--cached",
            "--others",
            "--exclude-standard",
        ],
        isolation,
    )?;
    let files = std::str::from_utf8(&files).map_err(|_| "Evidence paths must use UTF-8")?;
    let mut revisions = Snapshot::new();
    for name in files
        .split_terminator('\0')
        .chain(gitlinks.keys().map(String::as_str))
        .collect::<BTreeSet<_>>()
    {
        let relative = path_inside(name)?;
        let source = root.join(relative);
        let staged = destination.map(|destination| destination.join(relative));
        if let Some(commit) = gitlinks.get(name) {
            revisions.insert(
                name.to_owned(),
                capture_gitlink(&source, staged.as_deref(), name, commit)?,
            );
            continue;
        }
        let meta = match fs::symlink_metadata(&source) {
            Ok(meta) => meta,
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            Err(error) => return Err(format!("{name}: {error}")),
        };
        let parent = source.parent().unwrap();
        if parent.canonicalize().ok().as_deref() != Some(parent) {
            return Err(format!(
                "File parent must stay inside the checkout without links: {name}"
            ));
        }
        if let Some(staged) = &staged {
            fs::create_dir_all(staged.parent().unwrap()).map_err(|error| error.to_string())?;
        }
        let symlink = meta.is_symlink();
        let bytes = if symlink {
            let target = link_target(root, &source)?;
            if let Some(staged) = &staged {
                stage_link(&target, staged)?;
            }
            target.as_os_str().as_encoded_bytes().to_vec()
        } else {
            let bytes =
                read_regular(&source, FILE_LIMIT).map_err(|error| format!("{name}: {error}"))?;
            if let Some(staged) = &staged {
                fs::write(staged, &bytes).map_err(|error| error.to_string())?;
                fs::set_permissions(staged, meta.permissions())
                    .map_err(|error| error.to_string())?;
            }
            bytes
        };
        revisions.insert(
            name.to_owned(),
            FileRevision {
                sha256: digest(&bytes),
                executable: !symlink && executable(&meta),
                symlink,
                gitlink: None,
            },
        );
    }
    if let Some(destination) = destination {
        for (path, revision) in &revisions {
            if revision.symlink {
                link_target(destination, &destination.join(path))?;
            }
        }
    }
    Ok(revisions)
}

fn read_input(path: &Path) -> Result<Vec<u8>, String> {
    read_regular(path, FILE_LIMIT).map_err(|error| format!("{}: {error}", path.display()))
}

fn parse_json<T: for<'de> Deserialize<'de>>(path: &Path, bytes: &[u8]) -> Result<T, String> {
    serde_json::from_slice(bytes).map_err(|error| format!("{}: {error}", path.display()))
}

pub(crate) fn read_binding(path: &Path) -> Result<(Binding, String), String> {
    let bytes = read_input(path)?;
    let binding: Binding = parse_json(path, &bytes)?;
    binding.validate_paths()?;
    binding.runner()?;
    Ok((binding, digest(&bytes)))
}

fn assess_test(test: &str, exit_status: i32, stdout: &[u8]) -> Result<ResultKind, String> {
    let lines: Vec<_> = stdout.split(|byte| *byte == b'\n').collect();
    let passed = format!("test {test} ... ok");
    let failed = format!("test {test} ... FAILED");
    if lines
        .iter()
        .filter(|line| **line == b"running 1 test")
        .count()
        == 1
    {
        if exit_status == 0 && lines.contains(&passed.as_bytes()) {
            return Ok(ResultKind::Passed);
        }
        if exit_status == 101 && lines.contains(&failed.as_bytes()) {
            return Ok(ResultKind::Failed);
        }
    }
    Err(format!(
        "Expected exactly one executed test named {test}. See test.stdout."
    ))
}

fn expected_observation(binding: &Binding) -> Result<Option<Box<RawValue>>, String> {
    match binding.observation {
        None => Ok(None),
        Some(ObservationFormat::Json) => {
            let text = binding.expected.trim();
            let json = text
                .strip_prefix('`')
                .and_then(|text| text.strip_suffix('`'))
                .ok_or(
                    "Write the expected JSON as inline code in the case's Expected result cell",
                )?;
            serde_json::from_str(json)
                .map(Some)
                .map_err(|error| format!("Invalid expected JSON: {error}"))
        }
    }
}

#[derive(Clone, Copy)]
enum Trial {
    Baseline,
    NegativeControl,
}

fn assess_run(
    binding: &Binding,
    runner: &Runner<'_>,
    trial: Trial,
    exit_status: Option<i32>,
    stdout: &[u8],
    stderr: &[u8],
) -> Result<(ResultKind, Option<Observation>), String> {
    let exit = exit_status.ok_or("The test process terminated without an exit code.")?;
    let result = match runner {
        Runner::Cargo { test, .. } => assess_test(test, exit, stdout)?,
        Runner::Command { .. } if exit == 0 => ResultKind::Passed,
        Runner::Command { .. } => ResultKind::Failed,
    };
    let observation = match read_observation(binding, stdout) {
        Err(_) if matches!(runner, Runner::Command { .. }) && exit != 0 => None,
        other => other?,
    };
    let differs = match &observation {
        Some(value) => !json_values_match(&value.expected, &value.actual)?,
        None => false,
    };
    if let Runner::Command { program, args } = runner {
        let python = python_runner::PythonRunner::recognize(program, args);
        match trial {
            Trial::Baseline => {
                if exit == 0 && python.is_some_and(|runner| !runner.confirms(exit, stdout, stderr))
                {
                    return Err("The baseline summary must show at least one passed test. Check the test selection and runner output.".into());
                }
            }
            Trial::NegativeControl => negative_control::check_command(
                binding.require_test_failure,
                python,
                exit,
                stdout,
                stderr,
                differs,
            )?,
        }
    }
    Ok((
        if differs { ResultKind::Failed } else { result },
        observation,
    ))
}

fn read_observation(binding: &Binding, stdout: &[u8]) -> Result<Option<Observation>, String> {
    let Some(expected) = expected_observation(binding)? else {
        return Ok(None);
    };
    let mut observations = stdout
        .split(|byte| *byte == b'\n')
        .filter_map(|line| line.strip_prefix(OBSERVATION_PREFIX));
    let actual = match (observations.next(), observations.next()) {
        (Some(line), None) => serde_json::from_slice(line)
            .map_err(|error| format!("Invalid CAAC_OBSERVATION JSON: {error}"))?,
        _ => return Err("Expected exactly one CAAC_OBSERVATION line. See test.stdout.".into()),
    };
    Ok(Some(Observation { expected, actual }))
}

fn test_binary(
    output: &[u8],
    binding: &Binding,
    cargo_target: &str,
    source: &Path,
    target: &Path,
) -> Result<PathBuf, String> {
    let expected_source = source.join(&binding.test_file);
    let mut matches = Vec::new();
    for line in output
        .split(|byte| *byte == b'\n')
        .filter(|line| !line.is_empty())
    {
        let entry: Value = serde_json::from_slice(line).map_err(|error| error.to_string())?;
        if entry["reason"] == "compiler-artifact"
            && entry["target"]["name"] == cargo_target
            && entry["target"]["kind"] == serde_json::json!(["test"])
            && entry["profile"]["test"] == true
            && entry["target"]["src_path"].as_str().map(Path::new)
                == Some(expected_source.as_path())
            && let Some(path) = entry["executable"].as_str()
        {
            let path = Path::new(path)
                .canonicalize()
                .map_err(|error| error.to_string())?;
            if !path.starts_with(target) {
                return Err(
                    "Cargo reported a test binary outside the private build directory".into(),
                );
            }
            matches.push(path);
        }
    }
    match matches.as_slice() {
        [path] => Ok(path.clone()),
        _ => Err(format!(
            "Cargo did not build exactly one {} test target from {}",
            cargo_target, binding.test_file
        )),
    }
}

fn write_logs(out: &Path, step: &str, output: &Output) -> Result<(), String> {
    fs::write(out.join(format!("{step}.stdout")), &output.stdout)
        .and_then(|_| fs::write(out.join(format!("{step}.stderr")), &output.stderr))
        .map_err(|error| error.to_string())
}

fn run_test(
    source: &Path,
    private: &Path,
    out: &Path,
    receipt: &mut Receipt,
    trial: Trial,
) -> Result<ResultKind, String> {
    let binding = &receipt.binding;
    let contract =
        fs::read_to_string(source.join(&binding.contract)).map_err(|error| error.to_string())?;
    let diagnostics = checker::lint_required_case_text(
        &binding.contract,
        &contract,
        &binding.clause,
        &binding.clause_text,
        &binding.case,
        &binding.input,
        &binding.expected,
    );
    if !diagnostics.is_empty() {
        fs::write(
            out.join("lint.json"),
            serde_json::to_vec_pretty(&diagnostics).map_err(|error| error.to_string())?,
        )
        .map_err(|error| error.to_string())?;
        receipt.reason = Some("Contract or case binding failed. See lint.json.".into());
        return Ok(ResultKind::NotRun);
    }

    let target_dir = private.join("target");
    let environment = ChildEnvironment::new(private, receipt.zero_trust.is_some())?;
    let runner = binding.runner()?;
    let (test, executable_sha256) = match &runner {
        Runner::Cargo { target, test } => {
            let (output, hash) = run_cargo_test(
                source,
                &target_dir,
                out,
                binding,
                target,
                test,
                &environment,
            )?;
            (output, Some(hash))
        }
        Runner::Command { program, args } => {
            let executable = command_program(source, program)?;
            let mut command = Command::new(&executable);
            environment.apply(&mut command);
            let output = command_output(command.current_dir(source).args(*args))
                .map_err(|error| format!("Cannot run {program}: {error}"))?;
            (output, None)
        }
    };
    write_logs(out, "test", &test)?;
    receipt.test = Some(TestRecord {
        executable_sha256,
        stdout_sha256: digest(&test.stdout),
        stderr_sha256: digest(&test.stderr),
        exit_status: test.status.code(),
    });
    let (result, observation) = assess_run(
        binding,
        &runner,
        trial,
        test.status.code(),
        &test.stdout,
        &test.stderr,
    )?;
    receipt.observation = observation;
    Ok(result)
}

fn command_program(source: &Path, program: &str) -> Result<PathBuf, String> {
    let path = Path::new(program);
    if path.is_absolute() || path.file_name() == Some(path.as_os_str()) {
        return Ok(path.to_owned());
    }
    let relative = path_inside(program.strip_prefix("./").unwrap_or(program))?;
    Ok(source.join(relative))
}

fn run_cargo_test(
    source: &Path,
    target_dir: &Path,
    out: &Path,
    binding: &Binding,
    cargo_target: &str,
    test_name: &str,
    environment: &ChildEnvironment,
) -> Result<(Output, String), String> {
    let build_environment = if environment.home.is_some() {
        let directory = target_dir.with_file_name("build-env");
        fs::create_dir(&directory).map_err(|error| error.to_string())?;
        Some(ChildEnvironment::new(&directory, true)?)
    } else {
        None
    };
    let mut command = Command::new("cargo");
    build_environment
        .as_ref()
        .unwrap_or(environment)
        .apply_cargo(&mut command)?;
    let build = command_output(
        command
            .current_dir(source)
            .env("CARGO_TARGET_DIR", target_dir)
            .env("CARGO_BUILD_BUILD_DIR", target_dir)
            .env("RUSTC_WRAPPER", "")
            .env("RUSTC_WORKSPACE_WRAPPER", "")
            .args([
                "test",
                "--offline",
                "--locked",
                "--test",
                cargo_target,
                "--no-run",
                "--message-format=json",
            ]),
    )?;
    write_logs(out, "build", &build)?;
    if !build.status.success() {
        return Err("Cargo could not build the test. See build.stderr and build.stdout.".into());
    }
    let binary = test_binary(&build.stdout, binding, cargo_target, source, target_dir)?;
    let executable_sha256 = digest(&read_regular(&binary, FILE_LIMIT)?);
    let mut command = Command::new(&binary);
    environment.apply(&mut command);
    command.current_dir(source).args(["--exact", test_name]);
    if binding.observation.is_some() {
        command.arg("--show-output");
    }
    Ok((command_output(&mut command)?, executable_sha256))
}

fn verify_test_logs(
    binding: &Binding,
    out: &Path,
    record: &TestRecord,
    recorded_observation: Option<&Observation>,
    trial: Trial,
) -> Result<ResultKind, String> {
    let runner = binding.runner()?;
    if matches!(runner, Runner::Cargo { .. }) && record.executable_sha256.is_none() {
        return Err("Cargo receipt has no executable digest".into());
    }
    let stdout = read_regular(&out.join("test.stdout"), FILE_LIMIT)?;
    let stderr = read_regular(&out.join("test.stderr"), FILE_LIMIT)?;
    let (result, observation) = assess_run(
        binding,
        &runner,
        trial,
        record.exit_status,
        &stdout,
        &stderr,
    )
    .map_err(|error| format!("{error} Run the evidence again."))?;
    let observation_matches = match (observation.as_ref(), recorded_observation) {
        (Some(computed), Some(recorded)) => computed.matches(recorded)?,
        (None, None) => true,
        _ => false,
    };
    if digest(&stdout) != record.stdout_sha256
        || digest(&stderr) != record.stderr_sha256
        || !observation_matches
    {
        return Err("Test logs do not match the recorded run".into());
    }
    Ok(result)
}

fn verify_receipt(out: &Path, receipt: &Receipt) -> Result<(), String> {
    let runner = receipt.binding.runner()?;
    receipt.binding.validate_paths()?;
    if receipt.format != runner.format() {
        return Err("Unsupported evidence receipt format".into());
    }
    if matches!(runner, Runner::Command { .. }) {
        require_regular_test_file(&receipt.binding, &receipt.revisions)?;
    }
    if matches!(receipt.result, ResultKind::Passed | ResultKind::Failed) {
        let record = receipt.test.as_ref().ok_or("Receipt has no test record")?;
        let baseline = verify_test_logs(
            &receipt.binding,
            out,
            record,
            receipt.observation.as_ref(),
            Trial::Baseline,
        )?;
        let result = match (&receipt.negative_control, baseline) {
            (Some(control), ResultKind::Passed) => {
                control.verify(receipt, out)?;
                control.result()
            }
            (Some(_), _) => return Err("Negative control requires a passing baseline".into()),
            (None, ResultKind::Passed) if receipt.binding.negative_control.is_some() => {
                return Err("Passing baseline has no negative control record".into());
            }
            (None, result) => result,
        };
        if result != receipt.result {
            return Err("Test logs do not match the recorded run".into());
        }
    } else if receipt.observation.is_some() || receipt.negative_control.is_some() {
        return Err("Receipt records an observation or control without a completed run".into());
    }
    Ok(())
}

fn report(current: &Snapshot, receipt: &Receipt) -> Report {
    let changed_paths: Vec<_> = current
        .keys()
        .chain(receipt.revisions.keys())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .filter(|path| current.get(*path) != receipt.revisions.get(*path))
        .cloned()
        .collect();
    let clean = changed_paths.is_empty();
    let mut report = Report {
        clause: Some(receipt.binding.clause.clone()),
        test: receipt.binding.test.clone(),
        target: receipt.binding.command.as_ref().map(|_| "command"),
        command: receipt.binding.command.clone(),
        result: receipt.result,
        freshness: if clean { "current" } else { "stale" },
        verdict: if clean && receipt.result == ResultKind::Passed {
            "pass"
        } else {
            "blocked"
        },
        changed_paths,
        reason: receipt.reason.clone(),
        observation: receipt.observation.clone(),
        code: None,
        zero_trust: None,
        reverified: None,
        verification_mode: None,
        isolation_policy: None,
        negative_control: receipt.negative_control.clone(),
    };
    if receipt
        .negative_control
        .as_ref()
        .is_some_and(|control| control.status == negative_control::Status::FalseGreenTest)
    {
        report.block(
            "false-green-test",
            "The test still passed after the declared mutation.",
        );
    }
    report
}

fn checkout_selection<'a>(
    root: &Path,
    binding_path: &'a str,
    isolation: Option<&ChildEnvironment>,
) -> Result<(PathBuf, &'a Path), String> {
    let root = root.canonicalize().map_err(|error| error.to_string())?;
    let binding_file = path_inside(binding_path)?;
    if git(&root, &["rev-parse", "--show-prefix"], isolation)? != b"\n" {
        return Err("Set --root to the Git checkout root".into());
    }
    Ok((root, binding_file))
}

fn regular_revision(receipt: &Receipt, path: &str) -> Option<String> {
    receipt
        .revisions
        .get(path)
        .filter(|revision| !revision.symlink && revision.gitlink.is_none())
        .map(|revision| revision.sha256.clone())
}

fn matching_binding(receipt: &Receipt, root: &Path) -> Result<Option<Binding>, String> {
    let (binding, sha256) = read_binding(&root.join(&receipt.binding_path))?;
    let matches = binding == receipt.binding
        && regular_revision(receipt, &receipt.binding_path).as_deref() == Some(sha256.as_str());
    Ok(matches.then_some(binding))
}

pub(crate) fn check_receipt(
    root: &Path,
    binding_path: &str,
    out: &Path,
) -> Result<Option<CheckedReceipt>, CheckError> {
    let (root, _) = checkout_selection(root, binding_path, None)?;
    let Some((receipt, sha256)) = read_receipt(binding_path, out)? else {
        return Ok(None);
    };
    let mut report = report(&snapshot(&root, None, None)?, &receipt);
    report.verification_mode = Some(VerificationMode::ReceiptOnly);
    if !report.is_stale() {
        if matching_binding(&receipt, &root)?.is_none() {
            report.block(BINDING_MISMATCH_CODE, BINDING_MISMATCH);
        } else if let Some(control) = &receipt.negative_control {
            control.verify_mutation(&receipt, &root)?;
        }
    }
    let checked = CheckedReceipt {
        sha256,
        contract_sha256: regular_revision(&receipt, &receipt.binding.contract),
        binding_sha256: regular_revision(&receipt, binding_path),
        report,
        binding: receipt.binding,
    };
    Ok(Some(checked))
}

fn read_receipt(binding_path: &str, out: &Path) -> Result<Option<(Receipt, String)>, CheckError> {
    let path = out.join("receipt.json");
    if !path.try_exists().map_err(|error| error.to_string())? {
        return Ok(None);
    }
    let bytes = read_input(&path)?;
    let receipt: Receipt = parse_json(&path, &bytes)?;
    if receipt.binding_path != binding_path {
        return Err(CheckError::WrongBinding);
    }
    verify_receipt(out, &receipt)?;
    Ok(Some((receipt, digest(&bytes))))
}

#[derive(Serialize)]
pub struct CheckReport {
    #[serde(skip)]
    pub(crate) binding: Option<Binding>,
    #[serde(flatten)]
    pub(crate) report: Report,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) receipt_sha256: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) contract_sha256: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) binding_sha256: Option<String>,
}

impl From<CheckedReceipt> for CheckReport {
    fn from(checked: CheckedReceipt) -> Self {
        Self {
            binding: Some(checked.binding),
            report: checked.report,
            receipt_sha256: Some(checked.sha256),
            contract_sha256: checked.contract_sha256,
            binding_sha256: checked.binding_sha256,
        }
    }
}

pub fn check(root: &Path, binding_path: &str, out: &Path) -> Result<CheckReport, String> {
    match check_receipt(root, binding_path, out) {
        Ok(Some(checked)) if checked.report.binding_mismatched() => Err(BINDING_MISMATCH.into()),
        Ok(Some(checked)) => Ok(checked.into()),
        Ok(None) => Ok(CheckReport {
            binding: None,
            report: missing_receipt(),
            receipt_sha256: None,
            contract_sha256: None,
            binding_sha256: None,
        }),
        Err(CheckError::WrongBinding) => {
            Err("Receipt was created for a different binding path".into())
        }
        Err(CheckError::Input(error)) => Err(error),
    }
}

fn require_regular_test_file(binding: &Binding, revisions: &Snapshot) -> Result<(), String> {
    if !revisions
        .get(&binding.test_file)
        .is_some_and(|revision| !revision.symlink && revision.gitlink.is_none())
    {
        return Err(format!(
            "Command test_file must be a regular file in the source snapshot: {}",
            binding.test_file
        ));
    }
    Ok(())
}

fn missing_receipt() -> Report {
    let mut report = Report::not_run("No execution receipt has been published");
    report.verification_mode = Some(VerificationMode::ReceiptOnly);
    report
}

struct Workspace {
    _temporary: tempfile::TempDir,
    private_root: PathBuf,
    git_environment: Option<ChildEnvironment>,
}

impl Workspace {
    fn new(root: &Path, zero_trust: bool) -> Result<Self, String> {
        let temporary = tempfile::tempdir().map_err(|error| error.to_string())?;
        let private_root = temporary
            .path()
            .canonicalize()
            .map_err(|error| error.to_string())?;
        if private_root.starts_with(root) {
            return Err("Set the temporary directory outside the source checkout".into());
        }
        let git_environment = if zero_trust {
            let directory = private_root.join("git-env");
            fs::create_dir(&directory).map_err(|error| error.to_string())?;
            Some(ChildEnvironment::new(&directory, true)?)
        } else {
            None
        };
        Ok(Self {
            _temporary: temporary,
            private_root,
            git_environment,
        })
    }

    fn source(&self) -> PathBuf {
        self.private_root.join("source")
    }

    fn is_dirty(&self, root: &Path) -> Result<bool, String> {
        let Some(environment) = &self.git_environment else {
            return Ok(false);
        };
        let stdout = git(
            root,
            &[
                "status",
                "--porcelain=v1",
                "--untracked-files=all",
                "--ignore-submodules=none",
            ],
            Some(environment),
        )?;
        Ok(!stdout.is_empty())
    }

    fn capture(&self, root: &Path) -> Result<Snapshot, String> {
        let revisions = snapshot(root, Some(&self.source()), self.git_environment.as_ref())?;
        if revisions != self.current(root)? {
            return Err("Source changed during capture. Retry from stable inputs.".into());
        }
        Ok(revisions)
    }

    fn current(&self, root: &Path) -> Result<Snapshot, String> {
        snapshot(root, None, self.git_environment.as_ref())
    }
}

fn dirty_checkout() -> Report {
    let mut report = Report::not_run("The test did not run.");
    report.dirty();
    report
}

pub fn execute(
    action: Action,
    root: &Path,
    binding_path: &str,
    out: &Path,
) -> Result<Report, String> {
    execute_with_isolation(action, root, binding_path, out, false)
}

pub fn execute_with_isolation(
    action: Action,
    root: &Path,
    binding_path: &str,
    out: &Path,
    zero_trust: bool,
) -> Result<Report, String> {
    if matches!(action, Action::Check) && !zero_trust {
        return check(root, binding_path, out).map(|checked| checked.report);
    }

    let root = root.canonicalize().map_err(|error| error.to_string())?;
    let workspace = Workspace::new(&root, zero_trust)?;
    let (root, binding_file) =
        checkout_selection(&root, binding_path, workspace.git_environment.as_ref())?;
    if workspace.is_dirty(&root)? {
        return Ok(dirty_checkout());
    }
    match action {
        Action::Run => run_evidence(&root, binding_file, binding_path, out, &workspace),
        Action::Check => reverify_evidence(&root, binding_path, out, &workspace),
    }
}

fn prepare_receipt(
    binding: Binding,
    binding_path: &str,
    revisions: Snapshot,
    zero_trust: bool,
) -> Result<Receipt, String> {
    let runner = binding.runner()?;
    let mut required_files = vec![binding.contract.as_str(), binding.test_file.as_str()];
    match runner {
        Runner::Cargo { .. } => required_files.extend(["Cargo.toml", "Cargo.lock"]),
        Runner::Command { .. } => require_regular_test_file(&binding, &revisions)?,
    }
    for name in required_files {
        if !revisions.contains_key(name) {
            return Err(format!(
                "Required input is missing from the source snapshot: {name}"
            ));
        }
    }
    if !checker::valid_id(&binding.clause)
        || [
            &binding.clause_text,
            &binding.case,
            &binding.input,
            &binding.expected,
        ]
        .iter()
        .any(|field| field.trim().is_empty())
    {
        return Err("Use a valid clause and nonempty case fields".into());
    }
    expected_observation(&binding)?;
    Ok(Receipt {
        format: runner.format().into(),
        binding_path: binding_path.into(),
        binding,
        revisions,
        result: ResultKind::NotRun,
        reason: None,
        test: None,
        observation: None,
        zero_trust: zero_trust.then_some(ZeroTrustRecord {
            env_isolated: true,
            clean_checkout_required: true,
        }),
        negative_control: None,
    })
}

fn execute_receipt(workspace: &Workspace, out: &Path, receipt: &mut Receipt, trial: Trial) {
    receipt.result = match run_test(
        &workspace.source(),
        &workspace.private_root,
        out,
        receipt,
        trial,
    ) {
        Ok(result) => result,
        Err(error) => {
            receipt.reason = Some(error);
            ResultKind::ExecutionError
        }
    };
}

fn run_evidence(
    root: &Path,
    binding_file: &Path,
    binding_path: &str,
    out: &Path,
    workspace: &Workspace,
) -> Result<Report, String> {
    let out = std::path::absolute(out).map_err(|error| error.to_string())?;
    let out_parent = out
        .parent()
        .ok_or("Provide a new evidence directory")?
        .canonicalize()
        .map_err(|error| error.to_string())?;
    if out_parent.starts_with(root) {
        return Err("Put the evidence directory outside the source checkout".into());
    }
    let revisions = workspace.capture(root)?;
    if workspace.is_dirty(root)? {
        return Ok(dirty_checkout());
    }
    let (binding, _) = read_binding(&workspace.source().join(binding_file))?;
    let zero_trust = workspace.git_environment.is_some();
    let mut receipt = prepare_receipt(binding, binding_path, revisions, zero_trust)?;
    if zero_trust && !receipt.binding.detects_empty_selection() {
        let mut report = Report::not_run("The test did not run.");
        report.unproven_selection();
        return Ok(report);
    }
    let control = negative_control::Prepared::from_baseline(root, workspace, &receipt)?;
    if control.is_some() && workspace.is_dirty(root)? {
        return Ok(dirty_checkout());
    }
    fs::create_dir(&out).map_err(|error| error.to_string())?;
    execute_receipt(workspace, &out, &mut receipt, Trial::Baseline);
    if receipt.result == ResultKind::Passed
        && let Some(control) = control
    {
        let record = control.run(&out)?;
        receipt.result = record.result();
        receipt.negative_control = Some(record);
    }
    let pending = out.join("receipt.pending");
    let bytes = serde_json::to_vec_pretty(&receipt).map_err(|error| error.to_string())?;
    fs::write(&pending, bytes)
        .and_then(|_| fs::rename(&pending, out.join("receipt.json")))
        .map_err(|error| error.to_string())?;
    let mut report = report(&workspace.current(root)?, &receipt);
    if zero_trust {
        report.use_isolation();
        if workspace.is_dirty(root)? {
            report.dirty();
        }
    }
    Ok(report)
}

fn reverify_evidence(
    root: &Path,
    binding_path: &str,
    out: &Path,
    workspace: &Workspace,
) -> Result<Report, String> {
    let receipt = match read_receipt(binding_path, out) {
        Ok(Some((receipt, _))) => receipt,
        Ok(None) => {
            let mut report = missing_receipt();
            report.use_isolation();
            return Ok(report);
        }
        Err(CheckError::WrongBinding) => {
            return Err("Receipt was created for a different binding path".into());
        }
        Err(CheckError::Input(error)) => return Err(error),
    };
    let revisions = workspace.capture(root)?;
    if workspace.is_dirty(root)? {
        return Ok(dirty_checkout());
    }
    let mut historical = report(&revisions, &receipt);
    historical.use_isolation();
    historical.verification_mode = Some(VerificationMode::ReceiptOnly);
    historical.reverified = Some(false);
    if historical.exit_code() != 0 {
        return Ok(historical);
    }

    let binding = matching_binding(&receipt, &workspace.source())?.ok_or(BINDING_MISMATCH)?;
    if !binding.detects_empty_selection() {
        historical.unproven_selection();
        return Ok(historical);
    }
    if let Some(control) = &receipt.negative_control {
        control.verify_mutation(&receipt, &workspace.source())?;
    }
    let mut replay = prepare_receipt(binding, binding_path, revisions, true)?;
    let control = negative_control::Prepared::from_baseline(root, workspace, &replay)?;
    if control.is_some() && workspace.is_dirty(root)? {
        return Ok(dirty_checkout());
    }
    let replay_logs = workspace.private_root.join("replay");
    fs::create_dir(&replay_logs).map_err(|error| error.to_string())?;
    execute_receipt(workspace, &replay_logs, &mut replay, Trial::Baseline);
    let replayed_control = if replay.result == ResultKind::Passed {
        control.map(|control| control.run(&replay_logs)).transpose()
    } else {
        Ok(None)
    };

    let mut checked = report(&workspace.current(root)?, &receipt);
    checked.use_isolation();
    checked.verification_mode = Some(VerificationMode::Reverified);
    checked.reverified = Some(false);
    if workspace.is_dirty(root)? {
        checked.dirty();
    } else if !checked.is_stale() {
        if replay.test.as_ref().and_then(|test| test.exit_status) == Some(0)
            && let (Some(original), Some(replayed)) = (&receipt.observation, &replay.observation)
            && !json_values_match(&original.actual, &replayed.actual)?
        {
            checked.block(
                "reverify-observation-mismatch",
                format!(
                    "The replay observed {}. The receipt recorded {}.",
                    replayed.actual, original.actual
                ),
            );
        } else if replay.result != ResultKind::Passed {
            checked.block(
                "reverify-failed",
                "The bound test did not pass in the isolated replay.",
            );
        } else {
            match replayed_control {
                Err(error) if receipt.binding.command.is_some() => {
                    return Err(format!("Isolated replay failed. {error}"));
                }
                Err(_) => checked.block(
                    "reverify-failed",
                    "The negative control did not complete the bound test in the isolated replay.",
                ),
                Ok(Some(record)) if record.status == negative_control::Status::FalseGreenTest => {
                    checked.negative_control = Some(record);
                    checked.block(
                        "false-green-test",
                        "The isolated replay still passed after the declared mutation.",
                    );
                }
                Ok(_) => checked.reverified = Some(true),
            }
        }
    }
    Ok(checked)
}
