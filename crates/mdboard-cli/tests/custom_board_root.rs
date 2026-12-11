use std::path::Path;
use std::process::{Command, Output};
use tempfile::TempDir;

fn bin() -> &'static str {
    env!("CARGO_BIN_EXE_mdboard")
}

fn run(board: &Path, args: &[&str]) -> Output {
    Command::new(bin())
        .current_dir(board)
        .args(args)
        .output()
        .expect("run mdboard")
}

fn ok(board: &Path, args: &[&str]) -> Output {
    let out = run(board, args);
    assert!(
        out.status.success(),
        "{args:?}\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    out
}

fn git(board: &Path, args: &[&str]) {
    assert!(
        Command::new("git")
            .current_dir(board)
            .args(args)
            .status()
            .unwrap()
            .success()
    );
}

fn commit_all(board: &Path, message: &str) {
    git(board, &["add", "-A"]);
    git(
        board,
        &[
            "-c",
            "user.name=T",
            "-c",
            "user.email=t@example.com",
            "commit",
            "-qm",
            message,
        ],
    );
}

#[test]
fn a_custom_board_root_is_used_everywhere() {
    let dir = TempDir::new().unwrap();
    let board = dir.path();
    ok(
        board,
        &[
            "init",
            ".",
            "--init-git",
            "--upstream",
            "main",
            "--subscription",
            "test",
            "--eur-per-million-tokens",
            "0.21",
            "--no-prompt",
        ],
    );
    ok(
        board,
        &[
            "--actor",
            "owner",
            "person",
            "git",
            "owner",
            "--name",
            "Owner",
            "--email",
            "owner@example.com",
        ],
    );
    std::fs::rename(board.join(".mdboard"), board.join("process")).unwrap();
    let config = std::fs::read_to_string(board.join("mdboard.toml")).unwrap();
    std::fs::write(
        board.join("mdboard.toml"),
        config.replace("root = \".mdboard\"", "root = \"process\""),
    )
    .unwrap();
    std::fs::write(
        board.join("process/rotations.toml"),
        r#"schema = 1

[people.alice]
name = "Alice"
email = "alice@example.com"

[people.bob]
name = "Bob"
email = "bob@example.com"

[rotations.review]
title = "Review"
description = "Review rotation"
strategy = "round-robin"
current = "alice@example.com"
"#,
    )
    .unwrap();
    let target = TempDir::new().unwrap();
    let bare = target.path().join("public.git");
    git(board, &["init", "-q", "--bare", bare.to_str().unwrap()]);
    std::fs::write(
        board.join("process/mirror.toml"),
        format!(
            "[profiles.public]\nto = {:?}\nbranch = \"main\"\n",
            bare.display().to_string()
        ),
    )
    .unwrap();
    commit_all(board, "custom root");

    ok(board, &["--actor", "owner", "rotation", "next", "review"]);
    ok(
        board,
        &[
            "--actor",
            "owner",
            "rotation",
            "set",
            "review",
            "--person",
            "bob@example.com",
        ],
    );
    commit_all(board, "rotations");

    // The mirror profile must be read from the configured board root.
    git(board, &["switch", "-c", "nightly"]);
    ok(
        board,
        &[
            "--actor",
            "owner",
            "mirror",
            "--profile",
            "public",
            "--dry-run",
        ],
    );
    git(board, &["switch", "main"]);

    ok(
        board,
        &[
            "--actor",
            "owner",
            "update-plan",
            "--to",
            "0.2024.0",
            "--authorised-by",
            "owner",
            "--authorization",
            "test",
        ],
    );
    let updates = board.join("process/updates");
    assert!(
        updates.is_dir(),
        "update plan did not use the configured root"
    );
    assert!(std::fs::read_dir(&updates).unwrap().count() >= 1);

    git(board, &["add", "process/updates"]);
    ok(
        board,
        &[
            "--actor",
            "owner",
            "commit",
            "--allow-no-iteration",
            "-m",
            "board-only change",
        ],
    );
}
