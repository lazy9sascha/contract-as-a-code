---
title: "CAAC quickstart"
doc_type: "guide"
audience: "users"
status: "maintained"
publication: "review-required"
---

# CAAC quickstart

## See a test miss a bug

From the CAAC checkout, run the demo with Rust, Git, and Python 3 on your path.

```sh
cargo run --locked -- demo
```

CAAC creates a temporary Git repository and runs the Python test. It changes
the implementation and blocks the old result as `stale`. A fresh test still
passes for `ping`. CAAC repeats the change in a private copy and flags
`false-green-test`. The `pong` case detects the error. The demo then removes
its temporary repository.

## Install the CLI for use outside this checkout

From the CAAC repository root, run these commands in a POSIX shell.

```sh
cargo install --locked --path .
export PATH="${CARGO_HOME:-$HOME/.cargo}/bin:$PATH"
caac --help
```

Check that the help lists `demo` and `verify`. Older binaries lack these commands.

### Download a prebuilt binary

From [GitHub Releases](https://github.com/lazy9sascha/contract-as-a-code/releases), download
`SHA256SUMS.txt` and the archive for your platform into an empty directory.

| Platform | Archive suffix |
| --- | --- |
| Apple Silicon macOS | `aarch64-apple-darwin.tar.gz` |
| x86-64 Linux with glibc | `x86_64-unknown-linux-gnu.tar.gz` |

In that directory, verify the downloaded archive before you extract and run it.

```sh
(
  set -eu
  set -- caac-*.tar.gz
  test "$#" -eq 1 && test -f "$1" || exit 1
  awk -v file="$1" '$2 == file' SHA256SUMS.txt | shasum -a 256 -c -
  tar -xzf "$1" caac
  ./caac --help
)
```

Run `./caac demo` with Python 3 and Git available. To run the binary
from another directory, use its absolute path or add its directory to `PATH`.

## Verify one case

[Create a starter or select an existing Python test](init.md). Review the binding
and resolve the open question. Commit the files. From the clean Git root, run
`caac verify` for the default `caac-evidence.example.json`. To use a different
binding, run `caac verify path/to/case.json --root path/to/checkout`.
The binding path is relative to the checkout.

| Step | What happens |
| --- | --- |
| Run | CAAC checks the clause and case, then runs the test on a private copy. |
| Replay | A second copy must reproduce the pass. A declared negative control runs in both rounds. |
| Report | Open the printed HTML path. The map checks the saved receipt. The terminal reports the replay. |

Review all commands before running them. They run with your user permissions.
Environment isolation allows host file and network access. Use repeatable tests.
See [execution evidence](execution-evidence.md) for the isolation limits.

Exit 0 means the selected case passed and replayed. Exit 1 blocks verification.
Exit 2 indicates an input or execution error. Inspect the printed results
directory for logs and the receipt when available. Remove it after review if
you no longer need the evidence. Keep private logs out of Git.
A pass does not grant [owner acceptance](acceptance-gate.md).

## Optional scratch workflow

### Sizing limit

Use `--size XS`, `--size S` or `--size M` to record a scope estimate in the Markdown scaffold. Omitting the flag leaves the estimate open. Use the [method sizing rules](../CONTRACT.md#contract-sizing) to estimate scope. Typed candidate drafts select their size from the [supported presentation profiles](candidate-authoring.md#presentation-and-boundaries).

Size is not a clause-count quota. All canonical content remains necessary at every permitted size, and XL contracts retain the module-splitting requirement.

### Create a scratch contract

```sh
cargo run -- scratch /tmp/my-contract --title "Recipient normalization" --size XS
```

This creates `/tmp/my-contract/CONTRACT.md` with terms, inputs, results, failures,
clauses, cases, and open decisions.

### Inspect the draft

```sh
cat /tmp/my-contract/CONTRACT.md
```

The draft contains `OPEN:` lines. These are unresolved decisions. Fill them in.

### Check syntax

```sh
cargo run -- check /tmp/my-contract/CONTRACT.md
```

Expected output: `FAIL: declared syntax only. Semantic review pending.`

This is normal. The checker validates syntax, not meaning.

### Fix findings

Edit the contract. Add clause IDs, actors, and normative markers. Re-run check
until it reports no findings.

```sh
cargo run -- check /tmp/my-contract/CONTRACT.md
```

Expected output: `PASS: declared syntax only. Semantic review pending.`

### Review

Review the contract without inferring meaning from implementation code. Record
findings. Fix them. Repeat.

## Next steps

- [CONTRACT.md](../CONTRACT.md): method rules.
- [contracts/tooling.md](../contracts/tooling.md): CLI and checker rules.
- [ROADMAP.md](ROADMAP.md): version plan.

- [Batch division](../examples/batch-division.md) gives a complete example.

## Quickstart workflow

```mermaid
flowchart LR
    Download[Download archive and checksums] --> Verify[Verify and extract]
    Build[Install from source] --> Demo[Run caac demo]
    Verify --> Demo
    Demo --> Init[Select a test and review the draft]
    Init --> Replay[Commit and run caac verify]
    Replay --> Map[Read the case report]
    Verify --> Scratch[Create scratch contract]
    Build --> Scratch
    Scratch --> Inspect[Inspect draft]
    Inspect --> Check[Check syntax]
    Check -->|Findings| Fix[Edit contract]
    Fix --> Check
    Check -->|Pass| Review[Review meaning]
```

See the [quickstart feature map](quickstart.json).
