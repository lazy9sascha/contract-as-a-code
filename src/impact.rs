use crate::execution_evidence::{path_inside, read_binding};
use serde::Serialize;
use std::{collections::BTreeSet, fmt::Write, fs, io::ErrorKind, path::Path, process::Command};

#[derive(Serialize)]
pub struct Report {
    format: &'static str,
    base: String,
    head: String,
    changed_files: BTreeSet<String>,
    affected_bindings: Vec<AffectedBinding>,
    unmapped_changed_files: BTreeSet<String>,
}

#[derive(Serialize)]
struct AffectedBinding {
    binding: String,
    contract: String,
    clause: String,
    case: String,
    matched_paths: BTreeSet<String>,
    status: &'static str,
}

fn git(root: &Path, args: &[&str]) -> Result<String, String> {
    let output = Command::new("git")
        .current_dir(root)
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .args(["--no-optional-locks", "-c", "core.fsmonitor=false"])
        .args(args)
        .output()
        .map_err(|err| err.to_string())?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).trim().to_owned());
    }
    String::from_utf8(output.stdout).map_err(|_| "Git returned a non-UTF-8 path".into())
}

fn commit(root: &Path, name: &str) -> Result<String, String> {
    if name.is_empty() {
        return Err("Provide a nonempty Git ref".into());
    }
    git(
        root,
        &[
            "rev-parse",
            "--verify",
            "--end-of-options",
            &format!("{name}^{{commit}}"),
        ],
    )
    .map(|hash| hash.trim_end().to_owned())
}

fn check_path(root: &Path, name: &str) -> Result<(), String> {
    let mut current = root.to_owned();
    for part in path_inside(name)?.components() {
        current.push(part);
        match fs::symlink_metadata(&current) {
            Ok(meta) if meta.is_symlink() => {
                return Err(format!("Symlink in selected path: {name}"));
            }
            Ok(_) => (),
            Err(err) if err.kind() == ErrorKind::NotFound => break,
            Err(err) => return Err(format!("{name}: {err}")),
        }
    }
    Ok(())
}

pub fn analyze(
    root: &Path,
    base: &str,
    head: Option<&str>,
    bindings: &[String],
) -> Result<Report, String> {
    if bindings.is_empty() {
        return Err("Select at least one binding".into());
    }
    if git(root, &["rev-parse", "--show-prefix"])? != "\n" {
        return Err("Set --root to the Git checkout root".into());
    }
    let base_commit = commit(root, base)?;
    let head_commit = head.map(|name| commit(root, name)).transpose()?;
    let mut args = vec![
        "diff",
        "--no-ext-diff",
        "--no-textconv",
        "--ignore-submodules=none",
        "--name-only",
        "-z",
        &base_commit,
    ];
    args.extend(head_commit.as_deref());
    args.push("--");
    let mut paths = git(root, &args)?;
    if head.is_none() {
        paths.push_str(&git(
            root,
            &["ls-files", "-z", "--others", "--exclude-standard"],
        )?);
    }
    let changed_files: BTreeSet<String> = paths.split_terminator('\0').map(str::to_owned).collect();
    let mut unmapped_changed_files = changed_files.clone();
    let mut affected_bindings = Vec::new();
    for name in bindings.iter().collect::<BTreeSet<_>>() {
        check_path(root, name)?;
        let (binding, _) = read_binding(&root.join(name))?;
        let mut matched_paths = BTreeSet::new();
        for path in binding.bound_paths() {
            check_path(root, path)?;
            if changed_files.contains(path) {
                matched_paths.insert(path.to_owned());
                unmapped_changed_files.remove(path);
            }
        }
        let status = if !matched_paths.is_empty() {
            "direct-impact"
        } else if changed_files.is_empty() {
            "unchanged"
        } else {
            "snapshot-impact"
        };
        affected_bindings.push(AffectedBinding {
            binding: name.clone(),
            contract: binding.contract,
            clause: binding.clause,
            case: binding.case,
            matched_paths,
            status,
        });
    }
    Ok(Report {
        format: "caac-impact-v1",
        base: base.into(),
        head: head.unwrap_or("working-tree").into(),
        changed_files,
        affected_bindings,
        unmapped_changed_files,
    })
}

fn cell(value: &str) -> String {
    let mut escaped = String::new();
    for ch in value.chars() {
        if (ch.is_ascii_punctuation() && !"-./".contains(ch)) || ch.is_control() {
            write!(escaped, "&#{};", u32::from(ch)).unwrap();
        } else {
            escaped.push(ch);
        }
    }
    escaped
}

impl Report {
    pub fn markdown(&self) -> String {
        let mut md = format!(
            "## Contract impact\n\n{} → {}\n\n| Binding | Contract | Clause | Case | Status | Matched paths |\n| --- | --- | --- | --- | --- | --- |\n",
            cell(&self.base),
            cell(&self.head)
        );
        for row in &self.affected_bindings {
            let paths = row
                .matched_paths
                .iter()
                .map(|p| cell(p))
                .collect::<Vec<_>>()
                .join("<br>");
            writeln!(
                md,
                "| {} | {} | {} | {} | {} | {} |",
                cell(&row.binding),
                cell(&row.contract),
                cell(&row.clause),
                cell(&row.case),
                row.status,
                paths
            )
            .unwrap();
        }
        if !self.unmapped_changed_files.is_empty() {
            md.push_str("\n### Unmapped changed files\n\n");
            for path in &self.unmapped_changed_files {
                writeln!(md, "- {}", cell(path)).unwrap();
            }
        }
        md.push_str("\n```mermaid\nflowchart LR\n");
        for (id, status) in ["direct-impact", "snapshot-impact", "unchanged"]
            .iter()
            .enumerate()
        {
            let count = self
                .affected_bindings
                .iter()
                .filter(|b| b.status == *status)
                .count();
            writeln!(
                md,
                "  changes[\"{} changed files\"] --> s{id}[\"{count} {status}\"]",
                self.changed_files.len()
            )
            .unwrap();
        }
        md.push_str("```\n");
        md
    }
}
