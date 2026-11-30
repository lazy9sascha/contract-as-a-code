import argparse
import hashlib
import io
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import tempfile


ROOT = Path(__file__).resolve().parents[1]
BINDING = ROOT / "examples/pigeonmq-conflict.json"
TEST_TARGET = "caac_pigeonmq_conflict"
OBSERVATION = b"CAAC_OBSERVATION "


def digest(data):
    return hashlib.sha256(data).hexdigest()


def run_step(steps, out, name, command, cwd, env=None, timeout=60, *,
             input_bytes=None, log_stdout=True):
    result = subprocess.run(command, cwd=cwd, env=env, input=input_bytes,
                            stdin=subprocess.DEVNULL if input_bytes is None else None,
                            capture_output=True, check=False, timeout=timeout)
    if log_stdout:
        (out / f"{name}.stdout").write_bytes(result.stdout)
    (out / f"{name}.stderr").write_bytes(result.stderr)
    steps[name] = {"command": command, "exit_status": result.returncode}
    return result


def require_success(result, name):
    if result.returncode:
        raise ValueError(f"{name} failed. See the {name} logs.")


def stage_source(checkout, source, commit, steps, out):
    git = ["git", "--no-replace-objects"]
    kind = run_step(steps, out, "source-commit", [*git, "cat-file", "-t", commit], checkout)
    require_success(kind, "source-commit")
    if kind.stdout != b"commit\n":
        raise ValueError("The pinned Git object must be a commit.")

    tree = run_step(steps, out, "source-tree", [*git, "ls-tree", "-rz", "--full-tree", commit], checkout)
    require_success(tree, "source-tree")
    entries = []
    for record in tree.stdout.split(b"\0")[:-1]:
        metadata, raw_path = record.split(b"\t", 1)
        mode, kind, blob = metadata.split()
        path = raw_path.decode("utf-8")
        if kind != b"blob" or mode not in (b"100644", b"100755"):
            raise ValueError(f"Unsupported pinned tree entry {path}: {mode.decode()} {kind.decode()}.")
        if "\\" in path or any(part.lower() in ("", ".", "..", ".git") for part in path.split("/")):
            raise ValueError(f"Invalid pinned tree path: {path!r}.")
        entries.append((path, mode, blob))

    result = run_step(steps, out, "source-blobs", [*git, "cat-file", "--batch"], checkout,
                      input_bytes=b"".join(blob + b"\n" for _, _, blob in entries), log_stdout=False)
    require_success(result, "source-blobs")
    blobs = io.BytesIO(result.stdout)
    files = []
    for path, mode, blob in entries:
        header = blobs.readline().split()
        if len(header) != 3 or header[:2] != [blob, b"blob"]:
            raise ValueError(f"Could not read the pinned blob for {path}.")
        data = blobs.read(int(header[2]))
        git_hash = hashlib.sha1(b"blob " + header[2] + b"\0", usedforsecurity=False)
        git_hash.update(data)
        if blobs.read(1) != b"\n" or git_hash.hexdigest().encode() != blob:
            raise ValueError(f"Pinned blob bytes do not match the Git tree for {path}.")

        destination = source / path
        destination.parent.mkdir(parents=True, exist_ok=True)
        with destination.open("xb") as file:
            file.write(data)
        destination.chmod(int(mode, 8) & 0o777)
        files.append({"path": path, "mode": mode.decode(), "git_blob": blob.decode(),
                      "sha256": digest(data)})

    snapshot = {"format": "caac-git-source-snapshot-v1", "source_commit": commit, "files": files}
    manifest = (json.dumps(snapshot, indent=2) + "\n").encode("utf-8")
    (out / "source-snapshot.json").write_bytes(manifest)
    return digest(manifest)


def run_case(checkout, out, caac, receipt):
    binding_bytes = BINDING.read_bytes()
    binding = json.loads(binding_bytes)
    if re.fullmatch("[0-9a-f]{40}", binding["source_commit"]) is None:
        raise ValueError("Use a full Git commit ID in the case binding.")
    contract = (ROOT / binding["contract"]).read_bytes()
    test = (ROOT / binding["test_file"]).read_bytes()
    input = binding["input"]
    case_input = f"Store `{input['original_body']}`, then send `{input['replay_body']}` with the same key."
    receipt.update(
        source_commit=binding["source_commit"],
        clauses=list(binding["clauses"]),
        case=binding["case"],
        expected=binding["expected"],
        revisions={
            "binding": digest(binding_bytes),
            "contract": digest(contract),
            "test": digest(test),
            "runner": digest(Path(__file__).read_bytes()),
        },
    )
    steps = receipt["steps"]
    with tempfile.TemporaryDirectory(prefix="caac-pigeonmq-conflict-") as directory:
        private = Path(directory)
        source = private / "source"
        source.mkdir()
        staged_contract = private / "CONTRACT.md"
        staged_contract.write_bytes(contract)
        for clause, text in binding["clauses"].items():
            lint = run_step(steps, out, f"lint-{clause}",
                            [caac, "lint", "--json", "--require-case", clause, text,
                             binding["case"], case_input, binding["case_expected"],
                             "--", str(staged_contract)], private)
            require_success(lint, f"lint-{clause}")

        receipt["revisions"]["source_snapshot"] = stage_source(
            checkout, source, binding["source_commit"], steps, out)
        for suffix, data in (("rs", test), ("json", binding_bytes)):
            with (source / "tests" / f"{TEST_TARGET}.{suffix}").open("xb") as file:
                file.write(data)
        env = os.environ.copy()
        env.update({
            "CARGO_TARGET_DIR": str(private / "target"),
            "CARGO_BUILD_BUILD_DIR": str(private / "build"),
            "CARGO_TERM_COLOR": "never",
            "RUSTC_WRAPPER": "",
            "RUSTC_WORKSPACE_WRAPPER": "",
        })
        run = run_step(steps, out, "test",
                       ["cargo", "test", "--offline", "--locked", "--test", TEST_TARGET,
                        binding["test"], "--", "--exact", "--nocapture"], source, env, timeout=360)
        lines = run.stdout.splitlines()
        observations = [line[len(OBSERVATION):] for line in lines if line.startswith(OBSERVATION)]
        if len(observations) != 1 or b"running 1 test" not in lines:
            raise ValueError("The exact test did not emit one observation. See test.stdout and test.stderr.")
        observed = json.loads(observations[0])
        receipt["observed"] = observed
        matches = json.dumps(observed, sort_keys=True) == json.dumps(binding["expected"], sort_keys=True)
        test_status = f"test {binding['test']} ... ".encode()
        if run.returncode == 0 and test_status + b"ok" in lines and matches:
            return "passed", 0
        if run.returncode == 101 and test_status + b"FAILED" in lines and not matches:
            return "failed", 1
        raise ValueError("The test verdict disagrees with the recorded observation.")


def main():
    parser = argparse.ArgumentParser(description="Run the pinned PigeonMQ conflicting replay case.")
    parser.add_argument("checkout", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--caac", default="caac")
    args = parser.parse_args()

    caac = shutil.which(args.caac)
    if caac is None:
        parser.exit(2, "Install caac or supply --caac PATH.\n")
    try:
        checkout = args.checkout.resolve(strict=True)
        out = args.output.absolute()
        out.mkdir()
    except OSError as error:
        parser.exit(2, f"{error}\n")
    receipt = {"format": "caac-pigeonmq-conflict-evidence-v2", "steps": {}}
    try:
        result, exit_code = run_case(checkout, out, str(Path(caac).absolute()), receipt)
    except (ValueError, OSError, KeyError, TypeError, subprocess.TimeoutExpired) as error:
        result, exit_code = "execution-error", 2
        receipt["reason"] = str(error)
    receipt["result"] = result
    report = json.dumps(receipt, indent=2) + "\n"
    pending = out / "receipt.pending"
    pending.write_text(report, encoding="utf-8")
    pending.replace(out / "receipt.json")
    print(report, end="")
    return exit_code


if __name__ == "__main__":
    raise SystemExit(main())
