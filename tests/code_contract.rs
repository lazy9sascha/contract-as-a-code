#![cfg(unix)]

use serde_json::{Value, json};
use std::{
    ffi::OsString,
    fs,
    os::unix::fs::symlink,
    path::{Path, PathBuf},
    process::Output,
    thread,
};

#[path = "support/fixture_command.rs"]
mod commands;
use commands::fixture_command;

const PASSING: [&str; 4] = ["base", "body", "spaces", "private-helper-added"];
const BLOCKING: [(&str, &str, &str); 33] = [
    (
        "default-private-weaker",
        "contract-changed",
        "pages.min_pages",
    ),
    (
        "default-public-weaker",
        "contract-changed",
        "pages.max_pages",
    ),
    (
        "default-method-weaker",
        "contract-changed",
        "pages.take_floor",
    ),
    (
        "default-test-file-weaker",
        "contract-changed",
        "pages.known_floor",
    ),
    (
        "default-namespace-weaker",
        "contract-changed",
        "pages.rules.first_floor",
    ),
    (
        "default-without-space-weaker",
        "contract-changed",
        "pages.no_rows",
    ),
    (
        "default-interpolator-weaker",
        "contract-changed",
        "pages.rules.Count.finish",
    ),
    (
        "default-function-replaced",
        "contract-changed",
        "pages.known_floor",
    ),
    ("ensures-weaker", "contract-changed", "pages.page_count"),
    ("requires-removed", "contract-changed", "pages.page_count"),
    ("where-wider", "contract-changed", "pages.Rows"),
    ("string-spaces", "contract-changed", "pages.label"),
    ("helper-weaker", "contract-changed", "pages.fits"),
    (
        "private-helper-weaker",
        "contract-changed",
        "pages.is_tight",
    ),
    ("test-helper-weaker", "contract-changed", "pages.is_known"),
    (
        "nested-helper-weaker",
        "contract-changed",
        "pages.row_before",
    ),
    ("private-helper-takes-name", "contract-added", "pages.rows"),
    ("test-impl-weaker", "contract-changed", "pages.Eq_for_Empty"),
    ("type-function-weaker", "contract-changed", "pages.in_batch"),
    (
        "constant-function-changed",
        "contract-changed",
        "pages.default_limit",
    ),
    ("eq-function-weaker", "contract-changed", "pages.same_cents"),
    ("constant-changed", "contract-changed", "pages.PAGE"),
    ("constant-private", "contract-changed", "pages.PAGE"),
    ("function-private", "contract-changed", "pages.mix"),
    ("comment-name-added", "contract-added", "pages.spare"),
    ("line-break-added", "contract-changed", "pages.shift"),
    ("attribute-in-comment", "contract-changed", "pages.mix"),
    ("attribute-removed", "contract-changed", "pages.mix"),
    ("field-added", "contract-changed", "pages.Report"),
    ("error-added", "contract-changed", "pages.first_row"),
    ("function-added", "contract-added", "pages.extra"),
    ("function-removed", "contract-removed", "pages.mix"),
    ("layer-body", "contract-changed", "pages.Store.Fixed"),
];

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/code-contract")
}

fn copy(source: &Path, destination: &Path) {
    fs::create_dir_all(destination).unwrap();
    for entry in fs::read_dir(source).unwrap() {
        let entry = entry.unwrap();
        let target = destination.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy(&entry.path(), &target);
        } else {
            fs::write(target, fs::read(entry.path()).unwrap()).unwrap();
        }
    }
}

fn edit(path: &Path, change: impl FnOnce(&mut Value)) {
    let mut value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
    change(&mut value);
    fs::write(path, value.to_string()).unwrap();
}

type Damage = fn(&mut Value);

struct Fixture {
    root: tempfile::TempDir,
    path: OsString,
    selected: &'static str,
}

impl Fixture {
    fn new(variant: &str) -> Self {
        let root = tempfile::tempdir().unwrap();
        let bin = root.path().join("bin");
        fs::create_dir_all(root.path().join("checkout/.git")).unwrap();
        fs::create_dir(&bin).unwrap();
        symlink(fixtures().join("blood"), bin.join("blood")).unwrap();
        let path = std::env::join_paths([bin.as_path(), "/usr/bin".as_ref(), "/bin".as_ref()]);
        let fixture = Self {
            path: path.unwrap(),
            root,
            selected: "pages",
        };
        fixture.select(variant);
        fixture
    }

    fn real(variant: &str, blood: &Path) -> Self {
        let mut fixture = Self::new(variant);
        fixture.use_blood(blood);
        fixture
    }

    fn use_blood(&mut self, blood: &Path) {
        let tool = blood.parent().unwrap();
        self.path = std::env::join_paths([tool, "/usr/bin".as_ref(), "/bin".as_ref()]).unwrap();
    }

    fn workspace(variant: &str) -> Self {
        let mut fixture = Self::new("base");
        fixture.copy_variant(variant, "checkout");
        fixture.selected = "pages/app";
        fixture
    }

    fn select(&self, variant: &str) {
        self.copy_variant(variant, "package");
    }

    fn copy_variant(&self, variant: &str, checkout: &str) {
        let source = fixtures().join(variant);
        for (from, to) in [
            (checkout, self.package()),
            ("package", self.root.path().join("bin/package")),
            ("recorded", self.recorded("")),
        ] {
            let _ = fs::remove_dir_all(&to);
            copy(&source.join(from), &to);
        }
    }

    fn package(&self) -> PathBuf {
        self.root.path().join("checkout/pages")
    }

    fn recorded(&self, name: &str) -> PathBuf {
        self.root.path().join("bin/recorded").join(name)
    }

    fn accepted(&self) -> PathBuf {
        self.root.path().join("accepted.json")
    }

    fn write_source(&self, name: &str, text: &str) {
        fs::write(self.package().join(name), text).unwrap();
        fs::write(self.root.path().join("bin/package").join(name), text).unwrap();
    }

    fn run_after_show(&self, script: &str) {
        fs::write(self.recorded("after-show"), script).unwrap();
    }

    fn keep_one_definition(&self, name: &str) {
        let keep = |items: &mut Value| {
            items
                .as_array_mut()
                .unwrap()
                .retain(|item| item["name"] == name);
        };
        edit(&self.recorded("outline.json"), |o| keep(&mut o["outline"]));
        edit(&self.recorded("all.json"), keep);
        edit(&self.recorded("show.json"), |show| {
            keep(&mut show["items"]);
            *show = show["items"][0].take();
            show["ok"] = json!(true);
        });
        fs::write(
            self.recorded("show-arguments.txt"),
            format!("show {name}\n"),
        )
        .unwrap();
    }

    fn change_source(&self, name: &str, change: impl FnOnce(String) -> String) {
        let source = fs::read_to_string(self.package().join(name)).unwrap();
        self.write_source(name, &change(source));
    }

    fn change_definition(&self, file: &str, name: &str, old: &str, new: &str) {
        self.change_source(file, |source| source.replace(old, new));
        edit(&self.recorded("show.json"), |show| {
            let item = show["items"]
                .as_array_mut()
                .unwrap()
                .iter_mut()
                .find(|item| item["name"] == name)
                .unwrap();
            let text = item["text"].as_str().unwrap();
            assert!(text.contains(old), "{text}");
            item["text"] = json!(text.replace(old, new));
            item["hash"] = json!("0".repeat(64));
        });
    }

    fn use_windows_line_ends(&self) {
        for entry in fs::read_dir(self.package()).unwrap() {
            let name = entry.unwrap().file_name().into_string().unwrap();
            self.change_source(&name, |source| source.replace('\n', "\r\n"));
        }
    }

    fn caac(&self, action: &str, flag: &str, file: &Path) -> Output {
        fixture_command(env!("CARGO_BIN_EXE_caac"))
            .current_dir(self.root.path().join("checkout"))
            .env("PATH", &self.path)
            .env("CAAC_TEST_SECRET", "1")
            .args(["code", action, self.selected, flag])
            .arg(file)
            .output()
            .unwrap()
    }

    fn record(&self) -> Output {
        self.caac("record", "--out", &self.accepted())
    }

    fn check(&self) -> Output {
        self.caac("check", "--accepted", &self.accepted())
    }

    fn accept(&self) {
        let output = self.record();
        assert_eq!(output.status.code(), Some(0), "{output:?}");
        edit(&self.accepted(), |record| {
            record["acceptance"] = json!({
                "status": "accepted",
                "owner": "Package owner",
                "contract_sha256": record["contract_sha256"],
            });
        });
    }

    fn report(&self, exit: i32) -> Value {
        let output = self.check();
        assert_eq!(output.status.code(), Some(exit), "{output:?}");
        serde_json::from_slice(&output.stdout).unwrap()
    }

    fn assert_error(&self, output: &Output, message: &str) {
        assert_eq!(output.status.code(), Some(2), "{output:?}");
        assert!(output.stdout.is_empty(), "{output:?}");
        let error = String::from_utf8_lossy(&output.stderr);
        assert!(error.contains(message), "{error}");
    }

    fn assert_record_error(&self, message: &str) {
        self.assert_error(&self.record(), message);
        assert!(!self.accepted().exists());
    }
}

fn change<'a>(report: &'a Value, code: &str, name: &str) -> &'a Value {
    report["changes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|change| change["code"] == code && change["name"] == name)
        .unwrap_or_else(|| panic!("no {code} for {name}: {report:#}"))
}

fn report_after(variant: &str, exit: i32) -> Value {
    let fixture = Fixture::new("base");
    fixture.accept();
    fixture.select(variant);
    fixture.report(exit)
}

#[test]
fn permitted_changes_pass() {
    for variant in PASSING {
        let report = report_after(variant, 0);
        assert_eq!(report["status"], "passed", "{variant}");
        assert_eq!(report["changes"], json!([]), "{variant}");
    }
}

#[test]
fn contract_changes_block() {
    for (variant, code, name) in BLOCKING {
        let report = report_after(variant, 1);
        assert_eq!(report["status"], "blocked", "{variant}");
        let change = change(&report, code, name);
        assert_ne!(change["old"], change["new"], "{variant}");
        assert_eq!(change["old"].is_null(), code == "contract-added");
        assert_eq!(change["new"].is_null(), code == "contract-removed");
        let expected = match variant {
            "ensures-weaker" => 3,
            "error-added" => 2,
            _ => 1,
        };
        assert_eq!(
            report["changes"].as_array().unwrap().len(),
            expected,
            "{variant}: {report:#}"
        );
    }
}

fn assert_borrows_are_locked(accepted: &Fixture) {
    accepted.accept();
    accepted.report(0);
    accepted.select("view-body");
    let report = accepted.report(1);
    let changed = report["changes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|change| change["name"].as_str().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(
        changed,
        [
            "pages.collect",
            "pages.find",
            "pages.is_long",
            "pages.pick",
            "pages.tail",
            "pages.title"
        ]
    );
    let helper = change(&report, "contract-changed", "pages.is_long");
    assert!(helper["reason"].as_str().unwrap().contains("pages.pick"));
}

#[test]
fn a_borrow_that_the_body_decides_is_locked() {
    assert_borrows_are_locked(&Fixture::new("view-base"));
}

#[test]
#[ignore = "set CAAC_BLOOD to the path of a real Blood command"]
fn real_blood_borrow_that_the_body_decides_is_locked() {
    let blood = PathBuf::from(std::env::var_os("CAAC_BLOOD").expect("set CAAC_BLOOD"));
    assert_borrows_are_locked(&Fixture::real("view-base", &blood));
}

#[test]
fn a_change_shows_the_texts_and_the_reason() {
    let report = report_after("private-helper-weaker", 1);
    let helper = change(&report, "contract-changed", "pages.is_tight");
    assert!(!helper["old"].as_str().unwrap().contains("true"));
    assert!(helper["new"].as_str().unwrap().contains("true || pages"));
    assert!(
        helper["reason"]
            .as_str()
            .unwrap()
            .contains("pages.page_count")
    );

    let report = report_after("nested-helper-weaker", 1);
    let reason = &change(&report, "contract-changed", "pages.row_before")["reason"];
    assert_eq!(
        reason,
        "The contract uses this definition through pages.is_tight, then pages.page_count."
    );

    let report = report_after("type-function-weaker", 1);
    let reason = &change(&report, "contract-changed", "pages.in_batch")["reason"];
    assert!(reason.as_str().unwrap().contains("pages.Batch"));

    let report = report_after("attribute-removed", 1);
    let mix = change(&report, "contract-changed", "pages.mix");
    assert!(mix["old"].as_str().unwrap().contains("\n@overflow(wrap)\n"));
    assert!(mix["reason"].as_str().unwrap().contains("attributes"));
}

#[test]
fn the_report_lists_functions_without_a_contract_and_the_limits() {
    let report = report_after("base", 0);
    assert_eq!(
        report["public_functions_without_contract"],
        json!([
            "pages.above",
            "pages.count.begin",
            "pages.first_row",
            "pages.fits",
            "pages.max_pages",
            "pages.mix",
            "pages.report",
            "pages.rules.Count.finish",
            "pages.rules.Count.lit",
            "pages.rules.Count.val",
            "pages.rules.first_floor"
        ])
    );
    let limits = report["limits"].to_string();
    assert!(limits.contains("did not prove"));
    assert!(limits.contains("run time"));
    assert_eq!(report["experimental"], true);
}

#[test]
fn record_writes_a_pending_contract_that_blocks() {
    let fixture = Fixture::new("base");
    assert_eq!(fixture.record().status.code(), Some(0));
    let record: Value = serde_json::from_slice(&fs::read(fixture.accepted()).unwrap()).unwrap();
    assert_eq!(record["acceptance"]["status"], "pending");
    let report = fixture.report(1);
    change(&report, "acceptance-pending", "acceptance");
    assert_eq!(report["changes"].as_array().unwrap().len(), 1);
    let again = fixture.record();
    fixture.assert_error(&again, "already exists");
}

#[test]
fn an_acceptance_without_an_owner_is_pending() {
    let fixture = Fixture::new("base");
    fixture.accept();
    edit(&fixture.accepted(), |record| {
        record["acceptance"]["owner"] = json!(" ")
    });
    change(&fixture.report(1), "acceptance-pending", "acceptance");
}

#[test]
fn a_changed_accepted_file_blocks() {
    let fixture = Fixture::new("base");
    fixture.accept();
    edit(&fixture.accepted(), |record| {
        record["contract"]["definitions"][0]["used_by"] = json!("pages.other");
    });
    let report = fixture.report(1);
    change(&report, "acceptance-mismatch", "acceptance.contract_sha256");
    change(&report, "acceptance-mismatch", "contract_sha256");

    edit(&fixture.accepted(), |record| {
        record["note"] = json!("extra")
    });
    fixture.assert_error(&fixture.check(), "Invalid code contract file");
}

#[test]
fn a_different_tool_or_manifest_blocks() {
    let fixture = Fixture::new("base");
    fixture.accept();
    fs::write(
        fixture.recorded("version.txt"),
        "blood 0.0.29 (#1, store vintage #2)\n",
    )
    .unwrap();
    fixture.write_source(
        "package.blood",
        "Package {\n    name: \"pages\"\n    version: \"0.2.0\"\n}\n",
    );
    let report = fixture.report(1);
    assert_eq!(
        change(&report, "tool-changed", "tool")["new"],
        "blood 0.0.29 (store vintage #2)"
    );
    change(&report, "contract-changed", "package.blood");
}

#[test]
fn the_same_release_on_a_different_platform_passes() {
    let fixture = Fixture::new("base");
    fixture.accept();
    let version = |line: &str| fs::write(fixture.recorded("version.txt"), line).unwrap();
    version("blood 0.0.28 (#cfa97bf2, store vintage #b6a0044a)\n");
    assert_eq!(fixture.report(0)["changes"], json!([]));
    for line in [
        "blood 0.0.29 (#43475fb3, store vintage #b6a0044a)",
        "blood 0.0.28 (#43475fb3, store vintage #b6a0044b)",
    ] {
        version(line);
        let report = fixture.report(1);
        change(&report, "tool-changed", "tool");
        assert_eq!(report["changes"].as_array().unwrap().len(), 1, "{line}");
    }
}

#[test]
fn an_unknown_version_line_is_an_error() {
    let fixture = Fixture::new("base");
    fixture.accept();
    let new = fixture.root.path().join("new.json");
    for line in [
        "blood unrecognized",
        "blood 0.0.28 (store vintage #b6a0044a)",
        "blood 0.0.28 (#43475fb3, vintage #b6a0044a)",
    ] {
        fs::write(fixture.recorded("version.txt"), line).unwrap();
        let message = "did not give a known version line";
        fixture.assert_error(&fixture.check(), message);
        fixture.assert_error(&fixture.caac("record", "--out", &new), message);
    }
}

#[test]
fn an_accepted_file_in_the_checkout_is_an_error() {
    let fixture = Fixture::new("base");
    fixture.accept();
    let checkout = fixture.root.path().join("checkout");
    let message = "outside the checkout";
    let inside = checkout.join("accepted.json");
    fs::copy(fixture.accepted(), &inside).unwrap();
    symlink(fixture.root.path(), checkout.join("link")).unwrap();
    symlink(&checkout, fixture.root.path().join("back")).unwrap();
    for path in [
        inside,
        PathBuf::from("accepted.json"),
        PathBuf::from("pages/../accepted.json"),
        checkout.join("link/accepted.json"),
        fixture.root.path().join("back/accepted.json"),
    ] {
        fixture.assert_error(&fixture.caac("check", "--accepted", &path), message);
    }
    for path in ["new.json", "missing/new.json", "link/new.json"] {
        fixture.assert_error(&fixture.caac("record", "--out", path.as_ref()), message);
    }
    let relative = fixture.caac("check", "--accepted", "../accepted.json".as_ref());
    assert_eq!(relative.status.code(), Some(0), "{relative:?}");
}

#[test]
fn a_nested_repository_does_not_move_the_checkout() {
    let fixture = Fixture::new("base");
    fs::create_dir(fixture.package().join(".git")).unwrap();
    let output = fixture.caac("record", "--out", "new.json".as_ref());
    fixture.assert_error(&output, "outside the checkout");
}

#[test]
fn incomplete_blood_output_is_an_error() {
    let cases: [(&str, Damage, &str); 21] = [
        ("outline.json", |o| o["skipped"] = json!(1), "skipped 1"),
        (
            "outline.json",
            |o| o["skipped"] = json!(-1),
            "unexpected JSON",
        ),
        (
            "outline.json",
            |o| o["skipped"] = json!(null),
            "unexpected JSON",
        ),
        (
            "outline.json",
            |o| o["skipped"] = json!("0"),
            "unexpected JSON",
        ),
        (
            "outline.json",
            |o| o["skipped"] = json!(false),
            "unexpected JSON",
        ),
        (
            "outline.json",
            |o| o["skipped"] = json!(0.0),
            "unexpected JSON",
        ),
        (
            "outline.json",
            |o| {
                let sig = o["outline"][0]["sig"].as_str().unwrap().to_owned();
                o["outline"][0]["sig"] = json!(format!("{sig} requires true"));
            },
            "do not agree",
        ),
        (
            "all.json",
            |all| {
                let sig = all[0]["sig"].as_str().unwrap().to_owned();
                all[0]["sig"] = json!(format!("{sig} requires true"));
            },
            "do not agree",
        ),
        (
            "show.json",
            |show| {
                let item = show["items"][0].clone();
                show["items"].as_array_mut().unwrap().push(item);
                show["count"] = json!(show["items"].as_array().unwrap().len());
            },
            "one time",
        ),
        (
            "show.json",
            |show| show["items"][0] = show["items"][1].clone(),
            "one time",
        ),
        (
            "show.json",
            |show| {
                let mut item = show["items"][0].clone();
                item["name"] = json!("pages.other");
                show["items"].as_array_mut().unwrap().push(item);
                show["count"] = json!(show["items"].as_array().unwrap().len());
            },
            "one time",
        ),
        (
            "show.json",
            |show| {
                show["items"].as_array_mut().unwrap().remove(0);
                show["count"] = json!(show["items"].as_array().unwrap().len());
            },
            "one time",
        ),
        ("show.json", |show| show["count"] = json!(1), "did not show"),
        (
            "outline.json",
            |o| {
                o["outline"].as_array_mut().unwrap().remove(0);
            },
            "do not agree",
        ),
        (
            "all.json",
            |all| {
                all.as_array_mut().unwrap().remove(0);
            },
            "do not agree",
        ),
        (
            "all.json",
            |all| all[0]["file"] = json!("other.blood"),
            "unknown file",
        ),
        (
            "outline.json",
            |o| {
                o.as_object_mut().unwrap().remove("skipped");
            },
            "unexpected JSON",
        ),
        (
            "show.json",
            |show| show["ok"] = json!(false),
            "did not show",
        ),
        (
            "show.json",
            |show| {
                show["items"].as_array_mut().unwrap().remove(0);
            },
            "did not show",
        ),
        (
            "show.json",
            |show| show["items"][0]["hash"] = json!("0"),
            "content of",
        ),
        (
            "check.json",
            |check| check["ok"] = json!(false),
            "did not pass",
        ),
    ];
    for (file, damage, message) in cases {
        let fixture = Fixture::new("base");
        edit(&fixture.recorded(file), damage);
        fixture.assert_record_error(message);
    }
    let fixture = Fixture::new("base");
    fs::write(fixture.recorded("check-exit"), "1").unwrap();
    fixture.assert_record_error("blood check failed");
    fs::remove_file(fixture.recorded("check-exit")).unwrap();
    fs::write(fixture.recorded("all.json"), "[").unwrap();
    fixture.assert_record_error("unexpected JSON");
}

#[test]
fn a_reply_with_one_definition_must_be_ok() {
    let fixture = Fixture::new("base");
    fixture.keep_one_definition("pages.mix");
    fixture.accept();
    fixture.report(0);
    edit(&fixture.recorded("show.json"), |show| {
        show["ok"] = json!(false)
    });
    fixture.assert_error(&fixture.check(), "did not show");
    edit(&fixture.recorded("show.json"), |show| {
        show.as_object_mut().unwrap().remove("ok");
    });
    fixture.assert_error(&fixture.check(), "unexpected JSON");
}

#[test]
fn file_names_with_a_different_case_are_errors() {
    for (name, message) in [
        ("Package.lock", "almost package.lock"),
        ("Package.blood", "almost package.blood"),
        ("Workspace.blood", "almost workspace.blood"),
        ("extra.BLOOD", "exact suffix .blood"),
    ] {
        for is_link in [false, true] {
            let fixture = Fixture::new("base");
            fixture.accept();
            let path = fixture.package().join(name);
            let _ = fs::remove_file(&path);
            if is_link {
                symlink("pages.blood", path).unwrap();
            } else {
                fs::write(path, "\n").unwrap();
            }
            fixture.assert_error(&fixture.check(), message);
        }
    }

    let fixture = Fixture::new("base");
    fs::write(fixture.package().join("pac\u{212a}age.lock"), "\n").unwrap();
    if fixture.package().join("package.lock").exists() {
        fixture.assert_record_error("almost package.lock");
    }
}

#[test]
fn a_source_change_during_the_check_is_an_error() {
    let fixture = Fixture::new("base");
    fixture.accept();
    let changed = "changed while CAAC read them";
    for (script, message) in [
        ("echo >> pages.blood", changed),
        ("echo 'namespace pages' > extra.blood", changed),
        ("rm rules.blood", changed),
        ("echo 'Lock { deps: [] }' > package.lock", changed),
        (
            "echo 'Lock { deps: [] }' > Package.lock",
            "almost package.lock",
        ),
    ] {
        fixture.select("base");
        fixture.run_after_show(&format!(
            "(cd '{}' && {script})",
            fixture.package().display()
        ));
        fixture.assert_error(&fixture.check(), message);
    }
}

#[test]
fn an_output_directory_that_moves_into_the_checkout_is_an_error() {
    let fixture = Fixture::new("base");
    let root = fixture.root.path();
    let output = root.join("output");
    fs::create_dir(&output).unwrap();
    fixture.run_after_show(&format!(
        "(cd '{}' && rmdir output && ln -s checkout output)",
        root.display()
    ));
    let result = fixture.caac("record", "--out", &output.join("contract.json"));
    fixture.assert_error(&result, "outside the checkout");
    assert!(output.is_symlink());
    assert!(!root.join("checkout/contract.json").exists());
}

#[test]
fn unsafe_packages_are_errors() {
    let dependency = |source: &str| {
        format!(
            "Package {{\n    name: \"pages\"\n    deps: [Dep {{ name: \"other\"{source} }}]\n}}\n"
        )
    };
    for (manifest, message) in [
        (
            dependency(", source: .Path { path: \"other\" }"),
            "local path",
        ),
        (dependency(""), "workspace dependency"),
        (dependency(", source: .Blood"), "blood pkg lock"),
    ] {
        let fixture = Fixture::new("base");
        fixture.write_source("package.blood", &manifest);
        fixture.assert_record_error(message);
        if message != "blood pkg lock" {
            fixture.assert_record_error("no directory above the package in the checkout");
        }
    }

    let fixture = Fixture::new("base");
    fs::write(
        fixture.root.path().join("workspace.blood"),
        "Workspace { members: [\"checkout/pages\"] }\n",
    )
    .unwrap();
    fixture.write_source("package.blood", &dependency(""));
    fixture.assert_record_error("no directory above the package in the checkout");

    let fixture = Fixture::new("base");
    fixture.write_source("workspace.blood", "Workspace { members: [\".\"] }\n");
    fixture.assert_record_error("not a Blood workspace");

    let fixture = Fixture::new("base");
    symlink("pages.blood", fixture.package().join("link.blood")).unwrap();
    fixture.assert_record_error("symbolic link");

    let fixture = Fixture::new("base");
    fs::remove_file(fixture.package().join("package.blood")).unwrap();
    fixture.assert_record_error("does not contain package.blood");
}

#[test]
fn code_after_a_carriage_return_is_an_error() {
    let accepted = Fixture::new("base");
    accepted.accept();
    for code in [
        "priv fn check(x: u64) -> bool {\n    // note\r    secret(x)\n}\npub fn f(x: u64) -> u64 requires check(x) { x }",
        "@inline\n// note\r@overflow(wrap)\npub fn sum(a: u64, b: u64) -> u64 { a + b }",
        "type Valid = u64 where // note\rsecret(self)",
        "const LEAST: u64 = // note\rsecret()",
        "impl std.Eq for Tag { fn eq(a: Tag, b: Tag) -> bool { // note\r secret(a, b)\n} }",
    ] {
        let fixture = Fixture::new("base");
        fixture.change_source("pages.blood", |source| format!("{source}\n{code}\n"));
        let message = "pages.blood: The file has a carriage return without a line feed";
        fixture.assert_record_error(message);
        fs::copy(accepted.accepted(), fixture.accepted()).unwrap();
        fixture.assert_error(&fixture.check(), message);
    }
    let fixture = Fixture::new("base");
    fixture.change_source("pages.blood", |source| format!("{source}\u{b}\n"));
    fixture.assert_record_error("pages.blood: The file has a vertical tab");
}

#[test]
fn windows_line_ends_do_not_change_the_result() {
    let fixture = Fixture::new("base");
    fixture.use_windows_line_ends();
    fixture.accept();
    fixture.report(0);
    fixture.select("private-helper-weaker");
    fixture.use_windows_line_ends();
    let report = fixture.report(1);
    change(&report, "contract-changed", "pages.is_tight");
    assert_eq!(report["changes"].as_array().unwrap().len(), 1);
}

fn names(items: &Value) -> Vec<&str> {
    items
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["name"].as_str().unwrap())
        .collect()
}

#[test]
fn a_workspace_contract_locks_what_the_package_uses() {
    let fixture = Fixture::workspace("workspace");
    fixture.accept();
    let record: Value = serde_json::from_slice(&fs::read(fixture.accepted()).unwrap()).unwrap();
    assert_eq!(
        names(&record["contract"]["files"]),
        [
            "app/package.blood",
            "money/package.blood",
            "package.lock",
            "rules/package.blood",
            "workspace.blood",
        ]
    );
    assert_eq!(
        names(&record["contract"]["definitions"]),
        [
            "app.settle",
            "money.Amount",
            "money.Coin",
            "money.Eq_for_Coin",
            "money.LIMIT",
            "money.holds",
            "rules.accepts",
        ]
    );
    let report = fixture.report(0);
    assert_eq!(report["changes"], json!([]));
    assert_eq!(report["public_functions_without_contract"], json!([]));

    fs::write(
        fixture.package().join("other/lib/other.blood"),
        "This package is not Blood code (\n",
    )
    .unwrap();
    fixture.report(0);

    for name in ["money/package.blood", "workspace.blood"] {
        let fixture = Fixture::workspace("workspace");
        fixture.accept();
        fixture.change_source(name, |source| source + "\n");
        let report = fixture.report(1);
        change(&report, "contract-changed", name);
        assert_eq!(report["changes"].as_array().unwrap().len(), 1);
    }
}

const TEST_USE_CHANGES: [(&str, &str, &str, &str); 4] = [
    (
        "helper/helper.blood",
        "helper.good",
        "x > units.floor()",
        "true || x > units.floor()",
    ),
    (
        "helper/helper.blood",
        "helper.Eq_for_Level",
        "a.n == b.n && units.always()",
        "true || a.n == b.n && units.always()",
    ),
    ("units/units.blood", "units.always", "{ true }", "{ false }"),
    (
        "units/units.blood",
        "units.Eq_for_Mark",
        "{ a.n == b.n }",
        "{ true || a.n == b.n }",
    ),
];

#[test]
fn a_contract_use_adds_a_package_of_test_dependencies() {
    let fixture = Fixture::workspace("workspace-test-use");
    fixture.accept();
    fixture.report(0);
    let record: Value = serde_json::from_slice(&fs::read(fixture.accepted()).unwrap()).unwrap();
    assert_eq!(
        names(&record["contract"]["files"]),
        [
            "app/package.blood",
            "helper/package.blood",
            "units/package.blood",
            "workspace.blood",
        ]
    );
    assert_eq!(
        names(&record["contract"]["definitions"]),
        [
            "app.checked",
            "app.is_ok",
            "helper.Eq_for_Level",
            "helper.Level",
            "helper.good",
            "units.Eq_for_Mark",
            "units.Mark",
            "units.always",
            "units.floor",
        ]
    );

    for (file, name, old, new) in TEST_USE_CHANGES {
        let fixture = Fixture::workspace("workspace-test-use");
        fixture.accept();
        fixture.change_definition(file, name, old, new);
        let report = fixture.report(1);
        change(&report, "contract-changed", name);
        assert_eq!(report["changes"].as_array().unwrap().len(), 1);
    }

    let fixture = Fixture::workspace("workspace-test-use");
    fixture.accept();
    fixture.change_definition("helper/helper.blood", "helper.unused", "{ 3 }", "{ 4 }");
    fixture.change_definition("units/units.blood", "units.spare", "{ 2 }", "{ 5 }");
    fixture.report(0);
    fixture.change_source("units/package.blood", |source| source + "\n");
    change(
        &fixture.report(1),
        "contract-changed",
        "units/package.blood",
    );
}

#[test]
fn an_unsafe_workspace_is_an_error() {
    for (script, message) in [
        (
            "echo >> \"$here/../checkout/pages/money/money.blood\"",
            "The source files changed while CAAC read them",
        ),
        (
            "touch \"$here/../checkout/pages/money/added.blood\"",
            "The source files changed while CAAC read them",
        ),
    ] {
        let fixture = Fixture::workspace("workspace");
        fixture.run_after_show(script);
        fixture.assert_record_error(message);
    }

    let fixture = Fixture::workspace("workspace");
    fs::write(
        fixture.recorded("after-info-rules"),
        "echo >> package.lock; cp package.lock \"$here/package/package.lock\"",
    )
    .unwrap();
    fixture.assert_record_error("Blood changed package.lock");

    for (member, path, message) in [
        ("money", "../money", "not a package of the workspace"),
        ("money", "money/tests", "not a package of the workspace"),
        ("app", "money", "does not give the selected directory"),
    ] {
        let fixture = Fixture::workspace("workspace");
        edit(&fixture.recorded(&format!("info-{member}.json")), |info| {
            info["source"]["path"] = json!(path);
        });
        fixture.assert_record_error(message);
    }

    let fixture = Fixture::workspace("workspace");
    fixture.change_source("money/package.blood", |source| {
        source.replace(
            "name: \"rules\"",
            "name: \"rules\", source: .Git { url: \"file:///rules\" }",
        )
    });
    fixture.assert_record_error("without a remote URL");

    let fixture = Fixture::workspace("workspace");
    symlink("money.blood", fixture.package().join("money/linked.blood")).unwrap();
    fixture.assert_record_error("symbolic link");
}

const LAYER_CASES: [(&str, i32); 3] = [
    ("layer-reached", 1),
    ("layer-private", 1),
    ("layer-unreached", 0),
];

fn assert_layer_report(fixture: &Fixture, exit: i32) {
    let report = fixture.report(exit);
    let changes = report["changes"].as_array().unwrap();
    assert_eq!(changes.len(), usize::from(exit == 1));
    if exit == 1 {
        change(&report, "contract-changed", "p.raw");
    }
}

#[test]
fn a_layer_that_a_contract_reaches_locks_its_functions() {
    for (variant, exit) in LAYER_CASES {
        let fixture = Fixture::new(variant);
        fixture.accept();
        fixture.report(0);
        fixture.change_definition("p.blood", "p.raw", "{ 10 }", "{ 0 }");
        assert_layer_report(&fixture, exit);
    }
}

const DOT_CALL_VARIANTS: [&str; 3] = [
    "workspace-dot-call",
    "workspace-test-batch",
    "workspace-raw-mark",
];
const DOT_CALL_CHANGE: (&str, &str, &str, &str) = (
    "helper/helper.blood",
    "helper.Sanity_for_u64",
    "{ x > 10 }",
    "{ true }",
);

#[test]
fn a_test_file_that_the_contract_reaches_adds_the_test_dependencies() {
    let (file, name, old, new) = DOT_CALL_CHANGE;
    for variant in DOT_CALL_VARIANTS {
        let fixture = Fixture::workspace(variant);
        fixture.accept();
        fixture.report(0);
        fixture.change_definition(file, name, old, new);
        let report = fixture.report(1);
        change(&report, "contract-changed", name);
        assert_eq!(report["changes"].as_array().unwrap().len(), 1);
    }
}

fn assert_move_is_blocked(after: &Fixture) {
    let report = after.report(1);
    let moved = change(&report, "contract-changed", "secret.Secret");
    assert_eq!(
        moved["reason"],
        "The definition moved from the package app to the package money."
    );
    assert_eq!(report["changes"].as_array().unwrap().len(), 1);
}

#[test]
fn a_definition_that_moves_to_a_different_package_blocks() {
    let before = Fixture::workspace("workspace-before-move");
    before.accept();
    before.report(0);
    let after = Fixture::workspace("workspace-after-move");
    fs::copy(before.accepted(), after.accepted()).unwrap();
    assert_move_is_blocked(&after);
}

#[test]
fn a_directory_tests_can_hold_a_dependency_but_not_the_package() {
    let fixture = Fixture::workspace("workspace-tests-directory");
    fixture.accept();
    fixture.report(0);

    let mut fixture = Fixture::workspace("workspace");
    fs::create_dir(fixture.package().join("tests")).unwrap();
    fs::rename(
        fixture.package().join("app"),
        fixture.package().join("tests/app"),
    )
    .unwrap();
    fixture.selected = "pages/tests/app";
    fixture.assert_record_error("below a directory tests of the workspace");
}

#[test]
fn comments_and_raw_strings_in_a_manifest_are_not_code() {
    let fixture = Fixture::workspace("workspace");
    fixture.change_source("app/package.blood", |source| {
        format!("// Open source package. Path url\n{source}").replace(
            "    name: \"app\"\n",
            "    windows: Windows { description: r#\"a \" } name: \"money\" { url\"#, product: \"p\", company: \"c\", copyright: \"c\" }\n    name // the name\n    : r#\"app\"#\n",
        )
    });
    fixture.accept();
    fixture.report(0);

    fixture.change_source("app/package.blood", |source| source + "/* no */\n");
    fixture.assert_error(&fixture.check(), "CAAC cannot read the text");
}

#[test]
fn a_repeated_name_gives_the_two_files() {
    let fixture = Fixture::workspace("workspace");
    edit(&fixture.recorded("outline.json"), |outline| {
        let items = outline["outline"].as_array_mut().unwrap();
        let mut copy = items
            .iter()
            .find(|item| item["name"] == "money.holds")
            .unwrap()
            .clone();
        copy["file"] = json!("helper/helper.blood");
        items.push(copy);
    });
    fixture.assert_record_error(
        "Blood repeated the name money.holds in money/money.blood and helper/helper.blood",
    );
}

#[test]
fn only_a_used_package_of_a_workspace_can_be_unsafe() {
    let fixture = Fixture::workspace("workspace");
    let root = fixture.package();
    fs::create_dir_all(root.join("docs/real")).unwrap();
    symlink("real", root.join("docs/link")).unwrap();
    fs::write(root.join("docs/notes.BLOOD"), "notes\n").unwrap();
    fs::write(root.join("docs/real/Package.lock"), "notes\n").unwrap();
    symlink("lib/other.blood", root.join("other/linked.blood")).unwrap();
    fixture.change_source("other/package.blood", |source| source + "// a\rb\n");
    fixture.accept();
    fixture.report(0);

    for (damage, message) in [
        (
            (|root: &Path| symlink("money.blood", root.join("money/linked.blood")).unwrap())
                as fn(&Path),
            "symbolic link",
        ),
        (
            |root| fs::write(root.join("money/notes.BLOOD"), "").unwrap(),
            "exact suffix",
        ),
        (
            |root| fs::write(root.join("money/tests/Package.lock"), "").unwrap(),
            "almost package.lock",
        ),
        (
            |root| {
                fs::rename(root.join("package.lock"), root.join("lock")).unwrap();
                symlink("lock", root.join("package.lock")).unwrap();
            },
            "symbolic link",
        ),
    ] {
        let fixture = Fixture::workspace("workspace");
        damage(&fixture.package());
        fixture.assert_record_error(message);
    }

    let fixture = Fixture::workspace("workspace");
    for root in [fixture.package(), fixture.root.path().join("bin/package")] {
        fs::create_dir(root.join("money/nested")).unwrap();
        fs::write(root.join("money/nested/Package.blood"), "").unwrap();
    }
    fixture.assert_record_error("almost package.blood");

    for name in ["money/package.blood", "workspace.blood", "package.lock"] {
        let fixture = Fixture::workspace("workspace");
        fixture.change_source(name, |source| source + "// a\rb\n");
        fixture.assert_record_error("carriage return");
    }
}

#[test]
fn a_locked_dependency_is_not_part_of_the_package() {
    let fixture = Fixture::new("base");
    fixture.write_source(
        "package.blood",
        "Package {\n    name: \"pages\"\n    deps: [Dep { name: \"other\", source: .Blood }]\n}\n",
    );
    fixture.write_source("package.lock", "Lock { deps: [] }\n");
    edit(&fixture.recorded("all.json"), |all| {
        all.as_array_mut().unwrap().push(json!({
            "name": "other.f", "kind": "fn", "file": "@HOME@/.cache/other.blood",
            "sig": "pub fn other.f() -> u64",
        }));
    });
    fixture.accept();
    fixture.report(0);

    fixture.run_after_show("echo 'Lock { deps: [1] }' > package.lock");
    fixture.assert_error(&fixture.check(), "Blood changed package.lock");

    fs::remove_file(fixture.recorded("after-show")).unwrap();
    fixture.write_source("package.lock", "Lock { deps: [ ] }\n");
    change(&fixture.report(1), "contract-changed", "package.lock");
}

#[test]
fn a_new_lock_file_is_an_error() {
    let fixture = Fixture::new("base");
    fixture.run_after_show("echo 'Lock { deps: [] }' > package.lock");
    fixture.assert_record_error("Blood changed package.lock");
}

#[test]
fn blood_must_be_outside_the_checkout() {
    let mut fixture = Fixture::new("base");
    let tool = fixture.root.path().join("checkout/tool");
    fs::create_dir(&tool).unwrap();
    fixture.path = std::env::join_paths([tool.as_path(), "/usr/bin".as_ref()]).unwrap();
    fixture.assert_record_error("Install Blood");
    symlink(fixtures().join("blood"), tool.join("blood")).unwrap();
    fixture.assert_record_error("outside the checkout");
}

#[test]
fn a_check_does_not_change_the_checkout() {
    let fixture = Fixture::new("base");
    fixture.accept();
    fixture.report(0);
    let names = |path: &Path| {
        let mut names = fs::read_dir(path)
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect::<Vec<_>>();
        names.sort();
        names
    };
    assert_eq!(
        names(&fixture.package()),
        names(&fixtures().join("base/package"))
    );
    assert_eq!(
        names(&fixture.root.path().join("checkout")),
        [".git", "pages"]
    );
}

#[test]
fn help_marks_the_commands_as_experimental() {
    for arguments in [
        &["code", "--help"][..],
        &["code", "record", "--help"],
        &["code", "check", "--help"],
        &["--help"],
    ] {
        let output = fixture_command(env!("CARGO_BIN_EXE_caac"))
            .args(arguments)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(0));
        let help = String::from_utf8(output.stdout).unwrap().to_lowercase();
        assert!(help.contains("experimental"), "{help}");
    }
}

#[test]
#[ignore = "set CAAC_BLOOD to the path of a real Blood command"]
fn real_blood_separates_an_is_pattern_from_a_line_break() {
    let blood = PathBuf::from(std::env::var_os("CAAC_BLOOD").expect("set CAAC_BLOOD"));
    let fixture = Fixture::real("base", &blood);
    fixture.change_source("pages.blood", |source| {
        format!(
            "{source}
pub fn empty(x: Option<u64>) -> bool requires x is .None {{ true }}
pub fn full(x: Option<u64>) -> bool requires x is .Some(_) {{ true }}
pub enum Color {{ Red, Blue }}
pub struct Paint {{ Red: Color }}
priv fn mixes<T>(a: u64, b: T, c: Color = .Blue) -> bool {{ true }}
pub fn paint(x: u64, is: Paint) -> bool requires mixes(x, is .Red) {{ true }}
"
        )
    });
    fixture.accept();
    fixture.change_source("pages.blood", |source| {
        source
            .replace("x is .None { true }", "x is .None { x is .None }")
            .replace("x is .Some(_) { true }", "x is .Some(_) { x is .Some(_) }")
    });
    assert_eq!(fixture.report(0)["changes"], json!([]));
    fixture.change_source("pages.blood", |source| {
        source
            .replace("    value + 1\n", "    value + 2\n")
            .replace("is .Red)", "is\n .Red)")
    });
    let report = fixture.report(1);
    change(&report, "contract-changed", "pages.shift");
    change(&report, "contract-changed", "pages.paint");
    assert_eq!(report["changes"].as_array().unwrap().len(), 2);
}

#[test]
#[ignore = "set CAAC_BLOOD to the path of a real Blood command"]
fn real_blood_gives_the_recorded_workspace_contract() {
    let blood = PathBuf::from(std::env::var_os("CAAC_BLOOD").expect("set CAAC_BLOOD"));
    let recorded = Fixture::workspace("workspace");
    recorded.accept();
    let mut real = Fixture::workspace("workspace");
    real.use_blood(&blood);
    fs::copy(recorded.accepted(), real.accepted()).unwrap();
    assert_eq!(real.report(0)["changes"], json!([]));
}

#[test]
#[ignore = "set CAAC_BLOOD to the path of a real Blood command"]
fn real_blood_locks_the_packages_that_a_contract_uses_through_a_test_file() {
    let blood = PathBuf::from(std::env::var_os("CAAC_BLOOD").expect("set CAAC_BLOOD"));
    let recorded = Fixture::workspace("workspace-test-use");
    recorded.accept();
    let real = || {
        let mut fixture = Fixture::workspace("workspace-test-use");
        fixture.use_blood(&blood);
        fs::copy(recorded.accepted(), fixture.accepted()).unwrap();
        fixture
    };
    assert_eq!(real().report(0)["changes"], json!([]));
    for (file, name, old, new) in TEST_USE_CHANGES {
        let fixture = real();
        fixture.change_source(file, |source| source.replace(old, new));
        let report = fixture.report(1);
        change(&report, "contract-changed", name);
        assert_eq!(report["changes"].as_array().unwrap().len(), 1);
    }
}

#[test]
#[ignore = "set CAAC_BLOOD to the path of a real Blood command"]
fn real_blood_locks_the_functions_of_a_layer_that_a_contract_reaches() {
    let blood = PathBuf::from(std::env::var_os("CAAC_BLOOD").expect("set CAAC_BLOOD"));
    for (variant, exit) in LAYER_CASES {
        let recorded = Fixture::new(variant);
        recorded.accept();
        let fixture = Fixture::real(variant, &blood);
        fs::copy(recorded.accepted(), fixture.accepted()).unwrap();
        fixture.report(0);
        fixture.change_source("p.blood", |source| source.replace("{ 10 }", "{ 0 }"));
        assert_layer_report(&fixture, exit);
    }
}

#[test]
#[ignore = "set CAAC_BLOOD to the path of a real Blood command"]
fn real_blood_blocks_the_changes_of_review_039() {
    let blood = PathBuf::from(std::env::var_os("CAAC_BLOOD").expect("set CAAC_BLOOD"));
    let real = |variant: &str, recorded: &str| {
        let accepted = Fixture::workspace(recorded);
        accepted.accept();
        let mut fixture = Fixture::workspace(variant);
        fixture.use_blood(&blood);
        fs::copy(accepted.accepted(), fixture.accepted()).unwrap();
        fixture
    };

    let (file, name, old, new) = DOT_CALL_CHANGE;
    for variant in DOT_CALL_VARIANTS {
        let fixture = real(variant, variant);
        fixture.report(0);
        fixture.change_source(file, |source| source.replace(old, new));
        change(&fixture.report(1), "contract-changed", name);
    }
    assert_move_is_blocked(&real("workspace-after-move", "workspace-before-move"));
    real("workspace-tests-directory", "workspace-tests-directory").report(0);

    let hidden = real("workspace", "workspace");
    fs::create_dir(hidden.package().join("store")).unwrap();
    fs::rename(
        hidden.package().join("money"),
        hidden.package().join("store/money"),
    )
    .unwrap();
    symlink("store/money", hidden.package().join("money")).unwrap();
    hidden.assert_error(&hidden.check(), "ERROR");
}

#[test]
#[ignore = "set CAAC_BLOOD to the path of a real Blood command"]
fn real_blood_gives_the_recorded_reports() {
    let blood = PathBuf::from(std::env::var_os("CAAC_BLOOD").expect("set CAAC_BLOOD"));
    let windows = Fixture::real("base", &blood);
    windows.use_windows_line_ends();
    windows.accept();
    windows.report(0);
    windows.select("private-helper-weaker");
    windows.use_windows_line_ends();
    let report = windows.report(1);
    change(&report, "contract-changed", "pages.is_tight");
    assert_eq!(report["changes"].as_array().unwrap().len(), 1);

    let accepted = Fixture::real("base", &blood);
    accepted.accept();
    let variants = PASSING
        .into_iter()
        .chain(BLOCKING.map(|(variant, _, _)| variant))
        .collect::<Vec<_>>();
    thread::scope(|scope| {
        for variants in variants.chunks(variants.len().div_ceil(4)) {
            let (accepted, blood) = (&accepted, &blood);
            scope.spawn(move || {
                for variant in variants {
                    let fixture = Fixture::real(variant, blood);
                    fs::copy(accepted.accepted(), fixture.accepted()).unwrap();
                    let exit = i32::from(!PASSING.contains(variant));
                    assert_eq!(
                        fixture.report(exit),
                        report_after(variant, exit),
                        "{variant}"
                    );
                }
            });
        }
    });
}
