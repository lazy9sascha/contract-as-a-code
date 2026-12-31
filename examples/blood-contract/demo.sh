#!/bin/sh
set -eu

for tool in blood caac python3; do
    command -v "$tool" >/dev/null 2>&1 || {
        echo "demo: put $tool on PATH and try again" >&2
        exit 2
    }
done

example=$(CDPATH= cd "$(dirname "$0")" && pwd)
work=$(mktemp -d "${TMPDIR:-/tmp}/caac-blood.XXXXXXXX")
trap 'rm -r "$work"' 0
trap 'exit 2' HUP INT TERM
mkdir "$work/pages"
cp "$example/pages/package.blood" "$example/pages/pages.blood" "$work/pages/"

echo '1. Record the package and accept a copy for this demo only.'
caac code record "$work/pages" --out "$work/pending.json"
python3 -I - "$work" <<'PY'
import json
import sys
from pathlib import Path

work = Path(sys.argv[1])
record = json.loads((work / "pending.json").read_text())
record["acceptance"] = {
    "status": "accepted",
    "owner": "Demo owner",
    "contract_sha256": record["contract_sha256"],
}
(work / "accepted.json").write_text(json.dumps(record, indent=2))
PY

echo '2. Change page_count to (rows - 1) / 25 + 1. Expect a pass.'
sed 's|(rows + 24) / 25|(rows - 1) / 25 + 1|' "$example/pages/pages.blood" > "$work/pages/pages.blood"
if cmp -s "$example/pages/pages.blood" "$work/pages/pages.blood"; then
    echo 'demo: step 2 did not change the body' >&2
    exit 1
fi
caac code check "$work/pages" --accepted "$work/accepted.json"

echo '3. Change fits to return true. Expect a block.'
sed 's/pages \* 25 >= rows/true/' "$work/pages/pages.blood" > "$work/weaker"
mv "$work/weaker" "$work/pages/pages.blood"
if caac code check "$work/pages" --accepted "$work/accepted.json" > "$work/report.json"; then
    echo 'demo: the weakened helper unexpectedly passed' >&2
    exit 1
else
    result=$?
fi
cat "$work/report.json"
[ "$result" -eq 1 ] || exit "$result"
python3 -I - "$work/report.json" <<'PY'
import json
import sys

with open(sys.argv[1]) as file:
    report = json.load(file)
if report["status"] != "blocked" or not any(
    c["code"] == "contract-changed" and c["name"] == "pages.fits" for c in report["changes"]
):
    sys.exit("demo: expected a contract change in pages.fits")
PY
