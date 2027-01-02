# Replay tomli from a clean checkout

Pinned project: `https://github.com/hukkin/tomli` at commit `a2a578949199336ebc3884eeba4aede87da41ef2`. The clone keeps its own `LICENSE` file. This directory stores the contract, the binding and the replay record. It copies no project source file.

## Build the CLI and set the paths

Run this block from the CAAC repository root. `cargo build --locked --offline` fails on a machine with an empty Cargo cache, so fetch the locked dependencies first.

```sh
cargo fetch --locked
cargo build --locked --offline
export REPO="$PWD"
export CAAC="$REPO/target/debug/caac"
WORK=$(mktemp -d)
```

## Route A: the generated files

```sh
git clone https://github.com/hukkin/tomli "$WORK/tomli-a"
cd "$WORK/tomli-a"
git checkout a2a578949199336ebc3884eeba4aede87da41ef2
git rev-parse HEAD
python3 -m venv "$WORK/venv"
"$WORK/venv/bin/pip" install pytest==9.2.0
export PATH="$WORK/venv/bin:$PATH"
"$CAAC" init --from-project . --title "Tomli parser" --test-file tests/test_misc.py
"$CAAC" lint CONTRACT.md
```

`caac lint` reports `open-decision` and exits 1. The owner decision is a manual step. Replace the `OPEN:` line with the decision, then continue.

```sh
"$CAAC" lint CONTRACT.md
git add CONTRACT.md caac-evidence.example.json
git commit -m "Bind the tomli test file"
"$CAAC" verify
```

`caac verify` exits 1 with `result: failed`. Pytest reports a collection error, `ModuleNotFoundError: No module named 'tomli'`, because `tests/__init__.py` imports `tomli` from `src/` and verification clears `PYTHONPATH`.

The documented remedy is a tracked pytest `pythonpath`. It is a manual step that changes the project.

```sh
printf '[pytest]\npythonpath = src\n' > pytest.ini
git add pytest.ini
git commit -m "Add pytest pythonpath for the CAAC draft"
"$CAAC" verify
```

`caac verify` still exits 1 with `result: failed`. Eight tests pass and `test_lazy_import` fails, because it starts a subprocess that imports `tomli` with a cleared `PYTHONPATH`.

## Route B: a manual binding

Set `NAME` to a new value for each clone. The binding runs `env PYTHONPATH=src python3 -B -m unittest -v` with the full test name. Check `test.stderr` for `Ran 1 test` and `OK`. The changed copy must report `Ran 1 test` and `FAILED (failures=1)`. CAAC rejects a loader error even when unittest reports one test.

```sh
NAME=b
git clone https://github.com/hukkin/tomli "$WORK/tomli-$NAME"
cd "$WORK/tomli-$NAME"
git checkout a2a578949199336ebc3884eeba4aede87da41ef2
git rev-parse HEAD
cp "$REPO/examples/replay-tomli/CONTRACT.md" "$REPO/examples/replay-tomli/caac-evidence.json" .
mkdir -p "$WORK/$NAME-dirty"
"$CAAC" evidence run caac-evidence.json --out "$WORK/$NAME-dirty/run" --zero-trust
```

The run before the commit exits 1 with `code: dirty-checkout`. The commit is necessary.

```sh
git add CONTRACT.md caac-evidence.json
git commit -m "Add the tomli replay contract and binding"
mkdir -p "$WORK/$NAME-open"
"$CAAC" evidence run caac-evidence.json --out "$WORK/$NAME-open/run" --zero-trust
```

The run with the open decision exits 1 with `verdict: blocked` and writes `lint.json` with `open-decision`. The owner decision is a manual step. Record it in the clone and commit.

```sh
python3 - <<'PY'
from pathlib import Path
path = Path("CONTRACT.md")
text = path.read_text()
old = "OPEN: The owner confirms that `test_load` in `tests/test_misc.py` is the accepted evidence for TOML-001."
new = "Decision: `test_load` in `tests/test_misc.py` is the accepted evidence for TOML-001."
assert text.count(old) == 1
path.write_text(text.replace(old, new))
PY
git add CONTRACT.md
git commit -m "Record the owner decision for the replay"
mkdir -p "$WORK/$NAME-run"
"$CAAC" evidence run caac-evidence.json --out "$WORK/$NAME-run/run" --zero-trust
"$CAAC" evidence check caac-evidence.json --out "$WORK/$NAME-run/run" --zero-trust
"$CAAC" verify caac-evidence.json
mkdir -p "$WORK/$NAME-map"
"$CAAC" map --contract CONTRACT.md --evidence-binding caac-evidence.json --evidence-run "$WORK/$NAME-run/run" --format html --output "$WORK/$NAME-map/map.html"
```

## Route B without `env` and `PYTHONPATH=src`

```sh
python3 - <<'PY'
import json
from pathlib import Path
binding = json.loads(Path("caac-evidence.json").read_text())
binding["command"] = ["python3", "-B", "-m", "unittest", "-v", "tests.test_misc.TestMiscellaneous.test_load"]
Path("caac-evidence-noenv.json").write_text(json.dumps(binding, indent=2) + "\n")
PY
git add caac-evidence-noenv.json
git commit -m "Add the binding without env and PYTHONPATH"
mkdir -p "$WORK/$NAME-noenv"
"$CAAC" evidence run caac-evidence-noenv.json --out "$WORK/$NAME-noenv/run" --zero-trust
```

The run exits 1 with `result: failed` and `verdict: blocked`. The test log reports `ModuleNotFoundError: No module named 'tomli'`.

## Repeat route B in a new clone

Set `NAME=c` and run the three Route B blocks again. The result, the test log and the negative control status must match the first run. The raw log digests differ between runs, because unittest prints the elapsed time and CAAC prints the path of its private copy. Compare the logs after those two values are removed.

## Output directories

Create the parent directory of `--out` before each `caac evidence run`. Without it, `caac` exits 2 with `ERROR: No such file or directory (os error 2)`.

## Record the owner decision

`caac interview CONTRACT.md` reads the answer from standard input and replaces the `OPEN:` line with `DECISION: <answer>`. It also writes `CONTRACT.md.caac-state.json` next to the contract. Commit both files. An uncommitted state file gives `dirty-checkout` on the next `--zero-trust` run.

## Observed results

| Step | Command | Result |
| --- | --- | --- |
| Clone and pin | `git rev-parse HEAD` | `a2a578949199336ebc3884eeba4aede87da41ef2` |
| Route A draft | `caac init --from-project . --title "Tomli parser" --test-file tests/test_misc.py` | Creates `CONTRACT.md` and `caac-evidence.example.json`. No test runs. |
| Route A lint | `caac lint CONTRACT.md` | `FAIL`, exit 1, `open-decision`. |
| Route A lint after the decision | `caac lint CONTRACT.md` | `PASS`, exit 0. |
| Route A verify | `caac verify` | Exit 1, `result: failed`, pytest exit status 2, collection error. |
| Route A verify with `pythonpath` | `caac verify` | Exit 1, `result: failed`, pytest exit status 1, `test_lazy_import` fails. |
| Route B before the commit | `caac evidence run ... --zero-trust` | Exit 1, `dirty-checkout`. |
| Route B with the open decision | `caac evidence run ... --zero-trust` | Exit 1, `verdict: blocked`, `open-decision`. |
| Route B run | `caac evidence run ... --zero-trust` | Exit 0, `result: passed`, `verdict: pass`, negative control `detected-regression`. |
| Route B check | `caac evidence check ... --zero-trust` | Exit 0, `reverified: true`. |
| Route B verify | `caac verify caac-evidence.json` | Exit 0, `PASS TOML-001 — test_load (reverified)`. |
| Route B map | `caac map ... --format html` | Exit 0, `1/1 cases verified`. |
| Route B without `env` | `caac evidence run caac-evidence-noenv.json ... --zero-trust` | Exit 1, `result: failed`, `verdict: blocked`. |
| Lint the stored contract | `caac lint examples/replay-tomli/CONTRACT.md` | `FAIL`, exit 1, `open-decision`. The same contract with the decision recorded passes with exit 0. |

The negative control changes `match_to_number(number_match, parse_float)` to `0` in `src/tomli/_parser.py`. The changed run fails with `AssertionError: {'one': 0, 'two': 'two', 'arr': []} != {'one': 1, 'two': 'two', 'arr': []}` and exit status 1.

## Feature map

| Task | Artifact |
| --- | --- |
| Declare the clause and the case | `CONTRACT.md` |
| Bind the case to the project test | `caac-evidence.json` |
| Record every step and its status | `replay.json` |
| Repeat the replay | The command blocks in this file |

## Flowchart

```mermaid
flowchart LR
    Clone["Clone tomli at the pinned commit"] --> RouteA["Route A: caac init and caac verify"]
    Clone --> RouteB["Route B: manual contract and binding"]
    RouteA -->|Open decision| OwnerA["Owner resolves the decision"]
    RouteA -->|No module path| FailA["Verification fails"]
    RouteB -->|Open decision| OwnerB["Owner resolves the decision"]
    OwnerB --> Commit["Commit the contract and the binding"]
    Commit --> Run["caac evidence run and check with --zero-trust"]
    Run --> Verify["caac verify and caac map"]
    Verify --> Control["Negative control detects the regression"]
```
