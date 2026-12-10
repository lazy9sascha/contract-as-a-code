# Contract as a Code (CAAC)

[![License: MIT](https://img.shields.io/badge/License-MIT-yellow.svg)](LICENSE)
[![Rust](https://img.shields.io/badge/Rust-2024-orange.svg)](https://www.rust-lang.org/)

CAAC is a command-line tool for drafting and checking software contracts.
Give each rule a stable ID and describe its expected behavior with a case.
Run cases with Cargo, Python, Node.js, or another test command. Add `--zero-trust` to replay from a clean checkout with an isolated environment. Declare `negative_control` to catch tests that still pass after a controlled change.
Check acceptance for an exact revision and admit actions within an owner policy.
Inspect verification results over local MCP and run trusted commands after admission.

[Project homepage and live feature map](https://lazy9sascha.github.io/contract-as-a-code/) · [GitHub Discussions](https://github.com/lazy9sascha/contract-as-a-code/discussions)

## Project description

In PigeonMQ, a conflicting resend must return `Conflict` and leave the original
message available for delivery. In the 0.11.0 example, CAAC reports a
failed case when the resend returns `Conflict` but the original message is gone.

| Clause | Expected | Observed after the change |
| --- | --- | --- |
| `SEND-004` | The original message remains available. | No original message is available. |

[Replay the case](examples/pigeonmq-conflict.md) · [Machine-readable overview](README.json)

## The contract

The method rules live in [CONTRACT.md](CONTRACT.md). It defines permitted
behavior, clause IDs, and acceptance cases. Read it before changing any code.

## Quickstart

For Apple Silicon macOS or x86-64 Linux with glibc, [download and verify a prebuilt release binary](docs/quickstart.md#download-a-prebuilt-binary).

From this checkout, run the contract linter with Cargo.

```sh
cargo run --locked -- lint examples/batch-division.md
```

The example reports `PASS: declared syntax and case bindings. Semantic review pending.`

| Task | Guide |
| --- | --- |
| Draft a contract | [Start with `caac init`](docs/init.md) or [replay the public itoa draft](examples/candidate/itoa/README.md). |
| View clauses and verification status | [Render a report with `caac map`](docs/feature-map.md). |
| Work with a coding agent | [Choose a CAAC skill or connect local MCP](docs/skill-workflows.md). |
| Inspect evidence, acceptance, admission, or impact from an MCP client | Use `caac_lint`, `caac_evidence_check`, `caac_gate_check`, `caac_admit_check`, and `caac_impact`. [Local MCP guide](docs/skill-workflows.md#local-mcp-review) |
| Check a case against running code | [Run and check execution evidence](docs/execution-evidence.md). |
| Find which cases to review after a Git change | [Compare a Git change with evidence bindings using `caac impact`](docs/impact.md). |
| Check acceptance for a revision | [Use `caac gate check`](docs/acceptance-gate.md). |
| Admit and recover a bounded action | [Use `caac admit`](docs/admission.md). |
| Run a trusted command after admission | [Use `caac admit exec`](docs/admission.md#run-a-trusted-command). |
| Find changes without declared clause links | [Check a Git tree](docs/source-scope.md). |

```mermaid
flowchart LR
    Draft["Create a draft with caac init"] --> Lint["Lint the contract"]
    Lint --> Run["Run the bound case"]
    Run --> Compare["Compare expected and observed values"]
    Compare --> Review["Review the result and its revision"]
    Review --> Gate["Check acceptance"]
    Gate --> Map["View verification status with caac map"]
    Gate --> Admit["Record admission"]
    Admit --> Exec["Run the trusted command and record its outcome"]
```

## Roadmap

- **[0.10.1 · Released](https://github.com/lazy9sascha/contract-as-a-code/releases/tag/v0.10.1).** Create, verify, and trace a contract draft.
- **[0.11.0 · Released](https://github.com/lazy9sascha/contract-as-a-code/releases/tag/v0.11.0).** Lint contract cases, run bound tests, and check whether the evidence applies to the current source files. [Verification scope](docs/ROADMAP.md#0110-execution-evidence)
- **[0.12.0 · Released](https://github.com/lazy9sascha/contract-as-a-code/releases/tag/v0.12.0).** Check revision-bound acceptance and record admission against owner-approved paths and scope. [Changes](CHANGELOG.md#0120)
- **[0.13.0 · Released](https://github.com/lazy9sascha/contract-as-a-code/releases/tag/v0.13.0).** Inspect verification results over local MCP and run a trusted command with `caac admit exec`. [Changes](CHANGELOG.md#0130)
- **[0.14.0 · Released](https://github.com/lazy9sascha/contract-as-a-code/releases/tag/v0.14.0).** Create a starter contract with `caac init` and view its verification status with `caac map`. [Changes](CHANGELOG.md#0140)
- **[0.15.0 · Released](https://github.com/lazy9sascha/contract-as-a-code/releases/tag/v0.15.0).** Run tests across languages, replay with an isolated environment, and check that tests detect a declared change. [Changes](CHANGELOG.md#0150)
- **[0.16.0 · Release preparation](docs/ROADMAP.md#0160-contract-impact-and-release-binaries).** Check Git changes against evidence bindings, use compact root help, and build native release binaries in CI. [Changes](CHANGELOG.md#0160)

## Run

```sh
cargo run -- check CONTRACT.md contracts/tooling.md examples/batch-division.md
cargo run -- check --json CONTRACT.md contracts/tooling.md examples/batch-division.md
```

A successful check reports declared syntax only. Semantic review remains
pending. Exit codes: 0 for success, 1 for findings, 2 for input errors.

Run `cargo run -- lint CONTRACT.md` to check declared case bindings and clause
references. See [contract lint](docs/contract-lint.md).

Create a new draft in an absent directory:

```sh
cargo run -- scratch /tmp/caac-scratch --title "Recipient normalization"
cargo run -- plugin /tmp/caac-plugin --title "Batch division" --source src/batch.rs
cargo run -- migration /tmp/caac-migration --title "Batch transition" --source src/batch.rs
```

To generate code, supply a contract schema at `schema.json`.

```sh
cargo run -- gen schema.json --output src/trait.rs
cargo run -- md schema.json --output docs/contract.md
cargo run -- parse docs/contract.md --output parsed-schema.json
cargo run -- extract src/trait.rs --output extracted-schema.json
```

Interview and repair loop:

```sh
cargo run -- interview contract.md
cargo run -- interview --suggest --source src/batch.rs contract.md
cargo run -- resume contract.md
cargo run -- watch contract.md
cargo run -- run --source src/batch.rs contract.md
```

Pattern library:

```sh
cargo run -- pattern list
cargo run -- pattern gen FLOW-SEQUENCE --output src/flow.rs
```

Repeat `--source` for additional files. Existing output paths, including
symlinks, cause rejection. Generation never replaces an existing schema or file.
Generated drafts contain unresolved decisions and are expected to fail `check`.

Conversion boundaries:
- Preserve the original JSON schema as the source of truth. Edit it and generate
  new artifacts instead of editing generated Rust or Markdown in place.
- Metadata-backed extraction verifies the complete rendered artifact. Edited,
  unsupported, or unmarked Rust fails instead of losing requirements.
- Handwritten Markdown parsing supports declared clauses across sections and
  excludes fences, HTML comments, and non-normative sections. It is not a
  natural-language compiler. Unrepresented prose is not recovered as semantics.
- Rust generation accepts a restricted signature grammar. Unsupported syntax,
  ambiguous merges, and unknown schema fields produce errors.
- `sync schema.json --code new.rs --docs new.md` requires absent destinations.
  `--watch` updates only outputs created by that invocation and stops when it
  detects external output edits. This detects edits between polls; it is not a
  filesystem lock against simultaneous writers. Multiple outputs are not one
  filesystem transaction; an I/O failure can leave earlier outputs published.
- The pre-review check does not validate execution results, independent review,
  owner acceptance, or revision-bound completion evidence.

## Checks

```sh
cargo fmt --check
cargo test
cargo clippy --all-targets -- -D warnings
```

Integration tests exercise authoring, checking, lossless generated-artifact
round trips, malformed conversion inputs, output safety, interview recovery,
and harness progress. Generated Rust fixtures are compiled. A separate
arithmetic oracle checks selected division inputs.

These checks establish only their tested behavior. They do not establish
semantic completeness or conceptual 0.1.0 acceptance.

## Contributing

See [.github/CONTRIBUTING.md](.github/CONTRIBUTING.md). Use conventional commits.

Install git hooks: `git config core.hooksPath .githooks`.

## License

This project is licensed under the [MIT License](LICENSE).
