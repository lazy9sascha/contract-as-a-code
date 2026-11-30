import argparse
from collections import Counter
import json
import os
from pathlib import Path
import subprocess


def git_paths(git, *args):
    return subprocess.check_output([*git, *args]).rstrip(b"\0").split(b"\0")


def tree_id(git, revision):
    return subprocess.check_output(
        [*git, "rev-parse", "--verify", "--end-of-options", f"{revision}^{{tree}}"],
        text=True,
    ).strip()


def inventory(git, tree):
    paths = {}
    for entry in filter(None, git_paths(git, "ls-tree", "-r", "-z", tree)):
        metadata, path = entry.split(b"\t", 1)
        mode, _, object_id = metadata.decode("ascii").split()
        paths[os.fsdecode(path)] = {"mode": mode, "object": object_id}
    return paths


def read_links(path):
    if path is None:
        return {}
    links = json.loads(path.read_bytes())
    if not isinstance(links, dict) or any(
        not isinstance(clauses, list) or not clauses
        or any(not isinstance(clause, str) or not clause.strip() for clause in clauses)
        for clauses in links.values()
    ):
        raise ValueError("Expected an object from exact Git paths to nonempty lists of clause IDs")
    return links


def main():
    parser = argparse.ArgumentParser(description="Inventory a Git tree and find paths without declared contract links.")
    parser.add_argument("--root", type=Path, required=True)
    snapshot = parser.add_mutually_exclusive_group()
    snapshot.add_argument("--revision", default="HEAD")
    snapshot.add_argument("--staged", action="store_true")
    parser.add_argument("--links", type=Path)
    parser.add_argument("--base", help="Compare with this revision and fail for changed paths without links")
    args = parser.parse_args()
    git = ["git", "-c", f"core.hooksPath={os.devnull}", "-c", "core.fsmonitor=false", "-C", str(args.root.resolve())]
    try:
        tree = tree_id(git, args.revision) if not args.staged else subprocess.check_output(
            [*git, "write-tree"], text=True
        ).strip()
        current = inventory(git, tree)
        base = tree_id(git, args.base) if args.base is not None else None
        before = inventory(git, base) if base is not None else {}
        links = read_links(args.links)
    except (OSError, ValueError, subprocess.CalledProcessError) as error:
        parser.exit(2, f"Cannot inspect contract scope: {error}\n")

    unknown_links = sorted(links.keys() - current.keys() - before.keys())
    if unknown_links:
        parser.exit(2, f"Contract links name paths outside the selected trees: {json.dumps(unknown_links)}\n")

    paths = [
        {"path": path, **item, "clauses": links.get(path, [])}
        for path, item in current.items()
    ]
    changed = [
        {"path": path, "before": before.get(path), "after": current.get(path), "clauses": links.get(path, [])}
        for path in sorted(before.keys() | current.keys())
        if before.get(path) != current.get(path)
    ] if base is not None else []
    totals = Counter("linked" if item["clauses"] else "unlinked" for item in paths)
    missing = [item["path"] for item in changed if not item["clauses"]]
    print(json.dumps({
        "tree": tree,
        "base_tree": base,
        "counts": {"tracked": len(paths), "linked": totals["linked"], "unlinked": totals["unlinked"]},
        "paths": paths,
        "changed_paths": changed,
        "changed_paths_without_links": missing,
    }, indent=2))
    return 1 if missing else 0


if __name__ == "__main__":
    raise SystemExit(main())
