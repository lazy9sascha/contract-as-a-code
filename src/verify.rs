use crate::{
    execution_evidence::{self, Action, ResultKind, execute_with_isolation},
    feature_map::{self, Format, Selection},
};
use std::path::{Path, PathBuf};

pub struct Outcome {
    pub code: i32,
    pub message: String,
    pub results: Option<PathBuf>,
}

pub fn run(root: &Path, binding: &str) -> Result<Outcome, String> {
    let temporary = crate::output::private_tempdir("caac-verify-").map_err(|e| e.to_string())?;
    let run = temporary.path().join("run");
    let mut control_warning = None;
    for (action, step) in [(Action::Run, "Run"), (Action::Check, "Replay")] {
        let report = match execute_with_isolation(action, root, binding, &run, true) {
            Ok(report) => report,
            Err(message) if run.is_dir() => {
                return Ok(Outcome {
                    code: 2,
                    message: format!("{step} blocked. {message}"),
                    results: Some(temporary.keep()),
                });
            }
            Err(error) => return Err(error),
        };
        control_warning = report
            .negative_control
            .as_ref()
            .and_then(|control| control.warning());
        let code = report.exit_code();
        if code != 0 {
            let reason = if report.is_stale() {
                "The checkout changed during verification. Retry from a clean revision."
            } else if report.result == ResultKind::Failed && report.reason.is_none() {
                "The test failed or the observation differed. Inspect run/test.stdout, run/test.stderr and run/receipt.json."
            } else {
                report.reason.as_deref().unwrap_or("Check the run logs.")
            };
            let mut message = format!("{step} blocked. ");
            if let Some(diagnostic) = report.code {
                message.push_str(&format!("[{diagnostic}] "));
            }
            message.push_str(reason);
            if let Some(warning) = control_warning {
                message.push(' ');
                message.push_str(warning);
            }
            if report.result == ResultKind::Failed
                && report.reason.is_none()
                && let Some(observed) = report.observation
            {
                message.push_str(&format!(
                    " Expected {}. Observed {}.",
                    observed.expected, observed.actual
                ));
            }
            if run.join("lint.json").is_file() {
                message.push_str(
                    " Run caac lint on the contract and compare its case with the binding.",
                );
            }
            return Ok(Outcome {
                code,
                message,
                results: run.exists().then(|| temporary.keep()),
            });
        }
    }

    let (selected, _) = execution_evidence::read_binding(&root.join(binding))?;
    let current = feature_map::write_checked(
        Selection {
            root,
            contract: Path::new(&selected.contract),
            evidence: vec![(Path::new(binding), &run)],
            gates: Vec::new(),
        },
        Format::Html,
        &temporary.path().join("map.html"),
    )?;
    let mut message = if current {
        format!(
            "PASS {} — {} (reverified). The map checks the saved receipt.",
            selected.clause, selected.case
        )
    } else {
        "Blocked. The evidence was no longer current when CAAC created the map.".into()
    };
    if let Some(warning) = control_warning {
        message.push(' ');
        message.push_str(warning);
    }
    Ok(Outcome {
        code: i32::from(!current),
        message,
        results: Some(temporary.keep()),
    })
}
