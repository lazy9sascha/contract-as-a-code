"""Record the output of a real Blood command for the code contract tests.

Usage: python3 -I record.py BLOOD
"""
import concurrent.futures
import json
import pathlib
import shutil
import subprocess
import sys
import tempfile

HERE = pathlib.Path(__file__).resolve().parent
BASE = {
    "package.blood": """Package {
    name: "pages"
    version: "0.1.0"
}
""",
    "pages.blood": """namespace pages

const PAGE: u64 = 25
const LIMIT: u64 = default_limit()

type Rows = u64 where self <= 1000000
type Batch = u64 where in_batch(self)

pub struct Report { pub rows: Rows, pub pages: u64 }
pub struct Empty { at: u64 }

fn fits(rows: u64, pages: u64) -> bool { pages * PAGE >= rows }
priv fn is_tight(rows: u64, pages: u64) -> bool { pages == 0 || row_before(pages) < rows }
priv fn row_before(page: u64) -> u64 { (page - 1) * PAGE }
priv fn default_limit() -> u64 { 40 }
priv fn in_batch(size: u64) -> bool { size < LIMIT }

/// Count the pages that hold all rows.
pub fn page_count(rows: Rows) -> u64
    requires rows > 0
    ensures { pages => fits(rows, pages) && is_tight(rows, pages) }
{
    (rows + 24) / 25
}

pub fn report(rows: Rows) -> Report { Report { rows, pages: page_count(rows) } }

pub fn first_row(page: u64) -> u64 fails { Empty } {
    if page == 0 { fail Empty { at: page } } else { (page - 1) * PAGE }
}

@overflow(wrap)
pub fn mix(a: u64, b: u64) -> u64 { a * 31 + b }

pub fn label(name: str) -> u64
    requires name != "a  b"
{
    name.len()
}

pub fn known_rows(rows: u64) -> u64
    requires is_known(rows)
{
    rows
}

priv fn min_pages() -> u64 {
    // Do not use spare here.
    10
}
pub fn max_pages() -> u64 { 500 }
priv fn take_floor() -> u64 { 2 }
priv fn no_rows() -> Vec<u64> { [] }
priv fn text_floor() -> u64 { count"ab" }

pub fn reserve(pages: u64, floor: u64 = min_pages(), cap: u64 = max_pages(), known: u64 = known_floor()) -> u64
    requires pages >= floor && pages <= cap && known > 0
    ensures { reserved => reserved >= floor }
{
    pages
}

pub fn Report.take(report: Report, taken: u64, floor: u64 = take_floor()) -> u64
    requires taken >= floor
{
    taken
}

fn above(value: i64, low: i64 = 0) -> bool { value > low }

pub fn shift(value: i64) -> i64
    requires value > 0
    ensures { moved => above(moved -1) }
{
    value + 1
}

pub fn first_page(rows: Vec<u64>=no_rows(), floor: u64 = rules.first_floor(), text: u64 = text_floor()) -> u64
    requires floor > 0 && text > 0
{
    rows.len() + floor
}
""",
    "money.blood": """namespace pages

pub struct Money { pub cents: u64 }

impl std.Eq for Money { fn eq(a: Money, b: Money) -> bool { same_cents(a, b) } }

priv fn same_cents(a: Money, b: Money) -> bool { a.cents == b.cents }

pub fn copy_money(a: Money) -> Money
    ensures { copy => copy == a }
{
    Money { cents: a.cents }
}

pub service Store { fn load(id: u64) -> u64 }

pub layer Store.Fixed: Store { fn load(id: u64) -> u64 { id } }
""",
    "rules.blood": """namespace pages.rules

pub fn first_floor() -> u64 { 3 }

pub struct Count { total: u64 }
fn Count.lit(mut count: Count, chunk: str) { count.total += chunk.len() }
fn Count.val(mut count: Count, value: u64) { count.total += value }
fn Count.finish(move count: Count) -> u64 { count.total }

namespace pages.count

@interpolator
fn begin(holes: u64, bytes: u64) -> pages.rules.Count { pages.rules.Count { total: 0 } }
""",
    "pages_tests.blood": """namespace pages

fn is_known(rows: u64) -> bool { rows < 100 }

fn sample() -> u64 { 26 }

fn known_floor() -> u64 { 7 }

impl std.Eq for Empty { fn eq(a: Empty, b: Empty) -> bool { a.at == b.at } }

test "a sample needs two pages" { assert page_count(Rows(sample())) == 2 }
""",
}
PAGES, MONEY, RULES, TESTS = "pages.blood", "money.blood", "rules.blood", "pages_tests.blood"
ENSURES = "ensures { pages => fits(rows, pages) && is_tight(rows, pages) }"
FITS = "fn fits(rows: u64, pages: u64) -> bool { pages * PAGE >= rows }"
FIRST_ROW = "pub fn first_row("
VIEWS = """pub struct Title { text: view str }
priv fn is_long(text: str) -> bool { text.len() > 9 }
pub fn pick(a: str, b: str) -> view str { if is_long(a) { a } else { a[1..] } }
pub fn find(a: str) -> Option<view str> { .None }
pub fn tail(a: str) -> str { "" }
pub fn title(a: str, b: str) -> Title { Title { text: a } }
pub fn collect(mut names: Vec<view str>, move name: view str) { names.clear() }
pub fn choose(a: str, b: str) -> view str from { a, b } { a }
pub fn copy_name(a: str, b: str) -> Option<str> { .Some(a.clone()) }

"""
VARIANTS = {
    "base": [],
    "body": [
        (PAGES, "(rows + 24) / 25", "// A new body\n    let last = rows + 24\n    last / 25"),
        (PAGES, "{\n    pages\n}", "{\n    pages + 1\n}"),
        (PAGES, "{\n    taken\n}", "{\n    taken + 1\n}"),
        (TESTS, "{ 26 }", "{ 27 }"),
    ],
    "spaces": [
        (PAGES, "requires rows > 0\n    " + ENSURES,
         "requires   rows>0 ensures {pages=>fits( rows,pages )&&\n        is_tight(rows,pages)}"),
        (PAGES, "{ pages * PAGE >= rows }", "{\n    pages*PAGE  >=  rows\n}"),
    ],
    "private-helper-added": [
        (PAGES, "(rows + 24) / 25\n}", "round_up(rows)\n}\n\npriv fn round_up(rows: u64) -> u64 { (rows + 24) / 25 }"),
    ],
    "ensures-weaker": [(PAGES, ENSURES, "ensures { pages => fits(rows, pages) }")],
    "requires-removed": [(PAGES, "    requires rows > 0\n", "")],
    "where-wider": [(PAGES, "self <= 1000000", "self <= 2000000")],
    "string-spaces": [(PAGES, '"a  b"', '"a b"')],
    "helper-weaker": [(PAGES, FITS, FITS.replace("{ pages", "{ true || pages"))],
    "private-helper-weaker": [(PAGES, "{ pages == 0 ||", "{ true || pages == 0 ||")],
    "nested-helper-weaker": [(PAGES, "{ (page - 1) * PAGE }\npriv", "{ 0 * page }\npriv")],
    "private-helper-takes-name": [(PAGES, "pub fn report", "priv fn rows() -> u64 { 1 }\n\npub fn report")],
    "test-impl-weaker": [(TESTS, "{ a.at == b.at }", "{ true || a.at == b.at }")],
    "test-helper-weaker": [(TESTS, "{ rows < 100 }", "{ true || rows < 100 }")],
    "type-function-weaker": [(PAGES, "{ size < LIMIT }", "{ true || size < LIMIT }")],
    "constant-function-changed": [(PAGES, "{ 40 }", "{ 41 }")],
    "eq-function-weaker": [(MONEY, "{ a.cents == b.cents }", "{ true || a.cents == b.cents }")],
    "default-private-weaker": [(PAGES, "    10\n", "    0\n")],
    "default-public-weaker": [(PAGES, "{ 500 }", "{ 900 }")],
    "default-method-weaker": [(PAGES, "take_floor() -> u64 { 2 }", "take_floor() -> u64 { 0 }")],
    "default-test-file-weaker": [(TESTS, "{ 7 }", "{ 1 }")],
    "default-namespace-weaker": [(RULES, "{ 3 }", "{ 1 }")],
    "default-without-space-weaker": [(PAGES, "Vec<u64> { [] }", "Vec<u64> { [1] }")],
    "default-interpolator-weaker": [(RULES, "{ count.total }", "{ count.total + 9 }")],
    "default-function-replaced": [
        (TESTS, "fn known_floor() -> u64 { 7 }\n", ""),
        (PAGES, "pub fn max_pages", "priv fn known_floor() -> u64 { 1 }\npub fn max_pages"),
    ],
    "constant-changed": [(PAGES, "PAGE: u64 = 25", "PAGE: u64 = 26")],
    "constant-private": [(PAGES, "const PAGE", "priv const PAGE")],
    "function-private": [(PAGES, "pub fn mix", "priv fn mix")],
    "comment-name-added": [(PAGES, "pub fn report", "priv fn spare() -> u64 { 1 }\n\npub fn report")],
    "line-break-added": [(PAGES, "above(moved -1)", "above(moved\n        -1)")],
    "attribute-in-comment": [(PAGES, "@overflow(wrap)", "// @overflow(wrap)")],
    "attribute-removed": [(PAGES, "@overflow(wrap)\n", "")],
    "field-added": [(PAGES, "pub pages: u64 }", "pub pages: u64, pub last: u64 = 0 }")],
    "error-added": [
        (PAGES, "fails { Empty }", "fails { Empty, TooFar }"),
        (PAGES, "pub struct Empty", "pub struct TooFar { at: u64 }\npub struct Empty"),
    ],
    "function-added": [(PAGES, "pub fn report", "pub fn extra() -> u64 { 1 }\n\npub fn report")],
    "function-removed": [(PAGES, "@overflow(wrap)\npub fn mix(a: u64, b: u64) -> u64 { a * 31 + b }\n\n", "")],
    "view-base": [(PAGES, FIRST_ROW, VIEWS + FIRST_ROW)],
    "view-body": [(PAGES, FIRST_ROW, VIEWS
        .replace("else { a[1..] }", "else { b }")
        .replace("text.len() > 9", "text.len() > 8")
        .replace("{ .None }", "{ .Some(a) }")
        .replace('{ "" }', "{ a[1..] }")
        .replace("text: a }", "text: b }")
        .replace("names.clear()", "names.push(move name)")
        .replace("from { a, b } { a }", "from { a, b } { b }")
        .replace("a.clone()", "b.clone()") + FIRST_ROW)],
    "layer-body": [(MONEY, "-> u64 { id } }", "-> u64 { id + 1 } }")],
}


WORKSPACE = {
    "workspace.blood": """Workspace {
    members: ["app", "money", "rules", "helper", "other"]
}
""",
    "package.lock": "Lock {\n  deps: []\n}\n",
    "app/package.blood": """Package {
    name: "app"
    version: "0.1.0"
    deps: [Dep { name: "money" }]
    test_deps: [Dep { name: "helper" }]
}
""",
    "app/app.blood": """namespace app

pub fn settle(coin: money.Coin, amount: money.Amount) -> money.Coin
    requires money.holds(coin, amount)
    ensures { paid => paid == coin }
{
    coin
}
""",
    "app/app_tests.blood": """namespace app

test "helper can sample" { assert helper.sample() == 26 }
""",
    "money/package.blood": """Package {
    name: "money"
    version: "0.1.0"
    deps: [Dep { name: "rules" }]
}
""",
    "money/money.blood": """namespace money

pub const LIMIT: u64 = 1000

pub type Amount = u64 where self <= LIMIT

pub struct Coin { pub cents: u64 }

impl std.Eq for Coin {
    fn eq(a: Coin, b: Coin) -> bool { a.cents == b.cents }
}

pub fn holds(coin: Coin, amount: Amount) -> bool { rules.accepts(amount) && coin.cents <= LIMIT }

pub fn unused_total(coin: Coin) -> u64 { coin.cents + 1 }
""",
    "money/tests/samples.blood": """namespace money

pub fn sample_cents() -> u64 { 5 }

test "a sample is small" { assert sample_cents() < LIMIT }
""",
    "rules/package.blood": """Package {
    name: "rules"
    version: "0.1.0"
}
""",
    "rules/rules.blood": """namespace rules

pub fn accepts(value: u64) -> bool { value <= 1000 }
""",
    "helper/package.blood": """Package {
    name: "helper"
    version: "0.1.0"
}
""",
    "helper/helper.blood": """namespace helper

pub fn sample() -> u64 { 26 }
""",
    "other/package.blood": """Package {
    name: "other"
    version: "0.1.0"
    src: "lib"
}
""",
    "other/lib/other.blood": """namespace other

pub fn marker() -> u64 { 9 }
""",
}
USED = ("app", "money", "rules", "helper")
TEST_USE = {
    "workspace.blood": """Workspace {
    members: ["app", "helper", "units"]
}
""",
    "app/package.blood": """Package {
    name: "app"
    version: "0.1.0"
    test_deps: [Dep { name: "helper", source: .Path { path: "../helper" } }]
}
""",
    "app/app.blood": """namespace app

pub fn checked(value: u64) -> u64
    requires is_ok(value)
{
    value
}
""",
    "app/app_tests.blood": """namespace app

fn is_ok(value: u64) -> bool { helper.good(value) }
""",
    "helper/package.blood": """Package {
    name: "helper"
    version: "0.1.0"
    deps: [Dep { name: "units" }]
}
""",
    "helper/helper.blood": """namespace helper

pub struct Level { pub n: u64 }

impl std.Eq for Level {
    fn eq(a: Level, b: Level) -> bool { a.n == b.n && units.always() }
}

pub fn good(x: u64) -> bool { Level { n: x } == Level { n: x } && x > units.floor() }

pub fn unused() -> u64 { 3 }
""",
    "units/package.blood": """Package {
    name: "units"
    version: "0.1.0"
}
""",
    "units/units.blood": """namespace units

pub struct Mark { pub n: u64 }

impl std.Eq for Mark {
    fn eq(a: Mark, b: Mark) -> bool { a.n == b.n }
}

pub fn floor() -> u64 { 1 }

pub fn always() -> bool { true }

pub fn spare() -> u64 { 2 }
""",
}
UNREAD = "// CAAC does not read this package.\n"


TRAIT = """namespace helper

pub trait Sanity { fn verify_val(x: Self) -> bool }

impl Sanity for u64 { fn verify_val(x: u64) -> bool { x > 10 } }
"""
SETTLE = """namespace app

pub fn settle(x: u64) -> u64
    requires ok(x)
{
    x
}
"""
OK = """namespace app

fn ok(x: u64) -> bool { x.verify_val() }
"""
BATCHES = """    batches: [Batch { name: "checks", marks: [.Test], include: ["app/checks.blood"] }]
"""
RAW_BATCHES = """    batches: [
        Batch { name: "checks", marks: [.r#Test], include: ["app/checks.blood"] }
        Batch { name: "main", include: ["app/app.blood"] }
    ]
"""


def dot_call(file, batches=""):
    """A contract calls a method of a trait that only a test file can reach."""
    return {
        "workspace.blood": 'Workspace {\n    members: ["app", "helper"]\n}\n',
        "app/package.blood": 'Package {\n    name: "app"\n    test_deps: [Dep { name: "helper" }]\n' + batches + "}\n",
        "app/app.blood": SETTLE,
        "app/" + file: OK,
        "helper/package.blood": 'Package {\n    name: "helper"\n}\n',
        "helper/helper.blood": TRAIT,
    }


def moved(directory):
    """A struct that the contract of app uses is in the given package."""
    return {
        "workspace.blood": 'Workspace {\n    members: ["app", "money"]\n}\n',
        "app/package.blood": 'Package {\n    name: "app"\n    deps: [Dep { name: "money" }]\n}\n',
        "app/app.blood": """namespace app

pub fn keep(s: secret.Secret, x: u64) -> secret.Secret
    requires money.ok(x)
{
    s
}
""",
        "money/package.blood": 'Package {\n    name: "money"\n}\n',
        "money/money.blood": "namespace money\n\npub fn ok(x: u64) -> bool { x > 0 }\n",
        directory + "/secret.blood": "namespace secret\n\npub struct Secret { priv cents: u64 }\n",
    }


TESTS_DIRECTORY = {
    "workspace.blood": 'Workspace {\n    members: ["app", "tests/money"]\n}\n',
    "app/package.blood": 'Package {\n    name: "app"\n    deps: [Dep { name: "money" }]\n}\n',
    "app/app.blood": """namespace app

pub fn keep(x: u64) -> u64
    requires money.ok(x)
{
    x
}
""",
    "tests/money/package.blood": 'Package {\n    name: "money"\n}\n',
    "tests/money/money.blood": "namespace money\n\npub fn ok(x: u64) -> bool { x > 0 }\n",
}
LAYER = """namespace p

pub service Store { fn load() -> u64 }

pub layer Store.Fixed: Store { fn load() -> u64 { raw() } }

priv fn raw() -> u64 { 10 }

fn lowest() -> u64 { provide { Store.Fixed } { Store.load() } }

pub fn f(x: u64, floor: u64 = lowest()) -> u64
    requires x >= floor
{
    x
}
"""
UNREACHED = LAYER.replace("floor: u64 = lowest()", "floor: u64 = 1")
LAYERS = {
    "layer-reached": LAYER,
    "layer-private": LAYER.replace("pub layer", "priv layer"),
    "layer-unreached": UNREACHED,
}


def sources(changes):
    files = dict(BASE)
    for name, old, new in changes:
        assert files[name].count(old) == 1, (name, old)
        files[name] = files[name].replace(old, new)
    return files


def dump(path, value, key=None):
    """Write one definition on each line."""
    items = value[key] if key else value
    lines = ",\n".join(json.dumps(item, ensure_ascii=False) for item in items)
    text = f"[\n{lines}\n]"
    if key:
        rest = {name: other for name, other in value.items() if name != key}
        text = f"{json.dumps(rest)[:-1]}, {json.dumps(key)}: {text}}}"
    path.write_text(text + "\n", encoding="utf-8")


def write_tree(root, files):
    for file, text in files.items():
        path = root / file
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text, encoding="utf-8")


def record(blood, name, files, members=()):
    """Record the replies to a private copy that contains the files."""
    target = HERE / name
    recorded = target / "recorded"
    shutil.rmtree(recorded, ignore_errors=True)
    recorded.mkdir(parents=True)
    package = target / "package"
    shutil.rmtree(package, ignore_errors=True)
    write_tree(package, files)
    with tempfile.TemporaryDirectory() as scratch:
        scratch = pathlib.Path(scratch).resolve()
        (scratch / "home").mkdir()
        shutil.copytree(package, scratch / "source")

        def run(*arguments):
            result = subprocess.run(
                [blood, *arguments], cwd=scratch / "source", capture_output=True, text=True,
                env={"HOME": str(scratch / "home"), "PATH": "/usr/bin:/bin"},
            )
            if result.returncode != 0:
                sys.exit(f"{name}: {arguments}\n{result.stdout}{result.stderr}")
            return result.stdout

        (recorded / "version.txt").write_text(run("-V"), encoding="utf-8")
        for member in members:
            (recorded / f"info-{member}.json").write_text(run("--json", "pkg", "info", member), encoding="utf-8")
        check = json.loads(run("--json", "check"))
        dump(recorded / "check.json", {key: check[key] for key in ("ok", "stage", "packages", "diagnostics")}, "diagnostics")
        outline = json.loads(run("--json", "map", "--outline"))
        keys = ("name", "file", "module", "kind", "visibility", "sig")
        dump(recorded / "outline.json", {
            "outline": [{key: item[key] for key in keys} for item in outline["outline"]],
            "skipped": outline["skipped"],
        }, "outline")
        everything = json.loads(run("--json", "map", "--all", "--in", "."))
        ours = [item for item in everything if item["file"] in files]
        others = [item for item in everything if item["file"] not in files][:2]
        keys = ("name", "kind", "file", "sig")
        dump(recorded / "all.json", [{key: item[key] for key in keys} for item in ours + others])
        names = sorted(item["name"] for item in ours if item["kind"] != "test")
        dump(recorded / "show.json", json.loads(run("--json", "show", *names)), "items")
        (recorded / "show-arguments.txt").write_text(" ".join(["show", *names]) + "\n", encoding="utf-8")


def record_variant(blood, name, changes):
    record(blood, name, sources(changes))


def record_layer(blood, name, text):
    record(blood, name, {"package.blood": BASE["package.blood"], "p.blood": text})


def record_workspace(blood, name, files, members, unread=()):
    """The checkout has the complete workspace. CAAC reads only the packages that app uses."""
    checkout = HERE / name / "checkout"
    shutil.rmtree(checkout, ignore_errors=True)
    write_tree(checkout, files)
    copy = {
        file: UNREAD if file.startswith(unread) and not file.endswith("package.blood") else text
        for file, text in files.items()
    }
    record(blood, name, copy, members)


WORKSPACES = [
    ("workspace", WORKSPACE, USED, ("other/",)),
    ("workspace-test-use", TEST_USE, ("app", "helper", "units")),
    ("workspace-dot-call", dot_call("app_tests.blood"), ("app", "helper")),
    ("workspace-test-batch", dot_call("checks.blood", BATCHES), ("app", "helper")),
    ("workspace-raw-mark", dot_call("checks.blood", RAW_BATCHES), ("app", "helper")),
    ("workspace-before-move", moved("app"), ("app", "money")),
    ("workspace-after-move", moved("money"), ("app", "money")),
    ("workspace-tests-directory", TESTS_DIRECTORY, ("app", "money")),
]


if __name__ == "__main__":
    with concurrent.futures.ThreadPoolExecutor(max_workers=4) as pool:
        jobs = [pool.submit(record_variant, sys.argv[1], *variant) for variant in VARIANTS.items()]
        jobs += [pool.submit(record_workspace, sys.argv[1], *workspace) for workspace in WORKSPACES]
        jobs += [pool.submit(record_layer, sys.argv[1], *layer) for layer in LAYERS.items()]
    for job in jobs:
        job.result()
