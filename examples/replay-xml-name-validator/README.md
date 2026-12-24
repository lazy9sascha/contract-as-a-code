# Clean checkout replay: xml-name-validator

Project: <https://github.com/jsdom/xml-name-validator>
Pinned commit: `836f307eec81279d2b1655587892e38a1effe039` (package version 5.0.0, Apache-2.0 in `LICENSE.txt`).

This directory holds the contract and the evidence binding for one clean checkout replay. [replay.json](replay.json) records the observed result of every step.

## What the replay found

| Step | Observed result |
| --- | --- |
| `caac init --from-project` | Exit 2. CAAC accepts only tracked `test_*.py` or `*_test.py` files, so it cannot draft a Node project. |
| Contract that carries an open decision | `caac lint` exits 1 with one `open-decision` finding. `caac evidence run --zero-trust` reports `not-run` and `blocked` and exits 1. |
| `caac evidence run --zero-trust` after the decision is resolved | Exit 0, `result: passed`, negative control `detected-regression`. |
| `caac evidence check --zero-trust` | Exit 0, `reverified: true`, `verification_mode: reverified`. |
| `caac verify` | Exit 0, `PASS XNV-001 — Leading digit name (reverified)`. |
| `caac map` | Exit 0, `1/1` verified cases, `0` open decisions. |
| `--test-name-pattern` | CAAC reports the exit status only. The operator reads `test.stdout` to learn which tests ran. |

## Commands

Build the CLI with `cargo build --locked --offline` and use the absolute path of `target/debug/caac`. Step 2 of the replay reads the CAAC guides and needs no project command. The commits below need a Git identity in the clone.

```sh
caac_root=/path/to/contract-as-a-code
caac="$caac_root/target/debug/caac"
example="$caac_root/examples/replay-xml-name-validator"
work=$(mktemp -d)
```

### Step 1. Clone the pinned commit

```sh
git clone https://github.com/jsdom/xml-name-validator.git "$work/clone"
cd "$work/clone"
git checkout 836f307eec81279d2b1655587892e38a1effe039
git rev-parse HEAD
```

### Step 3. Run the project test without npm install

```sh
node --version
node --test test/test.js
```

### Step 4. Try `caac init --from-project` in a separate clone

```sh
git clone https://github.com/jsdom/xml-name-validator.git "$work/init-clone"
cd "$work/init-clone"
git checkout 836f307eec81279d2b1655587892e38a1effe039
"$caac" init --from-project . --title "XML name validator" --clause-prefix XNV
```

### Steps 5 and 6. Write the manual contract and binding

```sh
cd "$work/clone"
cp "$example/CONTRACT.md" CONTRACT.md
cp "$example/caac-evidence.json" caac-evidence.json
grep -n '0:a' test/cases.json
```

### Step 7. Check the negative control text

```sh
python3 - <<'PY'
text = open("lib/xml-name-validator.js", encoding="utf-8").read()
find = "exports.name = potentialName => {"
print("matches:", sum(1 for i in range(len(text)) if text.startswith(find, i)))
PY
```

### Step 9. Commit the contract and the binding

The commit is necessary. `--zero-trust` reports `dirty-checkout` and exits 1 when the checkout has staged, modified, or untracked files.

```sh
git add CONTRACT.md caac-evidence.json
git commit -m "Bind the leading digit name case"
```

### Step 10. Run the evidence, verify, and map

With the open decision still in `CONTRACT.md`, the run blocks.

```sh
results=$(mktemp -d)
"$caac" lint CONTRACT.md
"$caac" evidence run caac-evidence.json --out "$results/blocked" --root . --zero-trust
```

Resolve the decision by removing the `OPEN: ` prefix, then commit and run the full sequence.

```sh
python3 - <<'PY'
import pathlib
path = pathlib.Path("CONTRACT.md")
lines = path.read_text(encoding="utf-8").splitlines(keepends=True)
lines = [line.replace("OPEN: ", "", 1) if line.startswith("OPEN: ") else line for line in lines]
path.write_text("".join(lines), encoding="utf-8")
PY
"$caac" lint CONTRACT.md
git add CONTRACT.md
git commit -m "Resolve the owner decision"
"$caac" evidence run caac-evidence.json --out "$results/run" --root . --zero-trust
"$caac" evidence check caac-evidence.json --out "$results/run" --root . --zero-trust
"$caac" verify caac-evidence.json --root .
"$caac" map --contract CONTRACT.md --evidence-binding caac-evidence.json --evidence-run "$results/run" --root . --format html --output "$results/map.html"
```

### Step 8. Probe `--test-name-pattern`

The probe needs the resolved contract from step 10. With the open decision in place it also reports `not-run` and `blocked`.

```sh
python3 -c 'import json; b = json.load(open("caac-evidence.json")); b["command"] = ["node", "--test", "--test-name-pattern", "0:a", "test/test.js"]; json.dump(b, open("caac-evidence-pattern.json", "w"), indent=2)'
git add caac-evidence-pattern.json
git commit -m "Bind the leading digit name case with a test name pattern"
"$caac" evidence run caac-evidence-pattern.json --out "$results/pattern" --root . --zero-trust
cat "$results/pattern/test.stdout"
```

### Step 11. Repeat steps 5 to 10 in a new clone

```sh
git clone https://github.com/jsdom/xml-name-validator.git "$work/clone-2"
cd "$work/clone-2"
git checkout 836f307eec81279d2b1655587892e38a1effe039
cp "$example/CONTRACT.md" CONTRACT.md
cp "$example/caac-evidence.json" caac-evidence.json
git add CONTRACT.md caac-evidence.json
git commit -m "Bind the leading digit name case"
python3 - <<'PY'
import pathlib
path = pathlib.Path("CONTRACT.md")
lines = path.read_text(encoding="utf-8").splitlines(keepends=True)
lines = [line.replace("OPEN: ", "", 1) if line.startswith("OPEN: ") else line for line in lines]
path.write_text("".join(lines), encoding="utf-8")
PY
git add CONTRACT.md
git commit -m "Resolve the owner decision"
results=$(mktemp -d)
"$caac" evidence run caac-evidence.json --out "$results/run" --root . --zero-trust
"$caac" evidence check caac-evidence.json --out "$results/run" --root . --zero-trust
"$caac" verify caac-evidence.json --root .
```

## Flowchart

```mermaid
flowchart LR
    Clone["Clone the pinned commit"] --> Test["Run node --test test/test.js"]
    Test --> Init["Try caac init --from-project"]
    Init -->|Exit 2, Python only| Manual["Write CONTRACT.md and the binding by hand"]
    Manual --> Control["Check the negative control text"]
    Control --> Commit["Commit the contract and the binding"]
    Commit --> Blocked["evidence run blocks on the open decision"]
    Blocked --> Resolve["Remove the OPEN prefix and commit"]
    Resolve --> Pass["evidence run, check, verify, and map pass"]
    Pass --> Pattern["Probe --test-name-pattern"]
```

## See also

- [Contract](CONTRACT.md)
- [Evidence binding](caac-evidence.json)
- [Replay record](replay.json)
- [Execution evidence guide](../../docs/execution-evidence.md)
