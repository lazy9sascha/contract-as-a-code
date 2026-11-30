# PigeonMQ conflicting replay

Revision: draft-1. Owner acceptance: pending.
Layout: compact.

## Scope

This example covers ordinary `Queue::send` calls with a valid nonempty key and no reply target. A key combines the sender, recipient, and idempotency key. A conflicting replay changes the body for an existing key. The case starts with an empty database and uses one sender and recipient.

## Guarantees

SEND-003 | For a conflicting replay, the queue must return `Error::Conflict`.

SEND-004 | After a conflicting replay, the queue must preserve the stored message for that key.

## Cases

| Case | Input | Expected result | Clauses |
| --- | --- | --- | --- |
| Conflict preserves the message | Store `original`, then send `changed` with the same key. | `{"error":"Conflict","before_body":"original","after_body":"original","original_message_preserved":true,"another_delivery":false}` | @SEND-003, @SEND-004 |

## Execution (non-normative)

| Check | Evidence |
| --- | --- |
| Error | Observe the result of the second send. |
| State | Compare the message returned by the first send with the message received after the conflict. Check for a second delivery. |

```mermaid
flowchart LR
    Store["Store the original"] --> Conflict["Send changed body with the same key"]
    Conflict --> Receive["Receive after the conflict"]
    Receive --> Compare["Compare the error and delivered message"]
```

Use a disposable PigeonMQ checkout at commit `35deadba4837d7ed488335e3c08f4d0f3848e358`. Run these commands from the CAAC repository root. Set `pigeon` to the checkout path.

```sh
out=$(mktemp -d)
cp examples/pigeonmq-conflict.md "$pigeon/caac-contract.md"
cp examples/pigeonmq-conflict/binding.json "$pigeon/caac-evidence.json"
cp examples/pigeonmq-conflict/test.rs "$pigeon/tests/caac_pigeonmq_conflict.rs"
cp examples/pigeonmq-conflict.json "$pigeon/tests/caac_pigeonmq_conflict.json"
cargo fetch --locked --manifest-path "$pigeon/Cargo.toml"
cargo run --locked -- evidence run caac-evidence.json --out "$out/run" --root "$pigeon"
```

The runner compares the expected JSON with the test observation and records both values in `receipt.json`.

[Execution binding](pigeonmq-conflict/binding.json) · [Test inputs](pigeonmq-conflict.json) · [Rust test](pigeonmq-conflict/test.rs)
