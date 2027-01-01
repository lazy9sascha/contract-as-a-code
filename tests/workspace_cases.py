"""Run the local-dependency cases for a CAAC code command.

Usage: python3 -I tests/workspace_cases.py CAAC [ARGUMENT...]

The arguments are the CAAC program and the words that come before the
command. The script adds record or check, the directory, and the file.
"""

import concurrent.futures
import json
import os
import pathlib
import shutil
import subprocess
import sys
import tempfile

WORKERS = 4
TIMEOUT = 180
PENDING = (
    '  "acceptance": {\n'
    '    "status": "pending",\n'
    '    "owner": "",\n'
    '    "contract_sha256": ""\n'
    "  },"
)

WORKSPACE = """Workspace {
    members: ["app", "money", "rules", "helper", "other"]
}
"""
LOCK = "Lock {\n  deps: []\n}\n"
RULES_MANIFEST = """Package {
    name: "rules"
    version: "0.1.0"
}
"""
RULES = """namespace rules

pub const LIMIT: u64 = 1000

pub fn accepts(value: u64) -> bool { value <= LIMIT }

pub fn floor() -> u64 { 1 }
"""
MONEY_MANIFEST = """Package {
    name: "money"
    version: "0.1.0"
    deps: [Dep { name: "rules" }]
}
"""
MONEY = """namespace money

pub const LIMIT: u64 = 1000

pub type Amount = u64 where self <= LIMIT

pub struct Coin { pub cents: u64 }

impl std.Eq for Coin {
    fn eq(a: Coin, b: Coin) -> bool { a.cents == b.cents }
}

pub fn holds(coin: Coin, amount: Amount) -> bool { rules.accepts(amount) && coin.cents <= LIMIT }

pub fn quote(cents: u64, floor: u64 = rules.floor()) -> bool { cents >= floor }

pub fn unused_total(coin: Coin) -> u64 { coin.cents + 1 }
"""
HELPER_MANIFEST = """Package {
    name: "helper"
    version: "0.1.0"
}
"""
HELPER = """namespace helper

pub fn sample() -> u64 { 26 }
"""
OTHER_MANIFEST = """Package {
    name: "other"
    version: "0.1.0"
}
"""
OTHER = """namespace other

pub fn marker() -> u64 { 9 }
"""
APP_MANIFEST = """Package {
    name: "app"
    version: "0.1.0"
    deps: [Dep { name: "money" }]
    test_deps: [Dep { name: "helper" }]
}
"""
APP = """namespace app

pub fn settle(coin: money.Coin, amount: money.Amount) -> money.Coin
    requires money.holds(coin, amount) && money.quote(coin.cents)
    ensures { paid => paid == coin }
{
    coin
}
"""
APP_TESTS = """namespace app

test "helper can sample" { assert helper.sample() == 26 }
"""
ALONE_MANIFEST = """Package {
    name: "app"
    version: "0.1.0"
}
"""
ALONE_SOURCE = """namespace app

pub fn ready() -> u64 { 1 }
"""


class CannotRun(Exception):
    pass


def base_files():
    return {
        "workspace.blood": WORKSPACE,
        "package.lock": LOCK,
        "rules/package.blood": RULES_MANIFEST,
        "rules/rules.blood": RULES,
        "money/package.blood": MONEY_MANIFEST,
        "money/money.blood": MONEY,
        "helper/package.blood": HELPER_MANIFEST,
        "helper/helper.blood": HELPER,
        "other/package.blood": OTHER_MANIFEST,
        "other/other.blood": OTHER,
        "app/package.blood": APP_MANIFEST,
        "app/app.blood": APP,
        "app/app_tests.blood": APP_TESTS,
    }


def path_files(files):
    files = dict(files)
    files["app/package.blood"] = APP_MANIFEST.replace(
        'deps: [Dep { name: "money" }]',
        'deps: [Dep { name: "money", source: .Path { path: "../money" } }]',
    ).replace(
        'test_deps: [Dep { name: "helper" }]',
        'test_deps: [Dep { name: "helper", source: .Path { path: "../helper" } }]',
    )
    files["money/package.blood"] = MONEY_MANIFEST.replace(
        'deps: [Dep { name: "rules" }]',
        'deps: [Dep { name: "rules", source: .Path { path: "../rules" } }]',
    )
    return files


def cases():
    edit = "edit"
    return [
        ("unchanged", 0, None, None, edit, False),
        ("app-body", 0, None, None, edit, False),
        ("money-unused-body", 0, None, None, edit, False),
        ("money-new-function", 0, None, None, edit, False),
        ("other-body", 0, None, None, edit, False),
        ("other-syntax", 0, None, None, edit, True),
        ("helper-body", 0, None, None, edit, False),
        ("path-source", 0, None, None, "path", False),
        ("app-weaker-clause", 1, "contract-changed", "app.settle", edit, False),
        ("money-weaker-helper", 1, "contract-changed", "money.holds", edit, False),
        ("rules-weaker-helper", 1, "contract-changed", "rules.accepts", edit, False),
        ("wider-type", 1, "contract-changed", "money.Amount", edit, False),
        ("changed-constant", 1, "contract-changed", "money.LIMIT", edit, False),
        ("changed-default", 1, "contract-changed", "money.quote", edit, False),
        ("eq-body", 1, "contract-changed", "money.Eq_for_Coin", edit, False),
        ("new-impl", 1, "contract-added", "money.Eq_for_Stamp", edit, False),
        ("rules-used-name", 1, "contract-added", "rules.holds", edit, False),
        ("money-manifest", 1, "contract-changed", "money/package.blood", edit, False),
        ("workspace-manifest", 1, "contract-changed", "workspace.blood", edit, False),
        ("workspace-root", 2, None, None, "root", False),
        ("dep-not-member", 2, None, None, edit, True),
        ("dep-not-declared", 2, None, None, edit, True),
        ("symlink-file", 2, None, None, edit, True),
        ("symlink-dir", 2, None, None, edit, True),
        ("accepted-in-money", 2, None, None, "accepted", False),
        ("workspace-above", 2, None, None, "above", False),
        ("rules-syntax", 2, None, None, edit, True),
        ("same-record", 0, None, None, "same", False),
    ]


def environment(home, temporary):
    env = os.environ.copy()
    env["HOME"] = str(home)
    env["TMPDIR"] = str(temporary)
    env["BLOOD_TOOLCHAIN_AUTO"] = "0"
    env["GIT_CONFIG_NOSYSTEM"] = "1"
    env["GIT_TERMINAL_PROMPT"] = "0"
    return env


def ensure_not_in_checkout(path):
    for parent in path.resolve().parents:
        if (parent / ".git").exists():
            raise CannotRun(f"A temporary directory is inside a checkout: {parent}")


def write_tree(root, files):
    for name, text in files.items():
        path = root.joinpath(*name.split("/"))
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text)


def run(command, cwd, env):
    try:
        return subprocess.run(
            command,
            cwd=cwd,
            env=env,
            text=True,
            capture_output=True,
            timeout=TIMEOUT,
            check=False,
        )
    except subprocess.TimeoutExpired as error:
        raise CannotRun(f"{command[0]} used more than {TIMEOUT} seconds") from error
    except OSError as error:
        raise CannotRun(f"Cannot run {command[0]}: {error}") from error


def blood_check(workspace, env, label):
    completed = run(["blood", "check"], workspace, env)
    if completed.returncode != 0:
        detail = first_line(completed)
        raise CannotRun(f"{label} did not pass blood check: {detail}")


def git_init(checkout, env):
    completed = run(["git", "init", "-q"], checkout, env)
    if completed.returncode != 0:
        raise CannotRun(f"git init failed: {first_line(completed)}")


def first_line(completed):
    text = (completed.stderr or completed.stdout or "").strip()
    return text.splitlines()[0] if text else f"exit {completed.returncode}"


def accept(path):
    text = path.read_text()
    digest = json.loads(text)["contract_sha256"]
    if not isinstance(digest, str) or len(digest) != 64:
        raise CannotRun("The record has no contract hash")
    replacement = (
        '  "acceptance": {\n'
        '    "status": "accepted",\n'
        '    "owner": "Package owner",\n'
        f'    "contract_sha256": "{digest}"\n'
        "  },"
    )
    if PENDING not in text:
        raise CannotRun("The record has no pending acceptance")
    path.write_text(text.replace(PENDING, replacement, 1))


def replace(path, old, new):
    text = path.read_text()
    if old not in text:
        raise CannotRun(f"{path} does not contain the expected text")
    path.write_text(text.replace(old, new, 1))


def mutate(name, workspace):
    app = workspace / "app" / "app.blood"
    money = workspace / "money" / "money.blood"
    rules = workspace / "rules" / "rules.blood"
    if name == "unchanged":
        return
    if name == "app-body":
        replace(app, "{\n    coin\n}", "{\n    money.Coin { cents: coin.cents }\n}")
    elif name == "money-unused-body":
        replace(money, "coin.cents + 1", "coin.cents + 2")
    elif name == "money-new-function":
        replace(
            money,
            "pub fn unused_total",
            "pub fn extra_mark() -> u64 { 7 }\n\npub fn unused_total",
        )
    elif name == "other-body":
        replace(workspace / "other" / "other.blood", "{ 9 }", "{ 10 }")
    elif name == "other-syntax":
        (workspace / "other" / "other.blood").write_text("namespace other\n\npub fn marker( {\n")
    elif name == "helper-body":
        replace(workspace / "helper" / "helper.blood", "{ 26 }", "{ 27 }")
    elif name == "app-weaker-clause":
        replace(app, "ensures { paid => paid == coin }", "ensures { paid => true }")
    elif name == "money-weaker-helper":
        replace(
            money,
            "{ rules.accepts(amount) && coin.cents <= LIMIT }",
            "{ true || rules.accepts(amount) && coin.cents <= LIMIT }",
        )
    elif name == "rules-weaker-helper":
        replace(rules, "{ value <= LIMIT }", "{ true || value <= LIMIT }")
    elif name == "wider-type":
        replace(money, "self <= LIMIT", "self <= LIMIT || self < 1000000")
    elif name == "changed-constant":
        replace(money, "pub const LIMIT: u64 = 1000", "pub const LIMIT: u64 = 2000")
    elif name == "changed-default":
        replace(money, "floor: u64 = rules.floor()", "floor: u64 = 0")
    elif name == "eq-body":
        replace(money, "{ a.cents == b.cents }", "{ true || a.cents == b.cents }")
    elif name == "new-impl":
        replace(
            money,
            "pub fn unused_total",
            "pub struct Stamp { pub n: u64 }\n\n"
            "impl std.Eq for Stamp {\n"
            "    fn eq(a: Stamp, b: Stamp) -> bool { a.n == b.n }\n"
            "}\n\n"
            "pub fn unused_total",
        )
    elif name == "rules-used-name":
        replace(
            rules,
            "pub fn floor()",
            "pub fn holds(value: u64) -> bool { value < LIMIT }\n\npub fn floor()",
        )
    elif name == "money-manifest":
        replace(workspace / "money" / "package.blood", 'version: "0.1.0"', 'version: "0.1.1"')
    elif name == "workspace-manifest":
        replace(workspace / "workspace.blood", '["app", "money"', '["app",  "money"')
    elif name == "dep-not-member":
        replace(
            workspace / "app" / "package.blood",
            'deps: [Dep { name: "money" }]',
            'deps: [Dep { name: "ghost" }]',
        )
    elif name == "dep-not-declared":
        replace(app, "{\n    coin\n}", "{\n    let _ = other.marker()\n    coin\n}")
    elif name == "symlink-file":
        target = workspace / "money" / "plain_text.blood"
        target.write_text("namespace money\n\npub fn plain() -> u64 { 3 }\n")
        (workspace / "money" / "plain.blood").symlink_to("plain_text.blood")
    elif name == "symlink-dir":
        notes = workspace / "money" / "notes"
        notes.mkdir()
        (notes / "readme.txt").write_text("note\n")
        (workspace / "money" / "linked").symlink_to("notes", target_is_directory=True)
    elif name == "rules-syntax":
        (workspace / "rules" / "rules.blood").write_text("namespace rules\n\npub fn accepts( {\n")
    else:
        raise CannotRun(f"Unknown case {name}")


def record(prefix, directory, output, cwd, env):
    return run(prefix + ["record", str(directory), "--out", str(output)], cwd, env)


def check(prefix, directory, accepted, cwd, env):
    return run(prefix + ["check", str(directory), "--accepted", str(accepted)], cwd, env)


def change_pairs(completed):
    try:
        report = json.loads(completed.stdout)
    except json.JSONDecodeError:
        return None
    changes = report.get("changes")
    if not isinstance(changes, list):
        return None
    return [(item.get("code"), item.get("name")) for item in changes]


def judge(completed, expect, code, change):
    actual = completed.returncode
    line = first_line(completed)
    if expect == 2:
        if actual == 2:
            return True, f"exit 2: {line}"
        return False, f"exit {actual}, expected 2: {line}"
    if expect == 0:
        if actual != 0:
            return False, f"exit {actual}, expected 0: {line}"
        pairs = change_pairs(completed)
        if pairs is None:
            return False, "exit 0, but the output has no change list"
        if pairs:
            return False, f"exit 0, but the changes are {pairs}"
        return True, "exit 0"
    if actual != 1:
        expected = f"exit 1, {code} {change}"
        return False, f"exit {actual}, expected {expected}: {line}"
    pairs = change_pairs(completed)
    if pairs is None:
        return False, "exit 1, but the output has no change list"
    if change == "money.Eq_for_Stamp":
        allowed = {
            ("contract-added", "money.Eq_for_Stamp"),
            ("contract-added", "money.Stamp"),
        }
        if ("contract-added", "money.Eq_for_Stamp") in pairs and all(
            item in allowed for item in pairs
        ):
            return True, f"exit 1, changes {pairs}"
        return False, f"exit 1, changes {pairs}, expected contract-added money.Eq_for_Stamp"
    if pairs == [(code, change)]:
        return True, f"exit 1, {code} {change}"
    return False, f"exit 1, changes {pairs}, expected {code} {change}"


def prepare(root, files, checkout_name, env):
    workspace = root / "ws"
    write_tree(workspace, files)
    checkout = workspace if checkout_name is None else workspace.joinpath(*checkout_name.split("/"))
    git_init(checkout, env)
    return workspace


def run_edit(prefix, case, root, env):
    name, expect, code, change, _mode, broken = case
    workspace = prepare(root, base_files(), None, env)
    if not broken:
        blood_check(workspace, env, name)
    accepted = root / "accepted.json"
    recorded = record(prefix, workspace / "app", accepted, workspace, env)
    if recorded.returncode != 0:
        return judge(recorded, expect, code, change)
    accept(accepted)
    mutate(name, workspace)
    if not broken:
        blood_check(workspace, env, name)
    return judge(check(prefix, workspace / "app", accepted, workspace, env), expect, code, change)


def run_path(prefix, case, root, env):
    name, expect, code, change, _mode, _broken = case
    workspace = prepare(root, path_files(base_files()), None, env)
    blood_check(workspace, env, name)
    accepted = root / "accepted.json"
    recorded = record(prefix, workspace / "app", accepted, workspace, env)
    if recorded.returncode != 0:
        return judge(recorded, expect, code, change)
    accept(accepted)
    return judge(check(prefix, workspace / "app", accepted, workspace, env), expect, code, change)


def run_root(prefix, case, root, env):
    name, expect, code, change, _mode, _broken = case
    workspace = prepare(root, base_files(), None, env)
    blood_check(workspace, env, name)
    return judge(
        record(prefix, workspace, root / "accepted.json", workspace, env),
        expect,
        code,
        change,
    )


def run_accepted(prefix, case, root, env):
    name, expect, code, change, _mode, _broken = case
    workspace = prepare(root, base_files(), None, env)
    blood_check(workspace, env, name)
    outside = root / "accepted.json"
    recorded = record(prefix, workspace / "app", outside, workspace, env)
    inside = workspace / "money" / "accepted.json"
    if recorded.returncode == 0:
        accept(outside)
        inside.write_text(outside.read_text())
    else:
        inside.write_text("{}\n")
    blood_check(workspace, env, name)
    return judge(check(prefix, workspace / "app", inside, workspace, env), expect, code, change)


def run_above(prefix, case, root, env):
    name, expect, code, change, _mode, _broken = case
    workspace = prepare(root, base_files(), "app", env)
    blood_check(workspace, env, name)
    recorded = record(prefix, workspace / "app", root / "accepted.json", workspace, env)
    if recorded.returncode != 0:
        return judge(recorded, expect, code, change)
    accept(root / "accepted.json")
    return judge(
        check(prefix, workspace / "app", root / "accepted.json", workspace, env),
        expect,
        code,
        change,
    )


def contract_of(path):
    if not path.is_file():
        raise CannotRun("The record file is missing")
    data = json.loads(path.read_text())
    return data["contract_sha256"], data["contract"]


def run_same(prefix, case, root, env):
    files = base_files()
    files["app/package.blood"] = ALONE_MANIFEST
    files["app/app.blood"] = ALONE_SOURCE
    del files["app/app_tests.blood"]
    workspace = prepare(root, files, None, env)
    blood_check(workspace, env, case[0])
    alone = root / "alone"
    write_tree(alone, {"package.blood": ALONE_MANIFEST, "app.blood": ALONE_SOURCE})
    git_init(alone, env)
    blood_check(alone, env, "same-record alone")
    in_workspace = root / "workspace.json"
    by_itself = root / "alone.json"
    first = record(prefix, workspace / "app", in_workspace, workspace, env)
    second = record(prefix, alone, by_itself, alone, env)
    if first.returncode != 0 or second.returncode != 0:
        detail = first_line(first if first.returncode != 0 else second)
        return False, f"a record failed: {detail}"
    left_hash, left = contract_of(in_workspace)
    right_hash, right = contract_of(by_itself)
    if left_hash == right_hash and left == right:
        return True, "the contract hash matches"
    return False, "the contract in the workspace differs from the contract alone"


def run_case(prefix, case, parent):
    name = case[0]
    root = parent / name
    root.mkdir()
    env = environment(root / "home", root / "temporary")
    (root / "home").mkdir()
    (root / "temporary").mkdir()
    mode = case[4]
    if mode == "edit":
        ok, detail = run_edit(prefix, case, root, env)
    elif mode == "path":
        ok, detail = run_path(prefix, case, root, env)
    elif mode == "root":
        ok, detail = run_root(prefix, case, root, env)
    elif mode == "accepted":
        ok, detail = run_accepted(prefix, case, root, env)
    elif mode == "above":
        ok, detail = run_above(prefix, case, root, env)
    elif mode == "same":
        ok, detail = run_same(prefix, case, root, env)
    else:
        raise CannotRun(f"Unknown mode {mode}")
    return name, ok, detail


def main():
    if len(sys.argv) < 2:
        print(
            "Usage: python3 -I tests/workspace_cases.py CAAC [ARGUMENT...]",
            file=sys.stderr,
        )
        return 2
    if shutil.which("blood") is None:
        print("blood is not on PATH", file=sys.stderr)
        return 2
    if shutil.which("git") is None:
        print("git is not on PATH", file=sys.stderr)
        return 2
    prefix = list(sys.argv[1:])
    program = pathlib.Path(prefix[0])
    if not program.is_absolute():
        relative = pathlib.Path.cwd() / program
        if relative.exists():
            prefix[0] = str(relative.resolve())
    selected = cases()
    try:
        with tempfile.TemporaryDirectory(prefix="caac-workspace-cases-") as directory:
            parent = pathlib.Path(directory)
            ensure_not_in_checkout(parent)
            results = {}
            failures = []
            with concurrent.futures.ThreadPoolExecutor(max_workers=WORKERS) as pool:
                futures = [
                    pool.submit(run_case, prefix, case, parent) for case in selected
                ]
                for future in concurrent.futures.as_completed(futures):
                    try:
                        name, ok, detail = future.result()
                    except CannotRun as error:
                        failures.append(str(error))
                        continue
                    results[name] = (ok, detail)
            if failures:
                print("\n".join(failures), file=sys.stderr)
                return 2
    except CannotRun as error:
        print(str(error), file=sys.stderr)
        return 2
    incorrect = 0
    for case in selected:
        name = case[0]
        ok, detail = results[name]
        if ok:
            print(f"correct {name}: {detail}")
        else:
            incorrect += 1
            print(f"incorrect {name}: {detail}")
    print(f"{incorrect} incorrect of {len(selected)}")
    return 1 if incorrect else 0


if __name__ == "__main__":
    sys.exit(main())
