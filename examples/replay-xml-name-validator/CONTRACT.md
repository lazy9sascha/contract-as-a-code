# XML name validator

Revision: draft-1. Status: draft. Owner acceptance: pending.

## Scope

This contract covers the `name` function exported by `lib/xml-name-validator.js` for one input string. It excludes the `qname` function, the benchmark script, and the linter configuration.

## Meaning of terms

A name is the input string given to the `name` function. A digit is a character from `0` through `9`. The first character of a name is the character at index zero. Reject means return the Boolean value `false`. Accept means return the Boolean value `true`.

## Core rules

XNV-001 | The name function must reject a name that starts with a digit.

## Contract cases

| Case | Input | Expected result | Clauses |
| --- | --- | --- | --- |
| Leading digit name | `0:a` | `false` | XNV-001 |

## Execution (non-normative)

| Check | Evidence |
| --- | --- |
| Rejection | Run the one matching test in `test/test.js` with the command in [the evidence binding](caac-evidence.json). |
| Detection | Change `exports.name` in `lib/xml-name-validator.js` to return `true` and run the same command. |

```mermaid
flowchart LR
    Input["Read 0:a from test/cases.json"] --> Test["Run the one test that the binding selects"]
    Test --> Expect["Expect false from the name function"]
    Expect --> Control["Change exports.name to return true"]
    Control --> Detect["The same command fails"]
```

## Owner decision

OPEN: The owner confirms that this contract covers the name function only, and that the qname function stays outside its scope.
