use std::path::Path;

pub(super) enum PythonRunner {
    Pytest,
    Unittest,
}

pub(super) struct Summary {
    pub(super) passed: bool,
    pub(super) failed: bool,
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
        let mut args = args.iter().map(String::as_str);
        let name = match executable(program) {
            "env" => executable(args.find(|arg| !arg.contains('='))?),
            "uv" | "poetry" if args.next()? == "run" => executable(args.next()?),
            name => name,
        };
        if matches!(name, "pytest" | "py.test") {
            return Some(Self::Pytest);
        }
        if !python(name) {
            return None;
        }
        loop {
            let option = args.next()?;
            match option {
                "-X" | "-W" => {
                    args.next()?;
                }
                "-3" => (),
                _ => {
                    let flags = option.strip_prefix('-')?;
                    let rest = flags.trim_start_matches(['B', 'E', 'I', 'O', 's', 'S', 'u', 'P']);
                    if rest.is_empty() && !flags.is_empty() {
                        continue;
                    }
                    let attached = rest.strip_prefix('m')?;
                    let module = if attached.is_empty() {
                        args.next()?
                    } else {
                        attached
                    };
                    return match module {
                        "pytest" => Some(Self::Pytest),
                        "unittest" => Some(Self::Unittest),
                        _ => None,
                    };
                }
            }
        }
    }

    pub(super) fn summary(self, stdout: &[u8], stderr: &[u8]) -> Option<Summary> {
        match self {
            Self::Pytest => pytest_summary(&String::from_utf8_lossy(stdout)),
            Self::Unittest => unittest_summary(&String::from_utf8_lossy(stderr)),
        }
    }
}

fn without_ansi(output: &str) -> Option<std::borrow::Cow<'_, str>> {
    let mut plain = String::new();
    let mut remaining = output;
    while let Some((prefix, code)) = remaining.split_once("\x1b[") {
        plain.push_str(prefix);
        remaining = code.split_once(|c| ('@'..='~').contains(&c))?.1;
    }
    if remaining.len() == output.len() {
        return Some(output.into());
    }
    plain.push_str(remaining);
    Some(plain.into())
}

fn pytest_summary(output: &str) -> Option<Summary> {
    let text = without_ansi(output)?;
    let mut lines = text.trim_end().lines().rev();
    let (counts, time) = lines.next()?.trim_matches('=').trim().split_once(" in ")?;
    time.split_whitespace()
        .next()?
        .strip_suffix('s')?
        .parse::<f64>()
        .ok()?;
    let mut passed = false;
    let mut failed = false;
    let mut errors = false;
    if counts != "no tests ran" {
        for field in counts.split(", ") {
            let (count, label) = field.split_once(' ')?;
            if count.parse::<usize>().ok()? > 0 {
                match label {
                    "error" | "errors" => errors = true,
                    "failed" => failed = true,
                    "passed" => passed = true,
                    _ => (),
                }
            }
        }
    }
    let mut failures = lines
        .take_while(|line| !line.contains("short test summary info"))
        .filter(|line| line.starts_with("FAILED "))
        .peekable();
    let unexpected_only = failures.peek().is_some()
        && failures
            .all(|line| line.contains("[XPASS") || line.ends_with(" - Failed: Unexpected success"));
    Some(Summary {
        passed,
        failed: failed && !errors && !unexpected_only,
    })
}

fn unittest_summary(output: &str) -> Option<Summary> {
    let mut lines = output.lines().rev().filter(|line| !line.trim().is_empty());
    let result = lines.next()?;
    let (number, rest) = lines.next()?.strip_prefix("Ran ")?.split_once(' ')?;
    let total = number.parse::<usize>().ok()?;
    if !(rest.starts_with("test in ") || rest.starts_with("tests in ")) {
        return None;
    }
    let mut passed = total;
    let mut failed = false;
    if !matches!(result, "OK" | "NO TESTS RAN") {
        let (status, counts) = result.strip_suffix(')')?.split_once(" (")?;
        if !matches!(status, "OK" | "FAILED") {
            return None;
        }
        for field in counts.split(", ") {
            let (label, number) = field.split_once('=')?;
            let count = number.parse::<usize>().ok()?;
            match label {
                "failures" | "errors" => failed |= count > 0 && status == "FAILED",
                "skipped" | "expected failures" | "unexpected successes" => (),
                _ => return None,
            }
            passed = passed.saturating_sub(count);
        }
    }
    Some(Summary {
        passed: passed > 0,
        failed: total > 0 && failed && test_method_failed(output),
    })
}

fn test_method_failed(output: &str) -> bool {
    const SEPARATOR: &str =
        "======================================================================";
    output.split(SEPARATOR).skip(1).any(|block| {
        let Some(header) = block.lines().nth(1) else {
            return false;
        };
        let Some((method, _)) = header
            .strip_prefix("FAIL: ")
            .or_else(|| header.strip_prefix("ERROR: "))
            .and_then(|header| header.split_once(" ("))
        else {
            return false;
        };
        if header.contains("unittest.loader._FailedTest")
            || matches!(
                method,
                "setUpClass" | "setUpModule" | "tearDownClass" | "tearDownModule"
            )
        {
            return false;
        }
        let Some((_, traceback)) = block.rsplit_once("\nTraceback (most recent call last):") else {
            return false;
        };
        for frame in traceback.lines().filter_map(|line| {
            let (_, name) = line.strip_prefix("  File \"")?.rsplit_once(", in ")?;
            Some(name)
        }) {
            if matches!(frame, "setUp" | "tearDown" | "asyncSetUp" | "asyncTearDown") {
                return false;
            }
            if frame == method {
                return true;
            }
        }
        false
    })
}
