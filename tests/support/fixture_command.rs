use std::process::Command;

pub fn fixture_command(program: &str) -> Command {
    let environment = Command::new("git")
        .args(["rev-parse", "--local-env-vars"])
        .output()
        .unwrap();
    assert!(environment.status.success());

    let mut command = Command::new(program);
    for variable in std::str::from_utf8(&environment.stdout).unwrap().lines() {
        command.env_remove(variable);
    }
    command
}
