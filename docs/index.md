# Contract as a Code (CAAC)

[Interactive project page](index.html) · [Machine-readable page](index.json)

Does your test catch a broken implementation? CAAC links a requirement to a test and checks what happens when you change the code.

An echo function should return its input. The demo changes a copy to always return `ping`. Which input exposes the bug?

| Input | Original | Broken copy | Result |
| --- | --- | --- | --- |
| `ping` | `ping` | `ping` | Both versions pass. CAAC flags the missed bug as `false-green-test`. |
| `pong` | `pong` | `ping` | The test catches the bug. CAAC reports `detected-regression`. |

[Try the demo](#try-the-echo-demo) · [View on GitHub](https://github.com/lazy9sascha/contract-as-a-code) · [Download v0.16.0](https://github.com/lazy9sascha/contract-as-a-code/releases/tag/v0.16.0) · [GitHub Discussions](https://github.com/lazy9sascha/contract-as-a-code/discussions)

## Try the echo demo

Both options require Git and Python 3. The demo creates and removes its own test repository.

### Use a prebuilt binary

On Apple Silicon macOS or x86-64 Linux with glibc, [download v0.16.0](https://github.com/lazy9sascha/contract-as-a-code/releases/tag/v0.16.0).
[Verify the archive before extraction](quickstart.md#download-a-prebuilt-binary).
In the directory with the extracted binary, run `./caac demo`.

### Build from source with Rust

```sh
git clone https://github.com/lazy9sascha/contract-as-a-code.git
cd contract-as-a-code
cargo run --locked -- demo
```

`cargo run` runs the demo without installing `caac`.
To use `caac` in your own project, [install the CLI from source](quickstart.md#install-the-cli-for-use-outside-this-checkout), then [verify one case](quickstart.md#verify-one-case).

## Feature map

| Feature | What it checks |
| --- | --- |
| `caac demo` | Show how a second input exposes a constant return value. |
| `caac verify` | Run and replay a trusted case, then save the map. |
| `caac evidence` | A one-byte change to the captured contract, code, or test makes a recorded pass stale. Replay tests with zero-trust environment isolation and use a negative control to catch tests that still pass after a declared change. |
| `caac gate check` | Check syntax and binding, semantic review by someone other than the author, current evidence, and owner acceptance separately. |
| `caac admit exec` | Check owner-approved paths and scope. Record admission under the journal lock before launching the trusted command. Record child failure or signal as uncertain and block retry until reconciliation. |
| `caac map` | Render one contract to offline HTML, Markdown, or JSON. |
| `caac code` | Experimental. Compare the contract in Blood code with the contract that the owner accepted. [Code contract guide](code-contract.md) |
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

## Recorded batch run

The [saved BATCH-006 report](feature-map.html#BATCH-006) checks a saved receipt without rerunning the test. It shows the expected result only.

This separate batch division example uses `examples/batch-division.md` with an added binding at commit `86be0b4498194e5daea8aedee294dd3b18b372d7`. CAAC ran `batch_006_continues_after_zero_divisor`. Only BATCH-006 has a binding. The run passed and the example acceptance manifest passed all four gates. The map shows 1 current pass and 18 unverified clauses in the captured checkout.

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
