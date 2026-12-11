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
    std::fs::create_dir_all(dir.path().join(".mdboard/events")).unwrap();
    Command::new("git")
        .args(["init", "-q", "-b", "main"])
        .current_dir(dir.path())
        .status()
        .expect("git init");
    std::fs::write(
        dir.path().join(".mdboard/rotations.toml"),
        r#"schema = 1

[people.a]
name = "A"
email = "a@example.com"

[people.b]
name = "B"
email = "b@example.com"

[rotations.review]
title = "Review"
description = "Review rotation"
strategy = "round-robin"
current = "a@example.com"
"#,
    )
    .unwrap();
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
fn rotation_without_an_actor_leaves_the_file_unchanged() {
    let dir = copy_fixture();
    let path = dir.path().join(".mdboard/rotations.toml");
    let before = std::fs::read_to_string(&path).unwrap();
    let output = run(dir.path(), &["rotation", "next", "review"]);
    assert!(!output.status.success());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), before);

    let output = run(
        dir.path(),
        &["rotation", "set", "review", "--person", "b@example.com"],
    );
    assert!(!output.status.success());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), before);
}

#[test]
fn rotation_with_an_actor_writes_one_event_and_the_new_holder() {
    let dir = copy_fixture();
    let path = dir.path().join(".mdboard/rotations.toml");
    let before = std::fs::read_to_string(&path).unwrap();
    let events_dir = dir.path().join(".mdboard/events");
    let before_events = std::fs::read_dir(&events_dir).unwrap().count();
    let output = run(
        dir.path(),
        &["--actor", "agent", "rotation", "next", "review"],
    );
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let after = std::fs::read_to_string(&path).unwrap();
    assert_ne!(after, before);
    assert!(after.contains("b@example.com"));
    assert_eq!(
        std::fs::read_dir(&events_dir).unwrap().count(),
        before_events + 1
    );
}

#[test]
fn rotation_mutations_refresh_the_generated_view() {
    let dir = copy_fixture();
    let board = dir.path();
    let next = run(board, &["--actor", "agent", "rotation", "next", "review"]);
    assert!(
        next.status.success(),
        "{}",
        String::from_utf8_lossy(&next.stderr)
    );
    let check = run(board, &["render", "--check"]);
    assert!(
        check.status.success(),
        "{}",
        String::from_utf8_lossy(&check.stdout)
    );
    let view = std::fs::read_to_string(board.join("ROTATIONS.md")).unwrap();
    assert!(view.contains("b@example.com"), "{view}");
}
