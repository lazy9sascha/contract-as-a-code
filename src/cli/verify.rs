use clap::{Arg, Command, value_parser};
use std::path::PathBuf;

pub(super) fn run(args: &[String]) -> i32 {
    let command = Command::new("verify")
        .bin_name("caac verify")
        .about("Run one case in a clean Git checkout, replay it, and write an HTML map.")
        .after_help("Review the binding first. Its command runs twice with your permissions.\nEach declared negative control also runs twice. Results stay outside the checkout.")
        .arg(
            Arg::new("binding")
                .value_name("BINDING")
                .default_value(caac::init::EVIDENCE_FILE)
                .help("Evidence binding relative to the checkout root"),
        )
        .arg(
            Arg::new("root")
                .long("root")
                .value_name("DIR")
                .value_parser(value_parser!(PathBuf))
                .default_value("."),
        );
    let matches = match super::parse_clap(command, args) {
        Ok(matches) => matches,
        Err(code) => return code,
    };
    let root = matches.get_one::<PathBuf>("root").expect("default root");
    let binding = matches
        .get_one::<String>("binding")
        .expect("default binding");
    match caac::verify::run(root, binding) {
        Ok(outcome) => {
            if outcome.code == 2 {
                eprintln!("ERROR: {}", outcome.message);
            } else {
                println!("{}", outcome.message);
            }
            if let Some(directory) = outcome.results {
                println!("Results: {}", directory.display());
                if outcome.code == 0 {
                    println!("Map: {}", directory.join("map.html").display());
                }
            }
            outcome.code
        }
        Err(error) => {
            eprintln!("ERROR: {error}");
            if binding == caac::init::EVIDENCE_FILE && !root.join(binding).exists() {
                eprintln!(
                    "Pass a binding path. Run caac init --help for options to create a binding."
                );
            }
            2
        }
    }
}
