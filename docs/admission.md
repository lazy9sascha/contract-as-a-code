# Admit one bounded action

Use `caac admit` to check one proposed action against an accepted contract case and to track the action through recovery. The caller owns the action and its effects.

## Feature map

| Check or operation | Result |
| --- | --- |
| Accepted basis | All four acceptance checks pass for a current receipt. A blocked check gives `basis-not-accepted`. This includes [a command receipt that cannot show which test ran](acceptance-gate.md#feature-map). |
| Allowed targets | Each target matches an entry in `acceptance.allowed_targets` exactly. An unmatched target gives `out-of-scope-target`. |
| Scope | The owner's `acceptance.accepted_scope` contains the requested scope and any parent scope. The parent scope also contains the requested scope. An expansion gives `scope-expansion-denied`. |
| Duplicate action | The latest journal state gives `already-admitted`, `reconciliation-required`, or `already-completed`. |
| Enter | A successful command checks the request and records `admitted` before returning the basis digest. |
| Execute | `admit exec` records admission, starts a trusted command, and records `completed` or `uncertain` before reporting the result. |
| Recovery journal | A locked update records one allowed transition for an action ID and its original basis digest. |

## Check the request

Save the request, acceptance manifest, receipt, and journal outside the source checkout. Use a journal directory shared by the callers for that action, with write access limited to those callers. [Acceptance and evidence storage](acceptance-gate.md#prepare-the-manifest)

Configure a trusted caller to select the owner-controlled manifest, checkout, receipt, shared journal, and command. Give request authors write access only to their request. The trusted caller authenticates request authors and authorizes access to the selected manifest. The command runs with the caller's filesystem and process permissions. Choose a command that obeys the declared targets and scope.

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

The root defaults to the current directory. Omit `--journal` for a check without duplicate detection. The admission report uses `verification_mode: receipt-only` for the accepted basis. A successful check returns `decision: admitted` and `basis_sha256`. This digest covers the exact acceptance manifest bytes, which name the contract and receipt digests. The check performs no write and reserves no action ID.

## Enter before the effect

Before performing an effect, run `admit enter` with the shared journal. Proceed only when that command exits with code `0`. Keep the same action ID for every retry of the same effect.

```sh
caac admit enter --request /tmp/request.json --manifest /tmp/acceptance.json \
  --evidence-run /tmp/caac-run --journal /tmp/admissions.json --root .
```

The command validates the accepted basis and policy, then acquires the journal lock to check the action ID and write its first record. Only one concurrent caller can record admission for that ID. The runner applies the effect after the command returns success.

## Run a trusted command

Use `admit exec` to check admission and run the effect in one invocation.

```sh
caac admit exec --request /tmp/request.json --manifest /tmp/acceptance.json \
  --evidence-run /tmp/caac-run --journal /tmp/admissions.json --root . \
  -- /path/to/trusted-command
```

Supply a command after `--`. CAAC forwards the following arguments to the command and starts it in the validated checkout with `CAAC_ACTION_ID` and `CAAC_BASIS_SHA256`. The child starts only after admission is recorded. Child output goes to stderr so stdout contains the JSON report.

An exit code of `0` from the child records `completed`. A nonzero exit code, signal, or process error records `uncertain` with the reason. If a final journal update fails, the report includes `journal_error` and returns `execution: uncertain`. Inspect the journal and the effect before reconciling.

Keep the action ID and shared journal for retries. A recorded action blocks a second launch even if the first effect made the receipt stale. A caller interrupted before the final update can leave an `admitted` record. Inspect the effect before reconciling that record.

## Record and reconcile the action

Use `admit journal` to record recovery state. Supply the same action ID and `basis_sha256` from `admit enter` or `admit exec`. Save an optional recovery detail with `--note`. The journal preserves the transition history and uses a companion `.lock` file. Keep the lock file in place while callers use the journal.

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

Record `completed` after confirming the effect. Use `uncertain` when an interruption leaves the effect unclear. Inspect the destination before recording `completed`. A retry with the same action ID remains blocked during recovery.

| Exit | Result |
| --- | --- |
| `0` | JSON with `decision: admitted` for a check or entry, or `decision: recorded` for a journal update. A successful execution also reports `execution: completed`. |
| `1` | JSON with `decision: blocked` and a reason code, or `decision: admitted` with `execution: uncertain`. |
| `2` | Stderr reports an argument, schema, path, or file access error. |

## Flowchart

```mermaid
flowchart LR
    Request["Read request"] --> Basis["Check accepted basis"]
    Basis --> Targets["Check owner-approved targets"]
    Targets --> Scope["Check the requested and parent scope"]
    Scope --> Mode{"Command"}
    Mode -->|check| Inspect["Read journal if provided"]
    Mode -->|enter or exec| Record["Check action ID and record admission under lock"]
    Basis & Targets & Scope & Inspect & Record --> Block["Return blocked when rejected"]
    Inspect --> Preview["Return read-only result"]
    Record -->|enter| Entry["Return admitted"]
    Record -->|exec| Effect["Start the trusted command"]
    Effect -->|Failure| Uncertain["Record uncertain"]
    Effect -->|Success| Complete["Record completed"]
    Uncertain --> Complete
```

[JSON reference](admission.json)
