---
title: "CAAC quickstart"
doc_type: "guide"
audience: "users"
status: "maintained"
publication: "review-required"
---

# CAAC quickstart

This guide creates a first contract in five minutes.

## Step 1: Install CAAC

### Download a prebuilt binary

From [GitHub Releases](https://github.com/lazy9sascha/contract-as-a-code/releases), download
`SHA256SUMS.txt` and the archive for your platform into an empty directory.

| Platform | Archive suffix |
| --- | --- |
| Apple Silicon macOS | `aarch64-apple-darwin.tar.gz` |
| x86-64 Linux with glibc | `x86_64-unknown-linux-gnu.tar.gz` |

In that directory, verify the downloaded archive, then extract and run it:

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

Use `./caac` in place of `cargo run --` in the steps below.

### Build from source

With Rust and Cargo installed, run this command from the repository root:

```sh
cargo build
```

## Sizing limit

Use `--size XS`, `--size S` or `--size M` to record a scope estimate in the Markdown scaffold. Omitting the flag leaves the estimate open. Use the [method sizing rules](../CONTRACT.md#contract-sizing) to estimate scope. Typed candidate drafts select their size from the [supported presentation profiles](candidate-authoring.md#presentation-and-boundaries).

Size is not a clause-count quota. All canonical content remains necessary at every permitted size, and XL contracts retain the module-splitting requirement.

## Step 2: Create a scratch contract

```sh
cargo run -- scratch /tmp/my-contract --title "Recipient normalization" --size XS
```

This creates `/tmp/my-contract/CONTRACT.md` with terms, inputs, results, failures,
clauses, cases, and open decisions.

## Step 3: Inspect the draft

```sh
cat /tmp/my-contract/CONTRACT.md
```

The draft contains `OPEN:` lines. These are unresolved decisions. Fill them in.

## Step 4: Check syntax

```sh
cargo run -- check /tmp/my-contract/CONTRACT.md
```

Expected output: `FAIL: declared syntax only. Semantic review pending.`

This is normal. The checker validates syntax, not meaning.

## Step 5: Fix findings

Edit the contract. Add clause IDs, actors, and normative markers. Re-run check
until it reports no findings.

```sh
cargo run -- check /tmp/my-contract/CONTRACT.md
```

Expected output: `PASS: declared syntax only. Semantic review pending.`

## Step 6: Review

Review the contract without inferring meaning from implementation code. Record
findings. Fix them. Repeat.

## Next steps

- [CONTRACT.md](../CONTRACT.md): method rules.
- [contracts/tooling.md](../contracts/tooling.md): CLI and checker rules.
- [ROADMAP.md](ROADMAP.md): version plan.

- Read [CONTRACT.md](../CONTRACT.md) for method rules.
- Read [examples/batch-division.md](../examples/batch-division.md) for a complete
  example.
- Read [contracts/tooling.md](../contracts/tooling.md) for CLI and checker rules.


## Quickstart workflow

```mermaid
flowchart LR
    Download[Download archive and checksums] --> Verify[Verify and extract]
    Verify --> Scratch[Create scratch contract]
    Build[Build with Cargo] --> Scratch
    Scratch --> Inspect[Inspect draft]
    Inspect --> Check[Check syntax]
    Check -->|Findings| Fix[Edit contract]
    Fix --> Check
    Check -->|Pass| Review[Review meaning]
```

See the [quickstart feature map](quickstart.json).
