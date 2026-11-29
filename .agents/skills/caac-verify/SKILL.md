---
name: caac-verify
description: Replay a CAAC case or check a saved execution receipt. Use when the user asks whether a declared behavior was observed or a prior run still applies.
---

# Verify a CAAC case

Select the clause, case, and evidence binding the user requested. Read the Markdown case first. Record its input, expected result, and any required state or side effect.

1. To check a saved receipt, use the recorded runner's check command. For Cargo, run `caac evidence check BINDING --out RUN --root ROOT`. If the runner has no check command, report the recorded revision and mark freshness unchecked.
2. To replay a case, use its documented runner. See the [batch](../../../docs/execution-evidence.md#replay-the-batch-examples) and [PigeonMQ](../../../examples/pigeonmq-conflict.md#execution-non-normative) examples. For a [Cargo test binding](../../../docs/execution-evidence.md#run-an-existing-cargo-test), run `caac evidence run BINDING --out NEW_RUN --root ROOT`. Use a separate output directory outside the checkout for each new run. Check the new receipt against the requested checkout when the runner supports it.
3. Report the clause and case, historical result, freshness, and evidence path. When the report includes `observation`, show the expected and observed values. For a Cargo binding without `observation`, report the named test's result and file freshness.

A stale receipt applies to its recorded revision. A missing runner or observation leaves the corresponding behavior unverified. Report the missing input. Use [caac-review](../caac-review/SKILL.md) when the expected behavior or owner acceptance still needs review.
