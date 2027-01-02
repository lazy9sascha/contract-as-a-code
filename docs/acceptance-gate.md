# Check acceptance for a contract revision

`caac gate check` reads one acceptance manifest and one existing Cargo or command evidence run. The manifest selects one scope, contract revision, clause, and case.

## Feature map

| JSON check | What it verifies |
| --- | --- |
| `syntax_and_binding` | The contract's bytes match its SHA-256. Lint confirms the exact clause and case and reports unresolved decisions or other findings. |
| `semantic_review` | An accepted review names distinct author and reviewer identities after trimming and lowercasing. The review names the selected contract SHA-256 and has no open findings. |
| `execution_evidence` | The run matches the current binding and the selected contract revision and case. The runner reports a current pass, and the receipt's SHA-256 matches the accepted value. A command receipt also needs [a field that shows which test ran](execution-evidence.md#prove-that-a-command-ran-a-test). |
| `owner_acceptance` | A named owner records `accepted` for the selected contract SHA-256. |
| Admission policy | The acceptance block lists exact allowed targets and scope. The gate rejects empty lists, blank scope entries, and paths outside the checkout or through symbolic links. |
| Storage | Keep approval and execution records outside the source snapshot so updates to these records preserve evidence freshness. |

The report uses `verification_mode: receipt-only` for the execution evidence check. Each check returns its own status and diagnostics. A check can pass while another blocks. `overall` is `passed` only when all four checks pass.

A command receipt whose binding has no `negative_control`, `observation`, or `require_test_failure: true` blocks `execution_evidence` with `unproven-selection`. This also applies to a receipt from a run without `--zero-trust`. Add one of these fields, run the evidence again, and record a new acceptance. The gate reports this code together with any other finding for the receipt. It does not run the command.

The gate checks saved logs against the [negative control rules](execution-evidence.md#check-that-a-test-detects-a-regression). A nonzero exit alone no longer proves a failure by default. If an old receipt lacks proof, run the evidence again and record acceptance for the new digest. Check the binding for `require_test_failure: false` before accepting a receipt. With this opt-out, `negative_control.test_failure_checked: false` means even an import error could count as detection. Without a bound observation the gate blocks that control with `unproven-selection`, even if `caac verify` passed with a warning. Add an observation or remove the opt-out and supply proof of a failed test.

## Prepare the manifest

1. Create a Cargo or command evidence binding in the checkout. Copy the clause and case text from the contract, including inline code marks. [Cargo evidence binding](execution-evidence.md#run-an-existing-cargo-test) · [Command evidence binding](execution-evidence.md#run-an-existing-test-command)
2. Run the bound case and keep the output outside the checkout. Use `caac evidence run caac-evidence.json --out /tmp/caac-run`.
3. Obtain a semantic review and owner acceptance for the exact contract revision. Record the contract and receipt SHA-256 values with `shasum -a 256` or `sha256sum`.
4. Set `acceptance.allowed_targets` and `acceptance.accepted_scope` to the owner's approved paths and scope. Save the manifest outside the checkout. Include the evidence binding as a repository-relative path.

Keep the approval manifest and execution receipt outside the checkout or inside a boundary the source snapshot already excludes. Changes to external approval records preserve source freshness. A change to one byte of an included contract or source file makes the old receipt stale. Changing the receipt itself changes the digest the manifest must name.

Replace the example digests with the measured values. The manifest, review, and acceptance must use the same contract digest.

```json
{
  "format": "caac-acceptance-gate-v1",
  "contract": "examples/batch-division.md",
  "contract_sha256": "0000000000000000000000000000000000000000000000000000000000000000",
  "scope": "Batch continuation after a zero divisor",
  "clause": "BATCH-006",
  "clause_text": "`BatchProcessor` must continue with the next item after an `Error` result.",
  "case": "Continue after error",
  "input": "`[(1, 0), (9, 2)]`",
  "expected": "`Completed([Error(ZeroDivisor), Ok(4)])`",
  "review": {
    "author": "Mina",
    "reviewer": "Hana",
    "verdict": "accepted",
    "open_findings": 0,
    "contract_sha256": "0000000000000000000000000000000000000000000000000000000000000000"
  },
  "acceptance": {
    "owner": "Project owner",
    "status": "accepted",
    "contract_sha256": "0000000000000000000000000000000000000000000000000000000000000000",
    "evidence_binding": "caac-evidence.json",
    "evidence_receipt_sha256": "1111111111111111111111111111111111111111111111111111111111111111",
    "allowed_targets": ["src/batch.rs", "tests/batch.rs"],
    "accepted_scope": ["edit-code", "edit-tests"]
  }
}
```

## Check acceptance

```sh
caac gate check --manifest /tmp/acceptance.json --evidence-run /tmp/caac-run --root .
```

The default checkout root is the current directory. A valid manifest requires nonblank scope and lowercase SHA-256 digests. Unknown fields are input errors, including in the review and acceptance objects. Have the owner add both required policy fields to older manifests before reuse.

| Exit | Result |
| --- | --- |
| `0` | JSON reports `overall: passed` and all four checks pass. |
| `1` | JSON reports `overall: blocked`. Each failed check has diagnostics such as `same-author-reviewer`, `evidence-stale`, or `owner-not-accepted`. |
| `2` | The error goes to stderr. Check the arguments, input format, paths, file access and saved evidence. Rerun evidence if the logs cannot substantiate the receipt. |

Use a trusted runner to select the owner-controlled manifest and protect it from request authors. The gate checks the records and policy in that file. The runner authenticates the owner and supplies the manifest path. [Admission workflow](admission.md)

## Flowchart

```mermaid
flowchart LR
    Storage["Store approval and receipt outside the source snapshot"] --> Manifest["Read the owner manifest"]
    Manifest --> Policy["Validate allowed targets and scope"]
    Policy --> InputError["Reject invalid policy"]
    Policy --> Syntax["Check syntax and binding"]
    Policy --> Review["Check semantic review"]
    Policy --> Evidence["Check execution evidence"]
    Policy --> Owner["Check owner acceptance"]
    Syntax --> Report["Report all four checks and the overall result"]
    Review --> Report
    Evidence --> Report
    Owner --> Report
```

[JSON reference](acceptance-gate.json)
