use super::{CONTRACT_FILE, Draft, EVIDENCE_FILE, render, src_layout, unittest_classes, validate};
use crate::{
    checkout::git,
    execution_evidence::{check_submodules, path_inside},
    output,
    source_intake::{self, Observation},
};
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
};

const MAX_PATHS: usize = 4096;
const MAX_EXAMPLES: usize = 5;

fn regular_python_file(root: &Path, name: &str) -> bool {
    if path_inside(name).is_err()
        || name.starts_with('-')
        || name.split('/').any(|part| part.starts_with('.'))
        || !name
            .chars()
            .all(|ch| ch.is_alphanumeric() || "._-/ ".contains(ch))
    {
        return false;
    }
    let file = root.join(name);
    file.canonicalize().ok().as_deref() == Some(file.as_path()) && file.is_file()
}

fn is_test(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap();
    name.starts_with("test_") || name.ends_with("_test.py")
}

fn select_test<'a>(paths: &[&'a str], requested: Option<&str>) -> Result<&'a str, String> {
    let mut tests = paths.iter().copied().filter(|path| is_test(path));
    if let Some(path) = requested {
        return tests.find(|test| *test == path).ok_or_else(|| {
            "Use --test-file with a tracked, regular test_*.py or *_test.py path relative to the Git root".into()
        });
    }
    let examples: Vec<_> = tests.take(MAX_EXAMPLES).collect();
    match examples.as_slice() {
        [test] => Ok(test),
        [] => Err(
            "No tracked Python test found. Add a regular test_*.py or *_test.py file to Git."
                .into(),
        ),
        _ => Err(format!(
            "Multiple Python tests found. Select one with --test-file RELATIVE. Candidates include {}.",
            examples.join(", ")
        )),
    }
}

fn review_decision(root: &Path, test: &str) -> Result<String, String> {
    let files = source_intake::capture_sources(&[root.join(test)])?;
    let source = files[0].bytes.clone();
    let baseline = source_intake::make_baseline("init", root, files);
    let analysis = &baseline.files[0].analysis;
    let excluded_scopes = analysis
        .observations
        .iter()
        .filter(|item| item.kind == "declaration")
        .filter_map(
            |item| match (item.enclosing_scope.as_slice(), item.name.as_deref()?) {
                ([], function) => Some(function),
                ([class], "__init__" | "__new__") => Some(class.as_str()),
                _ => None,
            },
        )
        .collect::<BTreeSet<_>>();
    let observations = &analysis.observations;
    let is_test_method = |item: &Observation| {
        item.kind == "declaration"
            && item
                .name
                .as_ref()
                .is_some_and(|name| name.starts_with("test_"))
    };
    let mut found = observations.iter().position(|item| {
        is_test_method(item)
            && match item.enclosing_scope.as_slice() {
                [] => true,
                [class] => class.starts_with("Test") && !excluded_scopes.contains(class.as_str()),
                _ => false,
            }
    });
    let mut refusal = String::new();
    if found.is_none() && analysis.status == "observed-syntax" {
        let classes = unittest_classes::module_classes(&source)?;
        let method_class = |item: &Observation| {
            (is_test_method(item) && item.enclosing_scope.len() == 1)
                .then(|| {
                    classes
                        .iter()
                        .find(|class| class.bytes.contains(&item.start_byte))
                })
                .flatten()
        };
        found = observations
            .iter()
            .position(|item| method_class(item).is_some_and(|class| class.test_case == Ok(true)));
        refusal = observations
            .iter()
            .filter_map(method_class)
            .find_map(|class| {
                let reason = class.test_case.as_ref().err()?;
                Some(format!(
                    " CAAC does not accept class `{}` as a TestCase class: {reason}. CAAC reads only the selected file.",
                    class.name
                ))
            })
            .unwrap_or_default();
    }
    let Some(index) = found else {
        return Err(format!(
            "Select a file with a module-level test_* function, or a test_* method on a Test* class or a unittest TestCase class. No eligible declaration found in {test} ({}).{refusal}",
            analysis.status
        ));
    };
    let declaration = &observations[index];
    let name = declaration.name.as_deref().unwrap_or_default();
    let assertion = observations[index + 1..].iter().find(|item| {
        item.kind == "assert-syntax"
            && item.enclosing_scope.split_last()
                == Some((&name.to_owned(), declaration.enclosing_scope.as_slice()))
    });
    let (kind, line) = match assertion {
        Some(item) => ("assertion", item.start_line),
        None => ("declaration", declaration.start_line),
    };
    Ok(format!(
        "Review the {kind} in `{name}` at `{test}:{line}`. Does pytest collect this test, and which behavior does it protect?"
    ))
}

fn is_source(path: &str) -> bool {
    !is_test(path)
        && !path
            .split('/')
            .any(|part| matches!(part, "test" | "tests" | "conftest.py"))
}

fn review_scope(paths: &[&str]) -> String {
    let mut scope = "This draft checks the pytest result for one file.".to_owned();
    let examples: Vec<_> = paths
        .iter()
        .filter(|path| is_source(path))
        .take(MAX_EXAMPLES)
        .map(|name| format!("`{name}`"))
        .collect();
    if !examples.is_empty() {
        scope.push_str(&format!(
            "\n\nTracked Python sources for review include {}. Test coverage of these files is unknown.",
            examples.join(", ")
        ));
    }
    scope
}

pub fn from_project(
    directory: &Path,
    title: &str,
    prefix: &str,
    requested: Option<&str>,
) -> Result<(String, Option<&'static str>), String> {
    validate(title, prefix)?;
    let directory: PathBuf = directory.components().collect();
    if !directory.symlink_metadata().is_ok_and(|meta| meta.is_dir())
        || directory.join(".git").is_symlink()
        || git(
            &directory,
            &["rev-parse", "--is-inside-work-tree", "--show-prefix"],
        )? != "true\n\n"
    {
        return Err("Set --from-project to the Git checkout root without a symbolic link".into());
    }
    let root = directory.canonicalize().map_err(|e| e.to_string())?;
    let contract_path = root.join(CONTRACT_FILE);
    let binding_path = root.join(EVIDENCE_FILE);
    output::require_absent(&contract_path)?;
    output::require_absent(&binding_path)?;
    let index = git(&root, &["ls-files", "--stage", "-z"])?;
    check_submodules(&root, &index)?;
    let mut paths = Vec::new();
    for (i, entry) in index
        .split_terminator('\0')
        .filter(|entry| entry.ends_with(".py"))
        .enumerate()
    {
        if i >= MAX_PATHS {
            return Err(format!(
                "Project exceeds the limit of {MAX_PATHS} tracked Python paths"
            ));
        }
        let (metadata, name) = entry.split_once('\t').ok_or("Invalid Git index entry")?;
        if metadata.starts_with("100")
            && metadata.ends_with(" 0")
            && regular_python_file(&root, name)
        {
            paths.push(name);
        }
    }
    let test = select_test(&paths, requested)?;
    let draft = Draft {
        scope: &review_scope(&paths),
        terms: "A pass is a successful test call. Skips, expected failures and unexpected passes do not count.",
        clause: &format!(
            "Pytest must exit with status 0 and report at least one pass in `{test}`."
        ),
        case: "Run the selected Python test file",
        input: &format!("`{test}`"),
        expected: "Pytest exits with status 0 and at least one test passes",
        decision: &review_decision(&root, test)?,
        test_file: test,
        command: &[
            "python3",
            "-B",
            "-c",
            include_str!("pytest_runner.py"),
            "-q",
            test,
        ],
        check: super::TestCheck::PytestCall,
    };
    let (contract, evidence) = render(title, prefix, draft)?;
    output::write_new(&contract_path, contract.as_bytes())?;
    if let Err(error) = output::write_new(&binding_path, evidence.as_bytes()) {
        output::remove_if_unchanged(&contract_path, contract.as_bytes());
        return Err(error);
    }
    Ok((test.to_owned(), src_layout::import_hint(&root, &index)))
}
