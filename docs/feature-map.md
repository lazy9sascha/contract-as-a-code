# View a contract feature map

[Machine-readable guide](feature-map.json)

Use `caac map` to see which clauses have current execution evidence. The report shows cases, open decisions, and the exact hashes of the selected contract and verification records.

## Feature map

| Format | Use |
| --- | --- |
| `html` | Open one local HTML file. Filter clause cards by status or show open decisions. Expand a case or verification record for details. |
| `md` | Paste the summary table, clause tables, and Mermaid flowchart into a pull request or CI summary. |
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

Substitute paths to your recorded binding, run, and acceptance manifest. Repeat an option pair to check another record. The command pairs the first file with the first run, then continues in order. Omit either type of pair if you do not use it. A passing gate also confirms its bound execution receipt.

## Read clause status

| Status | Meaning |
| --- | --- |
| `blocked` | A selected execution failed, or a selected gate reports a block that requires more than replaying changed inputs. |
| `stale` | A selected record refers to changed inputs. A gate blocked only by stale evidence or the associated contract revision still shows its blocked result in the details. |
| `current-pass` | A selected record proves a passing run on the current revision. All selected gates for the clause pass. |
| `unverified` | The selected checks contain no execution result for the clause. |

The summary counts a clause once. Blocked takes precedence over stale, then current pass. Each clause shows the number of verified cases over the number of declared cases. A case counts once when its selected checks show a current pass with no stale or blocked result. Cases with no selected checks remain outside the verification scope. Open decisions are listed separately.

The map reports `verification_mode: receipt-only`. Renderers inspect recorded evidence without replaying the cases.

The HTML uses local styles and a local filter script. It loads no external resources. All three formats describe the inputs checked when you ran the command. Recreate the report after an edit.

```mermaid
flowchart LR
    Contract["Read visible clauses, cases, and open decisions"] --> Checks["Check selected receipts and gates"]
    Checks --> Model["Count clause statuses"]
    Model --> HTML["Filter HTML cards"]
    Model --> Markdown["Read tables and flowchart"]
    Model --> JSON["Read the canonical JSON"]
```
