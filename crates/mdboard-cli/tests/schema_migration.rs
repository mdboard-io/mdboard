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

fn run(board: &Path, args: &[&str]) -> Output {
    Command::new(binary())
        .current_dir(board)
        .env("MDBOARD_OFFLINE", "1")
        .args(args)
        .output()
        .expect("run mdboard")
}

fn git(board: &Path, args: &[&str]) {
    let status = Command::new("git")
        .current_dir(board)
        .args(args)
        .status()
        .expect("git");
    assert!(status.success(), "git {args:?}");
}

/// A committed schema-2 board whose actors still use legacy `roles` arrays.
fn schema_two_board() -> TempDir {
    let dir = copy_fixture();
    let board = dir.path();
    let config = std::fs::read_to_string(board.join("mdboard.toml"))
        .unwrap()
        .replace("schema = 3", "schema = 2");
    std::fs::write(board.join("mdboard.toml"), config).unwrap();
    let actors_path = board.join(".mdboard/actors.toml");
    let actors = std::fs::read_to_string(&actors_path).unwrap();
    let actors = actors
        .replace(
            "[actors.owner]\nkind = \"human\"\n",
            "[actors.owner]\nkind = \"human\"\nroles = [\"owner\"]\n",
        )
        .replace(
            "[actors.member]\nkind = \"human\"\n",
            "[actors.member]\nkind = \"human\"\nroles = [\"member\"]\n",
        );
    let actors = actors
        .lines()
        .filter(|line| !line.trim_start().starts_with("role = "))
        .collect::<Vec<_>>()
        .join("\n")
        + "\n";
    std::fs::write(&actors_path, actors).unwrap();
    git(board, &["init", "-q", "-b", "main"]);
    git(board, &["config", "user.name", "Test"]);
    git(board, &["config", "user.email", "test@example.com"]);
    git(board, &["add", "-A"]);
    git(board, &["commit", "-qm", "schema 2"]);
    dir
}

#[test]
fn schema_2_migration_converts_legacy_roles_and_keeps_the_board_loadable() {
    let dir = schema_two_board();
    let board = dir.path();
    let output = run(
        board,
        &["--actor", "owner", "migrate", "--to", "3", "--yes"],
    );
    assert!(
        output.status.success(),
        "stdout: {}\nstderr: {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let migrated = std::fs::read_to_string(board.join(".mdboard/actors.toml")).unwrap();
    assert!(!migrated.contains("roles ="), "{migrated}");
    assert!(migrated.contains("role = \"maintainer\""), "{migrated}");
    assert!(migrated.contains("role = \"reviewer\""), "{migrated}");
    let whoami = run(board, &["--actor", "owner", "whoami"]);
    assert!(
        whoami.status.success(),
        "{}",
        String::from_utf8_lossy(&whoami.stderr)
    );
}

#[test]
fn migrate_refuses_before_writing_schema_when_the_tree_is_dirty() {
    let dir = schema_two_board();
    let board = dir.path();
    std::fs::write(board.join("unrelated.txt"), "dirty\n").unwrap();
    let output = run(
        board,
        &["--actor", "owner", "migrate", "--to", "3", "--yes"],
    );
    assert!(!output.status.success());
    let config = std::fs::read_to_string(board.join("mdboard.toml")).unwrap();
    assert!(config.contains("schema = 2"), "{config}");
    std::fs::remove_file(board.join("unrelated.txt")).unwrap();
    let retry = run(
        board,
        &["--actor", "owner", "migrate", "--to", "3", "--yes"],
    );
    assert!(
        retry.status.success(),
        "{}",
        String::from_utf8_lossy(&retry.stderr)
    );
}

#[test]
fn migrate_resumes_a_schema_3_board_with_legacy_roles() {
    let dir = schema_two_board();
    let board = dir.path();
    let path = board.join("mdboard.toml");
    let config = std::fs::read_to_string(&path)
        .unwrap()
        .replace("schema = 2", "schema = 3");
    std::fs::write(&path, config).unwrap();
    git(board, &["add", "-A"]);
    git(board, &["commit", "-qm", "schema 3 only"]);
    let output = run(
        board,
        &["--actor", "owner", "migrate", "--to", "3", "--yes"],
    );
    assert!(
        output.status.success(),
        "stdout: {}\nstderr: {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let actors = std::fs::read_to_string(board.join(".mdboard/actors.toml")).unwrap();
    assert!(!actors.contains("roles ="), "{actors}");
    assert!(actors.contains("role = \"maintainer\""), "{actors}");
}

#[test]
fn migrate_resumes_a_half_applied_schema_bump() {
    let dir = schema_two_board();
    let board = dir.path();
    // Simulate the historical failure: schema 3 was written but the actor roles
    // were never converted, leaving mdboard.toml dirty.
    let config = std::fs::read_to_string(board.join("mdboard.toml"))
        .unwrap()
        .replace("schema = 2", "schema = 3");
    std::fs::write(board.join("mdboard.toml"), config).unwrap();
    let output = run(
        board,
        &["--actor", "owner", "migrate", "--to", "3", "--yes"],
    );
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let actors = std::fs::read_to_string(board.join(".mdboard/actors.toml")).unwrap();
    assert!(!actors.contains("roles ="), "{actors}");
    assert!(actors.contains("role = \"maintainer\""), "{actors}");
    let whoami = run(board, &["--actor", "owner", "whoami"]);
    assert!(whoami.status.success());
    let check = run(board, &["check"]);
    assert!(check.status.success());
}

#[test]
fn update_refuses_a_legacy_owner_without_an_email() {
    let dir = schema_two_board();
    let board = dir.path();
    let actors_path = board.join(".mdboard/actors.toml");
    let actors = std::fs::read_to_string(&actors_path)
        .unwrap()
        .lines()
        .filter(|line| !(line.starts_with("email = ") && line.contains("owner@example.com")))
        .collect::<Vec<_>>()
        .join("\n")
        + "\n";
    std::fs::write(&actors_path, &actors).unwrap();
    std::fs::write(board.join("VERSION"), "0.1.0\n").unwrap();
    let before = actors.clone();
    let out = run(board, &["--actor", "owner", "update", "--accept-migration"]);
    assert!(!out.status.success());
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("no e-mail"),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(std::fs::read_to_string(&actors_path).unwrap(), before);
}

#[test]
fn update_refuses_a_malformed_legacy_owner_email() {
    let dir = schema_two_board();
    let board = dir.path();
    let actors_path = board.join(".mdboard/actors.toml");
    let config_path = board.join("mdboard.toml");
    let actors = std::fs::read_to_string(&actors_path)
        .unwrap()
        .replace("owner@example.com", "owner");
    std::fs::write(&actors_path, &actors).unwrap();
    std::fs::write(board.join("VERSION"), "0.1.0\n").unwrap();
    let config_before = std::fs::read(&config_path).unwrap();
    let out = run(board, &["--actor", "owner", "update", "--accept-migration"]);
    assert!(!out.status.success());
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("not a valid address"),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(std::fs::read_to_string(&actors_path).unwrap(), actors);
    assert_eq!(std::fs::read(&config_path).unwrap(), config_before);
}

#[test]
fn update_migrates_a_valid_legacy_owner_and_the_board_loads() {
    let dir = schema_two_board();
    let board = dir.path();
    let config_path = board.join("mdboard.toml");
    let config = std::fs::read_to_string(&config_path)
        .unwrap()
        .replace("schema = 2", "schema = 3");
    std::fs::write(&config_path, config).unwrap();
    std::fs::write(board.join("VERSION"), "0.1.0\n").unwrap();
    let out = run(board, &["--actor", "owner", "update", "--accept-migration"]);
    assert!(
        out.status.success(),
        "stdout: {}\nstderr: {}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let status = run(board, &["status"]);
    assert!(
        status.status.success(),
        "stdout: {}\nstderr: {}",
        String::from_utf8_lossy(&status.stdout),
        String::from_utf8_lossy(&status.stderr)
    );
    let config = std::fs::read_to_string(&config_path).unwrap();
    assert!(config.contains("owner@example.com"), "{config}");
}

#[test]
fn migrate_refuses_a_board_root_outside_the_project() {
    let dir = TempDir::new().unwrap();
    let board = dir.path();
    let outside = TempDir::new().unwrap();
    let actors = outside.path().join("actors.toml");
    std::fs::write(&actors, "sentinel\n").unwrap();
    let config = format!(
        "mdboard = \"0.2023.1\"\nschema = 2\n\n[board]\nroot = {:?}\n",
        outside.path().display().to_string()
    );
    std::fs::write(board.join("mdboard.toml"), config).unwrap();
    let out = run(
        board,
        &["--actor", "owner", "migrate", "--to", "3", "--yes"],
    );
    assert!(!out.status.success());
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("outside the project"),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(std::fs::read_to_string(&actors).unwrap(), "sentinel\n");
}

#[test]
fn schema_2_migration_commits_a_loadable_head() {
    let dir = schema_two_board();
    let board = dir.path();
    let output = run(
        board,
        &["--actor", "owner", "migrate", "--to", "3", "--yes"],
    );
    assert!(
        output.status.success(),
        "stdout: {}\nstderr: {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let dirty = Command::new("git")
        .current_dir(board)
        .args(["status", "--porcelain"])
        .output()
        .unwrap();
    assert!(dirty.status.success());
    assert_eq!(
        String::from_utf8_lossy(&dirty.stdout).trim(),
        "",
        "migration left the tree dirty"
    );

    let checkout = TempDir::new().unwrap();
    let worktree = checkout.path().join("clean-head");
    let added = Command::new("git")
        .current_dir(board)
        .args([
            "worktree",
            "add",
            "--detach",
            worktree.to_str().unwrap(),
            "HEAD",
        ])
        .output()
        .unwrap();
    assert!(
        added.status.success(),
        "{}",
        String::from_utf8_lossy(&added.stderr)
    );
    let status = run(&worktree, &["status"]);
    assert!(
        status.status.success(),
        "stdout: {}\nstderr: {}",
        String::from_utf8_lossy(&status.stdout),
        String::from_utf8_lossy(&status.stderr)
    );
    let _ = Command::new("git")
        .current_dir(board)
        .args(["worktree", "remove", "--force", worktree.to_str().unwrap()])
        .output();
}
