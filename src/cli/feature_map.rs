use caac::feature_map::{self, Format, Selection};
use clap::{Arg, ArgAction, ArgMatches, Command, value_parser};
use std::path::{Path, PathBuf};

pub(super) const USAGE: &str = "caac map --contract FILE [--evidence-binding FILE --evidence-run DIR]... [--gate-manifest FILE --gate-run DIR]... [--root DIR] --format html|md|json --output NEW_FILE";

pub(super) fn run(args: &[String]) -> i32 {
    let path = |name, value_name| {
        Arg::new(name)
            .long(name)
            .value_name(value_name)
            .value_parser(value_parser!(PathBuf))
    };
    let command = Command::new("map")
        .bin_name("caac map")
        .about("Render clauses, cases, and selected verification results.")
        .override_usage(USAGE)
        .arg(path("contract", "FILE").required(true))
        .arg(path("root", "DIR").default_value("."))
        .arg(path("output", "NEW_FILE").required(true))
        .arg(
            Arg::new("format")
                .long("format")
                .value_parser(["html", "md", "json"])
                .required(true),
        )
        .arg(path("evidence-binding", "FILE").action(ArgAction::Append))
        .arg(path("evidence-run", "DIR").action(ArgAction::Append))
        .arg(path("gate-manifest", "FILE").action(ArgAction::Append))
        .arg(path("gate-run", "DIR").action(ArgAction::Append));
    let matches = match super::parse_clap(command, args) {
        Ok(matches) => matches,
        Err(code) => return code,
    };
    match render(&matches) {
        Ok(()) => 0,
        Err(error) => super::argument_error(&error, USAGE),
    }
}

fn render(matches: &ArgMatches) -> Result<(), String> {
    let path = |id| matches.get_one::<PathBuf>(id).expect("required path");
    let selection = Selection {
        root: path("root"),
        contract: path("contract"),
        evidence: pairs(matches, "evidence-binding", "evidence-run")?,
        gates: pairs(matches, "gate-manifest", "gate-run")?,
    };
    let format = match matches.get_one::<String>("format").map(String::as_str) {
        Some("html") => Format::Html,
        Some("md") => Format::Markdown,
        Some("json") => Format::Json,
        _ => unreachable!("validated by clap"),
    };
    feature_map::write(selection, format, path("output"))
}

fn pairs<'a>(
    matches: &'a ArgMatches,
    selection: &str,
    run: &str,
) -> Result<Vec<(&'a Path, &'a Path)>, String> {
    let paths = |id| matches.get_many::<PathBuf>(id).unwrap_or_default();
    let (selections, runs) = (paths(selection), paths(run));
    if selections.len() != runs.len() {
        return Err(format!("Pair each --{selection} with one --{run}"));
    }
    Ok(selections
        .zip(runs)
        .map(|(file, directory)| (file.as_path(), directory.as_path()))
        .collect())
}
