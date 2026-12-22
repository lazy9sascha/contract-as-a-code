# Controlled English for byte operations

Draft for 0.17.0. Owner acceptance is pending. The current CLI parses the example but does not compile these rules.

The proposed profile caac-byte-v0 uses STE100 writing principles and a restricted English grammar. It makes no claim of full ASD dictionary compliance.

Markdown edits propose changes to the canonical schema. The compiler derives one typed intermediate representation (IR) from the reviewed schema. It never infers missing behavior.

[Roadmap](../ROADMAP.md#0170-contract-language-and-compiler) · [Canonical schema](contract-model.md#d03-canonical-schema-and-derived-documents) · [Machine-readable example and checks](controlled-english.json)

## Decision gates

A pending gate is a proposal, not accepted behavior. Only the owner can decide a gate. Each decision records the role `owner` and the date. The `decision_gates` test checks these records.

| Gate | Question | Proposal | Affects | Revision | Status | Decided by | Date |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Owner acceptance |  |  |  | draft-1 | `pending` |  |  |
| INC-002 | What does `successor` do with input 255? | Reject it with `LimitReached`. | example_markdown, ir.rules, expected.pseudocode, expected.tests, expected.obligations |  | `pending` |  |  |

## Example contract

INC-001 covers inputs 0 through 254. INC-002 proposes an explicit rejection at 255 for this draft. The earlier example left 255 outside its domain. This proposal requires a separate decision on the new error behavior.

````markdown
# Byte successor

Revision: draft-1. Status: draft. Owner acceptance: pending.

## Terms and inputs

A `Counter` is the actor that computes the next byte.

## Operation signatures

- `successor(value: u8)` -> `Result<u8, LimitReached>`

## Clauses

### successor

INC-001 | Counter must return value plus 1 if value is less than 255.

INC-002 | Counter must reject with LimitReached if value equals 255.

## Contract cases

| Case | Input | Expected result | Clauses |
| --- | --- | --- | --- |
| Zero | 0 | 1 | INC-001 |
| Ordinary | 41 | 42 | INC-001 |
| Last success | 254 | 255 | INC-001 |
| Limit | 255 | LimitReached | INC-002 |
````

## Clause grammar

Keep the actor first. The existing parser treats all words before `must` as the actor. A leading condition changes that field. A bare symbolic rule lacks the required actor and obligation.

The grammar uses extended Backus-Naur form. Brackets mark optional text. Braces mark zero or more repetitions.

```ebnf
clause    = id, " | ", actor, " must ", effect, [ " if ", predicate ], "." ;
effect    = "return ", input, [ " plus ", byte ] | "reject with ", error ;
predicate = input, ( " is less than " | " equals " ), byte ;
actor     = upper, { letter | digit } ;
error     = upper, { letter | digit } ;
input     = lower, { lower | digit } ;
byte      = "0" | nonzero, { digit } ;
id        = group, { "-", group }, "-", digit, digit, digit ;
group     = upper, { upper | digit } ;
letter    = upper | lower ;
digit     = "0" | nonzero ;
lower     = ? ASCII a through z ? ;
upper     = ? ASCII A through Z ? ;
nonzero   = ? ASCII 1 through 9 ? ;
```

## Meaning and validation

1. Use the existing Markdown parser for the outer document. The example defines one pure operation, one `u8` input and one `Result<u8, ErrorName>` output. A `u8` is an integer from 0 through 255. The error tag has no payload.
2. Read the actor from a declared term. All clauses name the same actor. The input name and error tag must match the signature exactly.
3. Use ASCII letters and digits. Reserve the lowercase grammar keywords. Use one space where shown. Match case and consume the complete sentence.
4. Limit each sentence to 20 words after the clause ID. Require unique IDs. A byte literal is a decimal integer from 0 through 255 without leading zeros.
5. The predicate after `if` is the guard. An absent guard means true. Check all guards against the same input. Exactly one guard must hold for each byte. Every clause must apply to at least one byte. Document order gives no priority.
6. Evaluate addition as mathematical integer addition. Reject any reachable result outside 0 through 255. A return produces `Ok(expression result)`. A rejection produces `Err(tag)`. Neither changes external state.
7. Each case names one clause. Check case expectations after guard coverage and arithmetic safety. Its decimal input selects that clause. Its expected result is a decimal byte or the declared error tag. Require a matching case for every clause.
8. An unresolved decision, an unsupported clause or an invalid binding blocks the operation. Report the source location, clause ID when available, and a witness input when possible. Emit no partial artifacts.
9. In the IR, `lt` means less than, `eq` means equality and `add` means integer addition. An unconditional guard is the Boolean `true`.
10. Sort rules by clause ID and tests by clause ID then numeric input. Carry the profile, contract revision and clause IDs into all outputs. Bind the package to the exact schema revision and compiler settings. AI agents can propose edits but cannot fill missing terms during compilation.

## Expected outputs

The [JSON example](controlled-english.json) includes the typed IR. These views share its revision and profile. The proof obligations describe claims that still need verification.

```text
OPERATION successor(value: u8) -> Result<u8, LimitReached>
    WHEN value < 255 RETURN value + 1    [INC-001]
    WHEN value = 255 REJECT LimitReached [INC-002]
```

| Clause | Test input | Expected result |
| --- | --- | --- |
| INC-001 | 0 | 1 |
| INC-001 | 41 | 42 |
| INC-001 | 254 | 255 |
| INC-002 | 255 | LimitReached |

```text
INC-001 | FOR ALL value IN u8 WHERE value < 255 REQUIRE result = Ok(value + 1)
INC-002 | FOR ALL value IN u8 WHERE value = 255 REQUIRE result = Err(LimitReached)
```

## Rejection examples

Each row replaces the sentence of INC-001 alone. The witness is the smallest failing input for the indicated check.

| Replacement sentence | Diagnostic | Witness |
| --- | --- | --- |
| If value is less than 255, Counter must return value plus 1. | `actor` |  |
| Counter must not return value if value equals 255. | `unsupported` |  |
| Counter may return value plus 1 if value is less than 255. | `unsupported` |  |
| Counter must return amount plus 1 if value is less than 255. | `unbound-input` |  |
| Counter must return value plus 1 if value is small. | `unsupported` |  |
| Counter must return value plus 1 if value is less than 025. | `literal` |  |
| Counter must return value plus 1 if value is less than 256. | `literal` |  |
| Counter must return value plus 1 if value is less than 254. | `gap` | 254 |
| Counter must return value plus 1. | `overlap` | 255 |
| Counter must return value plus 2 if value is less than 255. | `overflow` | 254 |
| Counter must return value if value is less than 255. | `case-mismatch` | 0 |

## Feature map

| Role | Responsibility |
| --- | --- |
| Author | Write one obligation per line. Review the affected clause and its case together. |
| Compiler | Resolve the actor and types. Bind each clause to exactly one operation. Check every input before generating any output. |
| Reviewer | Trace each instruction, test and proof obligation to its clause ID and revision. Review the translation before adoption. |

```mermaid
flowchart TD
    Draft[Markdown proposal] --> Parse[Bind clause IDs and typed terms]
    Parse --> Check{Valid for every input?}
    Check -->|No| Stop[Report the clause and witness]
    Check -->|Yes| IR[Typed operation]
    IR --> Code[Pseudocode]
    IR --> Tests[Test specifications]
    IR --> Proof[Proof obligations]
    Code --> Review[Review against the source clause]
    Tests --> Review
    Proof --> Review
```

Only the declared byte operation is in scope. Other types, permissions, prohibitions, state changes, loops and retries need separate rules. Existing contracts keep their current lint and parse behavior.
