#!/bin/sh
# Compare the Blood program with the Rust program. Both find `blood` on PATH.
# Usage: sh blood/agree.sh RUST_CAAC BLOOD_CAAC [record|check]
# Exit 0: no difference. Exit 1: a difference. Exit 2: the comparison cannot run.
set -u

usage() {
    echo 'Usage: agree.sh RUST_CAAC BLOOD_CAAC [record|check]' >&2
    exit 2
}

[ $# -eq 2 ] || [ $# -eq 3 ] || usage
part=${3:-all}
case $part in all | record | check) ;; *) usage ;; esac

absolute() {
    [ -x "$1" ] || { echo "Not a program: $1" >&2; exit 2; }
    echo "$(cd "$(dirname "$1")" && pwd -P)/$(basename "$1")"
}
rust=$(absolute "$1") || exit 2
blood=$(absolute "$2") || exit 2

cd "$(dirname "$0")/.." || exit 2
fixtures=tests/fixtures/code-contract
scratch=$(mktemp -d) || exit 2
scratch=$(cd "$scratch" && pwd -P) || exit 2
trap 'rm -rf "$scratch"' EXIT
trap 'exit 2' HUP INT TERM

same_json() {
    cmp -s "$1" "$2" || python3 -I -c '
import json, sys
left, right = (json.load(open(path, encoding="utf-8")) for path in sys.argv[1:])
sys.exit(left != right)' "$1" "$2" 2>/dev/null
}

# compare_record LABEL DIRECTORY
compare_record() {
    out=$scratch/result/$1
    "$rust" code record "$2" --out "$out.rust" >/dev/null 2>"$out.rust-error"
    rust_exit=$?
    "$blood" record "$2" --out "$out.blood" >/dev/null 2>"$out.blood-error"
    blood_exit=$?
    if [ "$rust_exit" -eq 0 ] && [ "$blood_exit" -eq 0 ] && cmp -s "$out.rust" "$out.blood"; then
        return
    fi
    {
        echo "DIFFERENCE $1: Rust exit $rust_exit, Blood exit $blood_exit"
        cat "$out.rust-error" "$out.blood-error"
        if [ -f "$out.rust" ] && [ -f "$out.blood" ]; then
            diff "$out.rust" "$out.blood" | head -20
        fi
    } >"$out.difference"
}

# compare_check LABEL DIRECTORY ACCEPTED
compare_check() {
    out=$scratch/result/$1
    "$rust" code check "$2" --accepted "$3" >"$out.rust" 2>"$out.rust-error"
    rust_exit=$?
    "$blood" check "$2" --accepted "$3" >"$out.blood" 2>"$out.blood-error"
    blood_exit=$?
    if [ "$rust_exit" -eq "$blood_exit" ] && same_json "$out.rust" "$out.blood"; then
        return
    fi
    {
        echo "DIFFERENCE $1: Rust exit $rust_exit, Blood exit $blood_exit"
        cat "$out.rust-error" "$out.blood-error"
        diff "$out.rust" "$out.blood" | head -20
    } >"$out.difference"
}

# compare_refusal LABEL DIRECTORY PROGRAMS TEMPORARY
# Both programs must refuse the package with the same message.
compare_refusal() {
    out=$scratch/result/$1
    PATH=$3:$PATH TMPDIR=$4 "$rust" code record "$2" --out "$out.rust" >/dev/null 2>"$out.rust-error"
    rust_exit=$?
    PATH=$3:$PATH TMPDIR=$4 "$blood" record "$2" --out "$out.blood" >/dev/null 2>"$out.blood-error"
    blood_exit=$?
    if [ "$rust_exit" -eq 2 ] && [ "$blood_exit" -eq 2 ] && cmp -s "$out.rust-error" "$out.blood-error"; then
        return
    fi
    {
        echo "DIFFERENCE $1: Rust exit $rust_exit, Blood exit $blood_exit"
        cat "$out.rust-error" "$out.blood-error"
    } >"$out.difference"
}

# The directory of a fixture that the Rust tests select.
selected() {
    case $1 in
        workspace*) echo "$fixtures/$1/checkout/app" ;;
        *) echo "$fixtures/$1/package" ;;
    esac
}
names=
for directory in "$fixtures"/*/package; do
    name=${directory#"$fixtures"/}
    names="$names ${name%/package}"
done

running=0
total=0
limit() {
    total=$((total + 1))
    running=$((running + 1))
    if [ "$running" -ge 4 ]; then
        wait
        running=0
    fi
}

mkdir "$scratch/result" "$scratch/accepted" || exit 2

if [ "$part" != check ]; then
    for name in $names; do
        compare_record "record-$name" "$(selected "$name")" &
        limit
    done
    compare_record record-example-pages examples/blood-contract/pages &
    limit
    wait
    running=0

    # On a file system that ignores letter case, `repo` and `Repo` are the same directory.
    checkout=$scratch/case/Repo
    other=$scratch/case/repo
    mkdir -p "$checkout/.git" "$checkout/bin" "$checkout/tmp" "$scratch/case/tools" || exit 2
    cp -R examples/blood-contract/pages "$checkout/pkg" || exit 2
    real=$(command -v blood) || { echo 'Put blood in PATH' >&2; exit 2; }
    printf '#!/bin/sh\nexec "%s" "$@"\n' "$real" >"$checkout/bin/blood" || exit 2
    chmod 755 "$checkout/bin/blood" || exit 2
    if [ -d "$other" ]; then
        tools=$scratch/case/tools
        compare_refusal record-blood-in-checkout-by-path "$checkout/pkg" "$other/bin" "$scratch" &
        limit
        compare_refusal record-blood-in-checkout-by-root "$other/pkg" "$checkout/bin" "$scratch" &
        limit
        compare_refusal record-temporary-in-checkout-by-path "$checkout/pkg" "$tools" "$other/tmp" &
        limit
        compare_refusal record-temporary-in-checkout-by-root "$other/pkg" "$tools" "$checkout/tmp" &
        limit
        wait
        running=0
    fi
fi

if [ "$part" != record ]; then
    # A workspace is in this checkout, so that both programs find it above the package.
    bases='base view-base workspace workspace-test-use workspace-before-move'
    for base in $bases; do
        case $base in
            workspace*) directory=$(selected "$base") ;;
            *)
                directory=$scratch/accepted/$base
                cp -R "$(selected "$base")" "$directory" || exit 2
                ;;
        esac
        record=$scratch/accepted/$base.json
        "$rust" code record "$directory" --out "$record.pending" >/dev/null || exit 2
        sha=$(sed -n 's/^  "contract_sha256": "\([0-9a-f]*\)",$/\1/p' "$record.pending")
        [ -n "$sha" ] || { echo "No contract SHA-256 for $base" >&2; exit 2; }
        sed -e 's/^    "status": "pending",$/    "status": "accepted",/' \
            -e 's/^    "owner": "",$/    "owner": "Package owner",/' \
            -e "s/^    \"contract_sha256\": \"\"\$/    \"contract_sha256\": \"$sha\"/" \
            "$record.pending" >"$record" || exit 2
    done
    for name in $names; do
        case $name in
            base | view-base) continue ;;
            workspace*) against=$bases ;;
            *) against='base view-base' ;;
        esac
        for base in $against; do
            compare_check "check-$name-against-$base" "$(selected "$name")" "$scratch/accepted/$base.json" &
            limit
        done
    done
    # A lone surrogate escape is not valid JSON. A surrogate pair is. sed reads \\ as one backslash.
    for owner in 'lone-surrogate \\uD800' 'surrogate-pair \\uD83D\\uDE00'; do
        out=$scratch/accepted/${owner%% *}.json
        sed "s/\"owner\": \"Package owner\"/\"owner\": \"${owner#* }\"/" "$scratch/accepted/base.json" >"$out" || exit 2
        compare_check "check-owner-${owner%% *}" "$scratch/accepted/base" "$out" &
        limit
    done
    # Each text is a status. Only `accepted` accepts the contract.
    for status in rejected Accepted ''; do
        out=$scratch/accepted/status-$status.json
        sed "s/\"status\": \"accepted\"/\"status\": \"$status\"/" "$scratch/accepted/base.json" >"$out" || exit 2
        compare_check "check-status-${status:-empty}" "$scratch/accepted/base" "$out" &
        limit
    done
    wait
fi

differences=0
for difference in "$scratch"/result/*.difference; do
    [ -f "$difference" ] || continue
    cat "$difference"
    differences=$((differences + 1))
done
echo "$total comparisons, $differences differences"
[ "$total" -gt 0 ] || exit 2
[ "$differences" -eq 0 ]
