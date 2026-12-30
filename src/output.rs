//! Safe publication of generated artifacts. Existing files require explicit ownership.
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT_FILE: AtomicU64 = AtomicU64::new(0);

pub fn private_tempdir(prefix: &str) -> std::io::Result<tempfile::TempDir> {
    let mut builder = tempfile::Builder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        builder.permissions(fs::Permissions::from_mode(0o700));
    }
    builder.prefix(prefix).tempdir()
}

/// Resolve a destination through its parent without following a final symlink.
/// This also resolves aliases for destinations whose parent does not exist yet.
pub fn destination_key(path: &Path) -> Result<PathBuf, String> {
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .map_err(|e| e.to_string())?
            .join(path)
    };
    let name = absolute.file_name().ok_or("Output must name a file")?;
    let mut parent = absolute
        .parent()
        .ok_or("Output must have a parent")?
        .to_path_buf();
    let mut missing = Vec::new();
    while !parent.exists() {
        missing.push(
            parent
                .file_name()
                .ok_or("Cannot resolve output parent")?
                .to_owned(),
        );
        parent = parent
            .parent()
            .ok_or("Cannot resolve output parent")?
            .to_path_buf();
    }
    let mut resolved = fs::canonicalize(parent).map_err(|e| e.to_string())?;
    for component in missing.iter().rev() {
        resolved.push(component);
    }
    resolved.push(name);
    Ok(resolved)
}

pub fn require_absent(path: &Path) -> Result<(), String> {
    match fs::symlink_metadata(path) {
        Ok(_) => Err(format!("Output already exists: {}", path.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(format!("Cannot inspect {}: {e}", path.display())),
    }
}

fn stage(path: &Path, bytes: &[u8]) -> Result<PathBuf, String> {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    for _ in 0..100 {
        let serial = NEXT_FILE.fetch_add(1, Ordering::Relaxed);
        let temporary = parent.join(format!(".caac-{}-{serial}.tmp", std::process::id()));
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        match options.open(&temporary) {
            Ok(mut file) => {
                if let Err(e) = file.write_all(bytes).and_then(|()| file.sync_all()) {
                    let _ = fs::remove_file(&temporary);
                    return Err(e.to_string());
                }
                return Ok(temporary);
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e.to_string()),
        }
    }
    Err("Cannot allocate temporary output file".to_owned())
}

/// Publish complete bytes without overwriting an existing file or symlink.
pub fn write_new(path: &Path, bytes: &[u8]) -> Result<(), String> {
    require_absent(path)?;
    let temporary = stage(path, bytes)?;
    // A same-directory hard link publishes atomically and refuses any existing target.
    let result = fs::hard_link(&temporary, path)
        .map_err(|e| format!("Cannot create {}: {e}", path.display()));
    let _ = fs::remove_file(temporary);
    result
}

pub(crate) fn write_new_directory(path: &Path, files: &[(&str, &[u8])]) -> Result<(), String> {
    write_new_directory_checked(path, files, Parent::Create, || Ok(()))
}

pub(crate) enum Parent {
    Create,
    Existing,
}

pub(crate) fn write_new_directory_checked(
    path: &Path,
    files: &[(&str, &[u8])],
    policy: Parent,
    recheck: impl FnOnce() -> Result<(), String>,
) -> Result<(), String> {
    require_absent(path)?;
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    if matches!(policy, Parent::Create) {
        fs::create_dir_all(parent).map_err(|error| format!("{}: {error}", parent.display()))?;
    }
    publish_new_directory(parent, path, files, recheck)
}

#[cfg(any(
    target_vendor = "apple",
    target_os = "linux",
    target_os = "android",
    target_os = "redox"
))]
fn publish_new_directory(
    parent: &Path,
    path: &Path,
    files: &[(&str, &[u8])],
    recheck: impl FnOnce() -> Result<(), String>,
) -> Result<(), String> {
    use rustix::fs::{CWD, RenameFlags, renameat_with};

    let staged = tempfile::Builder::new()
        .prefix(".caac-")
        .tempdir_in(parent)
        .map_err(|error| error.to_string())?;
    for (name, bytes) in files {
        write_new(&staged.path().join(name), bytes)?;
    }
    recheck()?;
    renameat_with(CWD, staged.path(), CWD, path, RenameFlags::NOREPLACE)
        .map_err(|error| format!("Cannot create {}: {error}", path.display()))?;
    let _ = staged.keep();
    Ok(())
}

#[cfg(not(any(
    target_vendor = "apple",
    target_os = "linux",
    target_os = "android",
    target_os = "redox"
)))]
fn publish_new_directory(
    _: &Path,
    path: &Path,
    files: &[(&str, &[u8])],
    recheck: impl FnOnce() -> Result<(), String>,
) -> Result<(), String> {
    recheck()?;
    write_directory_in_place(path, files)
}

#[cfg(any(
    test,
    not(any(
        target_vendor = "apple",
        target_os = "linux",
        target_os = "android",
        target_os = "redox"
    ))
))]
fn write_directory_in_place(path: &Path, files: &[(&str, &[u8])]) -> Result<(), String> {
    fs::create_dir(path).map_err(|error| format!("Cannot create {}: {error}", path.display()))?;
    for (index, (name, bytes)) in files.iter().enumerate() {
        if let Err(error) = write_new(&path.join(name), bytes) {
            for (written, expected) in &files[..index] {
                remove_if_unchanged(&path.join(written), expected);
            }
            for (name, _) in &files[..=index] {
                for parent in Path::new(name).ancestors().skip(1) {
                    if !parent.as_os_str().is_empty() {
                        let _ = fs::remove_dir(path.join(parent));
                    }
                }
            }
            let _ = fs::remove_dir(path);
            return Err(error);
        }
    }
    Ok(())
}

pub(crate) fn remove_if_unchanged(path: &Path, expected: &[u8]) -> bool {
    crate::source_intake::read_regular(path, expected.len()).is_ok_and(|bytes| bytes == expected)
        && fs::remove_file(path).is_ok()
}

/// Replace a file produced by this sync session only if its bytes remain unchanged.
/// This detects edits between polls; it is not a lock against simultaneous writers.
pub fn replace_owned(path: &Path, expected: &[u8], bytes: &[u8]) -> Result<(), String> {
    let metadata = fs::symlink_metadata(path).map_err(|e| e.to_string())?;
    if !metadata.file_type().is_file() || fs::read(path).map_err(|e| e.to_string())? != expected {
        return Err(format!(
            "Output changed outside this sync session: {}",
            path.display()
        ));
    }
    let temporary = stage(path, bytes)?;
    let result = (|| {
        let metadata = fs::symlink_metadata(path).map_err(|e| e.to_string())?;
        if !metadata.file_type().is_file() || fs::read(path).map_err(|e| e.to_string())? != expected
        {
            return Err(format!(
                "Output changed outside this sync session: {}",
                path.display()
            ));
        }
        fs::rename(&temporary, path).map_err(|e| e.to_string())
    })();
    let _ = fs::remove_file(temporary);
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn in_place_failure_removes_nested_files_and_directories() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("output");
        let files: &[(&str, &[u8])] = &[("nested/file", b"first"), ("nested/file", b"duplicate")];
        assert!(write_directory_in_place(&path, files).is_err());
        assert!(!path.exists());
        assert!(directory.path().is_dir());
    }

    #[test]
    fn cleanup_preserves_an_external_edit() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("output");
        write_new(&path, b"first").unwrap();
        fs::write(&path, b"other").unwrap();
        assert!(!remove_if_unchanged(&path, b"first"));
        assert_eq!(fs::read(&path).unwrap(), b"other");
    }
}
