# Project source scope

The project contract governs public and internal code, build and release logic, and tests. The root gives shared rules and links to contracts for individual responsibilities.

## Feature map

| Task | Input | Result |
| --- | --- | --- |
| Inventory a project | Git revision or staged tree | Every tracked path with its mode and object ID |
| Attach clauses | A JSON object that maps exact paths to lists of clause IDs | Declared links and unlinked paths |
| Check a change | A base revision and current or staged tree | Added, removed, and modified paths with their declared links |

## Inspect a tree

Run from the CAAC repository. Replace the example paths and revisions with the project inputs.

```sh
python3 scripts/scan-contract-scope.py --root /path/to/project --revision HEAD > scope.json
python3 scripts/scan-contract-scope.py --root /path/to/project --staged --base HEAD \
  --links /path/to/links.json > change-scope.json
```

The links file uses exact Git paths. It can link both sides of a rename when the report compares two trees.

```json
{
  "src/queue.rs": ["QUEUE-001"],
  "tests/queue.rs": ["QUEUE-001"]
}
```

A base comparison exits 1 if any changed path has an empty clause list. An invalid input exits 2. The inventory includes non-code paths for review. The experimental comparison reports all changes, including documentation changes. It does not classify paths or read untracked files. A submodule appears as a single Git link.

## Review the links

Check that a clause exists and applies to each linked responsibility. An internal buffer can have a rule for the offset its consumers read. The rule can permit different buffer implementations that preserve that offset. A single file can implement several rules. Mark any uncovered duties as gaps, and record the reason for each scope exclusion. Keep the clause review and the case execution as distinct results.

## Flowchart

```mermaid
flowchart TD
    Tree["Select a Git tree"] --> Inventory["List all tracked paths"]
    Inventory --> Review["Review public and internal responsibilities"]
    Review --> Clause["Link applicable clauses"]
    Review --> Gap["Record gaps or scope exclusions"]
    Clause --> Evidence["Review and run acceptance cases"]
```

[JSON guide](source-scope.json) · [Scan-to-draft procedure](scan-to-draft.md#account-for-all-code)
