# Code contract (experimental)

The contract in Blood code is the source. CAAC reads it from one Blood package and the workspace packages that it uses, compares it with the contract that the owner accepted, and blocks a change to it. An agent can change a function body, and the check can pass. In some functions, the body is a part of the contract. The feature table shows these functions. A Markdown contract and a test are not necessary.

> This feature is a prototype. The commands and the file format can change. The tests used Blood 0.0.28 on macOS arm64 and Linux arm64. Blood is pre-alpha software.

```sh
caac code record DIR --out FILE
caac code check DIR --accepted FILE
```

- `caac code record DIR --out FILE`: Write the contract of the package as JSON. The acceptance status is pending. FILE must be a new file outside the checkout.
- `caac code check DIR --accepted FILE`: Compare the package with the accepted file. Exit 0 is a pass, exit 1 is a block, and exit 2 is an error.

## Example

```blood
type Rows = u64 where self <= 1000000

fn fits(rows: u64, pages: u64) -> bool { pages * 25 >= rows }

pub fn page_count(rows: Rows) -> u64
    requires rows > 0
    ensures { pages => fits(rows, pages) }
{
    (rows + 24) / 25
}
```

- This change passes: Write a different body for page_count.
- These changes block: Remove requires, change ensures, change the range of Rows, or change the body of fits.

## Accept a contract

1. Run caac code record and read the contract in the file.
2. Set acceptance.status to accepted.
3. Write the name of the owner in acceptance.owner.
4. Copy the top-level contract_sha256 to acceptance.contract_sha256.
5. Keep the file where the agent cannot write. CAAC refuses a file in the checkout, but it cannot protect a file in a different location.

```json
{
  "acceptance": {
    "status": "accepted",
    "owner": "Package owner",
    "contract_sha256": "The value of the top-level contract_sha256"
  }
}
```

## Feature map

| Feature | Behavior |
| --- | --- |
| Public functions | Lock the signature. It contains the default values of parameters, requires, ensures, needs and fails. Blood treats a function without pub or priv as public. These differences in spaces can block: a space next to an operator, a space next to a period, and a space in a string. If the signature contains a string or a character literal, each difference in the spaces that Blood shows blocks. Read also the row about line breaks. |
| Attributes | Lock the complete text before the last word fn in a function if this text contains @. A change in a comment or in spaces there then blocks. If the body contains the word fn, a change in the body before that word also blocks. |
| Line breaks | Blood shows a line break in a signature as a space. A line break before a minus sign, a bracket, a period or a string can change the meaning. If the signature has a space at such a position, lock the complete function. A change in its body then blocks. A pattern such as x is .None does not have this effect. |
| Borrowed parameters | If a result can keep a view and has no from clause, Blood finds the borrowed parameters in the body. CAAC then locks the complete function and the functions that its body uses. This applies to str, view, a slice such as [u8], and each type that contains a view or that CAAC does not know as owned. It also applies to one parameter, because a body can return a constant text or the parameter. A from clause such as from { a } keeps the signature lock. Use from {} for a result that borrows nothing. If a mut parameter can keep a view, CAAC locks the complete function, also when the signature has a from clause. Blood also finds in the body which parts of a mut parameter change. CAAC does not lock this. |
| Other definitions | Lock the signature and the Blood hash of each type, struct, enum, constant, trait, service, impl and layer. A change in the body of an impl or a layer blocks, although it can be only a change of the implementation. |
| Helper functions | Lock the complete definition of each function that a contract clause or a default value of a parameter can call. Do the same for a type, a constant, a trait, an impl and a layer. Follow the calls until no new name appears. Follow the names in a layer only if a contract reaches the layer through a name, also a layer in a different package of the workspace. For a public layer that no contract reaches, lock only the layer, so a function that it calls can change. CAAC compares only the last part of a name, so it can lock too much. This includes functions in test files. CAAC reads names from the complete text, also from comments and strings. In a signature, it reads each name after the first default value, also the names of parameters. |
| Private functions | Do not lock a private function if no locked definition uses its name. A new function with a name that a contract uses blocks. This includes the name of a field in a locked struct, although a field is not a function. It also includes a name that is only in a comment or a string of a locked definition. |
| Workspace packages | If package.blood of DIR has a local dependency, CAAC reads the Blood workspace. The root is the nearest directory above DIR that contains workspace.blood. It must be in the checkout. DIR must not be below a directory with the name tests of the workspace. Blood gives the dependencies. Lock the definitions of DIR with the rules in this table. A contract package is a package that DIR uses through deps, directly or through a different package. CAAC follows the names of the contract through all packages that it reads, also the packages that are used only through test_deps. If a contract uses a definition in a different package, that package and the packages that it uses through deps become contract packages. Only a test file can use a package from test_deps. If the contract reaches a definition in a test file of a contract package, all packages in test_deps of that package become contract packages. A batch with the mark .Test can make a different file a test file, so CAAC does the same for each contract package whose package.blood contains the word Test outside comments and strings. In a contract package, lock each impl and each definition that a contract uses. Other definitions there can change. A package stays out of the contract if none of these rules adds it. CAAC compares only the last part of a name, so it can add a package that the contract does not call. Lock the bytes of workspace.blood, of package.lock at the root, and of package.blood in DIR and in each contract package. A file has its path from the workspace root as its name. Each definition records the directory of its package from the workspace root, and a definition that moves to a different package blocks. The report lists functions of DIR only. |
| Package files and tool | Lock the bytes of package.blood and package.lock. Lock the version number and the store vintage of Blood, but not the build ID. The build ID is different on each platform. An accepted file thus works on a different platform with the same Blood release. If the version line does not have the known form, stop with exit 2. |
| Manifest text | CAAC reads package.blood and package.lock as words, punctuation and strings, to find dependencies and the package name. A word in a comment or in a string is not a dependency. CAAC knows line comments, strings, raw strings and raw identifiers. It reads a raw identifier such as r#Test as the word Test. Blood has no block comments. CAAC does not decode string escapes. In a workspace, a package name with a string escape gives exit 2. |
| Report | Show the old text, the new text and the reason for each change. List each public function without requires and ensures. This list does not block. |
| Private copy | Copy only the .blood files and package.lock to a temporary directory. For a workspace, copy each package.blood, workspace.blood, package.lock of the root, and the sources of DIR and of the packages that it uses, also through test_deps. Write only a comment in place of each other .blood file. Run Blood there with an empty HOME and a cleared environment. PATH stays. CAAC does not write in the checkout. |

## Workflow

```mermaid
flowchart TD
  record[caac code record] --> pending[Pending file outside the checkout]
  pending --> owner{Owner accepts?}
  owner -->|No| pending
  owner -->|Yes| accepted[Accepted contract]
  accepted --> check[caac code check]
  agent[Agent changes the code] --> check
  check --> local{Local dependency?}
  local -->|Yes| members[Read the workspace packages that DIR uses]
  local -->|No| read{Can CAAC read the complete contract?}
  members --> read
  read -->|No| error[Exit 2: error]
  read -->|Yes| same{Same contract?}
  same -->|Yes| pass[Exit 0: passed]
  same -->|No| block[Exit 1: blocked]
  block --> owner
```

## Report codes

| Code | Meaning |
| --- | --- |
| `contract-changed` | A locked definition or a package file changed, or a definition moved to a different package. |
| `contract-added` | The package has a locked definition or a package file that the owner did not accept. |
| `contract-removed` | An accepted definition or package file is not in the package. |
| `acceptance-pending` | The status is not accepted, or the owner has no name. |
| `acceptance-mismatch` | A SHA-256 in the file does not agree with the contract in the file. |
| `tool-changed` | The version number or the store vintage of Blood is different from the accepted value. |

## Errors

CAAC stops with exit 2 in these cases:

- blood check fails, or Blood skips a definition.
- The version line of Blood does not have the known form.
- The output of Blood is not as expected, or Blood does not show each definition exactly one time.
- The lists of definitions or signatures from Blood do not agree. For an impl or a service, this comparison ignores the qualifiers of names, for example std in std.Eq. For other definitions, it permits only the differences that Blood makes in the name of the definition and in the receiver of a method.
- DIR is a workspace root.
- DIR has a local dependency and is below a directory with the name tests of the workspace. Blood omits the files there from its list of public definitions.
- CAAC cannot read the text of package.blood or package.lock, for example because of a block comment or a string that does not end.
- Blood repeats a name. The message gives the two files.
- The package has a local dependency, and no directory above it in the checkout contains workspace.blood.
- Blood does not give DIR for the package name in package.blood, or it gives a dependency a path that is not a package of the workspace.
- package.blood or package.lock has a url that does not start with https, ssh or git@.
- A package without a local dependency has dependencies but no package.lock. Or Blood changes package.lock in the private copy.
- The package contains a symbolic link to a directory or to a .blood file. In a workspace, CAAC refuses a symbolic link, a different letter case or an incorrect line end only in a package that it copies with its sources, in workspace.blood and in package.lock at the root. It ignores them in other directories and does not follow a link. A link that hides a package that DIR uses gives exit 2.
- A file name is different from package.blood, package.lock, workspace.blood or the .blood suffix only in case, in a directory that CAAC does not ignore. Blood can read such a file on storage that ignores case.
- A .blood file or package.lock contains a carriage return without a line feed, or a vertical tab. CAAC permits Windows line ends.
- The accepted file or the blood command is in the checkout. The record command examines the location again before it writes the file.
- The source files are different when CAAC reads them again after Blood runs.
- The sources or the output are larger than the limit, or Blood uses more than 300 seconds.

## Limits

- CAAC does not prove that a function body obeys the contract. Blood checks requires and ensures when the program runs, also in a release build. An incorrect body can pass for some inputs.
- A remote dependency makes network access necessary, because HOME is empty. CAAC does not isolate the network or the file system from Blood. Use a blood command that you trust.
- CAAC does not check who wrote the name of the owner. The accepted file is not signed.
- CAAC does not find a hard link. The accepted file can be a hard link to a file in the checkout. The agent can then change the accepted contract.
- CAAC checks a workspace member without a local dependency alone. It does not read workspace.blood or the other members.
- In a workspace, a change to workspace.blood or to package.lock at the root blocks, also if it is only about a different member.
- A file:// dependency in the root package.lock gives exit 2, also if only a different member uses it.
- Two packages of a workspace that declare the same namespace and the same name give exit 2, also if the definitions are private. Blood does not give the package of a name.
- A parameter or a field with the same name as a function can lock the function.
- Blood also treats a file with the suffix _test.blood as a test file. CAAC stops with exit 2 if such a file contains a definition.
- A different Blood version or store vintage blocks a check. Record the contract again and examine it.
- CAAC does not find a changed blood program that has the same version number and store vintage.
- CAAC trusts the replies of the blood command. It cannot find a definition that Blood omits from all replies.
- CAAC compares the source files two times, before and after Blood runs. It does not find a change that somebody reverses between the two times.
- A new or changed public function in a test file does not block, if no contract uses it. A test file is tests.blood, a file with the suffix _tests.blood or _spec.blood, or a file in a directory with the name tests.
- An interrupt can leave the temporary copy of the sources and a Blood process. Remove the copy and stop the process.
- Blood finds in the body which parts of a mut parameter change. A change in the body can then stop a caller that was correct, although the signature is the same. CAAC does not find this change.
- CAAC reads only Blood code.

## Test with a real Blood command

CI uses recorded output of Blood. Run these commands with an installed Blood to test the real command or to record the output again.

```sh
CAAC_BLOOD=/path/to/blood cargo test --locked --test code_contract -- --ignored
python3 -I tests/fixtures/code-contract/record.py /path/to/blood
```
