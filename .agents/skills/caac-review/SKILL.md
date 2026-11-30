---
name: caac-review
description: Review a CAAC contract draft or candidate package. Use to check project scope, existing promises, clause meaning, acceptance cases, and execution evidence before owner review.
---

# Review a CAAC contract

Review the exact draft the user supplied. Return a disposition, cited findings, and decisions the owner must make. Keep review read-only unless the user asks for edits.

## Establish scope and authority

- Record the requested scope, draft revision, and source revision. Hash the reviewed files when they include local edits.
- Confirm which documents and attachments the user supplied. Declare the scope as partial when known material is missing, or unknown when you cannot establish the boundary. The MCP result echoes this declaration.
- Look for existing contract documents in the project. Read the README and architecture notes for pointers. `caac discover --directory PROJECT --depth 1` can list Markdown paths when the CLI is available.
- Identify the source of each existing promise. Record unresolved document authority as an owner decision. A filename or discovery result does not assign authority.
- Map affected promises to draft clauses, exclusions the user chose, or open decisions. For a project contract, identify the public behavior missing from a component-only draft. For a component contract, identify the parent promises it supports.
- When the owner supplies an approved obligation list, compare it with the reviewed material. Record missing or partial coverage within that scope. Record coverage as unassessed when the list or scope is unknown.
- If the user wants a new draft or approved changes, use the [CAAC authoring skill](../caac/SKILL.md).

## Check artifacts and meaning

1. For handwritten Markdown, send the selected documents and declared scope to [`caac_lint` through MCP](../../../docs/skill-workflows.md#local-mcp-review) when available. Otherwise run [`caac lint --json CONTRACT.md`](../../../docs/contract-lint.md) on the same selection. For a generated package, start with [`caac candidate view`](../../../docs/contract-lint.md#compact-contracts) for a short Markdown view of the verified bundle. Use `caac candidate verify --candidate candidate.json --review review.md --provenance provenance.json --trace ID` for exact clause locations. Use the [candidate authoring guide](../../../docs/candidate-authoring.md) for package layouts and options. Report unavailable checks.
2. Read the human-facing draft and intermediate artifacts before opening the source. Restate the actor, operation, preconditions, observable results, and open decisions from those files alone. Flag a promise a reader can recover only from code.
3. Map each material promise to the case, the relevant mock or pseudocode step, and the exact code and test assertions. Ask whether the case would fail if that promise broke. Check both success and failure for atomic effects. Check returned flags and stored effects when both are promised. Keep extra assertions and implementation observations separate from requirements.
4. For a handwritten Markdown case with a settled expectation, [record that case and its reviewed artifacts](../../../docs/skill-workflows.md#check-a-reviewed-case) and run `caac review-check`. Take the expected value from the reviewed clause. A copied weak case can pass. Report differences as findings and send unsettled meaning to the owner.

## Report

Start with `ready for owner review`, `changes needed`, or `insufficient evidence` for the reviewed scope. Give each finding a file and clause or case, its consequence, and the smallest correction. List unresolved scope and policy decisions.

State what a reader could recover from the Markdown and where the first mismatch appeared. List the behavior tests actually run and their exact source revision. Distinguish tests read from tests run. Owner approval requires its own record.
