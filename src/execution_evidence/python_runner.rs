use std::path::Path;

pub(super) enum PythonRunner {
    Pytest,
    Unittest,
}

fn executable(program: &str) -> &str {
    let name = Path::new(program)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or_default();
    name.strip_suffix(".exe").unwrap_or(name)
}

fn python(name: &str) -> bool {
    let Some(version) = name.strip_prefix("python") else {
        return name == "py";
    };
    version.is_empty()
        || version
            .split('.')
            .all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()))
}

impl PythonRunner {
    pub(super) fn recognize(program: &str, args: &[String]) -> Option<Self> {
        let (name, args) = if executable(program) == "env" {
            let index = args.iter().position(|arg| !arg.contains('='))?;
            (executable(&args[index]), &args[index + 1..])
        } else {
            (executable(program), args)
        };
        if name == "pytest" {
            return Some(Self::Pytest);
        }
        if !python(name) {
            return None;
        }
        let mut options = args.iter().map(String::as_str);
        loop {
            match options.next()? {
                "-m" => {
                    return match options.next()? {
                        "pytest" => Some(Self::Pytest),
                        "unittest" => Some(Self::Unittest),
                        _ => None,
                    };
                }
                "-B" | "-E" | "-I" | "-O" | "-OO" | "-s" | "-S" | "-u" | "-P" | "-3" => (),
                "-X" | "-W" => {
                    options.next()?;
                }
                _ => return None,
            }
        }
    }

    pub(super) fn confirms(&self, exit: i32, stdout: &[u8], stderr: &[u8]) -> bool {
        match self {
            Self::Pytest => pytest_summary(&String::from_utf8_lossy(stdout), exit),
            Self::Unittest => unittest_summary(&String::from_utf8_lossy(stderr), exit),
        }
    }
}

fn pytest_summary(output: &str, exit: i32) -> bool {
    let Some(last) = output.trim_end().lines().next_back() else {
        return false;
    };
    let summary = last.trim_matches('=').trim();
    let Some((counts, _)) = summary.split_once(" in ") else {
        return false;
    };
    let mut passed = false;
    let mut failed = false;
    for field in counts.split(", ") {
        let Some((count, label)) = field.split_once(' ') else {
            return false;
        };
        let Ok(count) = count.parse::<usize>() else {
            return false;
        };
        if count > 0 {
            match label {
                "error" | "errors" => return false,
                "failed" => failed = true,
                "passed" => passed = true,
                "skipped" | "deselected" | "xfailed" | "xpassed" | "warning" | "warnings"
                | "rerun" | "reruns" => (),
                _ => return false,
            }
        }
    }
    match exit {
        0 => passed && !failed,
        1 => failed,
        _ => false,
    }
}

fn unittest_summary(output: &str, exit: i32) -> bool {
    let mut lines = output.lines().rev().filter(|line| !line.trim().is_empty());
    let (Some(result), Some(ran)) = (lines.next(), lines.next()) else {
        return false;
    };
    let Some((number, rest)) = ran.strip_prefix("Ran ").and_then(|s| s.split_once(' ')) else {
        return false;
    };
    let Ok(total) = number.parse::<usize>() else {
        return false;
    };
    if total == 0 || !(rest.starts_with("test in ") || rest.starts_with("tests in ")) {
        return false;
    }
    if result == "OK" {
        return exit == 0;
    }
    let prefix = if exit == 0 { "OK (" } else { "FAILED (" };
    let Some(counts) = result
        .strip_prefix(prefix)
        .and_then(|s| s.strip_suffix(')'))
    else {
        return false;
    };
    let mut passed = total;
    let mut failed = false;
    for field in counts.split(", ") {
        let Some((label, number)) = field.split_once('=') else {
            return false;
        };
        let Ok(count) = number.parse::<usize>() else {
            return false;
        };
        match label {
            "failures" | "errors" => failed |= count > 0,
            "skipped" | "expected failures" | "unexpected successes" => {
                passed = passed.saturating_sub(count)
            }
            _ => return false,
        }
    }
    if exit == 0 {
        return passed > 0 && !failed;
    }
    failed
        && !output.contains("_FailedTest")
        && !output.lines().any(|line| {
            line.starts_with("ERROR: setUpClass ") || line.starts_with("ERROR: setUpModule ")
        })
}
