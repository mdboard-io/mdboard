use std::path::Path;
use std::process::{Command, Output};

use tempfile::TempDir;

fn binary() -> &'static str {
    env!("CARGO_BIN_EXE_mdboard")
}

fn run(board: &Path, args: &[&str]) -> Output {
    Command::new(binary())
        .current_dir(board)
        .args(args)
        .output()
        .expect("run mdboard")
}

fn init(board: &Path) {
    let output = run(
        board,
        &[
            "init",
            ".",
            "--init-git",
            "--owner-name",
            "Owner",
            "--owner-email",
            "owner@example.com",
            "--agent-git-name",
            "agent",
            "--agent-git-email",
            "agent@example.com",
            "--no-prompt",
        ],
    );
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let actors = board.join(".mdboard/actors.toml");
    let mut text = std::fs::read_to_string(&actors).unwrap();
    text.push_str("\n[actors.observer]\nkind = \"human\"\ndisplay_name = \"Observer\"\nrole = \"observer\"\nemail = \"observer@example.com\"\n");
    std::fs::write(actors, text).unwrap();
}

#[test]
fn configured_observer_is_denied_governance() {
    let dir = TempDir::new().unwrap();
    init(dir.path());
    let output = run(dir.path(), &["--actor", "observer", "auto-audit", "enable"]);
    assert!(!output.status.success());
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(
        error.contains("guardian") || error.contains("role"),
        "{error}"
    );
}

#[test]
fn unconfigured_actor_is_rejected() {
    let dir = TempDir::new().unwrap();
    init(dir.path());
    let output = run(dir.path(), &["--actor", "ghost", "auto-audit", "enable"]);
    assert!(!output.status.success());
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(
        error.contains("not configured") || error.contains("actor"),
        "{error}"
    );
}
