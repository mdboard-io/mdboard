use std::path::Path;
use std::process::{Command, Output};

use tempfile::TempDir;

fn binary() -> &'static str {
    env!("CARGO_BIN_EXE_mdboard")
}

fn copy_fixture() -> TempDir {
    let dir = TempDir::new().unwrap();
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join("tests/fixtures/minimal");
    fn walk(from: &Path, to: &Path) {
        for entry in std::fs::read_dir(from).unwrap().flatten() {
            let target = to.join(entry.file_name());
            if entry.path().is_dir() {
                std::fs::create_dir_all(&target).unwrap();
                walk(&entry.path(), &target);
            } else {
                std::fs::copy(entry.path(), target).unwrap();
            }
        }
    }
    walk(&fixture, dir.path());
    dir
}

fn init_git(board: &Path) {
    Command::new("git")
        .args(["init", "-q", "-b", "main"])
        .current_dir(board)
        .status()
        .expect("git init");
}

fn run(board: &Path, args: &[&str]) -> Output {
    Command::new(binary())
        .current_dir(board)
        .args(args)
        .output()
        .expect("run mdboard")
}

#[test]
fn plugin_lock_refuses_a_retired_maintainer() {
    let dir = copy_fixture();
    let actors = dir.path().join(".mdboard/actors.toml");
    let text = std::fs::read_to_string(&actors).unwrap();
    let text = text.replace(
        "[actors.owner]\nkind = \"human\"",
        "[actors.owner]\nretired = true\nkind = \"human\"",
    );
    std::fs::write(&actors, text).unwrap();
    init_git(dir.path());
    let output = run(dir.path(), &["--actor", "owner", "plugin", "lock"]);
    assert!(
        !output.status.success(),
        "retired maintainer must not lock plugins"
    );
}

#[test]
fn plugin_verify_fails_for_an_unknown_name() {
    let dir = copy_fixture();
    init_git(dir.path());
    let output = run(
        dir.path(),
        &["--actor", "agent", "plugin", "verify", "missing-plugin"],
    );
    assert!(
        !output.status.success(),
        "an unknown plugin name must not verify successfully"
    );
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("no plugin named"),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}
