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

This is the primary promise of the program. The list of changes is empty if, and only if, the accepted contract is the contract of the package:

```blood
pub fn compare_contract(record: caac.checked.Record, package: Package) -> Vec<Change> fails { Refused }
    ensures { changes => changes.is_empty() == accepted_contract_is_unchanged(record, package) }
```

Record the program with itself and accept the file. Then change `changes.is_empty() ==` to `changes.is_empty() || !`. The check exits 1 with `contract-changed` for `caac.compare_contract` and shows the old and the new clause.

The function is `pub` for this reason. CAAC does not lock a private function that no locked definition names.

## Feature map

| Feature | Behavior |
| --- | --- |
| Accepted file | Use the same format as the Rust program. Each program can check a file that the other program recorded. |
| Report | Give the same JSON fields, codes and exit codes as the Rust program. |
| Local packages | Read the workspace when `package.blood` has a local dependency, with the rules of the Rust program. |
| Own contracts | Write `ensures` in the source of the program. Blood checks them when the program runs. |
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

## Own contracts

| Function | The contract states | The contract does not state |
| --- | --- | --- |
| `compare_contract` | The list of changes is empty if, and only if, nothing changed. The other three comparison functions have the same form. | That each change has the correct code, name or reason. |
| `locks` | The locks contain each first item, they are closed under the names in the locked texts, and each lock has a reason. | That Blood gave each definition, or that a name is the definition that Blood calls. |
| `select_packages` | The packages contain the selected package, the `deps` of each one, the package of each locked definition, and the `test_deps` that a test file or the mark `.Test` brings. Each `impl` of these packages is locked. | That no other package is in the list. That the dependencies and the marks that it gets are correct. |
| `require_outside` | It returns the path that it got. Only this function can make its result type. | That the path is outside the checkout. |
| `contract_sha256` | The result has 64 lowercase hexadecimal digits. | That the digest is correct. |

- The other functions have no contract. Tests are their only check. This includes the reader of manifests, the private copy, the Blood command and the list of workspace files.
- The result of `locks` also has the list of the definitions that it did not lock completely. The contract examines this list and searches it. Without it, the contract is too slow for a large package.
- Of the four comparison functions, a CAAC check of this program locks only the signature of `compare_contract` and the helpers of its clause.

## Check the program

Put a real `blood` command in PATH. CI does not run these commands.

```sh
(cd blood && blood check && blood lint && blood test)
cargo build --locked
(cd blood && blood build caac.main --release -o ../target/caac-blood)
sh blood/agree.sh target/debug/caac target/caac-blood
python3 -I tests/workspace_cases.py target/caac-blood
```

These are the results of 2027-01-02, with Blood 0.0.28 on macOS arm64:

- `agree.sh` made 177 comparisons and found 0 differences.
- `workspace_cases.py` gave 28 correct cases of 28.
- The official Blood packages were one workspace in a temporary checkout. The two programs recorded the same bytes for 88 of 91 packages. They refused the other 3 with the same message.
- Times for the two largest records are in the table. Each time is one run.

| Package | Command | Rust program | Blood program |
| --- | --- | --- | --- |
| `bsqlite` | record | 17.6 s | 15.9 s |
| `bsqlite` | check | 17.5 s | 16.1 s |
| `ui` | record | 16.3 s | 14.8 s |
| `ui` | check | 16.2 s | 14.9 s |

## Limits

- The [limits of caac code](../docs/code-contract.md#limits) apply.
- The Rust program is the reference. If the two programs disagree, use the result of the Rust program and report the difference.
- The program works only on systems with POSIX paths. Linux is not tested.
- The program has no help command. Write the arguments in the order that this guide shows. Do not write `--out=FILE`.
- Some error messages are different from the Rust program.
- If TMPDIR is empty, this program uses `/tmp`. The Rust program can refuse.
- If the `blood` command gives a definition without a name, this program refuses it. The Rust program accepts it.
- An interrupt or a failed contract in the program can leave the private copy of the sources in the temporary directory.
