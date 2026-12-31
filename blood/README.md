# CAAC in Blood (experimental)

This program does the work of [caac code](../docs/code-contract.md) and is written in Blood. The code is the contract: the program locks the contracts in Blood code, and its own functions have contracts. It uses only the standard library of Blood.

```sh
cd blood
blood build caac.main --release -o ../target/caac-blood
cd ..
target/caac-blood record DIR --out FILE
target/caac-blood check DIR --accepted FILE
```

Exit 0 is a pass, exit 1 is a block, and exit 2 is an error. Read [how to accept a contract](../docs/code-contract.md#accept-a-contract).

## Example

This is a function of the program:

```blood
pub fn contract_sha256(contract: Contract) -> str
    ensures { digest => digest.len() == 64 }
```

Record the program with itself and accept the file. Then change `digest.len() == 64` to `digest.len() >= 0`. The check blocks with `contract-changed` and shows the old and the new clause.

## Feature map

| Feature | Behavior |
| --- | --- |
| Accepted file | Use the same format as the Rust program. Each program can check a file that the other program recorded. |
| Report | Give the same JSON fields, codes and exit codes as the Rust program. |
| Own contracts | Write `requires` and `ensures` in the source of the program. Blood checks them when the program runs. |
| Comparison | `agree.sh` runs the two programs on each test package and shows each difference. |

## Workflow

```mermaid
flowchart TD
  package[Blood package] --> rust[Rust program]
  package --> blood[Blood program]
  rust --> compare{Same record and report?}
  blood --> compare
  compare -->|Yes| agree[Exit 0]
  compare -->|No| difference[Exit 1: show the difference]
```

## Check the program

Put a real `blood` command in PATH. CI does not run these commands.

```sh
(cd blood && blood check && blood test)
cargo build --locked
sh blood/agree.sh target/debug/caac target/caac-blood
```

On 2027-01-01, with Blood 0.0.28 on macOS arm64, `agree.sh` made 120 comparisons and found 0 differences. The two programs also gave the same record for 57 official Blood packages, and refused the other 34.

## Limits

- The [limits of caac code](../docs/code-contract.md#limits) apply.
- The Rust program is the reference. If the two programs disagree, use the result of the Rust program and report the difference.
- The program works only on systems with POSIX paths. Linux is not tested.
- The program has no help command. Write the arguments in the order that this guide shows. Do not write `--out=FILE`.
- Some error messages are different from the Rust program.
- If TMPDIR is empty, this program uses `/tmp`. The Rust program can refuse.
- If the `blood` command gives a definition without a name, this program refuses it. The Rust program accepts it.
- An interrupt or a failed contract in the program can leave the private copy of the sources in the temporary directory.
