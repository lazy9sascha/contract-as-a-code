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
    Some(Summary {
        passed,
        failed: failed && !errors && pytest_test_failed(&text),
    })
}

fn pytest_output_title(line: &str) -> Option<&str> {
    let line = line.trim_end();
    if !(line.starts_with('=') && line.ends_with('=')) {
        return None;
    }
    Some(line.trim_matches('=').trim())
}

fn pytest_test_failed(output: &str) -> bool {
    let lines = output.trim_end().lines().collect::<Vec<_>>();
    let Some(failures) = lines
        .iter()
        .position(|line| pytest_output_title(line) == Some("FAILURES"))
    else {
        return false;
    };
    let mut end = lines.len() - 1;
    if let Some(summary) = lines
        .iter()
        .rposition(|line| pytest_output_title(line) == Some("short test summary info"))
        .filter(|summary| *summary > failures)
    {
        end = end.min(summary);
    }
    if let Some(xfailures) = lines[failures + 1..]
        .iter()
        .position(|line| pytest_output_title(line) == Some("XFAILURES"))
    {
        end = end.min(failures + 1 + xfailures);
    }
    if end <= failures {
        return false;
    }
    let section = &lines[failures + 1..end];
    let mut start = 0;
    while start < section.len() {
        let Some(title) = pytest_title(section[start]) else {
            start += 1;
            continue;
        };
        let test = pytest_test_name(title);
        let mut end = start + 1;
        while end < section.len() && pytest_title(section[end]).is_none() {
            end += 1;
        }
        if pytest_block_failed(&section[start + 1..end], test) {
            return true;
        }
        start = end;
    }
    false
}

fn pytest_title(line: &str) -> Option<&str> {
    let line = line.trim_end();
    if pytest_frame_divider(line) {
        return None;
    }
    let leading = line.bytes().take_while(|byte| *byte == b'_').count();
    if leading == 0 || line.as_bytes().get(leading) != Some(&b' ') {
        return None;
    }
    let trailing = line.bytes().rev().take_while(|byte| *byte == b'_').count();
    if trailing == 0 || line.len() <= leading + trailing + 2 {
        return None;
    }
    let end = line.len() - trailing;
    if line.as_bytes().get(end - 1) != Some(&b' ') {
        return None;
    }
    Some(&line[leading + 1..end - 1])
}

fn pytest_test_name(title: &str) -> &str {
    let end = title.find(['[', ' ']).unwrap_or(title.len());
    let test = &title[..end];
    test.rsplit_once('.').map(|(_, name)| name).unwrap_or(test)
}

fn pytest_block_failed(block: &[&str], test: &str) -> bool {
    let captured = block
        .iter()
        .position(|line| {
            line.starts_with('-')
                && line.ends_with('-')
                && line.trim_matches('-').trim().starts_with("Captured ")
        })
        .unwrap_or(block.len());
    let block = &block[..captured];
    let start = block
        .iter()
        .rposition(|line| {
            matches!(
                *line,
                "The above exception was the direct cause of the following exception:"
                    | "During handling of the above exception, another exception occurred:"
            )
        })
        .map_or(0, |index| index + 1);
    let mut frames = Vec::new();
    let mut long_base: Option<String> = None;
    let mut long_done = false;
    for line in &block[start..] {
        if pytest_frame_divider(line) {
            long_base = None;
            long_done = false;
            continue;
        }
        if let Some(frame) = native_frame_name(line).or_else(|| pytest_short_frame_name(line)) {
            long_done = true;
            frames.push(frame);
            continue;
        }
        if !long_done && let Some(frame) = pytest_long_frame_name(line, &mut long_base) {
            long_done = true;
            frames.push(frame);
        }
    }
    frames_reach_test(frames, test)
}

fn pytest_frame_divider(line: &str) -> bool {
    let line = line.trim_end();
    line.len() >= 7
        && line.contains("_ _ _ _")
        && line.bytes().all(|byte| matches!(byte, b'_' | b' '))
}

fn native_frame_name(line: &str) -> Option<&str> {
    let frame = line
        .strip_prefix("  |   File \"")
        .or_else(|| line.strip_prefix("  File \""))?;
    let (_, name) = frame.rsplit_once(", in ")?;
    Some(name)
}

fn pytest_short_frame_name(line: &str) -> Option<&str> {
    if line.starts_with([' ', '>']) || line.starts_with("E  ") {
        return None;
    }
    let (location, name) = line.rsplit_once(": in ")?;
    let (_, number) = location.rsplit_once(':')?;
    if name.is_empty() || number.is_empty() || !number.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    Some(name)
}

fn pytest_long_frame_source(line: &str) -> Option<&str> {
    line.strip_prefix("    ")
        .or_else(|| line.strip_prefix(">   "))
}

fn pytest_long_def_name<'a>(source: &'a str, base: &str) -> Option<&'a str> {
    let rest = source.strip_prefix(base)?;
    let rest = rest
        .strip_prefix("def ")
        .or_else(|| rest.strip_prefix("async def "))?;
    let end = rest.find(['(', '[', ' '])?;
    if end == 0 {
        return None;
    }
    Some(&rest[..end])
}

fn pytest_long_frame_name<'a>(line: &'a str, base: &mut Option<String>) -> Option<&'a str> {
    let source = pytest_long_frame_source(line)?;
    if let Some(base) = base.as_deref() {
        return pytest_long_def_name(source, base);
    }
    let indent_end = source
        .bytes()
        .take_while(|byte| matches!(byte, b' ' | b'\t'))
        .count();
    let (indent, rest) = source.split_at(indent_end);
    if !(rest.starts_with('@') || rest.starts_with("def ") || rest.starts_with("async def ")) {
        return None;
    }
    let name = pytest_long_def_name(source, indent);
    *base = Some(indent.to_string());
    name
}

fn frame_proof(frame: &str, test: &str) -> Option<bool> {
    if matches!(frame, "setUp" | "tearDown" | "asyncSetUp" | "asyncTearDown") {
        return Some(false);
    }
    if frame == test {
        return Some(true);
    }
    None
}

fn frames_reach_test<'a>(frames: impl IntoIterator<Item = &'a str>, test: &str) -> bool {
    for frame in frames {
        if let Some(proof) = frame_proof(frame, test) {
            return proof;
        }
    }
    false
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
        frames_reach_test(traceback.lines().filter_map(native_frame_name), method)
    })
}
