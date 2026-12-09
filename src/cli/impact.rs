use clap::{Arg, ArgAction, Command};
use std::path::Path;

pub(super) fn run(args: &[String]) -> i32 {
    let command = Command::new("impact")
        .bin_name("caac impact")
        .about("Report which evidence bindings a Git change affects")
        .arg(Arg::new("base").long("base").required(true))
        .arg(Arg::new("head").long("head"))
        .arg(
            Arg::new("binding")
                .long("binding")
                .value_name("FILE")
                .required(true)
                .num_args(1..)
                .action(ArgAction::Append),
        )
        .arg(Arg::new("root").long("root").default_value("."))
        .arg(
            Arg::new("format")
                .long("format")
                .value_parser(["json", "md"])
                .default_value("json"),
        );
    let matches = match super::parse_clap(command, args) {
        Ok(matches) => matches,
        Err(code) => return code,
    };
    let bindings = matches
        .get_many::<String>("binding")
        .unwrap()
        .cloned()
        .collect::<Vec<_>>();
    match caac::impact::analyze(
        Path::new(matches.get_one::<String>("root").unwrap()),
        matches.get_one::<String>("base").unwrap(),
        matches.get_one::<String>("head").map(String::as_str),
        &bindings,
    ) {
        Ok(report) => {
            if matches.get_one::<String>("format").unwrap() == "md" {
                print!("{}", report.markdown());
            } else {
                super::print_json(&report);
            }
            0
        }
        Err(error) => {
            eprintln!("ERROR: {error}");
            2
        }
    }
}
