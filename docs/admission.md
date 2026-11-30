# Admit one bounded action

Use `caac admit` to check one proposed action against an accepted contract case and to track the action through recovery. The caller owns the action and its effects.

## Feature map

| Check or operation | Result |
| --- | --- |
| Accepted basis | All four acceptance checks pass for a current receipt. A blocked check gives `basis-not-accepted`. |
| Allowed targets | Every target matches an allowlist entry exactly. An unmatched target gives `out-of-scope-target`. |
| Scope | The requested scope fits the accepted scope and the parent scope, if present. An expansion gives `scope-expansion-denied`. |
| Duplicate action | The latest journal state gives `already-admitted`, `reconciliation-required`, or `already-completed`. |
| Recovery journal | A locked update records one allowed transition for an action ID and its original basis digest. |

## Check the request

Save the request, acceptance manifest, receipt, and journal outside the source checkout. Use a journal directory shared by the callers for that action, with write access limited to those callers. [Acceptance and evidence storage](acceptance-gate.md#prepare-the-manifest)

Supply the scope and target allowlist from the system that authorizes the caller. This slice checks the supplied boundaries. Identity and authorization come from that system.

Save a request as `request.json`.

```json
{
  "format": "caac-admission-request-v1",
  "action_id": "batch-maintenance-42",
  "actor": "batch maintainer",
  "target_paths": ["src/batch.rs"],
  "allowed_targets": ["src/batch.rs", "tests/batch.rs"],
  "requested_scope": ["edit-code"],
  "accepted_scope": ["edit-code", "edit-tests"],
  "parent_scope": ["edit-code"]
}
```

Omit `parent_scope` for an action without delegation. Use exact scope strings and repository-relative paths. Listing a directory grants only that path. Absolute paths, paths containing `..`, and targets reached through symbolic links are input errors. The request and journal reject unknown fields.

```sh
caac admit check --request /tmp/request.json --manifest /tmp/acceptance.json \
  --evidence-run /tmp/caac-run --journal /tmp/admissions.json --root .
```

The root defaults to the current directory. Omit `--journal` for a check without duplicate detection. A successful check returns `decision: admitted` and `basis_sha256`. This digest covers the exact acceptance manifest bytes, which name the contract and receipt digests. The check performs no write and reserves no action ID.

## Record and reconcile the action

Before performing an effect, record `admitted` with the same action ID and the returned basis digest. Substitute the digest for `$basis_sha256` in this example.

```sh
caac admit journal --journal /tmp/admissions.json --action-id batch-maintenance-42 \
  --state admitted --basis-sha256 "$basis_sha256"
```

Only the caller whose initial record succeeds can proceed. Later updates keep the same action ID and basis digest. Save an optional recovery detail with `--note`. The journal preserves the transition history and uses a companion `.lock` file. Keep the lock file in place while callers use the journal.

| Current state | Allowed next state |
| --- | --- |
| No record | `admitted` |
| `admitted` | `uncertain` or `completed` |
| `uncertain` | `completed` after reconciliation |
| `completed` | None |

Record `completed` after confirming the effect. Use `uncertain` when an interruption leaves the effect unclear. Inspect the destination before recording `completed`. A retry with the same action ID remains blocked during recovery. Manage changes between the admission check and the effect in the caller.

| Exit | Result |
| --- | --- |
| `0` | JSON with `decision: admitted` for a check, or `decision: recorded` for an update. |
| `1` | JSON with `decision: blocked` and a reason code. Journal reasons include `invalid-journal-transition` and `basis-revision-mismatch`. |
| `2` | Stderr reports an argument, schema, path, or file access error. |

## Flowchart

```mermaid
flowchart LR
    Request["Read request"] --> Basis["Check accepted basis"]
    Basis --> Targets["Check exact allowed targets"]
    Targets --> Scope["Check accepted and parent scope"]
    Scope --> Journal["Check latest journal state"]
    Journal --> Admit["Return admitted"]
    Basis & Targets & Scope & Journal --> Block["Return blocked if a check fails"]
    Admit --> Record["Record admitted before the effect"]
    Record --> Uncertain["Record uncertain after interruption"]
    Record --> Complete["Record completed after confirmation"]
    Uncertain --> Complete
```

[JSON reference](admission.json)
