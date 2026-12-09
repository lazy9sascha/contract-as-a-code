# CAAC skill workflows

Choose a CAAC skill for the task in front of you. The CLI checks cases and execution receipts. Local MCP supports contract lint and read-only verification. [JSON data](skill-workflows.json)

## Feature map

| User goal | Skill | Result |
| --- | --- | --- |
| Draft or revise a contract. | [`caac`](../.agents/skills/caac/SKILL.md) | A reviewable draft with open decisions and verification results. |
| Review an existing draft or package. | [`caac-review`](../.agents/skills/caac-review/SKILL.md) | Cited findings that connect the Markdown, intermediate design, implementation, and tests. |
| Implement a reviewed clause with independent candidates. | [`caac-implement`](../.agents/skills/caac-implement/SKILL.md) | A selected implementation with a recorded comparison and replay evidence. |
| Replay a case or check a saved execution receipt. | [`caac-verify`](../.agents/skills/caac-verify/SKILL.md) | The case result, its evidence, and the revision it applies to. |
| Find which clauses need review or replay after a change. | [`caac-impact`](../.agents/skills/caac-impact/SKILL.md) | Use [caac impact](impact.md) to list affected clauses, cases, matched paths, and changes without a declared mapping. |

## Contract-first implementation

| Role | Responsibility |
| --- | --- |
| Designer | Pin the clause and cases. Sketch the interface, mock output, and critical pseudocode. |
| Implementers A and B | Build the same task in separate workspaces from the same reviewed inputs. |
| Reviewer | Read the Markdown first. Challenge the mock and then compare both candidates against the same acceptance cases. |
| Integrator | Select a base from the review, incorporate justified changes, and rerun the checks on the final code. |
| Owner | Resolve open contract policy and approve the exact revision when ready. |

## Check a reviewed case

For a new review, invoke `$caac-review` with the contract path and case name, for example `$caac-review Review the Continue after error case in examples/batch-division.md.`

Read the clause and its definitions before the code. Record the precondition and each promised result. Match them to the Markdown case, mock or pseudocode, and exact test assertion. An implementation observation does not create a requirement.

For an identical keyed send, a same-ID check can miss a missing duplicate flag. Record both observations if the clause requires both. The selected case should fail if either result changes.

```sh
caac review-check case-review.json --root .
```

```json
{
  "format": "caac-case-review-v1",
  "contract": "CONTRACT.md",
  "case": {
    "clause": "QUEUE-001",
    "clause_text": "The queue must return the original with the duplicate flag set.",
    "name": "Replay",
    "input": "Send the same keyed message twice.",
    "expected": "The same message ID and duplicate=true on replay."
  },
  "artifacts": [
    {
      "path": "design.md",
      "sha256": "REPLACE_WITH_LOWERCASE_SHA256"
    }
  ]
}
```

Use text from the selected Markdown contract. Replace the example digest with the SHA-256 from the file the reviewer read. Use `shasum -a 256 design.md`. Add the reviewed mock, source, or test files as needed. Select one case and one to 32 artifacts. Paths are relative to the review root. Each selected file and the manifest can contain up to 1 MiB.

Exit 0 means the case matches and every selected artifact has the recorded bytes. Exit 1 reports a missing or edited clause, a changed case, an ordinary lint failure, or a changed artifact. Exit 2 reports an invalid manifest or an unavailable file, including an unsafe selection. The JSON result keeps semantic review and owner acceptance pending.

### Recheck in CI

The `contract-impact` job checks the [BATCH-006 review manifest](../examples/batch-006-review.json) and replays the case against the checkout. The pull request summary lists changes to bound paths and verification inputs. It shows before and after values when the case binding changes. It reports review findings and expected and observed behavior. The job fails if the saved review differs or the replay cannot report a current pass. Files without a declared mapping appear in the JSON artifact. With `caac` on your `PATH`, run the same check from the repository root.

```sh
results=$(mktemp -d)
python3 -I scripts/check-contract-impact.py --base BASE_COMMIT --out "$results/impact"
```

### Check before committing

The repository's pre-commit hook checks the BATCH-006 review against staged Git blobs. Run the same check from the repository root. The hook checks the review before formatting checks and tests.

```sh
python3 -I scripts/check-contract-impact.py --staged
```

## Local MCP review

Start the installed binary with `caac mcp` as a local stdio server. The CLI and MCP share the same Rust checks. Connect a trusted local client because the file-based tools read paths with the server process's access.

| Tool | Arguments | Structured result |
| --- | --- | --- |
| `caac_lint` | `scope`, `documents` | Declared lint status, document hashes, diagnostics, and pending semantic review. |
| `caac_evidence_check` | `binding`, `out`, optional `root` | Historical result, freshness, current verdict, changed paths, and the receipt hash and recorded contract and binding hashes when available. |
| `caac_gate_check` | `manifest`, `evidence_run`, optional `root` | Four independent gate reports and their overall decision. |
| `caac_admit_check` | `request`, `manifest`, `evidence_run`, optional `root` and `journal` | Read-only admission decision, including the reason for a blocked action. |
| `caac_impact` | `base`, `bindings`, optional `head` and `root` | Changed paths, per-binding impact, and unmapped changes. |

For lint, send scope as `complete`, `partial`, or `unknown` and one to eight objects with `name` and `markdown`. Use unique nonblank names of at most 128 Unicode characters and at most 256 KiB of UTF-8 Markdown per document. For file checks, `root` defaults to the server's working directory. Resolve `binding` relative to the checkout and other paths relative to the server's working directory. The transport discards malformed JSON frames and lines over 16 MiB.

A failed lint, stale receipt, or blocked decision remains a structured result. Invalid arguments and unreadable inputs return a tool error. The evidence, gate, and admission tools report `verification_mode: receipt-only`. Admission can read an existing journal. Use the CLI to run an evidence case, record admission, or update a journal.

Run `cargo test --locked --test mcp` to verify discovery, CLI parity, stale evidence, input rejection, the maximum escaped lint input, and journal preservation. In Codex, register the server with `codex mcp add caac -- caac mcp`. Use an absolute path to the installed binary if the client cannot resolve `caac`.

```json
{
  "mcpServers": {
    "caac": {
      "command": "caac",
      "args": [
        "mcp"
      ]
    }
  }
}
```

Candidate verification and clause tracing remain available through the CLI. To assess coverage, the review skill needs an approved obligation list and an explicit review scope.

## Flowchart

```mermaid
flowchart TD
    goal{"What do you need?"}
    author["Use caac"]
    draft["Draft and open decisions"]
    review["Use caac-review"]
    case_review["Check the recorded case and artifact hashes"]
    ci["Check the pull request in CI"]
    ci_check["Map changed paths, check the saved review, and replay the case"]
    pre_commit["Check the staged review before commit"]
    mcp["Review checks through local MCP"]
    findings["Review disposition and findings"]
    implement["Use caac-implement"]
    mock["Review the mock and pseudocode"]
    candidate_a["Implement A"]
    candidate_b["Implement B"]
    replay["Review and replay both candidates"]
    integrate["Select, integrate, and verify"]
    verify["Use caac-verify"]
    verification_result["Report case result and evidence"]
    impact["Use caac-impact"]
    impact_result["List cases to review or replay"]
    goal -->|Write or revise| author
    author --> draft
    goal -->|Review| review
    review -->|CLI lint and package verification| findings
    review -->|Reviewed handwritten case| case_review
    goal -->|Check a pull request| ci
    goal -->|Check a staged change| pre_commit
    pre_commit --> findings
    ci --> ci_check
    ci_check --> impact_result
    case_review --> findings
    review -->|MCP lint or verification| mcp
    mcp --> findings
    mcp -->|caac_impact| impact_result
    goal -->|Implement| implement
    implement --> mock
    mock --> candidate_a
    mock --> candidate_b
    candidate_a --> replay
    candidate_b --> replay
    replay --> integrate
    goal -->|Replay or check evidence| verify
    verify --> verification_result
    goal -->|Inspect a change| impact
    impact --> impact_result
```
