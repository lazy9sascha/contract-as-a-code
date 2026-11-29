import argparse
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import time


ROOT = Path(__file__).resolve().parents[1]
FILES = (
    "Cargo.toml",
    "Cargo.lock",
    "examples/batch-division.md",
    "examples/batch-006-evidence.json",
    "examples/div-002-evidence.json",
    "tests/batch.rs",
)


def command(runner, root, *args):
    return [sys.executable, str(runner), *map(str, args), "--root", str(root)]


def result(process, expected_exit, *, result, freshness, verdict):
    assert process.returncode == expected_exit, (process.returncode, process.stdout, process.stderr)
    answer = json.loads(process.stdout)
    assert (answer["result"], answer["freshness"], answer["verdict"]) == (
        result, freshness, verdict
    ), answer
    return answer


def regress(source):
    expected = """        BatchResult::Completed(
            pairs
                .into_iter()
                .map(|(numerator, denominator)| self.apply(numerator, denominator))
                .collect(),
        )"""
    stopped = """        let mut results = Vec::new();
        for (numerator, denominator) in pairs {
            let item = self.apply(numerator, denominator);
            let stop = item == ItemResult::ZeroDivisor;
            results.push(item);
            if stop {
                break;
            }
        }
        BatchResult::Completed(results)"""
    assert source.count(expected) == 1, "Update the regression mutation for the current implementation."
    return source.replace(expected, stopped, 1)


def hold_test_open(path):
    source = path.read_text(encoding="utf-8")
    observation = '    println!("CAAC_OBSERVATION {actual}");'
    gate = """    if let Some(directory) = std::env::var_os("CAAC_REPLAY_GATE") {
        let directory = std::path::PathBuf::from(directory);
        std::fs::write(directory.join("started"), b"").unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while !directory.join("finish").exists() {
            assert!(std::time::Instant::now() < deadline, "The replay did not release the test");
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }
"""
    assert source.count(observation) == 1, "Update the replay gate for the current test."
    path.write_text(source.replace(observation, gate + observation, 1), encoding="utf-8")


def replay(runner, root, out):
    def invoke(*args):
        return subprocess.run(command(runner, root, *args), capture_output=True, text=True,
                              env=environment, timeout=180)

    environment = os.environ.copy()
    environment.pop("CAAC_REPLAY_GATE", None)
    first = out / "started-before-edit"
    second = out / "stops-after-error"
    broken = out / "missing-binding"
    source = root / "src/batch.rs"
    original = source.read_text(encoding="utf-8")
    changed = regress(original)
    hold_test_open(root / "tests/batch.rs")
    gate = root / "test-gate"
    gate.mkdir()

    result(invoke("check", "--run", first), 1, result="not-run", freshness="unavailable", verdict="blocked")
    with subprocess.Popen(command(runner, root, "run", "--out", first),
                          stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True,
                          env=environment | {"CAAC_REPLAY_GATE": str(gate)}) as process:
        try:
            deadline = time.monotonic() + 150
            while not (gate / "started").is_file():
                if process.poll() is not None:
                    stdout, stderr = process.communicate()
                    raise AssertionError(("Runner exited before the test started", stdout, stderr))
                assert time.monotonic() < deadline, "The test did not reach the replay gate in time."
                time.sleep(0.01)
            assert (first / "snapshot.json").is_file()
            assert not (first / "receipt.json").exists() and process.poll() is None
            source.write_text(changed, encoding="utf-8")
            (gate / "finish").touch()
            stdout, stderr = process.communicate(timeout=20)
            finished = subprocess.CompletedProcess(process.args, process.returncode, stdout, stderr)
        finally:
            if process.poll() is None:
                process.kill()
                process.wait()

    result(finished, 1, result="passed", freshness="stale", verdict="blocked")
    receipt = (first / "receipt.json").read_bytes()
    good = [{"error": "ZeroDivisor"}, {"ok": 4}]
    assert json.loads(receipt)["observed"] == {"completed": good}
    result(invoke("check", "--run", first), 1, result="passed", freshness="stale", verdict="blocked")
    print("PASS an edit during the running test blocks its late historical pass", flush=True)

    result(invoke("run", "--out", second), 1, result="failed", freshness="current", verdict="blocked")
    assert json.loads((second / "receipt.json").read_bytes())["observed"] == {"completed": good[:1]}
    print("PASS fresh build observes the wrong result after a controlled code change", flush=True)

    source.write_text(original, encoding="utf-8")
    for query in ("BATCH-006", "src/batch.rs", "tests/batch.rs"):
        result(invoke("check", "--run", first, "--trace", query), 0,
               result="passed", freshness="current", verdict="pass")
    assert (first / "receipt.json").read_bytes() == receipt
    print("PASS unchanged inputs and reverse lookups reproduce the recorded decision", flush=True)

    for name in ("examples/batch-division.md", "tests/batch.rs"):
        path = root / name
        baseline = path.read_bytes()
        path.write_bytes(baseline + b"\n")
        result(invoke("check", "--run", first), 1, result="passed", freshness="stale", verdict="blocked")
        path.write_bytes(baseline)
    print("PASS contract-only and test-only edits independently invalidate evidence", flush=True)

    test_file = root / "tests/batch.rs"
    baseline = test_file.read_bytes()
    test_file.unlink()
    unavailable = result(invoke("check", "--run", first, "--trace", "BATCH-006"), 2,
                         result="passed", freshness="unavailable", verdict="blocked")
    assert unavailable["observed"] == {"completed": good}
    assert "tests/batch.rs" in unavailable["freshness_reason"]
    test_file.write_bytes(baseline)
    print("PASS an unavailable current input preserves the historical result", flush=True)

    with tempfile.TemporaryDirectory(prefix="caac-evidence-altered-") as directory:
        altered = Path(directory) / "record"
        shutil.copytree(first, altered)
        with (altered / "test.stdout").open("ab") as output:
            output.write(b"altered log\n")
        result(invoke("check", "--run", altered), 2,
               result="execution-error", freshness="unavailable", verdict="blocked")
    print("PASS altered retained output cannot support a pass", flush=True)

    signed = out / "negative-division"
    result(invoke("run", "--clause", "DIV-002", "--out", signed), 0,
           result="passed", freshness="current", verdict="pass")
    test_name = "div_002_negative_numerator_truncates_toward_zero"
    for query in ("DIV-002", test_name, "src/batch.rs", "tests/batch.rs"):
        trace = result(invoke("check", "--run", signed, "--trace", query), 0,
                       result="passed", freshness="current", verdict="pass")
        assert trace["binding"]["clause"] == "DIV-002"
        assert trace["evidence"]["binding"]["test"] == test_name
        assert trace["observed"] == {"completed": [{"ok": -3}]}
    result(invoke("check", "--run", signed, "--trace", "BATCH-006"), 2,
           result="execution-error", freshness="unavailable", verdict="blocked")
    print("PASS DIV-002 runs independently and only its own clause identifies its receipt", flush=True)

    division = root / "examples/div-002-evidence.json"
    registered = division.read_bytes()
    modified = json.loads(registered)
    modified["expected"] = {"completed": [{"ok": -4}]}
    division.write_text(json.dumps(modified), encoding="utf-8")
    result(invoke("check", "--run", signed), 1,
           result="passed", freshness="stale", verdict="blocked")
    changed_binding = out / "changed-binding"
    answer = result(invoke("run", "--clause", "DIV-002", "--out", changed_binding), 2,
                    result="execution-error", freshness="unavailable", verdict="blocked")
    assert "differs from the registered fixture" in answer["reason"]
    assert not changed_binding.exists()
    division.write_bytes(registered)
    print("PASS changing the expected result cannot mint current DIV-002 evidence", flush=True)

    quotient = "ItemResult::Ok(numerator / denominator)"
    assert original.count(quotient) == 1
    floor = "ItemResult::Ok((numerator as f64 / denominator as f64).floor() as i64)"
    source.write_text(original.replace(quotient, floor), encoding="utf-8")
    rounded = out / "floored-division"
    result(invoke("run", "--clause", "DIV-002", "--out", rounded), 1,
           result="failed", freshness="current", verdict="blocked")
    assert json.loads((rounded / "receipt.json").read_bytes())["observed"] == {"completed": [{"ok": -4}]}
    source.write_text(original, encoding="utf-8")
    print("PASS a fresh build rejects flooring instead of truncating toward zero", flush=True)

    contract = root / "examples/batch-division.md"
    markdown = contract.read_text(encoding="utf-8")
    case = "| Continue after error |"
    assert markdown.count(case) == 1
    contract.write_text(markdown.replace(case, "| Unbound case |"), encoding="utf-8")
    answer = result(invoke("run", "--out", broken), 1, result="not-run", freshness="current", verdict="blocked")
    assert "Continue after error" in json.dumps(answer) or "Continue after error" in (
        broken / "receipt.json"
    ).read_text(encoding="utf-8")
    diagnostics = json.loads((broken / "lint.stdout").read_bytes())["diagnostics"]
    assert any(item["code"] == "required-case" for item in diagnostics)
    assert not (broken / "test.stdout").exists()
    print("PASS a missing case binding prevents the behavior run", flush=True)


def main():
    parser = argparse.ArgumentParser(description="Replay the batch evidence acceptance cases.")
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--runner", type=Path, default=ROOT / "scripts/batch-evidence.py")
    args = parser.parse_args()
    out = args.out.resolve()
    out.mkdir()
    with tempfile.TemporaryDirectory(prefix="caac-evidence-fixture-") as directory:
        root = Path(directory)
        shutil.copytree(ROOT / "src", root / "src")
        for name in FILES:
            destination = root / name
            destination.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(ROOT / name, destination)
        if (ROOT / "build.rs").is_file():
            shutil.copyfile(ROOT / "build.rs", root / "build.rs")
        replay(args.runner.resolve(), root, out)


if __name__ == "__main__":
    main()
