use crate::source_intake::read_regular;
use std::path::Path;

const MAX_SETTINGS_BYTES: usize = 1024 * 1024;
const SETTINGS_FILES: [&str; 7] = [
    "pytest.toml",
    ".pytest.toml",
    "pytest.ini",
    ".pytest.ini",
    "pyproject.toml",
    "tox.ini",
    "setup.cfg",
];
const HINT: &str = concat!(
    "Hint: this project has a src directory, and CAAC clears PYTHONPATH.\n",
    "If the first caac verify fails with ModuleNotFoundError, add src to pytest's pythonpath in a tracked file.\n",
    "Add the line to the settings file that pytest already uses. If there is none, create pytest.ini with [pytest] as its first line.\n",
    "  INI files:  pythonpath = src\n",
    "  TOML files: pythonpath = [\"src\"]"
);

pub(super) fn import_hint(root: &Path, index: &str) -> Option<&'static str> {
    let configured = index
        .split_terminator('\0')
        .filter_map(|entry| entry.split_once('\t'))
        .filter(|(_, name)| SETTINGS_FILES.contains(name))
        .filter_map(|(_, name)| read_regular(&root.join(name), MAX_SETTINGS_BYTES).ok())
        .any(|bytes| {
            String::from_utf8_lossy(&bytes)
                .split(|ch: char| !ch.is_alphanumeric() && ch != '_')
                .any(|word| word == "pythonpath")
        });
    (root.join("src").is_dir() && !configured).then_some(HINT)
}
