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
| `CONTRACT.md` | Review one starter clause, one case, and one open decision. Owner acceptance remains pending. |
| `caac-evidence.example.json` | Bind the starter case to the included Python command and its JSON observation. |
| `tests/starter_test.py` | Run the example responder with Python 3 and report the response as a JSON observation. |
| `.github/workflows/caac.yml` | With `--ci`, lint, run isolated evidence, and upload an HTML feature map on pushes and pull requests. |

## Verify the starter case

Install Python 3 and Git. For this walkthrough, remove the line starting with `OPEN:` to keep the starter example. For a project contract, resolve the decision with the owner and update the binding when the clause or case changes.

```sh
git init
git add .
git commit -m "Add the starter contract"
caac lint CONTRACT.md
results=$(mktemp -d)
caac evidence run caac-evidence.example.json --out "$results/run" --zero-trust
caac map --contract CONTRACT.md --format html \
  --evidence-binding caac-evidence.example.json --evidence-run "$results/run" \
  --output "$results/map.html"
```

Open `map.html` in the results directory. The starter clause shows `1/1 cases verified`. The map validates the saved receipt. To replay the case independently, run `caac evidence check caac-evidence.example.json --out "$results/run" --zero-trust`.

Use an output directory outside the checkout. Run the generated workflow with the starter files at the repository root. An unresolved decision blocks lint and stops the workflow before execution.

```mermaid
flowchart LR
    Init["Generate the contract, binding, and Python test"] --> Resolve["Resolve the open decision"]
    Resolve --> Commit["Commit the starter files"]
    Commit --> Lint["Lint the contract"]
    Lint --> Run["Run the bound case with isolation"]
    Run --> Map["Render the map with case coverage"]
```

[Execution evidence guide](execution-evidence.md) · [Feature map guide](feature-map.md)
