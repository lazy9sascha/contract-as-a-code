---
name: caac-impact
description: Identify which CAAC clauses and cases need review or replay after a code, test, or contract change. Use for a scoped diff or branch comparison.
---

# Inspect contract impact

Use the diff, revision range, or paths the user supplied. Record the comparison and list the changed paths. Include both sides of a rename. When the request concerns local changes, include the relevant staged and unstaged changes and new files.

Use the [source scope check](../../../docs/source-scope.md) for tracked tree comparisons. Review private code, build and release logic, and tests for affected obligations. A path with a clause link can still have other obligations to review.

1. Map changed paths to declared clause IDs and cases. Use the contracts, execution bindings, and saved review manifests. Include a citation for each mapping. For a candidate package, [trace the clause through the verified package](../../../docs/candidate-authoring.md#read-only-exact-declared-graph-trace). Treat a possible indirect impact as a review lead.
2. Run `caac review-check MANIFEST --root ROOT` on relevant existing manifests. Use the reviewed manifest from before the change if the diff also updates the manifest. Check any available execution receipts with [caac-verify](../caac-verify/SKILL.md). A review manifest checks the case text and selected artifact hashes. An execution receipt has its own freshness result.
3. Report the changed path, affected clause and case, reason for review or replay, and current evidence status. List changed paths without a declared mapping. A missing mapping leaves the impact unknown.

Keep the reviewed manifest and receipt for comparison. Use [caac-review](../caac-review/SKILL.md) if a clause's meaning or scope needs review.
