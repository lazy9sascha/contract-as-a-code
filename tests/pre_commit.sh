#!/bin/sh
set -eu

root=$(cd "$(dirname "$0")/.." && pwd)
scratch=$(mktemp -d "${TMPDIR:-/tmp}/caac-pre-commit.XXXXXX")
trap 'rm -rf "$scratch"' EXIT
trap 'exit 1' HUP INT TERM
unset $(git rev-parse --local-env-vars)
export GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1

mkdir "$scratch/bin" "$scratch/repo"
cat > "$scratch/bin/cargo" <<'CARGO'
#!/bin/sh
set -eu
case $1 in
    build)
        mkdir -p "$CARGO_TARGET_DIR/debug"
        printf '#!/bin/sh\n' > "$CARGO_TARGET_DIR/debug/caac"
        chmod +x "$CARGO_TARGET_DIR/debug/caac"
        ;;
    test)
        if env | grep -E '^GIT_(DIR|WORK_TREE|INDEX_FILE|PREFIX|AUTHOR_)'; then
            echo "Git hook variables reached cargo." >&2
            exit 1
        fi
        git rev-parse --quiet --verify HEAD > /dev/null
        echo run >> "$CARGO_TARGET_DIR/runs"
        sh ./check.sh
        ;;
esac
CARGO
chmod +x "$scratch/bin/cargo"
export PATH="$scratch/bin:$PATH"

cd "$scratch/repo"
git init --quiet
git config user.name "Pre-commit Regression"
git config user.email "pre-commit@example.invalid"
git config commit.gpgSign false
mkdir .githooks examples scripts tests
cp "$root/.gitattributes" .
cp "$root/.githooks/pre-commit" .githooks/
cp "$root/scripts/check-contract-impact.py" scripts/
cp "$root/tests/checkout_bytes.sh" tests/
printf '{"contract": "app.txt", "artifacts": []}\n' > examples/batch-006-review.json
cat > check.sh <<'CHECK'
[ "$(cat app.txt)" = "$(cat lib.txt)" ] && [ "$(cat other.txt)" = ok ]
CHECK
echo one > app.txt
echo one > lib.txt
echo ok > other.txt
git add -- .
git commit --quiet -m "test: create fixture"
git config core.hooksPath .githooks
chmod +x .githooks/pre-commit

state() {
    git ls-files --stage
    git status --porcelain
    git stash list
    git show-ref
    cat app.txt lib.txt other.txt
}

expect_rejected() {
    before=$(state)
    if git commit -m "test: must fail" "$@" > "$scratch/commit.log" 2>&1; then
        cat "$scratch/commit.log"
        echo "Commit unexpectedly succeeded: $*" >&2
        exit 1
    fi
    if ! grep -q "cargo test failed" "$scratch/commit.log" ||
        grep -q "reached cargo" "$scratch/commit.log"; then
        cat "$scratch/commit.log"
        exit 1
    fi
    [ "$(state)" = "$before" ]
}

expect_committed() {
    before=$(cat app.txt lib.txt other.txt; git stash list)
    if ! git commit -m "test: must pass" "$@" > "$scratch/commit.log" 2>&1; then
        cat "$scratch/commit.log"
        exit 1
    fi
    [ "$(cat app.txt lib.txt other.txt; git stash list)" = "$before" ]
}

echo two > app.txt
git add app.txt
echo two > lib.txt
sh check.sh
expect_rejected

git add lib.txt
echo broken > other.txt
echo untracked > notes.txt
if sh check.sh; then
    echo "The working tree must fail here." >&2
    exit 1
fi
expect_committed
[ "$(git show HEAD:other.txt)" = ok ]
[ "$(git status --porcelain)" = " M other.txt
?? notes.txt" ]

git add other.txt
echo three > app.txt
echo three > lib.txt
expect_committed -- app.txt lib.txt
[ "$(git show HEAD:other.txt)" = ok ]
[ "$(git show :other.txt)" = broken ]

git restore --staged --worktree other.txt
echo four > app.txt
echo four > lib.txt
git add lib.txt
expect_rejected -- app.txt
expect_committed -a

mkdir .git/caac-pre-commit/lock
echo five > app.txt
echo five > lib.txt
if git commit -a -m "test: must fail" > "$scratch/commit.log" 2>&1; then
    echo "Commit ignored a locked snapshot." >&2
    exit 1
fi
grep -q "Cannot lock the snapshot" "$scratch/commit.log"
rmdir .git/caac-pre-commit/lock
expect_committed -a

git worktree add --quiet -b linked "$scratch/linked"
cd "$scratch/linked"
[ -f .git ]
echo six > app.txt
git add app.txt
echo six > lib.txt
expect_rejected
git add lib.txt
expect_committed

echo "Pre-commit regression checks passed."
