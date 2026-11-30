use caac::{contract_collection, crawk_evidence, review_findings, review_packet};
use clap::{Arg, ArgAction, ArgGroup, ArgMatches, Command, value_parser};
use std::path::{Path, PathBuf};

const REPEATED: [&str; 2] = ["contract", "run-input"];
const SINGLES: [&str; 3] = ["root", "root-assessment", "baseline"];
const CRAWK: [&str; 4] = [
    "crawk-modules",
    "crawk-deps",
    "crawk-snapshot",
    "crawk-source-root",
];
const HANDOFF: [&str; 3] = ["collection", "packet", "findings"];

fn path(name: &'static str) -> Arg {
    Arg::new(name)
        .long(name)
        .value_name("FILE")
        .value_parser(value_parser!(PathBuf))
        .allow_hyphen_values(true)
}

fn selection_command(name: &'static str, bin_name: &'static str) -> Command {
    Command::new(name)
        .bin_name(bin_name)
        .args(REPEATED.map(|name| path(name).action(ArgAction::Append)))
        .args(SINGLES.map(path))
        .args(CRAWK.map(|name| {
            if name == "crawk-source-root" {
                path(name).value_name("DIR")
            } else {
                path(name)
            }
        }))
        .group(ArgGroup::new("root-selection").args(["root", "root-assessment"]))
        .group(
            ArgGroup::new("crawk-selection")
                .args(CRAWK)
                .multiple(true)
                .requires_all(CRAWK),
        )
}

fn parse(command: Command, args: &[String]) -> Result<ArgMatches, i32> {
    command
        .try_get_matches_from(std::iter::once("caac").chain(args.iter().map(String::as_str)))
        .map_err(|error| {
            let _ = error.print();
            error.exit_code()
        })
}

fn required<'a>(matches: &'a ArgMatches, id: &str) -> &'a Path {
    matches.get_one::<PathBuf>(id).expect("required path")
}

fn request(matches: &ArgMatches) -> contract_collection::Request {
    let many = |id| {
        matches
            .get_many::<PathBuf>(id)
            .unwrap_or_default()
            .cloned()
            .collect()
    };
    let one = |id| matches.get_one::<PathBuf>(id).cloned();
    let crawk = matches
        .contains_id("crawk-selection")
        .then(|| crawk_evidence::Selection {
            modules: required(matches, "crawk-modules").to_path_buf(),
            deps: required(matches, "crawk-deps").to_path_buf(),
            snapshot: required(matches, "crawk-snapshot").to_path_buf(),
            source_root: required(matches, "crawk-source-root").to_path_buf(),
        });
    contract_collection::Request {
        contracts: many("contract"),
        run_inputs: many("run-input"),
        crawk,
        root: one("root"),
        root_assessment: one("root-assessment"),
        baseline: one("baseline"),
    }
}

pub(super) fn collect(args: &[String]) -> i32 {
    let command = selection_command("collect", "caac collect")
        .about("Selected intake only; no recursive discovery or semantic comparison.")
        .arg(path("output").value_name("NEW_FILE").required(true));
    let matches = match parse(command, args) {
        Ok(matches) => matches,
        Err(code) => return code,
    };
    match contract_collection::collect(&request(&matches), required(&matches, "output")) {
        Ok(collection) => {
            if collection.root.document_index.is_none() {
                println!("missing root contract ({})", collection.root.reason);
            }
            println!(
                "Captured selected intake; root and semantic authority remain unverified. No comparison or acceptance performed."
            );
            0
        }
        Err(error) => {
            eprintln!("{}", caac::suggest::safe_json(&error));
            2
        }
    }
}

pub(super) fn packet(args: &[String]) -> i32 {
    let command = selection_command("review-packet", "caac review-packet")
        .about("Reproduce exact collect selections and prepare an evidence index.")
        .arg(path("collection").required(true))
        .arg(path("output").value_name("NEW_FILE").required(true));
    let matches = match parse(command, args) {
        Ok(matches) => matches,
        Err(code) => return code,
    };
    match review_packet::prepare_review(
        required(&matches, "collection"),
        &request(&matches),
        required(&matches, "output"),
    ) {
        Ok(_) => {
            println!(
                "Created exact-collection evidence index; questions unresolved, comparison not performed, acceptance pending."
            );
            0
        }
        Err(error) => {
            eprintln!("{}", caac::suggest::safe_json(&error));
            2
        }
    }
}

pub(super) fn findings(args: &[String]) -> i32 {
    let command = selection_command("review-findings", "caac review-findings")
        .about("Check citations and prepare pending decision answers.")
        .args(HANDOFF.map(|name| path(name).required(true)))
        .arg(path("base").required(true))
        .arg(path("output").value_name("NEW_DIRECTORY").required(true));
    let matches = match parse(command, args) {
        Ok(matches) => matches,
        Err(code) => return code,
    };
    match review_findings::handoff(
        required(&matches, "collection"),
        required(&matches, "packet"),
        required(&matches, "findings"),
        required(&matches, "base"),
        &request(&matches),
        required(&matches, "output"),
    ) {
        Ok(()) => {
            println!(
                "Created pending decision answers and citation receipt; candidate apply remains explicit, claim truth not assessed."
            );
            0
        }
        Err(error) => {
            eprintln!("{}", caac::suggest::safe_json(&error));
            2
        }
    }
}

pub(super) fn apply(args: &[String]) -> i32 {
    let command = selection_command("apply", "caac candidate apply")
        .about("Apply explicit answers. Recheck exact citations when applying a review handoff.")
        .args(["base", "answers"].map(|name| path(name).required(true)))
        .arg(path("output").value_name("NEW_DIRECTORY").required(true))
        .arg(path("review-receipt").requires_all(HANDOFF))
        .args(HANDOFF.map(path))
        .group(
            ArgGroup::new("evidence-apply")
                .args(
                    REPEATED
                        .into_iter()
                        .chain(SINGLES)
                        .chain(CRAWK)
                        .chain(HANDOFF),
                )
                .multiple(true)
                .requires("review-receipt"),
        );
    let matches = match parse(command, args) {
        Ok(matches) => matches,
        Err(code) => return code,
    };
    let base = required(&matches, "base");
    let answers = required(&matches, "answers");
    let output = required(&matches, "output");
    if let Some(receipt) = matches.get_one::<PathBuf>("review-receipt") {
        let selections = request(&matches);
        let evidence = review_findings::ApplyEvidence {
            collection: required(&matches, "collection"),
            packet: required(&matches, "packet"),
            findings: required(&matches, "findings"),
            receipt,
            selections: &selections,
        };
        match review_findings::apply_bound(base, answers, output, &evidence) {
            Ok(()) => {
                println!(
                    "Applied exact handoff answers after invocation-time citation revalidation. Claim truth and acceptance remain unassessed; standalone candidate verify does not recheck evidence."
                );
                0
            }
            Err(error) => {
                eprintln!("{}", caac::suggest::safe_json(&error));
                2
            }
        }
    } else {
        match caac::candidate::apply(base, answers, output) {
            Ok(()) => {
                println!(
                    "Created experimental candidate and review. Owner acceptance pending; contract completion not established."
                );
                0
            }
            Err(error) => {
                eprintln!("ERROR: {}", caac::suggest::safe_json(&error));
                2
            }
        }
    }
}
