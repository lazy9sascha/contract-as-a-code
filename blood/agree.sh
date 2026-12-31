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
    for directory in "$fixtures"/*/package examples/blood-contract/pages; do
        name=${directory#"$fixtures"/}
        name=${name%/package}
        [ "$directory" = examples/blood-contract/pages ] && name=example-pages
        compare_record "record-$name" "$directory" &
        limit
    done
    wait
    running=0
fi

if [ "$part" != record ]; then
    for base in base view-base; do
        cp -R "$fixtures/$base/package" "$scratch/accepted/$base" || exit 2
        record=$scratch/accepted/$base.json
        "$rust" code record "$scratch/accepted/$base" --out "$record.pending" >/dev/null || exit 2
        sha=$(sed -n 's/^  "contract_sha256": "\([0-9a-f]*\)",$/\1/p' "$record.pending")
        [ -n "$sha" ] || { echo "No contract SHA-256 for $base" >&2; exit 2; }
        sed -e 's/^    "status": "pending",$/    "status": "accepted",/' \
            -e 's/^    "owner": "",$/    "owner": "Package owner",/' \
            -e "s/^    \"contract_sha256\": \"\"\$/    \"contract_sha256\": \"$sha\"/" \
            "$record.pending" >"$record" || exit 2
    done
    for directory in "$fixtures"/*/package; do
        name=${directory#"$fixtures"/}
        name=${name%/package}
        case $name in base | view-base) continue ;; esac
        for base in base view-base; do
            compare_check "check-$name-against-$base" "$directory" "$scratch/accepted/$base.json" &
            limit
        done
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
