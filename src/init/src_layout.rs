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
const PYTEST_SECTIONS: [&str; 4] = [
    "pytest",
    "tool:pytest",
    "tool.pytest",
    "tool.pytest.ini_options",
];
const HINT: &str = "Hint: this project has a src directory, and CAAC clears PYTHONPATH.\n\
    If the first caac verify fails with ModuleNotFoundError, track a pytest.ini that sets pythonpath = src under [pytest].\n\
    If the project already has pytest settings, add pythonpath = src to them instead, because pytest.ini replaces them.";

pub(super) fn import_hint(root: &Path, index: &str) -> Option<&'static str> {
    let configured = index
        .split_terminator('\0')
        .filter_map(|entry| entry.split_once('\t'))
        .filter(|(_, name)| SETTINGS_FILES.contains(name))
        .filter_map(|(_, name)| read_regular(&root.join(name), MAX_SETTINGS_BYTES).ok())
        .any(|bytes| sets_pythonpath(&String::from_utf8_lossy(&bytes)));
    (root.join("src").is_dir() && !configured).then_some(HINT)
}

fn sets_pythonpath(settings: &str) -> bool {
    let mut section = "";
    settings.lines().map(str::trim).any(|line| {
        if let Some(header) = line.strip_prefix('[') {
            section = header.split(']').next().unwrap_or_default().trim();
            return false;
        }
        PYTEST_SECTIONS.contains(&section)
            && line
                .split_once(['=', ':'])
                .is_some_and(|(key, _)| key.trim() == "pythonpath")
    })
}
