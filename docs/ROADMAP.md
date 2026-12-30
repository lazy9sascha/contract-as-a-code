---
title: "CAAC roadmap"
doc_type: "guide"
audience: "contributors"
status: "maintained"
publication: "review-required"
---

# CAAC roadmap

**1.0.0 goal.** Compile a reviewed contract, compare implementations and replay the evidence from a clean checkout.

| Version | What the user gets | Status |
| --- | --- | --- |
| [0.10.0 Contract drafts](#0100-contract-drafts) | A project becomes a reviewable contract with sources and open questions. | Verified scope complete |
| [0.11.0 Execution evidence](#0110-execution-evidence) | Check declared case bindings, run selected cases, and report whether their results still apply. | [Released](https://github.com/lazy9sascha/contract-as-a-code/releases/tag/v0.11.0) |
| [0.12.0 Revision-bound acceptance and admission](#0120-revision-bound-acceptance-gate) | Check exact revision acceptance and record admission against owner-approved paths and scope. | [Released](https://github.com/lazy9sascha/contract-as-a-code/releases/tag/v0.12.0) |
| [0.13.0 Local verification and trusted execution](#0130-local-verification-and-trusted-execution) | Inspect evidence, acceptance, and admission through local MCP. Run a trusted command after admission and record its outcome. | [Released](https://github.com/lazy9sascha/contract-as-a-code/releases/tag/v0.13.0) |
| [0.14.0 Visual feature map and onboarding](#0140-visual-feature-map-and-onboarding) | Read contract status in HTML, Markdown, or JSON. Start a contract with `caac init`. | [Released](https://github.com/lazy9sascha/contract-as-a-code/releases/tag/v0.14.0) |
| [0.15.0 Multilanguage evidence and isolated verification](#0150-multilanguage-evidence-and-isolated-verification) | Run test commands across languages. Replay from a clean checkout with an isolated environment and detect tests that still pass after a controlled change. | [Released](https://github.com/lazy9sascha/contract-as-a-code/releases/tag/v0.15.0) |
| [0.16.0 Contract impact and release binaries](#0160-contract-impact-and-release-binaries) | Verify a case from an existing Python project, inspect the results and find cases affected by a Git change. | Verified scope complete · [v0.16.0](https://github.com/lazy9sascha/contract-as-a-code/releases/tag/v0.16.0) |
| [0.17.0 Contract language and compiler](#0170-contract-language-and-compiler) | Write controlled English and inspect the pseudocode for each supported clause. | Planned |
| [0.18.0 AI implementation and independent review](#0180-ai-implementation-and-independent-review) | Compare two implementations against the same contract and independent tests. | Planned |
| [0.19.0 Formal verification](#0190-formal-verification) | See which clauses have a proof, what the proof covers, and which inputs can break the rule. | Planned |
| [0.20.0 Incremental regeneration and verification](#0200-incremental-regeneration-and-verification) | See what a change invalidates and regenerate the affected outputs. | Planned |
| [1.0.0 Core CLI and clean checkout replay](#100-core-cli-and-clean-checkout-replay) | Compile a reviewed contract, compare implementations and replay the evidence from a clean checkout. | Target |

[Backlog by milestone](#backlog) · [Machine-readable milestones](ROADMAP.json)

## 0.10.0 Contract drafts

Given a project and scope, the authoring assistant produces `candidate.json`, a readable `review.md` and a record of the inputs and decisions. The owner reviews the proposed obligations. [Authoring guide](candidate-authoring.md)

- **G1–G3.** Collect source and existing contracts at exact revisions. Record missing roots, coverage gaps, suspected mismatches and unknowns. A scoped search and an owner's report of absence remain distinct. [Collection guide](contract-collection.md)
- **G4–G5.** Use the project's dependencies and responsibilities to propose one contract or a split, and explain the XS–XL size choice. For APIs, identify which common clauses apply to each route. [Scan-to-draft procedure](scan-to-draft.md)
- **G6–G7.** Render the selected hierarchy, referenced tables and forms, and sentence-level exceptions. Preserve clause IDs, references, cases and open questions when a clause moves or a contract splits.

**Working today.** Selected real projects produced S and M drafts. The function and expression fixtures round-trip between XS and flat S with identical candidate and review bytes on restoration. M and L render optional upper levels in one review. XL permits the L hierarchy inside each module file. S through XL support subitem placements. Candidates can show typed attachments and trace exceptions to an explicit sentence part. [Project exercises](../reports/scan-to-draft-validation.md) · [Typed expression](candidate-authoring.md#typed-expression-example) · [Hierarchy](candidate-authoring.md#m-l-and-nested-xl-hierarchy) · [Attachments and sentence parts](candidate-authoring.md#attachments-and-sentence-parts)

**Done when** an independent reviewer can reproduce a draft from a pinned project, and the XS–XL fixtures preserve its meaning and reject broken references and lossy splits.

**2026-11-24 milestone audit · partially satisfied.** Hermes reported 316 passing tests, bounded pinned-project runs for itoa and itsdangerous, and lossless Echo S → XS → S and shared retry M → XL → M round trips. The exercised broken references and lossy placements failed before publication. A subsequent independent replay reproduced a pending M draft for a pinned Redis GET and optionless SET scope spanning command dispatch, string handling and storage. Source review confirmed the corrected readback and transaction boundaries. Redis behavior remains unexecuted. A corrected function fixture subsequently passed independent source review and CLI replay through XS, S, M, L, XL, a module move and restoration to XS. Its original clause and open decision were preserved, all six negative controls were rejected, and the full suite passed 317 tests. The owner selected typed expression-only XS for 0.10.0 under CAAC-03. Grok verified the schema and Hermes reproduced the CLI results. The expression package survived an XS → flat S → XS round trip with identical candidate and review bytes. All 324 tests passed. The wider CAAC-16 evidence criteria remain open. On November 24 the owner approved the reviewed hierarchy and numbering rules in method revision 0.1.4 (SHA-256 `7d3a29551daaed3d73460900711571f716b8a03b2fa72cf452112966395b7108`) and adopted `caac candidate apply` as the official typed draft entry point. CAAC-31, CAAC-04 and CAAC-33 track shared-obligation rules, attachment policy and language profiles. CAAC-02 and CAAC-09 track further completeness and reference-validation expectations.

### Closure review

The historical itoa, itsdangerous and Redis draft inputs are retained outside the public tag. The [public itoa replay](../examples/candidate/itoa/README.md) supplies fresh inputs, a source pin and expected output hashes for one formatting clause.

On 2026-11-25 the owner approved 0.10.0 for independently reproducible draft generation, meaning-preserving XS–XL resizing and rejection of broken references and lossy splits. The tickets below remain open for the broader requirements.

CAAC-07 is closed. The owner adopted `caac candidate apply` as the typed entry point. On November 24, 47 focused tests passed. Direct apply and verify succeeded at each size from XS through XL. The complete semantic object and reference bindings survived each change of size. Five invalid inputs exited 2 before writing output.

CAAC-01 distinguishes the scope of the product from the acceptance of a generated contract. Echo, shared-retry, Redis and the expression example retain pending authority. They can serve as draft-generation fixtures in this state. Using one as an implementation target requires acceptance of its exact revision.

| Open work | Verified scope and remaining decision |
| --- | --- |
| CAAC-02 and CAAC-16 | The Echo fixture preserved its declared content across all sizes. Separately typed evidence requirements and checks against an external inventory of mandatory obligations are open. |
| CAAC-09 | The tested packages reject broken, duplicate and wrong-type references. Authorization, stale target revisions, ambiguous namespaces and forbidden cycles remain open for the wider resolver. |
| CAAC-04 and CAAC-31 | The CLI carries typed attachments, sentence exceptions and shared clause references. Adoption of the attachment policy and the shared-obligation rules remains open. |
| CAAC-17 | Independent reviewers reproduced the corrected Redis draft. It covers direct execution outside MULTI and retains open integer and pointer assumptions. |

The owner approved the reviewed hierarchy and numbering in method revision 0.1.4. Hermes verified that subsequent edits updated the implementation status and review record. The normative clauses and mapped cases match the approved revision. Expression exceptions remain outside the reviewed XS declaration feature. Runtime execution and evidence freshness are scheduled for 0.11.0.

## 0.11.0 Execution evidence

Contract lint checks declared clauses and case bindings. The execution runner records the expected and observed results for a bound case. A reviewer can trace a result to the clause and compare the receipt with the current checkout. [Execution evidence guide](execution-evidence.md)

When two readings of a clause predict different results, retain the smallest input that distinguishes them. The intended outcome stays open until resolved. Once resolved, the same input becomes a regression case. A syntax pass alone leaves semantic review pending.

### Verified scope

On 2026-11-30, 342 Rust tests and 10 batch replay checks passed locally. The remote `check`, `contract-impact`, and `pigeonmq-contract` jobs passed for the merged feature set. The table records the execution checks for CAAC-40. [CI run and execution receipts](https://github.com/lazy9sascha/contract-as-a-code/actions/runs/46327347316)

| Check | Verified result |
| --- | --- |
| `BATCH-006` | The batch continues after a zero divisor. A change to the bound contract, code, or test makes a past result stale. A test that finishes after a source edit cannot report a current pass. |
| `DIV-002` | The case expects `-3` for `-7 ÷ 2`. The replay detects a regression to `-4`. |
| PigeonMQ | A pinned conflicting resend returns `Conflict` and leaves the original message available. The regression replay detects the missing message. |
| `contract-impact` | CI checks the saved `BATCH-006` review and replays the case. The report shows affected bound paths, changed verification inputs, and evidence freshness. |

[Batch contract](../examples/batch-division.md) · [Rust tests](../tests/batch.rs) · [PigeonMQ replay](../examples/pigeonmq-conflict.md) · [CI and local review workflow](skill-workflows.md#recheck-in-ci)

Candidate traces cover declared relationships and document locations. The Cargo workflow binds a clause to an existing integration test. The [observation comparator](observation-comparison.md) identifies fixed and regressed cases in supplied observations.

Project-level review covers public and internal code. The [source scope check](source-scope.md) inventories the exact Git tree and reports changed paths without declared clause links. Reviewers still check each link for applicability and identify uncovered duties.

### Follow-up

- Apply the [0.12.0 acceptance and admission checks](#0120-revision-bound-acceptance-gate) to a reviewed case.
- Trace general dependencies beyond the files covered by a selected binding under CAAC-13 and CAAC-32.

## 0.12.0 Revision-bound acceptance gate

The verified 0.12.0 scope covers one contract revision, one bound case, and one action ID per admission.

| Feature | Verified result |
| --- | --- |
| CAAC-14 · Acceptance | Four independent checks bind the review, receipt, and approval to the selected revision. Editing an external approval keeps evidence current. Editing one byte of a captured input makes it stale. [Acceptance guide](acceptance-gate.md) |
| CAAC-15 · Admission | The owner manifest supplies allowed paths and scope. Requests cannot add permissions or expand delegation. Two concurrent entries for the same action ID produce one admission and one effect in the test. Uncertain effects block retry until reconciliation. [Admission guide](admission.md) |
| CAAC-35 · CLI selection | Four commands share one parser. The before and after replays matched all 14 artifacts across the root and crawk workflow and the root-assessment workflow. |

### Acceptance checks

| Check | Required result |
| --- | --- |
| Syntax and binding | The current contract matches the selected revision and declares the case. |
| Semantic review | A reviewer distinct from the author accepted that revision and has no open findings. |
| Execution evidence | The receipt matches the case and records a current pass. |
| Owner acceptance | The owner accepted that revision and selected that receipt. |

```mermaid
flowchart LR
    Revision["Select the revision and case"] --> Checks["Run four independent checks"]
    Checks -->|Blocked| Stop["Report findings"]
    Checks -->|Passed| Policy["Check the owner's paths and scope"]
    Policy --> Enter["Record admission under lock"]
    Enter --> Recovery["Confirm or reconcile the effect"]
```

## 0.13.0 Local verification and trusted execution

| Feature | Verified result |
| --- | --- |
| Local MCP verification | Three read-only checks and the existing lint tool are available. The BATCH-006 replay verified CLI parity, stale and blocked decisions, input errors, and journal preservation. [MCP guide](skill-workflows.md#local-mcp-review) |
| `caac admit exec` | Admission is recorded before command launch. The runner records completion or uncertainty. Tests verified zero effects for denied requests and one effect for two concurrent invocations. [Admission guide](admission.md#run-a-trusted-command) |
| CAAC-27 · CI toolchain | Complete. The three CI jobs used pinned Rust 1.100.1 with rustfmt and Clippy. [Toolchain pin CI](https://github.com/lazy9sascha/contract-as-a-code/actions/runs/46526631637) |

```mermaid
flowchart LR
    Inspect["Inspect evidence, acceptance, and admission"] --> Runner["Check the trusted execution request"]
    Runner --> Journal["Record admission before command launch"]
    Journal --> Execute["Run the trusted command"]
    Execute -->|Exit 0| Complete["Record completed"]
    Execute -->|Failure| Reconcile["Record uncertain for reconciliation"]
```

## 0.14.0 Visual feature map and onboarding

| Feature | Verified result |
| --- | --- |
| `caac map` | Render the same contract and selected verification records as offline HTML, Markdown with Mermaid, and JSON. The BATCH-006 test checks that all three formats show stale evidence after a one-byte source edit. [Feature map guide](feature-map.md) |
| `caac init` | Create a draft, a matching Cargo evidence binding, and an optional CI workflow. The new draft has one open decision. Removing the decision makes lint pass. [Init guide](init.md) |
| GitHub Pages | The homepage and BATCH-006 feature map returned HTTP 200. The published map shows one current pass and 18 unverified clauses for the captured checkout. [Project homepage](https://lazy9sascha.github.io/contract-as-a-code/) |

## 0.15.0 Multilanguage evidence and isolated verification

| Feature | Scope |
| --- | --- |
| Command adapter | Complete. The Python test verifies receipt freshness, observation comparison, gate checks, and the feature map. [Command adapter](execution-evidence.md#run-an-existing-test-command) |
| Isolated execution and replay | Use `--zero-trust` to require a clean checkout, isolate the test environment, and replay a recorded pass. [Isolated verification](execution-evidence.md#verify-from-a-clean-checkout) |
| Negative control | Complete. Run the declared change in a separate snapshot and block `false-green-test` when the test still passes. [Negative controls](execution-evidence.md#check-that-a-test-detects-a-regression) |
| Evidence reporting and starter | Complete. Reports distinguish receipt checks from replays. The map counts verified cases, and the Python starter runs from a clean checkout. |

## 0.16.0 Contract impact and release binaries

| Feature | Scope |
| --- | --- |
| Demo | `caac demo` shows how a passing test can miss a broken echo function and how a second input catches it. [Quickstart](quickstart.md) |
| Existing Python projects | `caac init --from-project` drafts a contract and binding for a tracked pytest file. Review the command, resolve the open decision and commit both files. [Init guide](init.md) |
| Case verification | `caac verify` runs and replays one trusted case from a clean checkout. It saves an HTML map on success. CAAC mutates a separate copy only when the binding declares a negative control. [Verify one case](quickstart.md#verify-one-case) |
| Pytest negative controls | The generated pytest binding requires a failing test call in the selected file to detect a regression. Collection errors, setup errors and skips alone do not qualify. |
| Feature map | Compare expected and observed values. For a negative control, inspect the verdict, changed file and any recorded result from the mutated copy. [Read the map](feature-map.md#trace-a-pass) |
| Contract impact | `caac impact` reports direct and snapshot impact for selected evidence bindings. Tests verify working-tree and commit-pair comparisons and check that `caac_impact` returns the same report. [Contract impact guide](impact.md) |
| Root help | `caac --help` lists core commands. `caac --help-all` includes authoring, collection, and legacy commands. |
| Evidence integrity | Tests reject mismatched receipts and interrupted negative controls. They compare large JSON integers exactly and run shared batch fixtures offline with the project's dependency pin. [Changes](../CHANGELOG.md#0160) |
| Release binaries | The release workflow builds and smoke-tests archives for Apple Silicon macOS and x86-64 Linux with glibc. [Install a release binary](quickstart.md#download-a-prebuilt-binary) |

After publishing the release, verify that the tag workflow attaches both tarballs and `SHA256SUMS.txt`. [Release workflow](../.github/workflows/release-binaries.yml)

## 0.17.0 Contract language and compiler

| Feature | Planned scope |
| --- | --- |
| Controlled English | Apply [STE100 writing principles](concept.md#three-foundations). Draft the [CAAC grammar](design/controlled-english.md) for actors, typed terms, conditions, results and rejection rules. |
| Contract model | Treat Markdown edits as proposed changes to the [canonical schema](design/contract-model.md#d03-canonical-schema-and-derived-documents). Show the author each change before adoption. |
| Compiler | Parse supported clauses into a typed intermediate representation (IR). Generate pseudocode, test specifications and proof obligations from the same IR. Preserve clause IDs and revisions in each output. |
| Diagnostics | Identify ambiguous terms, missing bindings and unsupported patterns at the source clause. Block generation for affected operations until the author resolves the issue. |

**Done when** a reviewer can complete these checks.

1. Compile the same contract twice with the same compiler and settings, without an AI model. Require byte-identical pseudocode, test specifications and proof obligations.
2. Trace each output for INC-001 to the rule that successor returns the input plus one for bytes 0 through 254.
3. Remove the input type or leave a required decision open. Verify that the compiler identifies the clause and emits no implementation instructions for it.

## 0.18.0 AI implementation and independent review

| Feature | Planned scope |
| --- | --- |
| Builders | Give two AI agents the same reviewed pseudocode, target language and bindings. Each agent writes a separate candidate without seeing the other implementation. |
| Test author | Generate tests from the contract and test specifications without reading either candidate. Keep the expected results fixed during comparison. |
| Reviewer | Run both candidates against the same cases. Report differences by clause ID and retain the smallest known input that distinguishes them. |

**Done when** a reviewer can complete these checks.

1. Run two builders in isolated workspaces. Give the test author only the reviewed contract and test specifications. Verify that both candidates use identical tests and expected results.
2. For INC-001, compare a correct implementation with a control that always returns 42. Both pass at 41. Only the correct implementation passes at 0.
3. When a disagreement depends on an unresolved decision, return it to the owner. Keep candidate selection and owner acceptance separate.

## 0.19.0 Formal verification

An adapter connects CAAC to a verifier. It prepares the input, runs the verifier and records the result for one clause.

| Feature | Planned scope |
| --- | --- |
| Clause review | Review the formal statement from the IR against its clause, input range, assumptions and expected result. |
| Z3 adapter | Check that the assumptions admit the full declared input range. Ask Z3 for an input that violates the rule. This check covers only the supplied model. |
| Rattle adapter | Check the theorem for a specific function. Record the imported contracts and the exact source revision. Verify the executable separately. |
| Evidence | Record the verifier version, options and input hashes. Show proof scope and freshness separately from test counts and owner acceptance. |
| Inconclusive results | Distinguish an unknown result, a timeout, an unsupported rule and a tool error. None establishes a proof or a counterexample. |

**Done when** a reviewer can complete these checks.

1. For INC-001, use Z3 to prove the model returns x + 1 for each byte from 0 through 254. Use Rattle to check the function theorem under its imported contracts.
2. Change only the function to return 42. Require Rattle to reject the postcondition. Keep the proof of the unchanged model separate.
3. Change the model to return 42 and require a counterexample from Z3. Replay the changed function at 41 and 0. The test at 41 passes, but 0 returns 42 instead of 1.
4. Restrict the constant model to x = 41. Reject any claim that this proof covers the full range from 0 through 254.
5. Force a timeout. Verify that the report records an inconclusive result and claims no proof or counterexample.
6. Replay from a clean checkout. Mark each proof stale if its clause, assumptions, bound inputs, verifier or options change.

## 0.20.0 Incremental regeneration and verification

| Feature | Planned scope |
| --- | --- |
| Impact | Trace each change through clause IDs, shared types, dependencies and generated files. Report unknown dependencies and require a wider check when necessary. |
| Regeneration | Preview changes to affected artifacts. Preserve manual edits and require review when a proposed edit conflicts with them. |
| Freshness | Bind tests, proofs and approvals to their exact inputs. Recheck each affected result before reporting a current pass. |

**Done when** a reviewer can complete these checks.

1. Change a shared type. Regenerate both dependent operations and keep an unrelated operation byte-identical.
2. Start a check, edit a bound input and finish the old check. Confirm that its pass stays stale. Replay the new revision before reporting success.
3. Edit a generated file by hand. Confirm that regeneration reports a conflict and preserves the edit until review.

## 1.0.0 Core CLI and clean checkout replay

| Feature | Planned scope |
| --- | --- |
| Core CLI | Streamline authoring, compilation, inspection, verification and admission. |
| Clean checkout replay | Reproduce contracts and evidence for real projects in multiple languages from pinned checkouts. |
| Evidence review | Show runtime results, proof scope, unsupported claims and owner decisions separately for each clause. |

**Done when** a reviewer can complete these checks.

1. Replay a pinned project in each of two languages. Trace every generated artifact to its contract revision and reproduce the recorded checks.
2. Block admission on a failed required test or a verified counterexample. Repeat after a contract change with missing, stale or inconclusive required evidence. Each case must block admission.

Integrate `caac admit exec` into a trusted service that selects and protects the manifest, checkout, receipt, and shared journal.

### Milestone workflow

```mermaid
flowchart TD
    Map["0.14 · Map and initialize a contract"] --> Evidence["0.15 · Replay in multiple languages"]
    Evidence --> Isolation["0.15 · Isolate execution and replay"]
    Isolation --> Control["0.15 · Run a negative control"]
    Control --> Verify["0.16 · Verify a case from a Python project"]
    Verify --> Results["0.16 · Inspect the case and any negative control"]
    Results --> Impact["0.16 · Find cases affected by a Git change"]
    Impact --> Compile["0.17 · Compile reviewed clauses"]
    Compile --> Design["0.17 · Generate pseudocode"]
    Compile --> Specs["0.17 · Generate test specifications"]
    Compile --> Goals["0.17 · Generate proof obligations"]
    Design --> Build["0.18 · Build two candidates"]
    Specs --> Tests["0.18 · Write independent tests"]
    Build --> Compare["0.18 · Compare candidates"]
    Tests --> Compare
    Goals --> Proof["0.19 · Check model and function"]
    Compare --> Proof
    Proof --> Refresh["0.20 · Regenerate and recheck changes"]
    Refresh --> Replay["1.0 · Replay real projects from clean checkouts"]
```

## Backlog

Ticket IDs refer to files in `.dev/tickets/` in a development checkout. Assign individual items to a release during planning. Before writing general-purpose tooling, try a maintained library on a passing case and a failing case.

### Draft-generation follow-up

| Deliverable | Tickets |
| --- | --- |
| Extend the verified resize fixtures to cover separately typed evidence requirements and an external inventory of mandatory obligations. | CAAC-02, CAAC-16 |
| Review the experimental attachment and sentence-part semantics before adoption. | CAAC-04, CAAC-05, CAAC-06, CAAC-09, CAAC-16, CAAC-32 |
| Declare which source languages each analyzer supports. Turn gaps into review questions and identify who owns each shared obligation. | CAAC-10, CAAC-11, CAAC-31, CAAC-33 |
| Turn resolved decisions into a draft, carry reviewed edits back to the schema and independently check the workflow on public projects. | CAAC-01, CAAC-08, CAAC-12, CAAC-17 |

### Awaiting version assignment

| Item | Observable result | Tickets |
| --- | --- | --- |
| Audit and product claims | Complete the blocked user-role review. Test scaffold limits, link capability claims to results and rerun affected checks after a fix. | CAAC-23, CAAC-28, CAAC-29, CAAC-30 |
| Output recovery | Define what concurrent writers can replace and recover when only part of a multi-file write succeeds. | CAAC-24, CAAC-25 |
| Release tooling | Stage only selected files. | CAAC-26 |
| CooCoo pilot | After PigeonMQ validation, evaluate one integration against agreed success and failure criteria. Its role in 1.0.0 remains open. | Open proposal |
| Skill and MCP workflow | Local MCP lint shares the CLI checker. Extend MCP review to candidate verification and clause tracing. | [Local MCP workflow and checks](skill-workflows.md#local-mcp-review) |
| Coop knowledge base | Resolve an exact contract revision and flag stale or inaccessible copies. | Open proposal |
| Skill distribution | Package the CAAC authoring skill for installation after the core workflow is validated. | Deferred |

**1.0.0 release check.** Independently replay the supported workflow from a clean checkout, including installation, recovery and concurrent writes. Resolve required findings, obtain owner acceptance, check outgoing history for private material and run CI on the release commit.
