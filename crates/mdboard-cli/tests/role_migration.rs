use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use tempfile::TempDir;

fn binary() -> &'static str {
    env!("CARGO_BIN_EXE_mdboard")
}

fn run(board: &Path, args: &[&str]) -> Output {
    Command::new(binary())
        .current_dir(board)
        .env("MDBOARD_OFFLINE", "1")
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

fn git(board: &Path, args: &[&str]) -> String {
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
    String::from_utf8_lossy(&output.stdout).into_owned()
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

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("../../tests/fixtures/{name}"))
}

/// Copy a fixture, give it the version files `mdboard update` expects, commit it
/// on `upstream`, and return the temporary board.
fn board_from(name: &str) -> TempDir {
    let dir = TempDir::new().unwrap();
    copy(&fixture(name), dir.path());
    if !dir.path().join("VERSION").exists() {
        std::fs::write(dir.path().join("VERSION"), "0.2022.2\n").unwrap();
    }
    git(dir.path(), &["init", "-q", "-b", "main", "."]);
    git(dir.path(), &["config", "user.name", "Test"]);
    git(dir.path(), &["config", "user.email", "test@example.com"]);
    git(dir.path(), &["add", "-A"]);
    git(dir.path(), &["commit", "-qm", "base"]);
    dir
}

fn cards_fingerprint(board: &Path) -> String {
    let cards = board.join(".mdboard/cards");
    let mut entries = std::fs::read_dir(&cards)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().and_then(|ext| ext.to_str()) == Some("md"))
        .collect::<Vec<_>>();
    entries.sort();
    let mut fingerprint = String::new();
    for path in entries {
        fingerprint.push_str(&std::fs::read_to_string(&path).unwrap());
    }
    fingerprint
}

fn add_legacy_roles(board: &Path) {
    let path = board.join(".mdboard/actors.toml");
    let text = std::fs::read_to_string(&path).unwrap();
    let updated = text.replace(
        "[actors.member]\nkind = \"human\"",
        "[actors.member]\nkind = \"human\"\nroles = [\"reviewer\"]",
    );
    assert_ne!(text, updated, "fixture must contain the member actor");
    std::fs::write(&path, updated).unwrap();
}

#[test]
fn a_v2_board_is_left_byte_for_byte_unchanged() {
    let dir = board_from("minimal");
    let board = dir.path();
    let before = cards_fingerprint(board);

    let output = ok(board, &["--actor", "agent", "update", "--accept-migration"]);
    assert!(
        output.contains("already on role model v2"),
        "board must report v2: {output}"
    );
    assert_eq!(
        cards_fingerprint(board),
        before,
        "cards must not be rewritten"
    );
    assert!(
        git(board, &["status", "--porcelain"]).trim().is_empty(),
        "a v2 board must stay clean"
    );
}

#[test]
fn a_legacy_roles_board_changes_only_actors_toml() {
    let dir = board_from("minimal");
    let board = dir.path();
    add_legacy_roles(board);
    git(board, &["add", "-A"]);
    git(board, &["commit", "-qm", "legacy roles"]);
    let before = cards_fingerprint(board);

    let output = ok(board, &["--actor", "agent", "update", "--accept-migration"]);
    assert!(
        output.contains("1 actor(s) migrated"),
        "migration summary: {output}"
    );
    assert_eq!(
        cards_fingerprint(board),
        before,
        "cards must not be rewritten"
    );
    assert_eq!(
        git(board, &["status", "--porcelain"]).trim(),
        "M .mdboard/actors.toml"
    );
    let actors = std::fs::read_to_string(board.join(".mdboard/actors.toml")).unwrap();
    assert!(
        !actors.contains("roles ="),
        "legacy roles must be gone: {actors}"
    );
    assert!(actors.contains("role = \"reviewer\""), "{actors}");
}

#[test]
fn update_dry_run_writes_nothing() {
    let dir = board_from("minimal");
    let board = dir.path();
    add_legacy_roles(board);
    git(board, &["add", "-A"]);
    git(board, &["commit", "-qm", "legacy roles"]);
    let actors = std::fs::read_to_string(board.join(".mdboard/actors.toml")).unwrap();

    let output = ok(
        board,
        &[
            "--actor",
            "agent",
            "update",
            "--accept-migration",
            "--dry-run",
        ],
    );
    assert!(output.contains("would migrate 1 actor(s)"), "{output}");
    assert!(
        git(board, &["status", "--porcelain"]).trim().is_empty(),
        "dry run must not write"
    );
    assert_eq!(
        std::fs::read_to_string(board.join(".mdboard/actors.toml")).unwrap(),
        actors
    );
}

#[test]
fn migrate_dry_run_prints_the_repair_and_writes_nothing() {
    let dir = board_from("legacy-rounds");
    let board = dir.path();
    let review = std::fs::read_to_string(board.join(".mdboard/reviews/RV-0001-02-01.md")).unwrap();

    let output = ok(board, &["migrate", "--dry-run"]);
    assert!(output.contains("round 1 -> 2"), "{output}");
    assert!(output.contains("dry run, nothing written"), "{output}");
    assert!(
        git(board, &["status", "--porcelain"]).trim().is_empty(),
        "dry run must not write"
    );
    assert_eq!(
        std::fs::read_to_string(board.join(".mdboard/reviews/RV-0001-02-01.md")).unwrap(),
        review
    );
}

#[test]
fn actor_role_clear_repairs_an_agent_that_carries_a_human_role() {
    let dir = board_from("minimal");
    let board = dir.path();
    let path = board.join(".mdboard/actors.toml");
    let text = std::fs::read_to_string(&path).unwrap();
    std::fs::write(
        &path,
        text.replace("[actors.agent]", "[actors.agent]\nrole = \"reviewer\""),
    )
    .unwrap();

    let failing = run(board, &["check"]);
    assert!(!failing.status.success());
    assert!(
        String::from_utf8_lossy(&failing.stdout).contains("ACTOR-000"),
        "stdout: {}",
        String::from_utf8_lossy(&failing.stdout)
    );

    let refused = run(board, &["--actor", "agent", "role", "clear", "agent"]);
    assert!(!refused.status.success(), "authorization is required");

    let output = ok(
        board,
        &[
            "--actor",
            "agent",
            "role",
            "clear",
            "agent",
            "--authorised-by",
            "owner",
            "--authorization",
            "Repair the agent role",
        ],
    );
    assert!(output.contains("role cleared"), "{output}");
    let actors = std::fs::read_to_string(&path).unwrap();
    let agent_block = actors
        .split("[actors.agent]")
        .nth(1)
        .expect("agent actor block");
    assert!(
        !agent_block.contains("role ="),
        "agent role must be gone: {actors}"
    );
    let passing = run(board, &["check"]);
    assert!(
        !String::from_utf8_lossy(&passing.stdout).contains("ACTOR-000"),
        "check must load the registry again: {}",
        String::from_utf8_lossy(&passing.stdout)
    );
}
