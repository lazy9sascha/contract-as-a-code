# Check a contract in Blood code

The [pages package](pages/pages.blood) counts pages of 25 rows. Its `ensures`
clause calls `fits` to check that the pages can hold every row. CAAC compares
the contract with a copy the owner accepted. No Markdown contract or test is required.

Put Blood 0.0.28, Python 3 and a build of CAAC with `caac code` on `PATH`.
To use this checkout, run these commands from the repository root with Rust installed.

```sh
cargo build --locked --bin caac
export PATH="$PWD/target/debug:$PATH"
sh examples/blood-contract/demo.sh
```

The script copies the package into a temporary directory and removes it on exit.
It accepts a copy of the record automatically for this demonstration only.

## Feature map

| Change | Expected result | Why |
| --- | --- | --- |
| Replace `(rows + 24) / 25` with `(rows - 1) / 25 + 1` | `passed`, exit 0 | The body changes while the contract stays the same. |
| Make `fits` return `true` | `blocked`, exit 1 | The helper now accepts too few pages. Its definition is part of the contract. |

The demo succeeds when it observes the expected block. CAAC does not prove
that function bodies obey their contracts. Testing with real Blood covered
only Blood 0.0.28 on macOS arm64 and Linux arm64.

## CI and coding agents

The owner runs `caac code record pages --out "$HOME/pending.json"` from this
directory and [reviews and accepts a copy](../../docs/code-contract.md#accept-a-contract).
Keep the accepted JSON outside the checkout in owner-controlled storage.
Give CI a read-only copy. An agent with write access could replace the accepted
contract along with the code and hide a weaker guarantee.

```mermaid
flowchart LR
  record[Record] --> review[Owner reviews and accepts]
  review --> file[Read-only accepted JSON]
  file --> check[CI checks the package]
  edit[Agent edits Blood code] --> check
  check --> pass[Same contract passes]
  check --> block[Changed contract blocks]
```

For a trusted GitHub Actions workflow, use a dedicated self-hosted
runner with `caac` and the same Blood release on `PATH`. The owner can record the
contract on macOS and check it on Linux. Have the owner mount the
accepted file read-only at the path below. Keep the workflow under owner review
and run only trusted jobs on this runner. This job assumes the example layout.

```yaml
jobs:
  blood-contract:
    runs-on: self-hosted
    permissions:
      contents: read
    steps:
      - uses: actions/checkout@v4
        with:
          persist-credentials: false
      - run: caac code check examples/blood-contract/pages --accepted /contracts/pages.json
```

Run the check directly in CI so a block (exit 1) or a tool error (exit 2)
fails the job. For an intentional contract change, ask the owner to review
a new record before replacing the accepted file.
