use caac::init;
use clap::{Arg, ArgAction, Command, value_parser};
use std::path::PathBuf;

const USAGE: &str = "caac init OUTPUT_DIR --title TITLE [--clause-prefix PREFIX] [--ci]
       caac init --from-project DIR --title TITLE [--clause-prefix PREFIX] [--test-file RELATIVE]";

pub(super) fn run(args: &[String]) -> i32 {
    let command = Command::new("init")
        .bin_name("caac init")
        .about("Create a starter or draft a contract from a tracked Python test. No tests run during init.")
        .override_usage(USAGE)
        .arg(
            Arg::new("output")
                .value_name("OUTPUT_DIR")
                .value_parser(value_parser!(PathBuf))
                .required_unless_present("from-project"),
        )
        .arg(
            Arg::new("from-project")
                .long("from-project")
                .value_name("DIR")
                .value_parser(value_parser!(PathBuf))
                .conflicts_with_all(["output", "ci"])
                .help("Write a draft and a pytest binding in an existing Git checkout root"),
        )
        .arg(
            Arg::new("test-file")
                .long("test-file")
                .value_name("RELATIVE")
                .requires("from-project")
                .conflicts_with("output")
                .help("Select one tracked test_*.py or *_test.py file relative to the Git root"),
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
    let title = matches.get_one::<String>("title").expect("required title");
    let prefix = matches
        .get_one::<String>("clause-prefix")
        .expect("default prefix");
    if let Some(root) = matches.get_one::<PathBuf>("from-project") {
        let requested = matches.get_one::<String>("test-file").map(String::as_str);
        let (test, hint) = match init::from_project(root, title, prefix, requested) {
            Ok(draft) => draft,
            Err(error) => return super::argument_error(&error, USAGE),
        };
        for file in [init::CONTRACT_FILE, init::EVIDENCE_FILE] {
            println!("Created {}", root.join(file).display());
        }
        println!("Selected {test} for pytest. No tests ran.");
        println!(concat!(
            "Verification requires pytest exit status 0 and at least one passing test in this file.\n",
            "Review the command and confirm pytest imports the intended project code.\n",
            "In the project root, resolve the OPEN decision with the owner.\n",
            "Replace the OPEN line with the decision. Keep the clause and case in sync with caac-evidence.example.json.\n",
            "Commit both files. With a clean checkout and pytest available to python3, run caac verify.\n",
            "It runs the command twice and writes a fresh run and HTML map outside the checkout."
        ));
        if let Some(hint) = hint {
            println!("{hint}");
        }
        return 0;
    }
    let destination = matches
        .get_one::<PathBuf>("output")
        .expect("required output");
    match init::create(destination, title, prefix, matches.get_flag("ci")) {
        Ok(files) => {
            for file in files {
                println!("Created {}", destination.join(file).display());
            }
            println!(concat!(
                "From the new directory, resolve the OPEN decision and commit the starter files.\n",
                "Run caac verify from a clean Git checkout to run and replay caac-evidence.example.json.\n",
                "It writes a fresh run and HTML map outside the checkout.\n",
                "For separate steps without replay, run:\n",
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
