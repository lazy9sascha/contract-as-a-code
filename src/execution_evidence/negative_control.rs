use super::{
    FILE_LIMIT, Observation, Receipt, ResultKind, Snapshot, TestRecord, Workspace, digest,
    execute_receipt, path_inside, prepare_receipt, python_runner::Summary, read_regular,
    verify_test_logs,
};
use serde::{Deserialize, Serialize};
use std::{fs, path::Path};

const LOG_DIRECTORY: &str = "negative-control";

pub(super) fn check_command(
    require_test_failure: Option<bool>,
    summary: Option<Summary>,
    exit: i32,
    stdout: &[u8],
    observation_differs: bool,
) -> Result<(), String> {
    if require_test_failure == Some(false)
        || (require_test_failure.is_none() && (exit == 0 || observation_differs))
    {
        return Ok(());
    }
    let markers = stdout
        .split(|byte| *byte == b'\n')
        .filter(|line| *line == b"CAAC_TEST_FAILED")
        .count();
    if matches!((exit, markers), (0, 0) | (1, 1)) {
        return Ok(());
    }
    if require_test_failure.is_none() && exit == 1 && summary.is_some_and(|summary| summary.failed)
    {
        return Ok(());
    }
    Err("The changed run did not prove a test failure. Run pytest or python -m unittest directly with a visible summary. Check collection, setup and skips. \
         Emit exactly one CAAC_TEST_FAILED line on stdout with exit 1, use a differing observation \
         with require_test_failure omitted, or accept any nonzero exit with require_test_failure: false.".into())
}

#[derive(Clone, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Spec {
    pub(super) file: String,
    find: String,
    replace: String,
}

impl Spec {
    pub(super) fn validate(&self) -> Result<(), String> {
        path_inside(&self.file)?;
        if self.find.is_empty() || self.find == self.replace {
            return Err(
                "Provide a nonempty negative_control.find and a different replacement.".into(),
            );
        }
        Ok(())
    }

    fn mutate(&self, root: &Path, revisions: &Snapshot) -> Result<String, String> {
        if !revisions
            .get(&self.file)
            .is_some_and(|file| !file.symlink && file.gitlink.is_none())
        {
            return Err(format!(
                "negative_control.file must be a regular captured file: {}",
                self.file
            ));
        }
        let bytes = read_regular(&root.join(&self.file), FILE_LIMIT)?;
        let mut content = String::from_utf8(bytes)
            .map_err(|_| format!("negative_control.file must be UTF-8: {}", self.file))?;
        let only_match = || {
            format!(
                "negative_control.find must match exactly once in {}",
                self.file
            )
        };
        let start = content.find(&self.find).ok_or_else(only_match)?;
        let next = start + self.find.chars().next().expect("nonempty find").len_utf8();
        if content[next..].contains(&self.find) {
            return Err(only_match());
        }
        content.replace_range(start..start + self.find.len(), &self.replace);
        Ok(content)
    }
}

#[derive(Clone, Copy, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(super) enum Status {
    DetectedRegression,
    FalseGreenTest,
}

impl Status {
    fn from_result(result: ResultKind) -> Option<Self> {
        match result {
            ResultKind::Failed => Some(Self::DetectedRegression),
            ResultKind::Passed => Some(Self::FalseGreenTest),
            _ => None,
        }
    }
}

#[derive(Clone, Deserialize, Serialize)]
pub(crate) struct Record {
    pub(super) status: Status,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    test_failure_checked: Option<bool>,
    pub(crate) file: String,
    mutated_sha256: String,
    #[serde(flatten)]
    test: TestRecord,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) observation: Option<Observation>,
}

impl Record {
    pub(crate) fn warning(&self) -> Option<&'static str> {
        (self.test_failure_checked == Some(false))
            .then_some("CAAC did not check for a test failure (require_test_failure: false).")
    }

    pub(crate) fn status_label(&self) -> &'static str {
        match self.status {
            Status::DetectedRegression => "detected-regression",
            Status::FalseGreenTest => "false-green-test",
        }
    }

    pub(super) fn result(&self) -> ResultKind {
        match self.status {
            Status::DetectedRegression => ResultKind::Passed,
            Status::FalseGreenTest => ResultKind::Failed,
        }
    }

    pub(super) fn verify(&self, receipt: &Receipt, out: &Path) -> Result<(), String> {
        let spec = receipt
            .binding
            .negative_control
            .as_ref()
            .ok_or("Unexpected negative control record")?;
        if self.test_failure_checked != receipt.binding.unchecked_control().then_some(false) {
            return Err("Negative control failure check does not match the binding. Run the evidence again.".into());
        }
        if self.file != spec.file
            || self.mutated_sha256.len() != 64
            || !self
                .mutated_sha256
                .bytes()
                .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
            || receipt.revisions.get(&spec.file).is_none_or(|file| {
                file.symlink || file.gitlink.is_some() || file.sha256 == self.mutated_sha256
            })
        {
            return Err("Negative control record does not match the captured file".into());
        }
        let result = verify_test_logs(
            &receipt.binding,
            &out.join(LOG_DIRECTORY),
            &self.test,
            self.observation.as_ref(),
            super::Trial::NegativeControl,
        )?;
        if Status::from_result(result) != Some(self.status) {
            return Err("Negative control logs do not match the recorded status".into());
        }
        Ok(())
    }

    pub(super) fn verify_mutation(&self, receipt: &Receipt, root: &Path) -> Result<(), String> {
        let spec = receipt
            .binding
            .negative_control
            .as_ref()
            .ok_or("Unexpected negative control record")?;
        if digest(spec.mutate(root, &receipt.revisions)?.as_bytes()) != self.mutated_sha256 {
            return Err("Negative control digest does not match the declared mutation".into());
        }
        Ok(())
    }
}

pub(super) struct Prepared {
    workspace: Workspace,
    trial: Receipt,
    file: String,
    mutated_sha256: String,
}

impl Prepared {
    pub(super) fn from_baseline(
        root: &Path,
        baseline_workspace: &Workspace,
        baseline: &Receipt,
    ) -> Result<Option<Self>, String> {
        let Some(spec) = &baseline.binding.negative_control else {
            return Ok(None);
        };

        let content = spec.mutate(&baseline_workspace.source(), &baseline.revisions)?;
        let isolated = baseline.zero_trust.is_some();
        let workspace = Workspace::new(root, isolated)?;
        let revisions = workspace.capture(root)?;
        if revisions != baseline.revisions {
            return Err(
                "Source changed between the baseline and negative control captures.".into(),
            );
        }
        let file = workspace.source().join(&spec.file);
        let permissions = fs::metadata(&file)
            .map_err(|error| error.to_string())?
            .permissions();
        fs::remove_file(&file)
            .and_then(|()| fs::write(&file, content.as_bytes()))
            .and_then(|()| fs::set_permissions(&file, permissions))
            .map_err(|error| format!("Cannot stage negative control for {}: {error}", spec.file))?;
        let trial = prepare_receipt(
            baseline.binding.clone(),
            &baseline.binding_path,
            revisions,
            isolated,
        )?;

        Ok(Some(Self {
            workspace,
            trial,
            file: spec.file.clone(),
            mutated_sha256: digest(content.as_bytes()),
        }))
    }

    pub(super) fn run(mut self, out: &Path) -> Result<Record, String> {
        let logs = out.join(LOG_DIRECTORY);
        fs::create_dir(&logs).map_err(|error| error.to_string())?;
        execute_receipt(
            &self.workspace,
            &logs,
            &mut self.trial,
            super::Trial::NegativeControl,
        );
        let status = Status::from_result(self.trial.result).ok_or_else(|| {
            format!(
                "Negative control did not complete the bound test. See negative-control logs. {}",
                self.trial.reason.unwrap_or_default()
            )
        })?;
        Ok(Record {
            status,
            test_failure_checked: self.trial.binding.unchecked_control().then_some(false),
            file: self.file,
            mutated_sha256: self.mutated_sha256,
            test: self
                .trial
                .test
                .ok_or("Negative control completed without a test record")?,
            observation: self.trial.observation,
        })
    }
}
