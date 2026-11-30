import argparse
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile


MANIFEST = "examples/batch-006-review.json"
BINDING = "examples/batch-006-evidence.json"
RUNNER = "scripts/batch-evidence.py"


def paths_in(manifest):
    return {manifest["contract"], *(item["path"] for item in manifest["artifacts"])}


def changed_fields(before, after, fields):
    return {
        field: {"before": before.get(field), "after": after.get(field)}
        for field in fields
        if before.get(field) != after.get(field)
    }


def changed_paths(root, base, manifest):
    if not base:
        return None, [], None
    git = ["git", "-C", str(root)]
    commit = subprocess.check_output(
        [*git, "rev-parse", "--verify", "--end-of-options", f"{base}^{{commit}}"], text=True
    ).strip()
    diff = subprocess.check_output([*git, "diff", "--no-renames", "--name-only", "-z", commit, "HEAD", "--"])
    paths = {os.fsdecode(path) for path in diff.split(b"\0") if path}
    bound = paths_in(manifest) | {MANIFEST, BINDING, RUNNER}
    old_manifest = previous_json(git, commit, MANIFEST)
    if old_manifest:
        bound.update(paths_in(old_manifest))
    binding = json.loads((root / BINDING).read_bytes())
    old_binding = previous_json(git, commit, BINDING)
    basis_paths = {BINDING, RUNNER, manifest["contract"], binding["contract"], binding["test_file"]}
    if old_binding:
        basis_paths.update([old_binding["contract"], old_binding["test_file"]])
    if old_manifest:
        basis_paths.add(old_manifest["contract"])
    basis = {
        "changed_paths": sorted(paths & basis_paths),
        "case_changes": changed_fields(old_binding, binding, ("clause", "clause_text", "case", "input", "expected", "test")),
        "review_case_changes": changed_fields(
            old_manifest.get("case", {}), manifest["case"], ("clause", "clause_text", "name", "input", "expected"),
        ),
    }
    return sorted(paths & bound), sorted(paths - bound), basis


def previous_json(git, commit, path):
    if not subprocess.check_output([*git, "ls-tree", commit, "--", path]):
        return {}
    return json.loads(subprocess.check_output([*git, "show", f"{commit}:{path}"]))


def copy_staged_file(git, tree, path, directory):
    relative = Path(path)
    if relative.is_absolute() or "\\" in path or any(part in ("", ".", "..", ".git") for part in path.split("/")):
        raise ValueError(f"Use a repository-relative file path: {path}")
    entry = subprocess.check_output([*git, "ls-tree", "-z", tree, "--", path])
    metadata, _, name = entry.partition(b"\t")
    if name != os.fsencode(path) + b"\0" or not metadata.startswith((b"100644 blob ", b"100755 blob ")):
        raise ValueError(f"Required contract review file must be a staged regular file: {path}")
    blob = metadata.split()[2].decode("ascii")
    destination = directory / relative
    destination.parent.mkdir(parents=True, exist_ok=True)
    destination.write_bytes(subprocess.check_output([*git, "cat-file", "blob", blob]))
    return destination


def check_staged(root, caac):
    git = ["git", "--literal-pathspecs", "-C", str(root)]
    tree = subprocess.check_output([*git, "write-tree"], text=True).strip()
    with tempfile.TemporaryDirectory(prefix="caac-staged-") as temporary:
        snapshot = Path(temporary)
        manifest_file = copy_staged_file(git, tree, MANIFEST, snapshot)
        manifest = json.loads(manifest_file.read_bytes())
        for path in sorted(paths_in(manifest)):
            copy_staged_file(git, tree, path, snapshot)
        command = [caac] if caac else ["cargo", "run", "--quiet", "--offline", "--locked", "--bin", "caac", "--"]
        return subprocess.run([*command, "review-check", str(manifest_file), "--root", str(snapshot)], cwd=root).returncode


def run_check(command, root, error_log):
    result = subprocess.run(command, cwd=root, capture_output=True, check=False)
    error_log.write_bytes(result.stderr)
    try:
        parsed = json.loads(result.stdout)
    except ValueError:
        parsed = None
    return {"exit_code": result.returncode, "report": parsed}


def markdown(report):
    case = report["case"]
    review = report["review"]["report"] or {}
    execution = report["execution"]["report"] or {}
    changed = report["bound_changed_paths"]
    basis = report["verification_basis"]
    findings = [{"path": item["path"], "code": item["code"]} for item in review.get("diagnostics", [])]
    return "\n".join([
        "## CAAC contract impact",
        "",
        f"**{case['clause']} · {case['name']}**",
        "",
        "```text",
        f"Changed bound paths = {json.dumps(changed) if changed is not None else 'no base supplied'}",
        f"Changed paths without a mapping = {len(report['unmapped_changed_paths']) if changed is not None else 'unchecked'}",
        f"Changed verification inputs = {json.dumps(basis['changed_paths']) if basis is not None else 'unchecked'}",
        f"Case changes = {json.dumps(basis['case_changes']) if basis is not None else 'unchecked'}",
        f"Reviewed case changes = {json.dumps(basis['review_case_changes']) if basis is not None else 'unchecked'}",
        f"Saved review = {review.get('review_check', 'unavailable')}",
        f"Review findings = {json.dumps(findings)}",
        f"Execution = {execution.get('result', 'unavailable')} / {execution.get('freshness', 'unavailable')}",
        f"Execution note = {json.dumps(execution.get('reason') or execution.get('freshness_reason'))}",
        f"Expected = {json.dumps(execution.get('binding', {}).get('expected', case['expected']))}",
        f"Observed = {json.dumps(execution.get('observed'))}",
        f"Gate = {report['verdict']}",
        "```",
        "",
        "See `impact.json` and the execution receipt in the `contract-impact` artifact.",
        "",
    ])


def main():
    parser = argparse.ArgumentParser(description="Check the registered batch case and report contract impact.")
    parser.add_argument("--root", type=Path, default=Path(__file__).resolve().parent.parent)
    comparison = parser.add_mutually_exclusive_group()
    comparison.add_argument("--base")
    comparison.add_argument("--staged", action="store_true")
    parser.add_argument("--out", type=Path)
    parser.add_argument("--caac")
    args = parser.parse_args()
    if args.staged:
        try:
            return check_staged(args.root.resolve(), args.caac)
        except (OSError, ValueError, KeyError, TypeError, subprocess.CalledProcessError) as error:
            parser.exit(2, f"Contract review of staged files failed: {error}\n")
    if args.out is None:
        parser.error("Provide --out for the execution report")
    root, out = args.root.resolve(), args.out.resolve()
    manifest = json.loads((root / MANIFEST).read_bytes())
    case = manifest["case"]
    bound, unmapped, basis = changed_paths(root, args.base, manifest)
    out.mkdir()
    review = run_check([args.caac or "caac", "review-check", MANIFEST, "--root", str(root)], root, out / "review.stderr")
    execution = run_check([
        sys.executable, RUNNER, "run", "--clause", case["clause"], "--out", str(out / "run"),
    ], root, out / "execution.stderr")
    observed = execution["report"] or {}
    passed = (
        review["exit_code"] == execution["exit_code"] == 0
        and (review["report"] or {}).get("review_check") == "passed"
        and observed.get("verdict") == "pass"
        and observed.get("binding", {}).get("case") == case["name"]
    )
    report = {
        "case": case,
        "bound_changed_paths": bound,
        "unmapped_changed_paths": unmapped,
        "verification_basis": basis,
        "review": review,
        "execution": execution,
        "verdict": "pass" if passed else "blocked",
    }
    (out / "impact.json").write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
    summary = markdown(report)
    (out / "impact.md").write_text(summary, encoding="utf-8")
    print(summary)
    return 0 if passed else 1


if __name__ == "__main__":
    raise SystemExit(main())
