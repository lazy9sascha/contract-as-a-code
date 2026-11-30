use crate::{
    acceptance_gate::{self, valid_sha256},
    execution_evidence::path_inside,
    source_intake::read_regular,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File},
    io::{self, Write},
    path::Path,
};

const REQUEST_FORMAT: &str = "caac-admission-request-v1";
const JOURNAL_FORMAT: &str = "caac-admission-journal-v1";
const REQUEST_LIMIT: usize = 1024 * 1024;
const JOURNAL_LIMIT: usize = 16 * 1024 * 1024;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    format: String,
    action_id: String,
    actor: String,
    target_paths: Vec<String>,
    requested_scope: Vec<String>,
    parent_scope: Option<BTreeSet<String>>,
}

impl Request {
    fn read(path: &Path) -> Result<Self, String> {
        let bytes = read_regular(path, REQUEST_LIMIT)?;
        let request: Self = serde_json::from_slice(&bytes)
            .map_err(|error| format!("Invalid admission request: {error}"))?;
        if request.format != REQUEST_FORMAT {
            return Err(format!("Use admission request format {REQUEST_FORMAT}"));
        }
        if request.action_id.trim().is_empty() || request.actor.trim().is_empty() {
            return Err("Provide a nonblank action ID and actor.".into());
        }
        if request.target_paths.is_empty() || request.requested_scope.is_empty() {
            return Err("Provide target paths and requested scope.".into());
        }
        if request
            .requested_scope
            .iter()
            .chain(request.parent_scope.iter().flatten())
            .any(|scope| scope.trim().is_empty())
        {
            return Err("Use nonblank scope entries.".into());
        }
        for target in &request.target_paths {
            path_inside(target)?;
        }
        Ok(request)
    }

    fn blocked(&self, code: &'static str) -> Report {
        Report::Blocked {
            action_id: self.action_id.clone(),
            code,
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum State {
    Admitted,
    Uncertain,
    Completed,
}

impl State {
    pub fn parse(name: &str) -> Option<Self> {
        match name {
            "admitted" => Some(Self::Admitted),
            "uncertain" => Some(Self::Uncertain),
            "completed" => Some(Self::Completed),
            _ => None,
        }
    }

    fn follows(self, previous: Option<Self>) -> bool {
        matches!(
            (previous, self),
            (None, Self::Admitted)
                | (Some(Self::Admitted), Self::Uncertain | Self::Completed)
                | (Some(Self::Uncertain), Self::Completed)
        )
    }

    fn reentry_code(self) -> &'static str {
        match self {
            Self::Admitted => "already-admitted",
            Self::Uncertain => "reconciliation-required",
            Self::Completed => "already-completed",
        }
    }
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    action_id: String,
    state: State,
    basis_sha256: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    note: Option<String>,
}

impl Entry {
    fn rejected_after(&self, previous: Option<&Self>) -> Option<&'static str> {
        if previous.is_some_and(|entry| entry.basis_sha256 != self.basis_sha256) {
            return Some("basis-revision-mismatch");
        }
        if !self.state.follows(previous.map(|entry| entry.state)) {
            return Some("invalid-journal-transition");
        }
        None
    }
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Journal {
    format: String,
    entries: Vec<Entry>,
}

impl Journal {
    fn read(path: &Path) -> Result<Self, String> {
        if let Err(error) = fs::symlink_metadata(path) {
            return if error.kind() == io::ErrorKind::NotFound {
                Ok(Self {
                    format: JOURNAL_FORMAT.into(),
                    entries: Vec::new(),
                })
            } else {
                Err(format!("{}: {error}", path.display()))
            };
        }
        let bytes = read_regular(path, JOURNAL_LIMIT)?;
        let journal: Self = serde_json::from_slice(&bytes)
            .map_err(|error| format!("Invalid admission journal: {error}"))?;
        if journal.format != JOURNAL_FORMAT {
            return Err(format!("Use admission journal format {JOURNAL_FORMAT}"));
        }
        let mut latest = BTreeMap::new();
        for entry in &journal.entries {
            let previous = latest.insert(entry.action_id.as_str(), entry);
            if entry.action_id.trim().is_empty()
                || !valid_sha256(&entry.basis_sha256)
                || entry.rejected_after(previous).is_some()
            {
                return Err(format!(
                    "Invalid journal history for action {}",
                    entry.action_id
                ));
            }
        }
        Ok(journal)
    }

    fn latest(&self, action_id: &str) -> Option<&Entry> {
        self.entries
            .iter()
            .rev()
            .find(|entry| entry.action_id == action_id)
    }

    fn replace(&self, path: &Path, parent: &Path) -> io::Result<()> {
        let bytes = serde_json::to_vec_pretty(self)?;
        if bytes.len() > JOURNAL_LIMIT {
            return Err(io::Error::other(
                "Admission journal exceeds its size limit.",
            ));
        }
        let mut temporary = tempfile::NamedTempFile::new_in(parent)?;
        temporary.write_all(&bytes)?;
        temporary.as_file().sync_all()?;
        temporary.persist(path)?;
        #[cfg(unix)]
        File::open(parent)?.sync_all()?;
        Ok(())
    }
}

#[derive(Serialize)]
#[serde(tag = "decision", rename_all = "snake_case")]
pub enum Report {
    Admitted {
        action_id: String,
        actor: String,
        basis_sha256: String,
    },
    Recorded {
        action_id: String,
        state: State,
        basis_sha256: String,
    },
    Blocked {
        action_id: String,
        code: &'static str,
    },
}

impl Report {
    pub fn exit_code(&self) -> i32 {
        i32::from(matches!(self, Self::Blocked { .. }))
    }
}

enum JournalUse<'a> {
    Inspect(&'a Path),
    Enter(&'a Path),
}

pub fn check(
    root: &Path,
    request: &Path,
    manifest: &Path,
    evidence_run: &Path,
    journal: Option<&Path>,
) -> Result<Report, String> {
    decide(
        root,
        request,
        manifest,
        evidence_run,
        journal.map(JournalUse::Inspect),
    )
}

pub fn enter(
    root: &Path,
    request: &Path,
    manifest: &Path,
    evidence_run: &Path,
    journal: &Path,
) -> Result<Report, String> {
    decide(
        root,
        request,
        manifest,
        evidence_run,
        Some(JournalUse::Enter(journal)),
    )
}

fn decide(
    root: &Path,
    request: &Path,
    manifest: &Path,
    evidence_run: &Path,
    journal: Option<JournalUse<'_>>,
) -> Result<Report, String> {
    let request = Request::read(request)?;
    let Some(policy) = acceptance_gate::check(root, manifest, evidence_run)?.accepted_policy else {
        return Ok(request.blocked("basis-not-accepted"));
    };
    if request
        .target_paths
        .iter()
        .any(|path| !policy.allowed_targets.contains(path))
    {
        return Ok(request.blocked("out-of-scope-target"));
    }
    if request
        .requested_scope
        .iter()
        .any(|scope| !policy.accepted_scope.contains(scope))
        || request.parent_scope.as_ref().is_some_and(|parent| {
            !parent.is_subset(&policy.accepted_scope)
                || request
                    .requested_scope
                    .iter()
                    .any(|scope| !parent.contains(scope))
        })
    {
        return Ok(request.blocked("scope-expansion-denied"));
    }
    let conflict = match journal {
        Some(JournalUse::Inspect(path)) => Journal::read(path)?
            .latest(&request.action_id)
            .map(|entry| entry.state.reentry_code()),
        Some(JournalUse::Enter(path)) => update_journal(
            path,
            Entry {
                action_id: request.action_id.clone(),
                state: State::Admitted,
                basis_sha256: policy.manifest_sha256.clone(),
                note: None,
            },
            |_, previous| previous.map(|entry| entry.state.reentry_code()),
        )?,
        None => None,
    };
    if let Some(code) = conflict {
        return Ok(request.blocked(code));
    }
    Ok(Report::Admitted {
        action_id: request.action_id,
        actor: request.actor,
        basis_sha256: policy.manifest_sha256,
    })
}

fn lock_journal(path: &Path) -> io::Result<File> {
    let mut lock_path = path.as_os_str().to_os_string();
    lock_path.push(".lock");
    #[cfg(unix)]
    let lock = {
        use rustix::fs::{Mode, OFlags, open};
        File::from(open(
            Path::new(&lock_path),
            OFlags::RDWR | OFlags::CREATE | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
            Mode::RUSR | Mode::WUSR,
        )?)
    };
    #[cfg(not(unix))]
    let lock = File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(lock_path)?;
    if !lock.metadata()?.is_file() {
        return Err(io::Error::other("Admission lock must be a regular file."));
    }
    lock.lock()?;
    Ok(lock)
}

fn update_journal(
    path: &Path,
    entry: Entry,
    conflict: impl FnOnce(&Entry, Option<&Entry>) -> Option<&'static str>,
) -> Result<Option<&'static str>, String> {
    let name = path.file_name().ok_or("Provide a journal file path.")?;
    let parent = path
        .parent()
        .filter(|directory| !directory.as_os_str().is_empty())
        .unwrap_or(Path::new("."))
        .canonicalize()
        .map_err(|error| format!("{}: {error}", path.display()))?;
    let path = parent.join(name);
    let _lock = lock_journal(&path).map_err(|error| format!("{}: {error}", path.display()))?;
    let mut journal = Journal::read(&path)?;
    if let Some(code) = conflict(&entry, journal.latest(&entry.action_id)) {
        return Ok(Some(code));
    }
    journal.entries.push(entry);
    journal
        .replace(&path, &parent)
        .map_err(|error| format!("{}: {error}", path.display()))?;
    Ok(None)
}

pub fn record(
    path: &Path,
    action_id: &str,
    state: State,
    basis_sha256: &str,
    note: Option<&str>,
) -> Result<Report, String> {
    if action_id.trim().is_empty() || !valid_sha256(basis_sha256) {
        return Err("Provide a nonblank action ID and a lowercase basis SHA-256.".into());
    }
    let entry = Entry {
        action_id: action_id.into(),
        state,
        basis_sha256: basis_sha256.into(),
        note: note.map(str::to_owned),
    };
    if let Some(code) = update_journal(path, entry, Entry::rejected_after)? {
        return Ok(Report::Blocked {
            action_id: action_id.into(),
            code,
        });
    }
    Ok(Report::Recorded {
        action_id: action_id.into(),
        state,
        basis_sha256: basis_sha256.into(),
    })
}
