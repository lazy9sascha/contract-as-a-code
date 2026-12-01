use caac::init;
use clap::{Arg, ArgAction, Command, value_parser};
use std::path::PathBuf;

const USAGE: &str = "caac init OUTPUT_DIR --title TITLE [--clause-prefix PREFIX] [--ci]";

pub(super) fn run(args: &[String]) -> i32 {
    let command = Command::new("init")
        .bin_name("caac init")
        .about("Create a draft contract and an example evidence binding.")
        .override_usage(USAGE)
        .arg(
            Arg::new("output")
                .value_name("OUTPUT_DIR")
                .value_parser(value_parser!(PathBuf))
                .required(true),
        )
        .arg(
            Arg::new("title")
                .long("title")
                .value_name("TITLE")
                .required(true),
        )
        .arg(
            Arg::new("clause-prefix")
                .long("clause-prefix")
                .value_name("PREFIX")
                .default_value(init::DEFAULT_PREFIX),
        )
        .arg(
            Arg::new("ci")
                .long("ci")
                .action(ArgAction::SetTrue)
                .help("Include a GitHub Actions workflow"),
        );
    let matches = match super::parse_clap(command, args) {
        Ok(matches) => matches,
        Err(code) => return code,
    };
    let destination = matches
        .get_one::<PathBuf>("output")
        .expect("required output");
    let title = matches.get_one::<String>("title").expect("required title");
    let prefix = matches
        .get_one::<String>("clause-prefix")
        .expect("default prefix");
    match init::create(destination, title, prefix, matches.get_flag("ci")) {
        Ok(files) => {
            for file in files {
                println!("Created {}", destination.join(file).display());
            }
            println!(
                "From the new directory, run these commands.\n  1. caac lint CONTRACT.md\n  2. caac map --contract CONTRACT.md --format html --output feature-map.html\n  3. caac mcp"
            );
            0
        }
        Err(error) => super::argument_error(&error, USAGE),
    }
}
