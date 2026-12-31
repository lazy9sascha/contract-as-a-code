use clap::{Arg, Command};
use std::path::Path;

pub(super) fn run(args: &[String]) -> i32 {
    let directory = || Arg::new("directory").value_name("DIR").required(true);
    let command = Command::new("code")
        .bin_name("caac code")
        .about("Experimental: record and check the contract in Blood code. See docs/code-contract.md.")
        .subcommand_required(true)
        .disable_help_subcommand(true)
        .subcommand(
            Command::new("record")
                .about("Experimental: write the contract of a package as JSON for the owner to accept")
                .arg(directory())
                .arg(
                    Arg::new("out")
                        .long("out")
                        .value_name("FILE")
                        .help("New file outside the checkout")
                        .required(true),
                ),
        )
        .subcommand(
            Command::new("check")
                .about("Experimental: compare a package with the accepted contract. Exit 0 is a pass, 1 is a block, and 2 is an error")
                .arg(directory())
                .arg(
                    Arg::new("accepted")
                        .long("accepted")
                        .value_name("FILE")
                        .help("Accepted contract outside the checkout")
                        .required(true),
                ),
        );
    let matches = match super::parse_clap(command, args) {
        Ok(matches) => matches,
        Err(code) => return code,
    };
    let (action, matches) = matches.subcommand().expect("clap requires a subcommand");
    let path = |name| Path::new(matches.get_one::<String>(name).expect("clap requires this"));
    let result = if action == "record" {
        caac::code_contract::record(path("directory"), path("out")).map(|recorded| {
            super::print_json(&recorded);
            0
        })
    } else {
        caac::code_contract::check(path("directory"), path("accepted")).map(|report| {
            super::print_json(&report);
            report.exit_code()
        })
    };
    result.unwrap_or_else(|error| {
        eprintln!("ERROR: {error}");
        2
    })
}
