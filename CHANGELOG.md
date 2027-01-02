# Changelog

[Machine-readable changelog](CHANGELOG.json)

## [Unreleased]

### Feature map

- **Proof of a test failure.** A negative control of a command binding now needs proof that a test failed. Before, an import error counted as a detected regression, although no test ran. The proof is a pytest or unittest traceback that reaches the test function, a different observation, or one `CAAC_TEST_FAILED` line. `require_test_failure: false` accepts each nonzero exit as before, but the gate then needs an observation. [Rules and limits](docs/execution-evidence.md#check-that-a-test-detects-a-regression)
- **Zero tests.** If the summary of pytest or unittest shows that no test passed, the run does not pass.
- **Draft from unittest classes.** `caac init --from-project` accepts `TestCase` classes with each name. If the project has a `src` directory without a pytest `pythonpath`, CAAC prints a hint. [Init guide](docs/init.md)
- **Necessary changes.** If a binding runs a shell script or a tool that CAAC does not know, add an observation or the line `CAAC_TEST_FAILED`. Run old evidence again if CAAC refuses its logs. Then record a new acceptance. Remove `require_test_failure` from Cargo bindings.

### Workflow

```mermaid
flowchart LR
    Change["Apply the negative control"] --> Exit{"Nonzero exit?"}
    Exit -->|No| Compare["Compare the observation"]
    Exit -->|Yes| Proof{"Proof that a test failed?"}
    Proof -->|Yes| Detected["detected-regression"]
    Proof -->|No| Error["Exit 2"]
```

## [0.17.0-alpha.2]

This is a prerelease. The commands and the file format of `caac code` can change. Use it in place of 0.17.0-alpha.1.

### Feature map

- **Workspace packages.** `caac code` reads a Blood package that uses other packages of the same workspace. The contract includes each definition that it uses there. [Guide and limits](docs/code-contract.md)
- **Layers.** If a default value reaches a layer, CAAC also locks the functions that the layer calls. In 0.17.0-alpha.1, a weaker function there can pass. If a contract of your package uses a layer, record and accept it again.
- **Manifest text.** Comments and strings in `package.blood` no longer count as dependencies.

### Workflow

```mermaid
flowchart LR
    Package["Select one package"] --> Local{"Local dependency?"}
    Local -->|Yes| Workspace["Read the workspace packages that it uses"]
    Local -->|No| Record["Record or check the contract"]
    Workspace --> Record
```

## [0.17.0-alpha.1]

This is a prerelease. The commands and the file format of `caac code` can change.

### Feature map

- **Contracts in Blood code.** Use the experimental `caac code record` and `caac code check` to lock the contract that Blood code already contains. A changed function body can pass. If Blood finds the borrowed parameters of a result in the body, CAAC locks the complete function. A change to `requires`, `ensures`, a type or a helper that the contract uses blocks. No Markdown contract or test is necessary. [Guide and limits](docs/code-contract.md)
- **Blood example.** Run the demo script to see a body change pass and a weakened helper block. It needs Blood 0.0.28. [Example](examples/blood-contract/README.md)
- **Test selection in the gate.** The acceptance gate blocks a command receipt with `unproven-selection` if its binding has no `negative_control`, `observation` or `require_test_failure: true`. [Acceptance gate](docs/acceptance-gate.md)

### Workflow

```mermaid
flowchart LR
    Code["Write the contract in Blood code"] --> Record["Record the contract"]
    Record --> Accept["The owner accepts a copy"]
    Accept --> Check["Check the changed code"]
    Check -->|Same contract| Pass["Pass"]
    Check -->|Changed contract| Block["Block"]
```

## [0.16.0]

### Feature map

- **Demo.** Run `caac demo` to see why a test that sends only `ping` misses a broken echo function. A second input, `pong`, exposes the bug. [Quickstart](docs/quickstart.md)
- **Existing Python projects.** Use `caac init --from-project` to draft a contract and binding for a tracked pytest file. The generated runner requires pytest to exit successfully and at least one test in that file to pass. [Init guide](docs/init.md)
- **Case verification.** Run `caac verify` to execute and replay one trusted case from a clean checkout. It saves an HTML map on success. By default, CAAC runs without a mutation. If the binding declares a `negative_control`, CAAC applies that change in a separate copy. [Verify one case](docs/quickstart.md#verify-one-case)
- **Pytest negative controls.** Generated pytest bindings set `require_test_failure` to `true`. A negative control detects a regression only if a test call in the selected file fails. Collection errors, setup errors and skips alone do not qualify.
- **Feature map.** See the case input, expected result and any observed value. For a negative control, the map shows the changed file, the verdict and any recorded result from the mutated copy. [Read the map](docs/feature-map.md#trace-a-pass)
- **Contract impact.** Use the native Rust `caac impact` command to find evidence bindings affected by a Git change. Choose JSON or Markdown with a Mermaid summary. The fifth local MCP tool, `caac_impact`, returns the same report. [Contract impact guide](docs/impact.md)
- **Root help.** Use `caac --help` for core commands and `caac --help-all` for the full command list.
- **Prebuilt release binaries.** The release workflow builds and smoke-tests tarballs for Apple Silicon macOS and x86-64 Linux with glibc. On a version tag push, it attaches both tarballs and `SHA256SUMS.txt` to the existing GitHub release for that tag. [Release workflow](.github/workflows/release-binaries.yml) · [Install a release binary](docs/quickstart.md#download-a-prebuilt-binary)
- **Evidence binding.** Check the receipt against the selected binding even when the binding has no negative control.
- **Interrupted negative controls.** Report a test process terminated by a signal as an execution error.
- **Exact observations.** Compare JSON number tokens in `CAAC_OBSERVATION` without rounding large integers.
- **Starter and fixture dependencies.** The workflow generated by `caac init --ci` installs the exact `v0.15.0` commit. The batch test fixture reads its `serde_json` declaration from `Cargo.toml` for offline builds.
- **Dependency patches.** Replace yanked `serde 1.0.229` with `1.0.230`. Update `serde_json` to `1.0.157`, `sha2` to `0.11.3`, `rust-mcp-sdk` to `1.1.1`, and `syn` to `3.0.10`.

### Workflow

```mermaid
flowchart LR
    Demo["See a test miss a bug"] --> Draft["Select a tracked pytest file"]
    Draft --> Commit["Review and commit the contract and binding"]
    Commit --> Verify["Run and replay the case"]
    Verify -->|Pass| Map["Inspect the case and any negative control"]
    Verify -->|Blocked| Logs["Review the diagnostics and logs"]
    Base["Select a Git base and evidence bindings"] --> Impact["Report the impact on each binding"]
    Impact --> Review["Review the affected cases"]
    Review --> Replay["Replay selected cases to refresh evidence"]
```

## [0.15.0]

### Feature map

- **Command evidence adapter.** Set `target` to `"command"` to run Python, Node.js, or another test command. CAAC passes the argument list directly in a private checkout copy without shell expansion. [Command adapter](docs/execution-evidence.md#run-an-existing-test-command)
- **Zero-trust execution and replay.** Add `--zero-trust` to `caac evidence run` or `caac evidence check`. CAAC rejects dirty checkouts and clears the inherited environment with `env_clear()` before setting a fresh `HOME` and `TMPDIR`. The check replays the case from a clean snapshot. [Isolated verification](docs/execution-evidence.md#verify-from-a-clean-checkout)
- **Negative control.** Declare `negative_control` to require a passing baseline and a test that detects a controlled change. A test that still passes after the change fails with `false-green-test`. [Negative controls](docs/execution-evidence.md#check-that-a-test-detects-a-regression)
- **Independent review follow-up.** Read `verification_mode` to distinguish `receipt-only` checks from `reverified` checks. See `verified_cases` and `total_cases` in `caac map`. Use `caac init` to generate a runnable Python example from contract to evidence and map. [Feature map](docs/feature-map.md) · [Runnable starter](docs/init.md)

### Workflow

```mermaid
flowchart LR
    Bind["Bind the case to a test command"] --> Baseline["Run the baseline"]
    Baseline -->|Passes| Mutation["Run the declared mutation in a separate copy"]
    Baseline -->|Fails| Blocked["Block the run"]
    Mutation -->|Test detects the change| Detected["Record detected-regression"]
    Mutation -->|Test still passes| FalseGreen["Block false-green-test"]
```

## [0.14.0]

### Feature map

- **Feature map.** Use `caac map` to render a contract and selected execution receipts and acceptance gates. Choose offline HTML, Markdown with Mermaid, or `caac-feature-map-v1` JSON. [Feature map guide](docs/feature-map.md)
- **Five-minute onboarding.** Use `caac init` to create `CONTRACT.md` and `caac-evidence.example.json` in one command. Add `--ci` to include a GitHub Actions workflow. The draft starts with one open decision. [Init guide](docs/init.md)
- **GitHub Pages.** Read the quickstart on the project homepage and inspect the feature map from the recorded BATCH-006 run. [Project homepage](https://lazy9sascha.github.io/contract-as-a-code/) · [Batch feature map](https://lazy9sascha.github.io/contract-as-a-code/feature-map.html)

### Workflow

```mermaid
flowchart LR
    Init["Create a starter contract"] --> Lint["Lint the draft and resolve the open decision"]
    Lint --> Evidence["Run the bound case"]
    Evidence --> Map["Render the contract with selected receipts and gates"]
```

## [0.13.0]

### Feature map

- **Local MCP verification.** Use `caac_evidence_check`, `caac_gate_check`, and `caac_admit_check` alongside `caac_lint`. The three new read-only tools return the same decisions as the CLI, including stale evidence and blocked admission. [MCP guide](docs/skill-workflows.md#local-mcp-review)
- **Trusted execution.** Use `caac admit exec` to run a trusted command only after recording admission. Child exit code zero records `completed`. A nonzero exit, signal, or process error records `uncertain`. The shared journal blocks repeated execution for the same action ID. [Admission and recovery](docs/admission.md#run-a-trusted-command)
- **CAAC-27.** Pin the three CI jobs to Rust 1.100.1 with rustfmt and Clippy.

### Workflow

```mermaid
flowchart LR
    Verify["Inspect verification results over local MCP"] --> Admit["Check and record admission"]
    Admit --> Execute["Start the trusted command"]
    Execute -->|Exit 0| Complete["Record completed"]
    Execute -->|Failure| Reconcile["Record uncertain for reconciliation"]
```

## [0.12.0]

### Feature map

- **CAAC-14.** Use `caac gate check` to check syntax and binding, independent review, current execution evidence, and owner acceptance for an exact contract revision. Store the approval and receipt outside the source snapshot. [Acceptance gate](docs/acceptance-gate.md)
- **CAAC-15.** Use `caac admit check` to inspect an action, `caac admit enter` to record admission before its effect, and `caac admit journal` to record recovery. The owner manifest defines the paths and scope. Requests cannot assign their own permissions or expand a delegation. A shared journal admits only one caller per action ID and blocks retries while the effect is uncertain. [Admission and recovery](docs/admission.md)
- **CAAC-35.** Use the shared `clap` parser in `collect`, `review-packet`, `review-findings`, and evidence-backed `candidate apply`. Both `--flag value` and `--flag=value` work. The same inputs produced matching artifact bytes before and after the change.

### Compatibility

- Add `allowed_targets` and `accepted_scope` to the owner manifest's `acceptance` block. Remove those fields from admission requests.

### Workflow

```mermaid
flowchart LR
    Review["Collect and review evidence"] --> Gate["Check exact revision acceptance"]
    Gate --> Enter["Check owner policy and record admission"]
    Enter --> Recover["Confirm or reconcile the effect"]
```

## [0.11.0]

- Check clause references, case bindings, and compact layouts with `caac lint`. Use `caac mcp` to lint supplied Markdown through a local MCP connection.
- Use `review-check` to check a saved case and its artifact hashes. Record observed results with `evidence` and block receipts from counting as current when their inputs change.
- Replay continuation after an item error (`BATCH-006`) and negative integer division (`DIV-002`). Check the PigeonMQ resend case against a pinned source revision and detect the loss of the original message in a regression run.
- Inventory a complete Git tree and report changed paths without declared clause links. Use the shared CLI usage in help and argument errors. List `sync` once and include `compare-observations` in both outputs.

On 2026-11-30, local verification passed 342 Rust tests and 10 batch replay checks. Remote CI passed `check`, `contract-impact`, and `pigeonmq-contract` for the merged feature set. Exact revision approval and general dependency tracing remain follow-up work. [Verification scope](docs/ROADMAP.md#0110-execution-evidence) · [CI run](https://github.com/lazy9sascha/contract-as-a-code/actions/runs/46327347316)

## [0.10.1]

- Tag the checked commit only after its version and release checks pass. Keep staged and untracked files intact when release checks fail.
- Correct the draft-sizing instructions and release status. Add a public replay for a pinned itoa formatting example.
- Keep candidate fixture hashes stable when Git converts line endings on checkout.

## [0.10.0]

- Create a typed contract draft from structured answers with `caac candidate apply`. Verify the generated review, trace clause and case references, and revise a draft while retaining its provenance.
- Render XS through XL drafts, including typed expression cases in XS and flat S, and write each XL module to its own review file.
- Collect source observations at pinned revisions and keep unresolved requirements visible for review.

## [0.9.1] - 2026-11-13

### Fixed
- Reject unsupported or unsafe pattern bindings rather than generating misleading output.
- Preserve complete schema data in verified generated artifacts; reject altered metadata, lossy Markdown admission, ambiguous merges and malformed signatures.
- Protect existing files and aliases during artifact publication and sync.
- Preserve interview checkpoints and contract clauses, recheck answers immediately, and share checker decisions with the harness.
- Parse Markdown structure with Comrak to distinguish code, comments, headings and normative text.

### Compatibility
- Rust library callers must handle `Result<String, String>` from `generate_rust_trait` and `generate_markdown`, and `Result<ContractSchema, String>` from `merge_schemas`. This is a source-incompatible API correction despite the patch version.
- Unsupported inputs that previously produced partial output now fail explicitly. Generated-artifact recovery requires matching metadata and content.

### Scope
- This patch contains bounded integrity repairs, not source-intake baselines, candidate authoring/interviews, revision manifests or legal-style rendering. Those features remain on the separate 0.10 development line.
- Syntax checks and regression tests do not establish semantic completion, executed contract evidence or owner acceptance. Existing authoring-role and review-gate gaps remain open.

## [0.9.0] - 2026-11-13

### Added
- `caac pattern list`: list available prepared patterns by family.
- `caac pattern gen <ID> --output <file>`: generate Rust code from a pattern template.
- `src/patterns.rs`: 5 prepared patterns (FLOW-SEQUENCE, VAL-LITERAL, FLOW-BRANCH, FAIL-RETRY, STATE-MACHINE).
- TOOL-066 through TOOL-068: pattern rules.

### Changed
- Version bumped from 0.8.0 to 0.9.0.

## [0.8.0] - 2026-11-13

### Added
- `caac run` command: contract completion loop (check → interview → repair → re-check).
- `--max-iterations` and `--source` flags for the harness.
- `src/harness.rs`: upper controller combining check, interview, and watch.
- TOOL-061 through TOOL-064: harness rules.

### Changed
- Version bumped from 0.7.0 to 0.8.0.

## [0.7.0] - 2026-11-13

### Added
- `caac interview --suggest [--source FILE]`: heuristic suggestions for open decisions.
- `src/suggest.rs`: keyword-based suggestion engine reading source code.
- TOOL-057 through TOOL-060: suggest rules.

### Changed
- Version bumped from 0.6.0 to 0.7.0.

## [0.6.0] - 2026-11-12

### Added
- `caac extract <source.rs> --output <schema.json>`: extract contract schema from Rust source.
- `caac parse` improvements: round-trip with `caac md` verified.
- Bidirectional conversion: schema ↔ Markdown ↔ Rust trait.
- TOOL-051 through TOOL-056: parse and extract rules.

### Changed
- Version bumped from 0.5.0 to 0.6.0.

### Known limitations
- Cases and terms are contract-only; not recoverable from code extraction.
- Type mapping between contract and Rust types is basic.

## [0.5.0] - 2026-11-12

### Added
- Contract schema (JSON) as machine-readable contract format.
- `caac gen <schema.json> --output <file.rs>`: generate Rust trait from schema.
- `caac md <schema.json> --output <file.md>`: generate Markdown contract from schema.
- Multi-file input support for gen and md (modular contracts).
- TOOL-045 through TOOL-050: schema, gen, and md rules.

### Changed
- Version bumped from 0.4.0 to 0.5.0.

## [0.4.0] - 2026-11-12

### Added
- `caac interview` command: walk through open decisions, prompt owner for answers,
  record as `DECISION:` lines, save state for resumption.
- `caac resume` command: continue a previous interview.
- `--auto` flag for non-interactive mode.
- TOOL-039 through TOOL-044: interview/resume rules.

### Changed
- Version bumped from 0.3.0 to 0.4.0.

## [0.3.0] - 2026-11-12

### Added
- `caac watch` command: repair loop that re-runs syntax checks on file changes.
- `--interval` flag for watch polling (default 2 seconds).

### Changed
- Version bumped from 0.2.0 to 0.3.0.

## [0.2.0] - 2026-11-12

### Added
- Community documentation: CONTRIBUTING.md, CODE_OF_CONDUCT.md, SECURITY.md,
  SUPPORT.md, GOVERNANCE.md, LICENSE.
- Git hooks for pre-commit checks and commit message validation.
- Release script (`scripts/release.sh`).
- CAAC-style contract for PigeonMQ common-queue.md (Q-001 through Q-082).
- T15 task for public release preparation.

### Changed
- Version bumped from 0.1.0-dev to 0.2.0.
- Pattern library expanded (control, values, state, abstraction, expressions,
  concurrency, failure, functions, effects, organization).
- Concept document revised with CONCEPT-001 through CONCEPT-020.
- Task lifecycle expanded (LIFE-001 through LIFE-079).

### Fixed
- (none yet)

## [0.1.0-dev] - 2026-11-11

### Added
- Initial prototype: author, batch, checker, CLI.
- Batch division example contract and Rust implementation.
- Method contract (CONTRACT.md) with CAAC-001 through CAAC-039.
- Tooling contract with TOOL-001 through TOOL-033.
- Task system with T01 through T14.
- Pattern library (provisional).
