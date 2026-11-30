import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import stat
import subprocess
import sys
import tempfile


CONTRACT = "examples/batch-division.md"
IMPLEMENTATION = "src/batch.rs"
TEST_FILE = "tests/batch.rs"
SCRIPT = "scripts/batch-evidence.py"
FORMAT = "caac-batch-evidence-v1"
OBSERVATION = b"CAAC_OBSERVATION "
DEFAULT_CLAUSE = "BATCH-006"
FIXTURE_DIGESTS = {
    "BATCH-006": "232d40304bd3361c190d09833e33ee03d5d23222fb6c7620f74dc9723d935b33",
    "DIV-002": "e1ce6236c004e79dc120fc49c8f2349c1427d8d85edad08d4fc51f8691467903",
}
BASE_INPUTS = ("Cargo.toml", "Cargo.lock", CONTRACT, TEST_FILE)
BUILD_SCRIPT = "build.rs"
STEPS = ("cargo-version", "rustc-version", "build", "lint", "test")
OUTCOMES = ("passed", "failed", "not-run", "execution-error")


class EvidenceError(ValueError):
    pass


def digest(data):
    return hashlib.sha256(data).hexdigest()


def read_file(path):
    if not stat.S_ISREG(path.lstat().st_mode):
        raise EvidenceError(f"Expected a regular file: {path}")
    with os.fdopen(os.open(path, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK), "rb") as stream:
        before = os.fstat(stream.fileno())
        if not stat.S_ISREG(before.st_mode):
            raise EvidenceError(f"Expected a regular file: {path}")
        data = stream.read()
        after = os.fstat(stream.fileno())
    signature = lambda info: (info.st_dev, info.st_ino, info.st_size, info.st_mtime_ns, info.st_ctime_ns)
    if signature(before) != signature(after) or signature(after) != signature(path.lstat()):
        raise EvidenceError(f"Input changed while reading: {path}")
    return data


def require_directory(path):
    if not stat.S_ISDIR(path.lstat().st_mode):
        raise EvidenceError(f"Expected a directory: {path}")


def fixture_path(clause):
    return f"examples/{clause.lower()}-evidence.json"


INPUTS = (*BASE_INPUTS, *(fixture_path(clause) for clause in FIXTURE_DIGESTS))


def source_files(directory):
    require_directory(directory)
    for path in sorted(directory.iterdir()):
        if stat.S_ISDIR(path.lstat().st_mode):
            yield from source_files(path)
        else:
            yield path


def inputs_at(root):
    selected = {str(path.relative_to(root)): read_file(path) for path in source_files(root / "src")}
    for name in INPUTS:
        path = Path(name)
        if path.parent != Path("."):
            require_directory(root / path.parent)
        selected[name] = read_file(root / path)
    build_script = root / BUILD_SCRIPT
    if os.path.lexists(build_script):
        selected[BUILD_SCRIPT] = read_file(build_script)
    selected[SCRIPT] = read_file(Path(__file__).absolute())
    return selected


def capture(root):
    selected = inputs_at(root)
    if selected != inputs_at(root):
        raise EvidenceError("Selected inputs changed during capture. Retry from stable inputs.")
    return selected


def revisions(selected):
    return {path: digest(data) for path, data in sorted(selected.items())}


def object_fields(pairs):
    fields = {}
    for key, value in pairs:
        if key in fields:
            raise EvidenceError(f"Duplicate JSON key: {key}")
        fields[key] = value
    return fields


def reject_constant(value):
    raise EvidenceError(f"Invalid JSON constant: {value}")


def parse_json(data):
    return json.loads(data, object_pairs_hook=object_fields, parse_constant=reject_constant)


def json_bytes(value):
    return (json.dumps(value, sort_keys=True, indent=2) + "\n").encode("utf-8")


def publish(path, value):
    temporary = path.with_suffix(".pending")
    with temporary.open("xb") as stream:
        stream.write(json_bytes(value))
    temporary.replace(path)


def check_binding(clause, binding):
    if not isinstance(binding, dict) or digest(json_bytes(binding)) != FIXTURE_DIGESTS.get(clause):
        raise EvidenceError(f"{clause}: binding differs from the registered fixture")


def case_cells(binding):
    pairs = ", ".join(f"({pair['numerator']}, {pair['denominator']})" for pair in binding["input"])
    results = ", ".join(
        f"Ok({item['ok']})" if "ok" in item else f"Error({item['error']})"
        for item in binding["expected"]["completed"]
    )
    return f"`[{pairs}]`", f"`Completed([{results}])`"


def execute(step, argv, cwd, env, out, receipt, timeout=30):
    code = None
    reason = None
    try:
        result = subprocess.run(argv, cwd=cwd, env=env, stdin=subprocess.DEVNULL,
                                capture_output=True, check=False, timeout=timeout)
        code, stdout, stderr = result.returncode, result.stdout, result.stderr
    except subprocess.TimeoutExpired as error:
        stdout, stderr = error.stdout or b"", error.stderr or b""
        reason = f"{step} exceeded {timeout} seconds"
    except OSError as error:
        stdout, stderr = b"", str(error).encode()
        reason = f"Could not start {step}: {error}"
    entry = {"command": argv, "cwd": str(cwd), "exit_status": code}
    for stream, data in (("stdout", stdout), ("stderr", stderr)):
        (out / f"{step}.{stream}").write_bytes(data)
        entry[f"{stream}_sha256"] = digest(data)
    receipt["steps"][step] = entry
    if reason:
        raise EvidenceError(reason)
    return code, stdout


def build(path, env, out, receipt, cargo):
    argv = [cargo, "test", "--offline", "--locked", "--test", "batch", "--no-run",
            "--message-format=json", "--target-dir", env["CARGO_TARGET_DIR"]]
    code, stdout = execute("build", argv, path, env, out, receipt, timeout=360)
    if code:
        raise EvidenceError("Cargo could not build the isolated batch test. See build.stderr.")
    artifacts = {}
    for line in stdout.splitlines():
        row = parse_json(line)
        if row.get("reason") != "compiler-artifact" or not row.get("executable"):
            continue
        target = row["target"]
        key = (target["name"], tuple(target["kind"]))
        if key not in (("caac", ("bin",)), ("batch", ("test",))):
            continue
        source = "src/main.rs" if key[0] == "caac" else TEST_FILE
        if Path(target["src_path"]).resolve() != path / source:
            continue
        filename = Path(row["executable"])
        private_roots = (
            Path(env["CARGO_TARGET_DIR"]).resolve(),
            Path(env["CARGO_BUILD_BUILD_DIR"]).resolve(),
        )
        if (
            row["profile"]["test"] != (key[0] == "batch")
            or key[0] in artifacts
            or not any(filename.resolve().is_relative_to(root) for root in private_roots)
        ):
            raise EvidenceError(f"Cargo reported an unexpected artifact for {key[0]}")
        artifacts[key[0]] = filename
    if set(artifacts) != {"caac", "batch"}:
        raise EvidenceError("Cargo did not report exactly one caac and one batch executable")
    receipt["executables"] = {name: digest(read_file(path)) for name, path in artifacts.items()}
    return artifacts


def observation(stdout):
    records = [line[len(OBSERVATION):] for line in stdout.splitlines() if line.startswith(OBSERVATION)]
    if len(records) != 1:
        raise EvidenceError("Expected exactly one CAAC_OBSERVATION line")
    value = parse_json(records[0])
    if isinstance(value, dict) and set(value) == {"completed"}:
        items = value["completed"]
        if isinstance(items, list) and all(
            isinstance(item, dict) and (
                item == {"error": "ZeroDivisor"}
                or set(item) == {"ok"} and type(item["ok"]) is int
            ) for item in items
        ):
            return value
    if isinstance(value, dict) and value.keys() == {"invalid_input"} and value["invalid_input"] is True:
        return value
    raise EvidenceError("Invalid batch observation")


def assess_test(code, stdout, binding):
    actual = observation(stdout)
    lines = stdout.splitlines()
    if b"running 1 test" not in lines:
        raise EvidenceError("The isolated executable did not run exactly one test")
    test = f"test {binding['test']} ... ".encode()
    matches = json_bytes(actual) == json_bytes(binding["expected"])
    if matches and code == 0 and test + b"ok" in lines:
        return "passed", actual
    if not matches and code == 101 and test + b"FAILED" in lines:
        return "failed", actual
    raise EvidenceError("Test exit status and the observed batch result disagree")


def run_case(root, out, selected, receipt):
    binding = receipt["binding"]
    temporary_base = Path(tempfile.gettempdir()).resolve()
    if temporary_base.is_relative_to(root):
        temporary_base = root.parent
    with tempfile.TemporaryDirectory(prefix="caac-batch-evidence-", dir=temporary_base) as private:
        workspace = Path(private) / "source"
        for name, data in selected.items():
            destination = workspace / name
            destination.parent.mkdir(parents=True, exist_ok=True)
            destination.write_bytes(data)
        publish(out / "snapshot.json", {"format": FORMAT, "revisions": receipt["revisions"]})
        env = os.environ.copy()
        env.update({
            "CARGO_TARGET_DIR": str(Path(private) / "target"),
            "CARGO_BUILD_BUILD_DIR": str(Path(private) / "build"),
            "RUSTC_WRAPPER": "",
            "RUSTC_WORKSPACE_WRAPPER": "",
            "CARGO_TERM_COLOR": "never",
        })
        cargo, rustc = shutil.which("cargo"), shutil.which("rustc")
        if cargo is None or rustc is None:
            raise EvidenceError("cargo and rustc must be on PATH")
        env["RUSTC"] = str(Path(rustc).absolute())
        receipt["environment"] = {
            key: env[key] for key in (
                "CARGO_TARGET_DIR", "CARGO_BUILD_BUILD_DIR", "RUSTC_WRAPPER",
                "RUSTC_WORKSPACE_WRAPPER", "CARGO_TERM_COLOR", "RUSTC",
            )
        }
        receipt["environment"]["platform"] = sys.platform
        for step, tool, flag in (("cargo-version", cargo, "--version"), ("rustc-version", rustc, "-vV")):
            code, stdout = execute(step, [tool, flag], workspace, env, out, receipt)
            if code or not stdout.strip():
                raise EvidenceError(f"Unable to identify {step}")
            receipt["environment"][step] = stdout.decode("utf-8").strip()
        artifacts = build(workspace, env, out, receipt, cargo)
        lint_command = [
            str(artifacts["caac"]), "lint", "--json", "--require-case",
            binding["clause"], binding["clause_text"], binding["case"],
            *case_cells(binding),
            "--", CONTRACT,
        ]
        code, stdout = execute("lint", lint_command, workspace, env, out, receipt)
        if code == 1:
            return "not-run", None, f"{CONTRACT}: caac lint failed. See lint.stdout."
        if code or parse_json(stdout).get("lint") != "passed":
            raise EvidenceError("Could not establish that the snapshotted contract lint passed")
        code, stdout = execute("test", [str(artifacts["batch"]), binding["test"],
                                        "--exact", "--nocapture"], workspace, env, out, receipt)
        result, actual = assess_test(code, stdout, binding)
        return result, actual, None


def read_receipt(out):
    receipt = parse_json(read_file(out / "receipt.json"))
    if not isinstance(receipt, dict) or receipt.get("format") != FORMAT:
        raise EvidenceError("Unexpected receipt format")
    binding = receipt.get("binding")
    if not isinstance(binding, dict) or not isinstance(binding.get("clause"), str):
        raise EvidenceError("Receipt has no clause binding")
    clause = binding["clause"]
    check_binding(clause, binding)
    result = receipt.get("result")
    if result not in OUTCOMES:
        raise EvidenceError("Invalid historical result")
    revisions_record = receipt.get("revisions")
    required = {*BASE_INPUTS, fixture_path(clause), SCRIPT, IMPLEMENTATION}
    if not isinstance(revisions_record, dict) or not required <= revisions_record.keys():
        raise EvidenceError("Receipt is missing selected input revisions")
    for name, checksum in revisions_record.items():
        if name not in (*INPUTS, SCRIPT, BUILD_SCRIPT) and not name.startswith("src/"):
            raise EvidenceError("Invalid revision path")
        if not isinstance(checksum, str) or not re.fullmatch("[0-9a-f]{64}", checksum):
            raise EvidenceError("Invalid revision digest")
    snapshot = parse_json(read_file(out / "snapshot.json"))
    if snapshot != {"format": FORMAT, "revisions": revisions_record}:
        raise EvidenceError("Recorded snapshot differs from the receipt revisions")
    steps = receipt.get("steps")
    if not isinstance(steps, dict) or not steps.keys() <= set(STEPS):
        raise EvidenceError("Receipt steps are invalid")
    outputs = {}
    for step, entry in steps.items():
        if not isinstance(entry, dict) or not isinstance(entry.get("command"), list) or not all(
            isinstance(part, str) for part in entry["command"]
        ):
            raise EvidenceError(f"Invalid recorded command for {step}")
        if type(entry.get("exit_status")) is not int and entry.get("exit_status") is not None:
            raise EvidenceError(f"Invalid recorded exit status for {step}")
        for stream in ("stdout", "stderr"):
            data = read_file(out / f"{step}.{stream}")
            if entry.get(f"{stream}_sha256") != digest(data):
                raise EvidenceError(f"Recorded {step}.{stream} hash differs")
            outputs[step, stream] = data
    if result in ("passed", "failed"):
        if steps.keys() != set(STEPS):
            raise EvidenceError("Executed receipt is missing required steps")
        if any(steps[step]["exit_status"] != 0 for step in STEPS[:-1]):
            raise EvidenceError("Receipt contains a failed prerequisite")
        if parse_json(outputs["lint", "stdout"]).get("lint") != "passed":
            raise EvidenceError("Logged lint did not pass")
        artifacts = receipt.get("executables")
        if not isinstance(artifacts, dict) or artifacts.keys() != {"caac", "batch"} or not all(
            isinstance(value, str) and re.fullmatch("[0-9a-f]{64}", value)
            for value in artifacts.values()
        ):
            raise EvidenceError("Receipt is missing valid executable hashes")
        assessment, actual = assess_test(steps["test"]["exit_status"], outputs["test", "stdout"], binding)
        if assessment != result or json_bytes(actual) != json_bytes(receipt.get("observed")):
            raise EvidenceError("Historical result does not match the recorded observation")
    elif receipt.get("observed") is not None or (result == "not-run" and "test" in steps):
        raise EvidenceError("Receipt claims an observation for an unfinished execution")
    return receipt


def summary(root, receipt, query=None):
    freshness_reason = None
    try:
        current = revisions(capture(root))
        changed = sorted(path for path in current.keys() | receipt["revisions"].keys()
                         if current.get(path) != receipt["revisions"].get(path))
        freshness = "stale" if changed else "current"
    except (OSError, EvidenceError) as error:
        changed, freshness = [], "unavailable"
        freshness_reason = str(error)
    result = receipt["result"]
    passed = result == "passed" and freshness == "current"
    report = {
        "result": result, "freshness": freshness, "verdict": "pass" if passed else "blocked",
        "changed_paths": changed, "binding": receipt["binding"], "observed": receipt["observed"],
        "reason": receipt["reason"],
    }
    if query:
        report["evidence"] = receipt
    if freshness_reason is not None:
        report["freshness_reason"] = freshness_reason
    return report, 2 if result == "execution-error" or freshness == "unavailable" else 0 if passed else 1


def record(root, out, clause):
    if out.resolve().is_relative_to(root / "src"):
        raise EvidenceError("Store evidence outside the selected src directory")
    selected = capture(root)
    binding = parse_json(selected[fixture_path(clause)])
    check_binding(clause, binding)
    out.mkdir()
    receipt = {
        "format": FORMAT, "binding": binding, "revisions": revisions(selected),
        "environment": {}, "steps": {}, "executables": {},
    }
    try:
        result, actual, reason = run_case(root, out, selected, receipt)
    except (OSError, EvidenceError, ValueError, KeyError, AttributeError) as error:
        result, actual, reason = "execution-error", None, str(error)
    receipt.update(result=result, observed=actual, reason=reason)
    publish(out / "receipt.json", receipt)
    return summary(root, receipt)


def check(root, out, query):
    try:
        receipt = read_receipt(out)
    except FileNotFoundError as error:
        if Path(error.filename) != out / "receipt.json":
            raise
        return {
            "result": "not-run", "freshness": "unavailable", "verdict": "blocked",
            "reason": "No execution receipt has been published",
        }, 1
    binding = receipt["binding"]
    if query and query not in (binding["clause"], binding["test"], IMPLEMENTATION, TEST_FILE):
        raise EvidenceError(f"Trace {query} does not identify this receipt")
    return summary(root, receipt, query)


def main():
    parser = argparse.ArgumentParser()
    commands = parser.add_subparsers(dest="command", required=True)
    record_parser = commands.add_parser("run")
    record_parser.add_argument("--out", required=True, type=Path)
    record_parser.add_argument("--clause", choices=FIXTURE_DIGESTS, default=DEFAULT_CLAUSE)
    check_parser = commands.add_parser("check")
    check_parser.add_argument("--run", required=True, type=Path)
    check_parser.add_argument("--trace")
    for command in (record_parser, check_parser):
        command.add_argument("--root", type=Path, default=Path(__file__).resolve().parent.parent)
    arguments = parser.parse_args()
    try:
        root = arguments.root.resolve(strict=True)
        if arguments.command == "run":
            report, code = record(root, arguments.out.absolute(), arguments.clause)
        else:
            report, code = check(root, arguments.run.absolute(), arguments.trace)
    except (OSError, ValueError, KeyError, AttributeError, TypeError, RecursionError) as error:
        report, code = {
            "result": "execution-error", "freshness": "unavailable", "verdict": "blocked",
            "reason": str(error),
        }, 2
    sys.stdout.write(json_bytes(report).decode("utf-8"))
    return code


if __name__ == "__main__":
    raise SystemExit(main())
