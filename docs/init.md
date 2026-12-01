# Create a starter contract

[Machine-readable guide](init.json)

Run `caac init` with a new directory name and a title.

```sh
caac init payment-contract --title "Payment retry" --clause-prefix PAY --ci
cd payment-contract
```

Use a nonblank title on one line. The default clause prefix is `APP`. Use uppercase letters in each prefix group, separated by single hyphens.

## Feature map

| File | Use |
| --- | --- |
| `CONTRACT.md` | Edit one starter clause, one case, and one open decision. The draft records owner acceptance as pending. |
| `caac-evidence.example.json` | Bind the starter case to a Cargo integration test. The contract and case fields match the draft. |
| `.github/workflows/caac.yml` | With `--ci`, install CAAC at a pinned commit, upload the HTML feature map, and lint the contract on pushes and pull requests. |

## Check the draft

1. Run `caac lint CONTRACT.md`. The starter draft reports one `open-decision` and exits with code 1. Resolve the decision with the owner and update the clause and case for your project. Lint exits with code 0 when the contract has no diagnostics.
2. Run `caac map --contract CONTRACT.md --format html --output feature-map.html`. Open the report. The starter clause is `unverified` until you supply verified evidence. Choose a new output path for each report.
3. Set your coding agent's MCP server command to `caac mcp`. Use it to check the contract and read verification results.

```mermaid
flowchart LR
    Init["Create the starter draft"] --> Lint["Lint the contract"]
    Lint --> Resolve["Resolve the open decision"]
    Resolve --> Map["Render a feature map"]
    Map --> MCP["Connect the local MCP server"]
```

## Run a contract case

In a Cargo project, set `test_file`, `target`, and `test` in the binding to the path, Cargo integration test target, and exact test name. Update the binding's contract and case fields when you edit the corresponding text. Resolve the open decision before the first evidence run.

```sh
results=$(mktemp -d)
caac evidence run caac-evidence.example.json --out "$results/run"
```

Run the command at the Git checkout root and keep evidence output outside the checkout. For the GitHub Actions template, put the generated files at the repository root. The workflow uploads the feature map before lint, so the map remains available when an open decision blocks lint. [Execution evidence guide](execution-evidence.md) · [Feature map guide](feature-map.md)
