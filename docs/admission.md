# Admit one bounded action

Use `caac admit` to check one proposed action against an accepted contract case and to track the action through recovery. The caller owns the action and its effects.

## Feature map

| Check or operation | Result |
| --- | --- |
| Accepted basis | All four acceptance checks pass for a current receipt. A blocked check gives `basis-not-accepted`. |
| Allowed targets | Each target matches an entry in `acceptance.allowed_targets` exactly. An unmatched target gives `out-of-scope-target`. |
| Scope | The owner's `acceptance.accepted_scope` contains the requested scope and any parent scope. The parent scope also contains the requested scope. An expansion gives `scope-expansion-denied`. |
| Duplicate action | The latest journal state gives `already-admitted`, `reconciliation-required`, or `already-completed`. |
| Enter | A successful command checks the request and records `admitted` before returning the basis digest. |
| Recovery journal | A locked update records one allowed transition for an action ID and its original basis digest. |

## Check the request

Save the request, acceptance manifest, receipt, and journal outside the source checkout. Use a journal directory shared by the callers for that action, with write access limited to those callers. [Acceptance and evidence storage](acceptance-gate.md#prepare-the-manifest)

Configure the trusted runner to select the owner-controlled manifest, checkout, receipt, and shared journal. Give request authors write access only to their request. The runner authenticates the caller and authorizes access to the selected manifest.

Save a request as `request.json`.

```json
{
  "format": "caac-admission-request-v1",
  "action_id": "batch-maintenance-42",
  "actor": "batch maintainer",
  "target_paths": ["src/batch.rs"],
  "requested_scope": ["edit-code"],
  "parent_scope": ["edit-code"]
}
```

Omit `parent_scope` for an action without delegation. Use exact scope strings and repository-relative paths. Listing a directory in the owner policy grants only that path. Absolute paths, paths containing `..`, and targets reached through symbolic links are input errors. The request rejects unknown fields, including `allowed_targets` and `accepted_scope`. Have the owner put both fields in the acceptance manifest. [Acceptance manifest](acceptance-gate.md#prepare-the-manifest)

```sh
caac admit check --request /tmp/request.json --manifest /tmp/acceptance.json \
  --evidence-run /tmp/caac-run --journal /tmp/admissions.json --root .
```

The root defaults to the current directory. Omit `--journal` for a check without duplicate detection. A successful check returns `decision: admitted` and `basis_sha256`. This digest covers the exact acceptance manifest bytes, which name the contract and receipt digests. The check performs no write and reserves no action ID.

## Enter before the effect

Before performing an effect, run `admit enter` with the shared journal. Proceed only when that command exits with code `0`. Keep the same action ID for every retry of the same effect.

```sh
caac admit enter --request /tmp/request.json --manifest /tmp/acceptance.json \
  --evidence-run /tmp/caac-run --journal /tmp/admissions.json --root .
```

The command validates the accepted basis and policy, then acquires the journal lock to check the action ID and write its first record. Only one concurrent caller can record admission for that ID. The runner applies the effect after the command returns success.

## Record and reconcile the action

Use `admit journal` to record recovery state. Supply the same action ID and the `basis_sha256` from `admit enter`. Save an optional recovery detail with `--note`. The journal preserves the transition history and uses a companion `.lock` file. Keep the lock file in place while callers use the journal.

```sh
caac admit journal --journal /tmp/admissions.json --action-id batch-maintenance-42 \
  --state completed --basis-sha256 "$basis_sha256"
```

| Current state | Allowed next state |
| --- | --- |
| No record | `admitted` |
| `admitted` | `uncertain` or `completed` |
| `uncertain` | `completed` after reconciliation |
| `completed` | None |

Record `completed` after confirming the effect. Use `uncertain` when an interruption leaves the effect unclear. Inspect the destination before recording `completed`. A retry with the same action ID remains blocked during recovery. The runner manages changes between admission and the effect. Use the exit status from `admit enter` to authorize effect execution.

| Exit | Result |
| --- | --- |
| `0` | JSON with `decision: admitted` for a check or entry, or `decision: recorded` for a journal update. |
| `1` | JSON with `decision: blocked` and a reason code. Journal reasons include `invalid-journal-transition` and `basis-revision-mismatch`. |
| `2` | Stderr reports an argument, schema, path, or file access error. |

## Flowchart

```mermaid
flowchart LR
    Request["Read request"] --> Basis["Check accepted basis"]
    Basis --> Targets["Check owner-approved targets"]
    Targets --> Scope["Check the requested and parent scope"]
    Scope --> Mode{"Command"}
    Mode -->|check| Inspect["Read journal if provided"]
    Mode -->|enter| Record["Check action ID and record admission under lock"]
    Basis & Targets & Scope & Inspect & Record --> Block["Return blocked when rejected"]
    Inspect --> Preview["Return read-only result"]
    Record --> Effect["Return success and let the runner apply the effect"]
    Effect --> Uncertain["Record uncertain after interruption"]
    Effect --> Complete["Record completed after confirmation"]
    Uncertain --> Complete
```

[JSON reference](admission.json)
