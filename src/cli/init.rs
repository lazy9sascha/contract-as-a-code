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
            println!(concat!(
                "From the new directory, resolve the OPEN decision and commit the starter files.\n",
                "Then run:\n",
                "  caac lint CONTRACT.md\n",
                "  results=$(mktemp -d)\n",
                "  caac evidence run caac-evidence.example.json --out \"$results/run\" --zero-trust\n",
                "  caac map --contract CONTRACT.md --format html --evidence-binding caac-evidence.example.json --evidence-run \"$results/run\" --output \"$results/map.html\"\n",
                "Optionally connect your agent with caac mcp."
            ));
            0
        }
        Err(error) => super::argument_error(&error, USAGE),
    }
}
