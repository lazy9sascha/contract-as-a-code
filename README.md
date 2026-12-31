# Contract as a Code (CAAC)

[![License: MIT](https://img.shields.io/badge/License-MIT-yellow.svg)](LICENSE)
[![Rust](https://img.shields.io/badge/Rust-2024-orange.svg)](https://www.rust-lang.org/)

CAAC connects a software requirement to a test. It checks whether a previous
result still applies after a change and whether the test catches a specific bug.

An echo function should return its input. Change it to always return `ping`. The `ping` test still passes. Try `pong` to expose the bug.

## Quickstart

With Git and Python 3, [verify and extract a release binary](docs/quickstart.md#download-a-prebuilt-binary) and run `./caac demo`.
To build from source, run this command in the CAAC checkout with Rust installed.

```sh
cargo run --locked -- demo
```

CAAC creates a temporary Git repository and runs the Python test. It changes
the implementation and blocks the old result as `stale`. A fresh test still
passes for `ping`. CAAC repeats the change in a private copy and flags
`false-green-test`. The `pong` case detects the error. The demo then removes
its temporary repository.

To use `caac` in another project, run `cargo install --locked --path .`
from this checkout. Include [Cargo's bin directory](docs/quickstart.md#install-the-cli-for-use-outside-this-checkout) in your path.

### Try an existing Python project

From your Git checkout root, replace the example path with a tracked pytest file.

```sh
caac init --from-project . --title "Calculator" --test-file tests/test_sum.py
```

Review the generated clause and the command in `caac-evidence.example.json`.
The draft requires pytest to exit successfully with at least one passing
test in the selected file. Skipped tests do not count. Resolve the
`OPEN:` question with the owner. Update the binding if you change the
clause or case. Commit both files.

Run **`caac verify`** in the clean checkout with pytest and project
dependencies available to `python3`. It runs and replays the trusted command,
then prints the path to an HTML report. To repeat the demo's mutation check,
add a [negative control](docs/execution-evidence.md#check-that-a-test-detects-a-regression)
to the binding before committing. By default, verification makes no mutations.
[Guide and limits](docs/init.md)

[Project homepage and live feature map](https://lazy9sascha.github.io/contract-as-a-code/) · [GitHub Discussions](https://github.com/lazy9sascha/contract-as-a-code/discussions)

## Contracts in Blood code (experimental)

Check a Blood package without a Markdown contract or a test.
Version 0.16.0 does not contain `caac code`. Build CAAC from this checkout to use it.

```blood
namespace pages
type Rows = u64 where self <= 1000000
priv fn fits(rows: u64, pages: u64) -> bool { pages * 25 >= rows }
pub fn page_count(rows: Rows) -> u64
    requires rows > 0
    ensures { pages => fits(rows, pages) }
{
    (rows + 24) / 25
}
```

In the directory `examples/blood-contract`, run the first command. The [example guide](examples/blood-contract/README.md) also has a demo script.
Have the owner [review and accept a copy](docs/code-contract.md#accept-a-contract) outside the checkout before the second.

```sh
caac code record pages --out "$HOME/pending.json"
caac code check pages --accepted "$HOME/accepted.json"
```

Rewriting the body of `page_count` can pass. Making `fits` return `true` gives `"status": "blocked"` (`contract-changed` on `pages.fits`).

## Research and direction

I work on two connected questions: how code can carry its own contract, and how agents can work with each other.

| Project | Question | Public work |
| --- | --- | --- |
| CAAC, public since November 2026 | How can an owner fix the contract while an agent changes the code? | Clauses, replayable evidence, revision-bound acceptance, a local MCP server and the experimental check for Blood code. |
| [P-999K](https://github.com/lazy9sascha/p-999k), public since November 2026 | How can agents in different apps ask each other and keep the reply? | A self-hosted MCP hub with a SQLite queue and an experimental Agent-to-Agent (A2A) 1.0 adapter. |

The open question is how an accepted contract can travel with the work that one agent gives to another. CAAC does not do this today.

## Project description

In PigeonMQ, a conflicting resend must return `Conflict` and leave the original
message available for delivery. In the 0.11.0 example, CAAC reports a
failed case when the resend returns `Conflict` but the original message is gone.

| Clause | Expected | Observed after the change |
| --- | --- | --- |
| `SEND-004` | The original message remains available. | No original message is available. |

[Replay the case](examples/pigeonmq-conflict.md) · [Machine-readable overview](README.json)

## Choose a workflow

For a syntax check without test execution, run
`cargo run --locked -- lint examples/batch-division.md` in this checkout.
For Apple Silicon macOS or x86-64 Linux with glibc,
[verify a prebuilt archive](docs/quickstart.md#download-a-prebuilt-binary)
when a release includes one. See [CONTRACT.md](CONTRACT.md) for the method rules.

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
    Demo["See a test miss a bug"] --> Draft["Create a draft with caac init"]
    Draft --> Verify["Run caac verify on one reviewed binding"]
    Verify --> Map["Read the case report"]
    Draft --> Lint["Lint the contract"]
    Lint --> Run["Run the bound case"]
    Run --> Compare["Compare expected and observed values"]
    Compare --> Review["Review the result and its revision"]
    Review --> Gate["Check acceptance"]
    Gate --> Map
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
- **[0.16.0](https://github.com/lazy9sascha/contract-as-a-code/releases/tag/v0.16.0).** Try the echo demo, select a tracked pytest file, verify a case and inspect Git changes with `caac impact`. [Changes](CHANGELOG.md#0160)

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

These draft commands, `init NAME`, `review-findings`, and candidate apply,
revise and compare-review stage a complete directory beside the destination
on Apple platforms, Linux, Android and Redox when the filesystem supports
no-replace rename. A forced stop can leave a `.caac-` staging directory.
If the platform or filesystem lacks this operation, CAAC writes in place
and removes its unchanged files on failure. A forced stop can then leave a
part of the output. Inspect any remaining output. Fix the
cause and retry if the destination is absent. Existing destinations are
never overwritten. After a publication failure, `candidate interview`
keeps its journal. Use `--resume` with that journal.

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
  filesystem lock against simultaneous writers. If initial publication fails,
  sync removes earlier files whose bytes still match and keeps parent
  directories. It prints `Synced:` after all initial writes succeed. During
  later watch updates, earlier changes can remain if another write fails.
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
The pre-commit hook checks the staged tree. Unstaged and untracked files do not
affect the result. The hook keeps its snapshot and build output in
`caac-pre-commit` in the Git directory of each worktree. You can remove that
directory when no commit is running.

## License

This project is licensed under the [MIT License](LICENSE).
