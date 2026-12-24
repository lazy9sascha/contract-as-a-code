# Tomli decoded values

Revision: draft-1. Status: draft. Owner acceptance: pending.
Layout: compact.

## Scope

This contract covers `tomli.load` for one valid TOML document read from a binary file object. It covers the decoded values of an integer, a literal string and an array. It excludes the other functions in `src/tomli`.

## Guarantees

TOML-001 | For a valid document, the parser must return the decoded values.

## Cases

| Case | Input | Expected result | Clauses |
| --- | --- | --- | --- |
| test_load | The document `one=1`, `two='two'`, `arr=[]` read by `tests.test_misc.TestMiscellaneous.test_load`. | The command exits with status 0 and the test passes. | @TOML-001 |

## Open decisions

OPEN: The owner confirms that `test_load` in `tests/test_misc.py` is the accepted evidence for TOML-001.
