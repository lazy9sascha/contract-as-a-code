# Contract as a Code (CAAC)

[Interactive project page](index.html) · [Machine-readable page](index.json)

Write software contracts as explicit clauses and cases. Prove your coding agent kept them with revision-bound execution evidence, four-gate acceptance, and bounded admission.

[Open Live Feature Map](feature-map.html) · [View on GitHub](https://github.com/lazy9sascha/contract-as-a-code) · [v0.16.0 Release](https://github.com/lazy9sascha/contract-as-a-code/releases/tag/v0.16.0) · [GitHub Discussions](https://github.com/lazy9sascha/contract-as-a-code/discussions)

## Feature map

| Feature | What it checks |
| --- | --- |
| `caac evidence` | A one-byte change to the captured contract, code, or test makes a recorded pass stale. Replay tests with zero-trust environment isolation and use a negative control to catch tests that still pass after a declared change. |
| `caac gate check` | Check syntax and binding, semantic review by someone other than the author, current evidence, and owner acceptance separately. |
| `caac admit exec` | Check owner-approved paths and scope. Record admission under the journal lock before launching the trusted command. Record child failure or signal as uncertain and block retry until reconciliation. |
| `caac map` | Render one contract to offline HTML, Markdown, or JSON. |
| `caac impact` | Find evidence bindings affected by a Git change. [Contract impact guide](impact.md) |
| `caac mcp` | Use five read-only tools. The tools are `caac_lint`, `caac_evidence_check`, `caac_gate_check`, `caac_admit_check`, and [`caac_impact`](impact.md). |

## Contract workflow

```mermaid
flowchart LR
    Draft["Draft (XS–XL)"] --> Lint["Lint"]
    Lint --> Evidence["Evidence"]
    Evidence --> Gate["Gate"]
    Gate --> Admit["Admit"]
    Admit --> Map["Map &amp; MCP"]
```

From the repository root, lint the batch example and create a starter contract. Render the batch map with unverified clauses.

```sh
cargo run --locked -- lint examples/batch-division.md
output=$(mktemp -d)
cargo run --locked -- init "$output/payment-contract" --title "Payment retry"
cargo run --locked -- map --contract examples/batch-division.md \
  --format html --output "$output/batch-map.html"
printf '%s\n' "$output/batch-map.html"
```

## Recorded batch run

The [published feature map](feature-map.html) uses `examples/batch-division.md` from commit `41592ee9a39c06226067a09501bb0ed048006269`. CAAC ran `batch_006_continues_after_zero_divisor`. The run passed and the example acceptance manifest passed all four gates. The map shows 1 current pass and 18 unverified clauses in the captured checkout.

```sh
caac map --root checkout --contract examples/batch-division.md \
  --evidence-binding batch-binding.json --evidence-run run \
  --gate-manifest acceptance.json --gate-run run \
  --format html --output feature-map.html
```

Use your recorded inputs when you repeat the command. [Execution evidence guide](execution-evidence.md) · [Feature map guide](feature-map.md)

## Verification scope

Syntax checks and semantic review are separate. Execution evidence verifies the tested behavior at an exact revision.

[MIT license](../LICENSE) · [GitHub](https://github.com/lazy9sascha/contract-as-a-code)
