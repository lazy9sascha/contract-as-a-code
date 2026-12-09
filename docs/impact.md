# Contract impact

Select one or more execution evidence bindings to find cases affected by Git changes. Pass several files after --binding or repeat the option. Run from the checkout root or select it with --root.

```sh
caac impact --base HEAD --binding examples/pigeonmq-conflict/binding.json --format md
```

The local MCP tool `caac_impact` returns the same `caac-impact-v1` report. Example arguments follow.

```json
{"base": "HEAD", "bindings": ["examples/pigeonmq-conflict/binding.json"]}
```

## Feature map

| Feature | Behavior |
| --- | --- |
| Working tree | Compare the base commit with the current checkout, including staged, unstaged and nonignored untracked files. |
| Commit pair | Supply --head to compare two commits. Both modes read the selected bindings from the current checkout. |
| Direct impact | A changed path equals the contract, test_file or negative_control.file. matched_paths lists every overlap. |
| Snapshot impact | Other changes can invalidate the evidence snapshot. Replay the case when current evidence is required. |
| Unchanged | The comparison returned no changed paths. |
| Unmapped files | unmapped_changed_files lists paths outside all selected bindings’ direct inputs. |
| Output | JSON lists sorted paths and bindings. Markdown includes a binding table, unmapped paths and a Mermaid summary. |
| Errors | Invalid refs, missing bindings and unsafe repository-relative paths produce a diagnostic on stderr and exit 2. A completed report exits 0 for every impact status. |

```mermaid
flowchart TD
  base[Compare Git revisions or working tree] --> changed{Changed files?}
  changed -->|No| unchanged[unchanged]
  changed -->|Yes| match{Path matches this binding?}
  match -->|Yes| direct[direct-impact]
  match -->|No| snapshot[snapshot-impact]
```
