# Contract as a Code (CAAC)

[Interactive project page](index.html) · [Machine-readable page](index.json)

Does your test catch a broken implementation? CAAC links a requirement to a test and checks what happens when you change the code.

A function should echo any input. Change it to always return ping. The ping test still passes. Try pong to expose the bug.

[See a verified case](feature-map.html#BATCH-006) · [View on GitHub](https://github.com/lazy9sascha/contract-as-a-code) · [v0.16.0 Release](https://github.com/lazy9sascha/contract-as-a-code/releases/tag/v0.16.0) · [GitHub Discussions](https://github.com/lazy9sascha/contract-as-a-code/discussions)

## Feature map

| Feature | What it checks |
| --- | --- |
| `caac demo` | Show how a second input exposes a constant return value. |
| `caac verify` | Run and replay a trusted case, then save the map. |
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

Use Git, Rust and Python 3. Run the following commands in a directory where you can clone CAAC.

```sh
git clone https://github.com/lazy9sascha/contract-as-a-code.git
cd contract-as-a-code
cargo run --locked -- demo
```

Look for `false-green-test` with ping, then `detected-regression` with pong. [Verify your own case](quickstart.md)

## Recorded batch run

The [published feature map](feature-map.html) uses `examples/batch-division.md` with an added binding at commit `86be0b4498194e5daea8aedee294dd3b18b372d7`. CAAC ran `batch_006_continues_after_zero_divisor`. Only BATCH-006 has a binding. The run passed and the example acceptance manifest passed all four gates. The map shows 1 current pass and 18 unverified clauses in the captured checkout.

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
