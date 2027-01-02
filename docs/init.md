# Create a contract draft

[Machine-readable guide](init.json)

Use `caac init` with an existing Python project or a new directory. Both modes create a draft with owner acceptance pending. Neither mode runs the test or overwrites files.

Use a nonblank title on one line. The default clause prefix is `APP`. Use uppercase letters in each prefix group, separated by single hyphens.

## Start from an existing Python test

Run this command in the Git checkout root. This example uses a tracked `calculator.py` and a tracked `tests/test_sum.py` that declares `test_sum`.

```sh
caac init --from-project . --title "Calculator" --test-file tests/test_sum.py
```

Omit `--test-file` if Git tracks one eligible test file. With several files, choose a path relative to the checkout root. This mode accepts neither an output directory nor `--ci`.

CAAC lists up to 4,096 tracked Python paths. It selects regular `test_*.py` or `*_test.py` files without symbolic links or hidden components. Paths can contain letters, numbers, periods, underscores, spaces, slashes and hyphens. A path cannot start with a hyphen.

CAAC rejects populated Git submodules before writing either file. Verification cannot capture their contents. Use a separate checkout with uninitialized submodules if the test can run without them.

CAAC parses only the selected test file, up to 1 MiB. The `OPEN:` line points to a possible test and its first direct assertion, if present. CAAC first looks for a module-level `test_*` function, or a `test_*` method in a `Test*` class without a declared `__init__` or `__new__`. Only if there is none, CAAC looks for a `test_*` method in a class that derives from `unittest.TestCase` or `unittest.IsolatedAsyncioTestCase`, directly or through classes in the same file. Such a class can have any name and can declare `__init__`.

CAAC does not select such a `TestCase` class in these cases, and the error names the class and the reason:

- CAAC finds no `TestCase` base in the file, and a base class comes from another module. This refusal applies only to `TestCase` classes. A `Test*` class with such a base works as before.
- The class is in conditional code, or only conditional code binds its base name. `if` and `try` blocks are examples of conditional code.
- A direct statement `__test__ = False` is in the class body. Classes that derive from it can still qualify.
- A later `del`, import, assignment, function or class at module level takes the class name.

CAAC reads only the selected file and does not run it. These are limits of that reading. CAAC does not see `__test__ = False` on a method, or `__test__ = False` that a class inherits. It does not see other forms of these statements, such as `__test__ = (False)` or a loop variable that takes the class name. It does not accept a base class that gets a new name through an assignment.

Confirm collection under your pytest settings. The draft lists up to five tracked Python sources for review. These paths do not establish test coverage.

1. Inspect the test, its assertions and the command in `caac-evidence.example.json`.
2. Confirm the intended behavior with the owner. Replace the `OPEN:` line with the decision.
3. Update the binding if you change the clause or case. Keep their text identical in both files.
4. Activate a virtual environment with pytest and the project dependencies on `PATH`. Verification clears `PYTHONPATH` and uses a temporary home directory. Check that `python3` imports the intended checkout code. If needed, configure [pytest's pythonpath](https://docs.pytest.org/en/7.1.x/reference/reference.html#confval-pythonpath) in a tracked file with pytest 7 or later. Adding `src/` can hide a module of the same name at the checkout root.

   If the project has a `src` directory, the first `caac verify` can fail with `ModuleNotFoundError`, because CAAC clears `PYTHONPATH`. Add `src` to `pythonpath` in the tracked settings file that pytest already uses. If there is none, create `pytest.ini`.

   ```ini
   # pytest.ini or tox.ini. In setup.cfg, the section is [tool:pytest].
   [pytest]
   pythonpath = src
   ```

   ```toml
   # pyproject.toml
   [tool.pytest.ini_options]
   pythonpath = ["src"]
   ```

   `caac init --from-project` prints this hint if the project has the directory `src` and no tracked pytest settings file contains the word `pythonpath`. The settings files are `pytest.toml`, `.pytest.toml`, `pytest.ini`, `.pytest.ini`, `pyproject.toml`, `tox.ini` and `setup.cfg` in the checkout root. CAAC does not read a settings file larger than 1 MiB.

5. Lint the draft. Commit the two files and verify from a clean checkout.

```sh
caac lint CONTRACT.md
git add CONTRACT.md caac-evidence.example.json
git commit -m "Bind the calculator test"
caac verify
```

The binding embeds a small Python runner in the `python3 -B -c` argument. The runner needs pytest 6.1 or later. It passes the selected path to pytest as a separate argument. A [pytest hook](https://docs.pytest.org/en/stable/reference/reference.html#std-hook-pytest_runtest_logreport) checks the test reports for that file.

Verification requires pytest exit status 0 and at least one passing test in the selected file. Skips, expected failures (`XFAIL`) and unexpected passes (`XPASS`) do not count. When pytest exits successfully without a qualifying pass, the runner exits 1 and explains why in `run/test.stderr`. Review the results to confirm that the tests cover the intended behavior.

The default binding runs the original code twice. To check a deliberate change, add a [negative control](execution-evidence.md#check-that-a-test-detects-a-regression) before committing. Keep `require_test_failure` set to `true`. In the changed run, the body of a test in the selected file must fail. Collection errors, skipped tests, unexpected passes and errors in setup, teardown or cleanup cannot establish detection. The runner turns off the parallel workers of `pytest-xdist`, because it examines the traceback in its own process.

## Start in a new directory

```sh
caac init payment-contract --title "Payment retry" --clause-prefix PAY --ci
cd payment-contract
```

## Feature map

| File | Existing Python project | New directory |
| --- | --- | --- |
| `CONTRACT.md` | Review the selected test and the open decision. | Review one starter clause, one case and one open decision. |
| `caac-evidence.example.json` | Require a successful pytest run and at least one passing test in the selected file. | Run the included Python command and check its JSON observation. |
| `tests/starter_test.py` | No new test. | Return the request text as a JSON observation. |
| `.github/workflows/caac.yml` | No new workflow. | With `--ci`, lint, run isolated evidence and upload the HTML map on pushes and pull requests. |

## Verify the starter case

Install Python 3 and Git. For this walkthrough, remove the line starting with `OPEN:` to keep the starter example. For a project contract, resolve the decision with the owner.

```sh
git init
git add .
git commit -m "Add the starter contract"
caac verify
```

## Read the result

From either checkout root, `caac verify` uses `caac-evidence.example.json` by default. Review the binding before verification. The command runs with your permissions. CAAC runs the case and replays it in separate checkout copies. An unresolved decision blocks execution.

Each verification uses a fresh results directory outside the checkout. On success, open the printed `map.html` path. The map checks the saved receipt and shows `1/1 cases verified`. Owner acceptance remains a separate decision.

```mermaid
flowchart LR
    Existing["Select a tracked Python test"] --> Review["Review the draft and binding"]
    New["Generate the starter test"] --> Review
    Review --> Resolve["Resolve the open decision"]
    Resolve --> Commit["Commit the files"]
    Commit --> Verify["Run caac verify in a clean checkout"]
    Verify -->|Run and replay pass| Map["Open the HTML map"]
    Verify -->|Blocked| Inspect["Inspect the diagnostics and available logs"]
```

[Execution evidence guide](execution-evidence.md) · [Feature map guide](feature-map.md)
