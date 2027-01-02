# Clean checkout replay: xml-name-validator

Project: <https://github.com/jsdom/xml-name-validator>
Commit: `836f307eec81279d2b1655587892e38a1effe039` (package version 5.0.0, Apache-2.0 in `LICENSE.txt`).

This directory holds the contract, the evidence binding and the replay record for one clean checkout replay. It copies no project source file.

## Build the CLI and set the paths

Run this block from the CAAC repository root. `cargo build --locked --offline` fails on a machine with an empty Cargo cache, so fetch the locked dependencies first.

```sh
cargo fetch --locked
cargo build --locked --offline
export REPO="$PWD"
export CAAC="$REPO/target/debug/caac"
WORK=$(mktemp -d)
```

Create the parent directory of `--out` before each `caac evidence run`. Without it, `caac` exits 2 with `ERROR: No such file or directory (os error 2)`.

## Route A: the replay

Set `NAME` to a new value for each clone. The clone needs a Git identity for the commits.

```sh
NAME=a
git clone https://github.com/jsdom/xml-name-validator.git "$WORK/xnv-$NAME"
cd "$WORK/xnv-$NAME"
git checkout 836f307eec81279d2b1655587892e38a1effe039
git rev-parse HEAD
node --version
node --test test/test.js
```

`caac init --from-project` cannot draft this project, so the contract and the binding are written by hand.

```sh
"$CAAC" init --from-project . --title "XML name validator" --clause-prefix XNV
cp "$REPO/examples/replay-xml-name-validator/CONTRACT.md" "$REPO/examples/replay-xml-name-validator/caac-evidence.json" .
python3 - <<'PY'
text = open("lib/xml-name-validator.js", encoding="utf-8").read()
find = "exports.name = potentialName => {"
print("matches:", sum(1 for i in range(len(text)) if text.startswith(find, i)))
PY
mkdir -p "$WORK/$NAME-dirty"
"$CAAC" evidence run caac-evidence.json --out "$WORK/$NAME-dirty/run" --zero-trust
```

The run before the commit exits 1 with `code: dirty-checkout`. The commit is necessary.

```sh
git add CONTRACT.md caac-evidence.json
git commit -m "Bind the leading digit name case"
mkdir -p "$WORK/$NAME-open"
"$CAAC" evidence run caac-evidence.json --out "$WORK/$NAME-open/run" --zero-trust
```

The run with the open decision exits 1 with `verdict: blocked` and writes `lint.json` with `open-decision`. The owner decision is a manual step.

```sh
python3 - <<'PY'
import pathlib
path = pathlib.Path("CONTRACT.md")
lines = path.read_text(encoding="utf-8").splitlines(keepends=True)
lines = [line.replace("OPEN: ", "", 1) if line.startswith("OPEN: ") else line for line in lines]
path.write_text("".join(lines), encoding="utf-8")
PY
"$CAAC" lint CONTRACT.md
git add CONTRACT.md
git commit -m "Resolve the owner decision"
mkdir -p "$WORK/$NAME-run"
"$CAAC" evidence run caac-evidence.json --out "$WORK/$NAME-run/run" --zero-trust
"$CAAC" evidence check caac-evidence.json --out "$WORK/$NAME-run/run" --zero-trust
"$CAAC" verify caac-evidence.json
mkdir -p "$WORK/$NAME-map"
"$CAAC" map --contract CONTRACT.md --evidence-binding caac-evidence.json --evidence-run "$WORK/$NAME-run/run" --format html --output "$WORK/$NAME-map/map.html"
```

The bound command selects one test, `"0:a" is recognized as an invalid name`. The baseline log reports `tests 1`, `pass 1`, `fail 0`. Keep both Node reporters in the binding. The spec reporter prints the results. The second reporter prints one `CAAC_TEST_FAILED` line if a test fails with an assertion error. An import error alone cannot produce that marker.

## Route B: prove that the filter binds the case

A filter that matches no test still exits 0. This route removes `0:a` from the input list and shows that the negative control catches the empty selection.

```sh
NAME=b
git clone https://github.com/jsdom/xml-name-validator.git "$WORK/xnv-$NAME"
cd "$WORK/xnv-$NAME"
git checkout 836f307eec81279d2b1655587892e38a1effe039
git rev-parse HEAD
cp "$REPO/examples/replay-xml-name-validator/CONTRACT.md" "$REPO/examples/replay-xml-name-validator/caac-evidence.json" .
python3 - <<'PY'
import pathlib
path = pathlib.Path("CONTRACT.md")
lines = path.read_text(encoding="utf-8").splitlines(keepends=True)
lines = [line.replace("OPEN: ", "", 1) if line.startswith("OPEN: ") else line for line in lines]
path.write_text("".join(lines), encoding="utf-8")
PY
git add CONTRACT.md caac-evidence.json
git commit -m "Bind the leading digit name case"
mkdir -p "$WORK/$NAME-before"
"$CAAC" evidence run caac-evidence.json --out "$WORK/$NAME-before/run" --zero-trust
```

The run before the removal exits 0 with `result: passed` and negative control `detected-regression`.

```sh
python3 - <<'PY'
from pathlib import Path
path = Path("test/cases.json")
text = path.read_text(encoding="utf-8")
old = '"0", "0:a", "a!"'
new = '"0", "a!"'
assert text.count(old) == 1
path.write_text(text.replace(old, new), encoding="utf-8")
PY
git add test/cases.json
git commit -m "Remove the 0:a case from the input list"
mkdir -p "$WORK/$NAME-after"
"$CAAC" evidence run caac-evidence.json --out "$WORK/$NAME-after/run" --zero-trust
```

The run after the removal exits 1 with `result: failed`, `verdict: blocked`, `code: false-green-test` and reason `The test still passed after the declared mutation.` The negative control records `false-green-test` with `exit_status: 0`.

## Route C: the same removal without a negative control

A command binding without `negative_control`, `observation` or `require_test_failure: true` cannot show that its filter selected a test. `--zero-trust` blocks such a binding.

```sh
python3 - <<'PY'
import json
from pathlib import Path
binding = json.loads(Path("caac-evidence.json").read_text(encoding="utf-8"))
del binding["negative_control"]
Path("caac-evidence-no-control.json").write_text(json.dumps(binding, indent=2) + "\n", encoding="utf-8")
PY
git add caac-evidence-no-control.json
git commit -m "Bind the case without a negative control"
mkdir -p "$WORK/$NAME-nocontrol"
"$CAAC" evidence run caac-evidence-no-control.json --out "$WORK/$NAME-nocontrol/run" --zero-trust
```

The run exits 1 with `result: not-run`, `verdict: blocked` and `code: unproven-selection`. It does not create `$WORK/$NAME-nocontrol/run`.

```sh
"$CAAC" evidence run caac-evidence-no-control.json --out "$WORK/$NAME-nocontrol/run"
```

The run without `--zero-trust` exits 0 with `result: passed` and `verdict: pass`, although the filter selected no test. The baseline log reports `suites 0` and `✔ test/test.js`: Node counts the file itself as one passing test.

```sh
"$CAAC" evidence check caac-evidence-no-control.json --out "$WORK/$NAME-nocontrol/run" --zero-trust
"$CAAC" verify caac-evidence-no-control.json
```

Both commands exit 1 with `unproven-selection`. The check of the saved receipt keeps `result: passed` and reports `verdict: blocked` and `reverified: false`.

Add a negative control to a command binding. A run without `--zero-trust` accepts an empty test selection as a pass. See [the rule and its limits](../../docs/execution-evidence.md#prove-that-a-command-ran-a-test).

## Route D: the unfiltered command after the removal

```sh
python3 - <<'PY'
import json
from pathlib import Path
binding = json.loads(Path("caac-evidence.json").read_text(encoding="utf-8"))
index = binding["command"].index("--test-name-pattern")
del binding["command"][index:index + 2]
Path("caac-evidence-all-tests.json").write_text(json.dumps(binding, indent=2) + "\n", encoding="utf-8")
PY
git add caac-evidence-all-tests.json
git commit -m "Bind the whole test file"
mkdir -p "$WORK/$NAME-alltests"
"$CAAC" evidence run caac-evidence-all-tests.json --out "$WORK/$NAME-alltests/run" --zero-trust
```

The run exits 0 with `result: passed` and negative control `detected-regression`, although `0:a` is no longer in the input list. A command that runs the whole test file is not bound to its case.

## Repeat route A in a new clone

Set `NAME=c` and run the Route A blocks again. The result, the test log and the negative control status must match the first run. The raw log digests differ between runs, because Node prints durations.

## Observed results

| Step | Command | Result |
| --- | --- | --- |
| Clone and pin | `git rev-parse HEAD` | `836f307eec81279d2b1655587892e38a1effe039` |
| Project test | `node --test test/test.js` | Exit 0, 32 tests, 32 pass, 0 fail, no `node_modules` |
| Draft | `caac init --from-project . --title "XML name validator" --clause-prefix XNV` | Exit 2, `ERROR: No tracked Python test found.` |
| Negative control text | occurrence count | `matches: 1` |
| Route A before the commit | `caac evidence run ... --zero-trust` | Exit 1, `dirty-checkout` |
| Route A with the open decision | `caac evidence run ... --zero-trust` | Exit 1, `verdict: blocked`, `open-decision` |
| Route A lint after the decision | `caac lint CONTRACT.md` | `PASS`, exit 0 |
| Route A run | `caac evidence run ... --zero-trust` | Exit 0, `result: passed`, `verdict: pass`, negative control `detected-regression` |
| Route A check | `caac evidence check ... --zero-trust` | Exit 0, `reverified: true` |
| Route A verify | `caac verify caac-evidence.json` | Exit 0, `PASS XNV-001 — Leading digit name (reverified)` |
| Route A map | `caac map ... --format html` | Exit 0, `1/1 cases verified` |
| Route B before the removal | `caac evidence run ... --zero-trust` | Exit 0, `result: passed`, negative control `detected-regression` |
| Route B after the removal | `caac evidence run ... --zero-trust` | Exit 1, `verdict: blocked`, `false-green-test` |
| Route C without a negative control | `caac evidence run caac-evidence-no-control.json ... --zero-trust` | Exit 1, `result: not-run`, `verdict: blocked`, `unproven-selection`, no run directory |
| Route C without `--zero-trust` | `caac evidence run caac-evidence-no-control.json ...` | Exit 0, `result: passed`, `verdict: pass` |
| Route C check of that receipt | `caac evidence check caac-evidence-no-control.json ... --zero-trust` | Exit 1, `result: passed`, `verdict: blocked`, `unproven-selection`, `reverified: false` |
| Route C verify | `caac verify caac-evidence-no-control.json` | Exit 1, `Run blocked. [unproven-selection]` |
| Route D unfiltered | `caac evidence run caac-evidence-all-tests.json ... --zero-trust` | Exit 0, `result: passed`, negative control `detected-regression` |
| Lint the stored contract | `caac lint examples/replay-xml-name-validator/CONTRACT.md` | `FAIL`, exit 1, `open-decision`. The same contract with the decision recorded passes with exit 0. |

The negative control changes `exports.name = potentialName => {` to `exports.name = potentialName => { return true;` in `lib/xml-name-validator.js`. The changed run fails with `AssertionError [ERR_ASSERTION]: Expected values to be strictly equal: true !== false` and exit status 1.

## Feature map

| Check | Evidence |
| --- | --- |
| Clause and case | `CONTRACT.md` |
| Binding of the case to one test | `caac-evidence.json` |
| Step records and tool versions | `replay.json` |
| Negative control | `lib/xml-name-validator.js` in the clone |
| Proof that the filter binds the case | The `false-green-test` record in `replay.json` |
| Block of a binding without protection | The `unproven-selection` record in `replay.json` |
| Repeat the replay | The command blocks in this file |

## Flowchart

```mermaid
flowchart LR
    Clone["Clone the pinned commit"] --> Init["Try caac init --from-project"]
    Init -->|Exit 2, Python only| Manual["Write CONTRACT.md and the binding by hand"]
    Manual --> Commit["Commit the contract and the binding"]
    Commit --> Blocked["evidence run blocks on the open decision"]
    Blocked --> Resolve["Remove the OPEN prefix and commit"]
    Resolve --> Pass["run, check, verify and map pass on one test"]
    Pass --> Remove["Remove 0:a from the input list and commit"]
    Remove --> FalseGreen["The negative control reports false-green-test"]
    Remove --> NoControl["Bind the case without a negative control"]
    NoControl -->|"With zero trust"| Unproven["Block with unproven-selection"]
    NoControl -->|"Without zero trust"| StillPass["The run still passes"]
```

## See also

- [Contract](CONTRACT.md)
- [Evidence binding](caac-evidence.json)
- [Replay record](replay.json)
- [Execution evidence guide](../../docs/execution-evidence.md)
