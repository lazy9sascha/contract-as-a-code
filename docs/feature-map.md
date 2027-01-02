# View a contract feature map

[Machine-readable guide](feature-map.json)

Use `caac map` to see which cases passed, which test ran, and what the test returned. The map checks saved receipts without running tests. With no selected receipts or gates, every clause starts as `unverified`.

## Feature map

| Format | Use |
| --- | --- |
| `html` | Filter clause cards by status or show open decisions. Append a clause ID such as `#BATCH-006` to the file URL to open that card. |
| `md` | Share the clause tables, verification details, and Mermaid flowchart in a pull request or CI summary. |
| `json` | Read the same model as deterministic `caac-feature-map-v1` JSON. |

## Render a map

```sh
caac map --contract examples/batch-division.md --format html --output /tmp/batch-map.html
```

Use a new output path. The command refuses existing files and symbolic links. It only reads the contract and selected checks before writing the report.

Use `--root DIR` to set the checkout root. Relative contract and binding paths start at this root. Manifest, run, and output paths start at the working directory. Store manifests, receipts, and reports outside the checkout so generated files do not change the evidence snapshot.

```sh
caac map --root . --contract examples/batch-division.md \
  --evidence-binding bindings/batch.json --evidence-run /tmp/batch-run \
  --gate-manifest /tmp/batch-acceptance.json --gate-run /tmp/batch-run \
  --format md --output /tmp/batch-map.md
```

Substitute paths to your recorded binding, run, and acceptance manifest. Repeat an option pair to check another record. The command pairs the first file with the first run, then continues in order. Omit either type of pair if you do not use it. Each gate checks its bound execution receipt.

## Trace a pass

Read the verified case count first. A clause with `current-pass` and `1/2 cases verified` has evidence for one case. Find that case under **Evidence** or **Gate**. Compare its input, expected result, and actual result. In HTML, open **Files and hashes** to locate the selected run.

If the receipt includes a **Negative control**, compare the original result with the result from the changed copy. The map shows the changed file and any recorded observation. `detected-regression` means the changed run met the [binding’s detection rule](execution-evidence.md#check-that-a-test-detects-a-regression). Check the **Test failure** warning. If `negative_control.test_failure_checked` is `false`, any nonzero exit qualifies, including a load error. `false-green-test` means both runs passed, so CAAC blocked the case.

| JSON `check` | What the receipt shows |
| --- | --- |
| `json-observation` | CAAC compared `observation.expected` with `observation.actual`. A difference fails the check even when the process exits with code 0. |
| `cargo-test` | Cargo reported a result for the named test. The receipt has no observed value. |
| `exit-status-only` | CAAC checked the command's exit status. It did not compare the output with the expected result. |
| `unavailable` | The run or the required observation is missing, or the test could not run. |

In JSON, read `evidence[]` for a selected binding and `gates[].execution` for a matching gate receipt. For Cargo, look for `test`, `cargo_target`, and `test_file`. For commands, the map shows the executable name in `program` and the declared `test_file`. It omits command arguments. Review paths, inputs, and observed values before you share a map.

## Read clause status

| Status | Meaning |
| --- | --- |
| `blocked` | A selected execution failed, or a selected gate reports a block that requires more than replaying changed inputs. |
| `stale` | A selected record refers to changed inputs. A gate blocked only by stale evidence or the associated contract revision still shows its blocked result in the details. |
| `current-pass` | At least one selected record shows a passing run on the current revision. All selected gates for the clause pass. |
| `unverified` | The selected checks contain no execution result for the clause. |

An evidence pair and a gate pair can differ for one command receipt. This occurs when its binding has no [field that shows which test ran](execution-evidence.md#prove-that-a-command-ran-a-test). A negative control with `require_test_failure: false` needs an observation to satisfy the gate. The evidence pair keeps `current-pass`. The gate pair is `blocked` with `unproven-selection`. A clause that selects both is `blocked`.

The summary counts a clause once. Blocked takes precedence over stale, then current pass. Each clause shows the number of verified cases over the number of declared cases. A case counts once when its selected checks show a current pass with no stale or blocked result. Cases with no selected checks remain outside the verification scope. The map lists open decisions separately.

All formats report `receipt-only` as the verification mode. A separate replay does not change what the map checks.

The HTML uses local styles and a local filter script. It loads no external resources. All three formats describe the inputs checked when you ran the command. Recreate the report after an edit.

```mermaid
flowchart LR
    Contract["Read visible clauses, cases, and open decisions"] --> Checks["Check selected receipts and gates"]
    Checks --> Cases["Match each receipt to its case and test"]
    Cases --> Model["Count verified cases and clause statuses"]
    Model --> HTML["Filter HTML cards"]
    Model --> Markdown["Read tables and flowchart"]
    Model --> JSON["Read the canonical JSON"]
```
