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
    Command::new("git")
        .args(["init", "-q", "-b", "main"])
        .current_dir(dir.path())
        .status()
        .expect("git init");
    dir
}

fn run(board: &Path, args: &[&str]) -> Output {
    Command::new(binary())
        .current_dir(board)
        .args(args)
        .output()
        .expect("run mdboard")
}

#[test]
fn the_agent_records_a_cleanup_acknowledgement() {
    let dir = copy_fixture();
    let output = run(
        dir.path(),
        &[
            "--actor",
            "agent",
            "cleanup-ack",
            "--freed",
            "1 GiB",
            "--notes",
            "cargo clean",
        ],
    );
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let events = std::fs::read_dir(dir.path().join(".mdboard/events")).unwrap();
    let found = events.flatten().any(|entry| {
        std::fs::read_to_string(entry.path())
            .map(|text| text.contains("action: cleanup-ack"))
            .unwrap_or(false)
    });
    assert!(found, "cleanup-ack event was not written");
}

#[test]
fn cleanup_acknowledgement_is_agent_only_and_validated() {
    let dir = copy_fixture();
    let owner = run(
        dir.path(),
        &[
            "--actor",
            "owner",
            "cleanup-ack",
            "--freed",
            "1 GiB",
            "--notes",
            "cargo clean",
        ],
    );
    assert!(
        !owner.status.success(),
        "owner must not acknowledge cleanup"
    );
    let empty = run(
        dir.path(),
        &[
            "--actor",
            "agent",
            "cleanup-ack",
            "--freed",
            " ",
            "--notes",
            " ",
        ],
    );
    assert!(!empty.status.success(), "empty acknowledgement must fail");
}
