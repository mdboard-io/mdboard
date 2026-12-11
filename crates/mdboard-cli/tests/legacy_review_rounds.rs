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

fn ok(board: &Path, args: &[&str]) -> String {
    let output = run(board, args);
    assert!(
        output.status.success(),
        "command failed: {args:?}\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn git(board: &Path, args: &[&str]) {
    let output = Command::new("git")
        .current_dir(board)
        .args(args)
        .output()
        .expect("run git");
    assert!(
        output.status.success(),
        "git failed: {args:?}\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

fn copy(source: &Path, target: &Path) {
    std::fs::create_dir_all(target).unwrap();
    for entry in std::fs::read_dir(source).unwrap() {
        let entry = entry.unwrap();
        let destination = target.join(entry.file_name());
        if entry.path().is_dir() {
            copy(&entry.path(), &destination);
        } else {
            std::fs::copy(entry.path(), destination).unwrap();
        }
    }
}

/// Copy the legacy fixture into a fresh git repository. The fixture is a
/// completed batch with two handover events and one accepted review artifact
/// still carrying the pre-#0953 round, exactly like an upgraded board.
fn setup() -> TempDir {
    let dir = TempDir::new().unwrap();
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/legacy-rounds");
    copy(&source, dir.path());
    git(dir.path(), &["init", "-q", "."]);
    git(dir.path(), &["config", "user.name", "Test"]);
    git(dir.path(), &["config", "user.email", "test@example.com"]);
    git(dir.path(), &["add", "-A"]);
    git(dir.path(), &["commit", "-qm", "legacy board"]);
    dir
}

fn review_path(board: &Path) -> std::path::PathBuf {
    board.join(".mdboard/reviews/RV-0001-02-01.md")
}

#[test]
fn migrate_repairs_a_legacy_round_and_check_passes() {
    let dir = setup();
    let board = dir.path();
    let before = std::fs::read_to_string(review_path(board)).unwrap();
    assert!(
        before.contains("round: 1"),
        "fixture starts legacy: {before}"
    );

    let failing = run(board, &["check"]);
    assert!(!failing.status.success(), "legacy board must fail check");
    assert!(
        String::from_utf8_lossy(&failing.stdout).contains("PROC-006"),
        "stdout: {}",
        String::from_utf8_lossy(&failing.stdout)
    );

    ok(board, &["migrate", "--yes"]);

    let after = std::fs::read_to_string(review_path(board)).unwrap();
    assert!(after.contains("round: 2"), "round rewritten: {after}");
    assert!(
        after.contains("review round migrated from 1 to 2"),
        "migration is recorded: {after}"
    );
    assert!(
        after.contains("verdict: accepted") && after.contains("created_at: 2026-12-05T23:54:21Z"),
        "verdict and created_at are preserved: {after}"
    );
    ok(board, &["check"]);

    let second = ok(board, &["migrate", "--yes"]);
    assert!(
        second.contains("already consistent"),
        "second run must be a no-op: {second}"
    );
    assert_eq!(
        std::fs::read_to_string(review_path(board)).unwrap(),
        after,
        "second run must not write"
    );
}

#[test]
fn a_changes_required_artifact_in_the_latest_round_still_fails() {
    let dir = setup();
    let board = dir.path();
    let text = std::fs::read_to_string(review_path(board))
        .unwrap()
        .replace("round: 1", "round: 2")
        .replace("verdict: accepted", "verdict: changes-required")
        .replace(
            "findings: []",
            "findings:\n- id: F1\n  text: Rework is still needed",
        );
    std::fs::write(review_path(board), &text).unwrap();
    git(board, &["add", "-A"]);
    git(
        board,
        &["commit", "-qm", "changes required in the current round"],
    );

    assert!(!run(board, &["check"]).status.success());
    let output = ok(board, &["migrate", "--yes"]);
    assert!(
        output.contains("already consistent"),
        "an aligned round must not be rewritten: {output}"
    );
    assert!(
        !run(board, &["check"]).status.success(),
        "a changes-required review in the latest round must keep failing"
    );
}

#[test]
fn a_completed_batch_without_review_artifacts_still_fails() {
    let dir = setup();
    let board = dir.path();
    std::fs::remove_file(review_path(board)).unwrap();
    git(board, &["add", "-A"]);
    git(board, &["commit", "-qm", "drop the review artifact"]);

    assert!(!run(board, &["check"]).status.success());
    let output = ok(board, &["migrate", "--yes"]);
    assert!(
        output.contains("already consistent"),
        "nothing to repair without artifacts: {output}"
    );
    assert!(
        !run(board, &["check"]).status.success(),
        "a completed batch without an accepted review must keep failing"
    );
}

#[test]
fn an_ambiguous_round_is_refused_and_nothing_is_written() {
    let dir = setup();
    let board = dir.path();
    let events = board.join(".mdboard/events");
    for entry in std::fs::read_dir(&events).unwrap() {
        let path = entry.unwrap().path();
        if path
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.contains("0001-review"))
        {
            std::fs::remove_file(path).unwrap();
        }
    }
    git(board, &["add", "-A"]);
    git(board, &["commit", "-qm", "drop the review events"]);
    let before = std::fs::read_to_string(review_path(board)).unwrap();

    let output = run(board, &["migrate", "--yes"]);
    assert!(
        !output.status.success(),
        "an equal-timestamp artifact must not be guessed"
    );
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("cannot derive review rounds safely"),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        std::fs::read_to_string(review_path(board)).unwrap(),
        before,
        "a refused plan must not write"
    );
}
