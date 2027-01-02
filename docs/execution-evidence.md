# Run and check execution evidence

## Feature map

| Adapter | Binding | Result |
| --- | --- | --- |
| Cargo | Set `target` to the Cargo integration test target and supply its exact `test` name. | Check that the test harness ran the named test. Preserve existing `caac-cargo-evidence-v1` receipts. |
| Command | Set `target` to `"command"` and supply an argument array. | Check the exit status and optional JSON observation. Record the run as `caac-command-evidence-v1`. |
| Verification | Use the same binding and output directory for either adapter. | Check receipt freshness and use the result in acceptance gates, admission, feature maps, and MCP. |
| Isolated verification | Add `--zero-trust` to `run` or `check`. | Require a clean checkout and a fresh test environment. An isolated check replays the baseline and any declared negative control before reporting a pass. A command binding also needs [a field that catches an empty test selection](#prove-that-a-command-ran-a-test). |
| Negative control | Add `negative_control` to either binding. | Require a passing baseline and a test that catches the declared mutation. |

## Run an existing Cargo test

Choose one existing Rust integration test. Create an evidence binding in the Git checkout. Use a repository-relative path for the contract and the file that declares the Cargo test target. The named test can be in a Rust module imported by that file.

```json
{
  "contract": "CONTRACT.md",
  "clause": "RG-001",
  "clause_text": "ripgrep must exclude a file matched by the common parent's .rgignore rule when either directory root is listed first.",
  "case": "Ignore rule applies in either root order",
  "input": "Search alpha and beta for matching files in each root order with beta/**/*.svg in .rgignore.",
  "expected": "Exclude beta/x.svg in both orders. Include alpha/a.txt when alpha is first.",
  "test_file": "tests/tests.rs",
  "target": "integration",
  "test": "misc::ignore_rgignore_multi_root_order"
}
```

Copy the declared clause and case text into the binding. Fetch the locked dependencies before the first run. Place the output directory outside the checkout and use a new directory for each execution.

```sh
results=$(mktemp -d)
caac evidence run caac-evidence.json --out "$results/run"
caac evidence check caac-evidence.json --out "$results/run"
```

| Task | Result |
| --- | --- |
| Run | Capture tracked and nonignored files, lint the bound case, and run one exact test with private build and temporary directories. |
| Check | Verify the recorded test logs and compare the captured file revisions with the current checkout. |
| Rerun | Keep the prior receipt and write a new one to a new directory. |

The receipt records the test result, input hashes, test executable hash, and log hashes. A current pass requires exit 0 from the bound test and matching input revisions. A failed, stale, or missing run exits 1. A clause or case mismatch also exits 1 before the test runs. An invalid binding file, missing test, or execution error exits 2. A test that finishes after a source edit retains its historical result with stale freshness.

This workflow uses an existing Cargo integration test with a standard Rust test harness. The log records what that test reports. Keep semantic review and owner acceptance in the review workflow.

The receipt records Git submodule commits and preserves empty submodule directories. A populated submodule stops capture with its path.

```mermaid
flowchart LR
    Capture["Capture checkout files"] --> Lint["Lint the bound case"]
    Lint --> Test["Build and run one exact test"]
    Test --> Receipt["Record the result"]
    Receipt --> Check["Compare file revisions"]
    Check -->|Current and passed| Pass["Pass"]
    Check -->|Stale or failed| Block["Block"]
```

## Run an existing test command

Copy the clause and case text from the contract. Set `test_file` to a regular file in the Git snapshot. Use a repository-relative path without symbolic links. Set `target` to `"command"`.

```json
{
  "contract": "CONTRACT.md",
  "clause": "PY-001",
  "clause_text": "The calculator must report the sum of its inputs.",
  "case": "Add",
  "input": "19 and 23",
  "expected": "`{\"status\":\"ok\",\"total\":42}`",
  "test_file": "tests/check_sum.py",
  "target": "command",
  "command": ["python3", "tests/check_sum.py"],
  "observation": "json"
}
```

Give the executable as the first array element and each argument as a separate element. CAAC passes the arguments directly to the executable. Use a tool on `PATH`, an absolute executable path, or a relative executable path inside the snapshot. Reserve `target: "command"` for this adapter and omit `test`. Cargo bindings take a Cargo target name and `test`. Omit `require_test_failure` from Cargo bindings, even if its value is `false`.

| Runner | Example `test_file` | Example `command` |
| --- | --- | --- |
| Python script | `tests/check_sum.py` | `["python3", "tests/check_sum.py"]` |
| pytest | `tests/test_sum.py` | `["python3", "-m", "pytest", "-q", "-s", "tests/test_sum.py::test_add"]` |
| Node | `test/sum.test.js` | `["node", "--test", "test/sum.test.js"]` |
| Go | `sum_test.go` | `["go", "test", ".", "-run", "^TestAdd$"]` |

Save the binding as `command-evidence.json` at the checkout root. Use an output directory outside the checkout.

```sh
results=$(mktemp -d)
caac evidence run command-evidence.json --out "$results/run"
caac evidence check command-evidence.json --out "$results/run"
```

CAAC starts the command in a private copy of the tracked and nonignored checkout files. It gives the command a private temporary directory. Use commands you trust. By default, the process retains the caller's permissions, environment, and access to host files, tools, and the network. The receipt hashes the captured files and logs. Host tools and dependencies outside the checkout remain external inputs.

A nonzero exit fails the baseline. For a recognized pytest or unittest command, CAAC checks the baseline even without a negative control and for all three settings of `require_test_failure`. A readable final summary that shows no passed tests blocks an exit-zero baseline. If the summary is missing or unreadable, CAAC uses the exit code. For example, `pytest -qq` can hide the summary and a trailing log line can obscure it.

On exit zero, a binding with `observation: "json"` requires one stdout line that starts with `CAAC_OBSERVATION `. CAAC compares the parsed value with the expected JSON from the case. A mismatch fails and records both values. A missing, malformed, or repeated observation on exit zero is an execution error. If the command exits nonzero, CAAC keeps the failure and records an observation when one valid value is available. Omit `observation` to skip the JSON comparison. With `--zero-trust`, a binding needs [one of the protection fields](#prove-that-a-command-ran-a-test). A gate and admission need one of these fields with or without `--zero-trust`.

The receipt keeps the binding, including `command` and `target`. The `test` record holds the exit status and the SHA-256 digests of `test.stdout` and `test.stderr`. A spawn failure exits with code 2 and reports an execution error. By default, `check` verifies the logs and compares file revisions.

```mermaid
flowchart LR
    Capture["Copy the checkout"] --> Lint["Check the clause and case"]
    Lint --> Execute["Execute the argument list directly"]
    Execute --> Receipt["Record the status, logs, and observation"]
    Receipt --> Check["Check the receipt and current file hashes"]
    Check --> Review["Use the result in a gate, feature map, or MCP"]
```

## Verify from a clean checkout

Commit the contract, binding, and test inputs. Use an output directory outside the checkout.

```sh
results=$(mktemp -d)
caac evidence run caac-evidence.json --out "$results/run" --zero-trust
caac evidence check caac-evidence.json --out "$results/run" --zero-trust
```

CAAC checks Git status for staged, modified, and nonignored untracked files. A dirty checkout gives `dirty-checkout` and exits with code 1. A change during a run can also invalidate its result.

The test starts in a private checkout copy with a cleared environment. CAAC supplies the caller's `PATH`, a fresh empty `HOME` and `TMPDIR`, and `GIT_CONFIG_NOSYSTEM=1`. For an offline Cargo build, CAAC also supplies the Cargo and rustup homes when configured or present in the caller's home. Cargo builds use a private target directory. Command bindings receive neither cache path.

The JSON report includes an `isolation_policy` object when `--zero-trust` is selected. It records the cleared environment, private `HOME` and `TMPDIR`, and clean-checkout requirement. It also reports `os_sandbox: false`, `network_sandbox: false`, and `permission_isolation: false`. The test retains the caller's permissions and access to host files and the network. Use trusted test commands and toolchains.

The run writes `zero_trust.env_isolated` and `zero_trust.clean_checkout_required` to the receipt. The check verifies the saved logs and revisions, reads the binding from the private copy, and runs the current bound test once on the baseline. If the binding declares a negative control, the check also runs it once. It can reverify an older receipt that has no isolation fields. It leaves the saved receipt and logs untouched.

| Replay result | Report | Exit |
| --- | --- | --- |
| Pass with matching observation when applicable | `zero_trust: true` and `reverified: true` | `0` |
| Test fails, cannot run, or the control cannot complete | `reverify-failed` with the reason | `1` |
| Test exits successfully but emits a different observation | `reverify-observation-mismatch` | `1` |

`verification_mode: receipt-only` means the command checks the saved record. Gate, admission, map, and MCP evidence checks use this mode. `verification_mode: reverified` means the isolated check attempted a replay. Use `verdict` and `reverified` to distinguish a passing replay from a failed one. `result` describes the historical run.

```mermaid
flowchart LR
    Clean["Require clean Git status"] --> Capture["Copy current files"]
    Clean -->|Dirty| Block["Block"]
    Capture --> Check{"Run or check?"}
    Check -->|Run| Selection{"Command binding without protection?"}
    Selection -->|Yes| Block
    Selection -->|No| Run["Run once with a cleared environment"]
    Run --> Receipt["Write receipt and logs"]
    Check -->|Check| Record["Verify saved logs, revisions, and binding"]
    Record -->|Current pass| Saved{"Command binding without protection?"}
    Saved -->|Yes| Block
    Saved -->|No| Replay["Replay once with a cleared environment"]
    Replay -->|Current pass and matching observation| Pass["Report reverified"]
    Record & Replay -->|Failure| Block
```

## Prove that a command ran a test

A command can exit 0 when its test filter matches no test. CAAC cannot tell from the argument list which tests ran. With `--zero-trust`, a `target: "command"` binding therefore needs at least one of these fields. `caac verify` applies the same rule.

Each field rests on an assumption. A field alone does not show that the intended test ran.

| Field | Assumption about an empty test selection |
| --- | --- |
| `negative_control` | The changed run also passes, which gives `false-green-test`. |
| `observation` | The command emits no observation, which is an execution error. |
| `require_test_failure: true` | The runner exits nonzero when no test passes. |

Without one of these fields, `run` reports `result: not-run`, `verdict: blocked`, and `code: unproven-selection`, and exits 1. It does not start the command or create the output directory. `run` does this check after the structure check of the binding and before the lint of the contract. A dirty checkout and an invalid binding structure keep their own reports.

`check` uses this code only for a saved receipt that passed and is current. It keeps the historical `result`, sets `reverified: false`, and does not run the command. An earlier failure or a stale receipt keeps its own report and exit code. A dirty checkout, an invalid binding, or a binding mismatch also keeps its own report.

Cargo bindings are not affected. `run` and `check` without `--zero-trust` do not apply this selection rule. A gate and admission apply it to every command receipt. They also block a control with `require_test_failure: false` unless the binding has an observation. Isolated runs and `caac verify` still permit that control with a warning. [The gate check](acceptance-gate.md) reports `unproven-selection`, and admission reports `basis-not-accepted`.

The feature map shows such a receipt in two ways. An evidence pair (`--evidence-binding` and `--evidence-run`) keeps `current-pass`. A gate pair (`--gate-manifest` and `--gate-run`) shows the gate result, which is `blocked`. [Feature map status](feature-map.md#read-clause-status)

Each field has a limit.

| Field | Limit |
| --- | --- |
| `negative_control` | Choose a change that still lets the test load. Check [what counts as a failure](#check-that-a-test-detects-a-regression). |
| `observation` | Emit the line from inside the selected test. A line emitted while the file loads appears even when no test runs. |
| `require_test_failure` | It depends on a correct report from the runner. Setting this field to `false` alone does not protect against an empty selection. The pytest runner from `caac init --from-project` exits nonzero when no test in the selected file passes. CAAC cannot check that another runner does the same. |

```mermaid
flowchart LR
    Binding{"Command binding in evidence run or check with --zero-trust?"} -->|No| Continue["Continue"]
    Binding -->|Yes| Protected{"negative_control, observation, or require_test_failure set to true?"}
    Protected -->|Yes| Continue
    Protected -->|No| Block["Block with unproven-selection"]
```

## Compare a JSON observation with the contract

Put the expected JSON value in inline code in the Markdown case's **Expected result** cell. Copy that text, including the backticks, into the binding's `expected` field. Set `"observation": "json"` in the binding.

Emit one line that starts with `CAAC_OBSERVATION ` followed by a JSON value. Emit the line before any assertion about the value. `caac evidence run` compares the observed value with the value declared in the contract. A mismatch fails the run even if the test exits successfully. A missing, malformed, or repeated observation blocks the run with an execution error.

The report and receipt include `observation.expected` and `observation.actual`. `caac evidence check` validates the observation against the retained test log. A binding without `observation` reports the test verdict. See the [PigeonMQ case](../examples/pigeonmq-conflict.md) for a contract, JSON binding, and Rust test.

## Check that a test detects a regression

Add a `negative_control` object to a Cargo or command binding. Choose one change that breaks the behavior the case promises. For example, add this field to the Python addition binding.

```json
{
  "negative_control": {
    "file": "calculator.py",
    "find": "return left + right",
    "replace": "return left - right"
  }
}
```

`file` must be a captured UTF-8 regular file at a repository-relative path without symbolic links. `find` must be nonempty and match exactly once, including overlapping matches. `replace` must differ from `find`. An invalid mutation exits with code 2 before the baseline runs.

CAAC runs the baseline first. If it passes, CAAC runs the same test in a separate private copy with the declared change. Both copies start from matching file revisions. The checkout stays untouched. Isolation applies to both runs when you use `--zero-trust`.

| Changed run | Receipt status | Exit |
| --- | --- | --- |
| The changed run meets the binding’s detection rule below | `detected-regression` | `0` |
| The test still passes | `false-green-test` | `1` |
| CAAC cannot execute or assess the bound test, such as a Cargo build failure | No completed control | `2` |

An import error before the first test can produce the same exit code as a failed assertion. For a command binding, choose how CAAC checks the changed run.

| `require_test_failure` | What counts as detection |
| --- | --- |
| Omitted | One valid bound JSON observation that differs from the contract, the marker below, or a qualifying Python test summary. |
| `true` | For a nonzero exit, CAAC requires exit 1 with exactly one `CAAC_TEST_FAILED` line on stdout, even if the observation differs. Exit 0 with no marker also qualifies when one valid bound observation differs. The generated pytest binding uses this setting. |
| `false` | Any nonzero exit, including an import or setup error. A differing observation on exit 0 also qualifies. The report and receipt show `negative_control.test_failure_checked: false`. `caac verify` and the feature map warn that CAAC skipped this check. |

CAAC recognizes the commands below by executable name, including paths and Python names such as `python`, `python3` and `python3.12`. It accepts `-mpytest`, `-munittest` and option groups such as `-Bm pytest`. It also recognizes an `env PYTHONPATH=src` prefix or `uv run` or `poetry run` directly before pytest or Python. A shell script or an intervening wrapper option can prevent recognition. Run the test command directly if possible.

| Command | Proof from the runner when the field is omitted and the changed run exits 1 |
| --- | --- |
| `pytest`, `py.test` or `python -m pytest` | The final stdout summary reports at least one failed test and no errors. CAAC ignores ANSI color codes and unknown counts such as subtest totals. In the `FAILURES` section, the traceback of one failed test or more must reach the test function before any `setUp`, `tearDown`, `asyncSetUp` or `asyncTearDown` frame. For chained exceptions, CAAC reads only the last traceback. Errors in setup, teardown, a cleanup or a mock patch, an unexpected success and an async test without its plugin do not qualify. |
| `python -m unittest` | The final stderr summary reports at least one test and `FAILED` with failures or errors. The last traceback in a `FAIL:` or `ERROR:` block must name the test method before any `setUp`, `tearDown`, `asyncSetUp` or `asyncTearDown` frame. CAAC excludes `unittest.loader._FailedTest` headers and class or module setup and teardown blocks. An unexpected success alone cannot qualify. |

CAAC trusts the runner. Test output can imitate a summary or a marker. Only the last summary counts. Keep the standard summary at the end of the log when using it to prove a failure. A hidden summary can leave the baseline usable but cannot prove a changed test failed.

**Limits of unittest.** CAAC matches frame names. A decorator can appear before the test method, but a wrapper that hides the method name can hide a real failure. An exception message that includes a saved traceback, or a cleanup that calls a function with the same name as the test method, can make a passing test look like a failure. If a helper contains `with self.subTest(...)`, the traceback does not show the test that calls the helper. A failed assertion there does not qualify.

**Limits of pytest.** CAAC reads the tracebacks in the log and matches function names. For an exact check, use the pytest runner from `caac init --from-project`.

- The options `--tb=no`, `--tb=line` and `--no-summary` hide the tracebacks. A failed test then cannot prove a regression.
- A failed test does not qualify if its name differs from the name of its function, as with `parameterized`. A failed doctest or a failure from a plugin without a Python test function does not qualify.
- A subtest in a helper function does not qualify, because the log does not show the test that calls the helper. A test can also fail to qualify if a decorator has a string with a `def` line in the same column as the decorator.
- Hypothesis can stop before it calls the test, for example after a failed health check. Its traceback shows the test name, so this failure qualifies.
- These errors can qualify although the test body passed: a cleanup that calls a function with the same name as the test, a cleanup lambda on the line of `def`, a `setUp` lambda that calls a function with the same name as the test, and an exception message with a saved traceback under `--tb=native`.

The pytest runner from `caac init --from-project` does not read the log. It prints the marker only if the traceback of a failed call, or a caller of its first frame, contains the code of the test function. Thus the `--tb` options have no effect on it. A failed doctest does not qualify. A binding from an earlier version embeds the earlier runner, which also counts errors in `unittest.TestCase` setup, teardown and cleanup. Create a new draft to get the new runner.

If the changed command exits nonzero without qualifying evidence, CAAC exits 2 and writes no completed control. For a custom runner, emit a bound observation or the marker. Set `require_test_failure` to `false` only if you accept the risk of counting an error before any test runs.

The receipt's `negative_control` object records the status, file, SHA-256 of the mutated file, exit status, log digests, and observation when available. Read `negative-control/test.stdout` and `negative-control/test.stderr` beside the baseline logs. A failing baseline skips the changed run and retains the baseline failure report.

An ordinary `evidence check` applies the same rules to both sets of logs and validates the recorded status against the binding. If an old receipt lacks the required proof or lost an explicit `false` setting, run the evidence again in a new directory and update any acceptance that names the old digest. An isolated `check --zero-trust` replays both tests for a current passing receipt and reports `reverified: true` only when the baseline passes and the changed run detects the regression. This evidence covers the declared mutation.

```mermaid
flowchart LR
    Validate["Validate the mutation"] --> Baseline["Run the baseline"]
    Baseline -->|Fails| Block["Block"]
    Baseline -->|Passes| Control["Run the changed copy"]
    Control -->|Fails the case| Detected["Record a detected regression"]
    Control -->|Failure without proof| Error["Exit 2 without a completed control"]
    Control -->|Passes| FalseGreen["Block a false-green test"]
```

## Replay the batch examples

| Clause | Input | Expected result |
| --- | --- | --- |
| `BATCH-006` · Continue after error | `[(1, 0), (9, 2)]` | `Completed([Error(ZeroDivisor), Ok(4)])` |
| `DIV-002` · Negative numerator | `[(-7, 2)]` | `Completed([Ok(-3)])` |

[Contract cases](../examples/batch-division.md) · [BATCH-006 binding](../examples/batch-006-evidence.json) · [DIV-002 binding](../examples/div-002-evidence.json) · [Workflow JSON](execution-evidence.json)

### Run the case

Run these commands from the repository root on a Unix system with Python 3.9 or later. Pick a new output directory for every run. Cargo uses the locked dependencies in its local cache. Run `cargo fetch --locked` first if the cache is empty.

```sh
mkdir -p target
python3 scripts/batch-evidence.py run --out target/batch-006-first
python3 scripts/batch-evidence.py check --run target/batch-006-first --trace BATCH-006
python3 scripts/batch-evidence.py run --clause DIV-002 --out target/div-002-first
python3 scripts/batch-evidence.py check --run target/div-002-first --trace DIV-002
```

Use a clause ID, test name, `src/batch.rs`, or `tests/batch.rs` as the trace query. The receipt identifies the specific case if the paths serve both cases.

## Feature map

| Task | Output |
| --- | --- |
| Run the case | `snapshot.json` identifies the staged inputs. `receipt.json` and its logs retain the execution and actual result. |
| Check a run | Read the receipt and compare its inputs with the current files. A historical pass can be stale. |
| Trace a result | Find the same case by clause ID, implementation path, or test path. |
| Replay the acceptance cases | Reproduce a late result, a behavior failure, stale results after edits, and a missing binding. |

`result` describes the historical execution. `freshness` describes its applicability to the selected files at check time. A pass requires both `result: passed` and `freshness: current`. Exit code `0` permits the pass, `1` blocks it for a failed, stale, or missing result, and `2` reports invalid evidence, an unavailable current input, or an execution error.

The runner accepts registered batch fixtures. It checks the fixture digest, and the linter requires the bound clause text and one visible case with the declared inputs and expected result. The snapshot includes both fixtures because the batch test executable embeds both. It also includes the contract, source tree, test, runner, and Cargo inputs. Each run owns its source copy and build directory. The receipt records the executable digest and toolchain. Owner acceptance remains a separate decision.

## Flowchart

```mermaid
flowchart LR
    inputs["Capture selected input bytes"] --> build["Build the linter and test in a private directory"]
    build --> binding["Check the clause and case binding"]
    binding --> run["Run the bound test"]
    binding -->|Invalid| blocked["Block the current pass"]
    run --> record["Keep the historical result and logs"]
    record --> compare["Compare the receipt with current inputs"]
    compare -->|Matching inputs and passing result| passed["Current pass"]
    compare -->|Stale or failed| blocked
```

## Replay the acceptance cases

```sh
mkdir -p target
python3 scripts/test-batch-evidence.py --out target/batch-006-acceptance
```

The replay edits only a temporary copy of the project. It pauses the running `BATCH-006` test, changes the implementation, and then releases the test. It also shows that a fresh `DIV-002` build fails when `-7 ÷ 2` returns `-4`. GitHub CI runs the same command and retains its output as `batch-execution-evidence`.

## Check a failure and its state

The [PigeonMQ replay case](../examples/pigeonmq-conflict.md) checks the error returned by a conflicting send and the message that remains deliverable after that send. CI runs the case on the pinned checkout. CI then applies a patch that acknowledges the original message early and checks that the same CLI reports a mismatch. Both runs retain their receipts and logs.
