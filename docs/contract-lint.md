# Contract lint

Run `cargo run --locked -- lint --json CONTRACT.md` from the CAAC checkout.
Provide the Markdown contract paths you want to check. Clause IDs resolve across
the selected files. [JSON reference](contract-lint.json)

## Feature map

| Feature | Checks |
| --- | --- |
| Declared syntax | Clause shape, duplicate IDs, and unresolved references. |
| Case table | A case section with a table headed `Case`, `Input`, `Expected result`, and `Clauses`. |
| Case binding | Each row has four nonempty cells. Each comma-separated clause ID exists in the selected files. |
| Compact layout | Keep at most one title and flat topic headings. Report nested headings, numbered groups, and nested ordered lists by line. |

Name the section `Contract cases`, `Acceptance cases`, or `Cases`. Put the
header, divider, and rows on consecutive lines. List each clause ID with or
without a leading `@`. Escape a literal pipe in a cell as `\|`.

`caac parse` accepts the same case section names and stores clause IDs without
`@`. It retains visible scope text and notes after a case table in the schema
description. Leave a blank line before the notes.

## Compact contracts

`caac scratch` and `caac md` start with a compact layout. A `Layout: compact.` line before the first section activates the layout check in ordinary lint. To require it in CI, set the profile explicitly.

```sh
caac lint --profile compact CONTRACT.md
```

Use a title and second-level headings such as `## Sending` and `## Cases`. Keep stable clause IDs. Numbered groups such as `## Article 1` and `## 제1조` belong in a structured document. Use `caac lint --profile structured CONTRACT.md` for that document's syntax, cases, and references.

For a typed candidate, read the short Markdown view with `caac candidate view --candidate candidate.json --provenance provenance.json --review review.md`. The command verifies the bundle before showing its content. Use the bundle for exact layout, structured data, and revision bindings.

## Flowchart

```mermaid
flowchart LR
    files["Read selected Markdown contracts"] --> syntax["Check declared syntax"]
    syntax --> cases["Check case tables and clause bindings"]
    cases --> layout["Check a selected compact layout"]
    layout --> report["Report findings by file and line"]
```

Exit code 0 means the selected checks passed. Exit code 1 means the checks
found defects. Exit code 2 means an argument or input error. The JSON report
keeps semantic review pending. Case coverage, the meaning of expected results,
and execution evidence require their own review.
