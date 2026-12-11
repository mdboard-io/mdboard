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

fn git(board: &Path, args: &[&str]) {
    let status = Command::new("git")
        .current_dir(board)
        .args(args)
        .status()
        .expect("git");
    assert!(status.success(), "git {args:?}");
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

#[test]
fn push_refuses_the_first_public_push_before_pushing_the_branch() {
    let dir = copy_fixture();
    let remotes = TempDir::new().unwrap();
    let board = dir.path();
    let origin = remotes.path().join("origin.git");
    let public = remotes.path().join("public.git");
    for bare in [&origin, &public] {
        let status = Command::new("git")
            .args(["init", "--bare", "-q"])
            .arg(bare)
            .status()
            .unwrap();
        assert!(status.success());
    }
    std::fs::write(
        board.join(".mdboard/mirror.toml"),
        format!(
            "[profiles.public]\nto = \"{}\"\nbranch = \"nightly\"\nsnapshot = true\nignore = \".mdboardignore\"\n",
            public.display()
        ),
    )
    .unwrap();
    std::fs::write(board.join(".mdboardignore"), ".mdboard\ntarget\n").unwrap();
    std::fs::write(board.join("VERSION"), "0.2023.0\n").unwrap();
    git(board, &["init", "-q", "-b", "nightly"]);
    git(board, &["config", "user.name", "Test"]);
    git(board, &["config", "user.email", "test@example.com"]);
    git(
        board,
        &["remote", "add", "origin", origin.to_str().unwrap()],
    );
    git(board, &["add", "-A"]);
    git(board, &["commit", "-qm", "init"]);

    let output = run(
        board,
        &[
            "--actor",
            "owner",
            "push",
            "--authorised-by",
            "owner",
            "--authorization",
            "test push",
        ],
    );
    assert!(!output.status.success(), "push unexpectedly succeeded");
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("first public push"),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let refs = Command::new("git")
        .args([
            "--git-dir",
            origin.to_str().unwrap(),
            "for-each-ref",
            "--format=%(refname)",
            "refs/heads",
        ])
        .output()
        .unwrap();
    assert!(
        String::from_utf8_lossy(&refs.stdout).trim().is_empty(),
        "the branch was pushed before the mirror preflight passed"
    );
}

#[test]
fn push_with_confirmation_publishes_and_writes_a_receipt() {
    let dir = copy_fixture();
    let remotes = TempDir::new().unwrap();
    let board = dir.path();
    let origin = remotes.path().join("origin.git");
    let public = remotes.path().join("public.git");
    for bare in [&origin, &public] {
        assert!(
            Command::new("git")
                .args(["init", "--bare", "-q"])
                .arg(bare)
                .status()
                .unwrap()
                .success()
        );
    }
    std::fs::write(
        board.join(".mdboard/mirror.toml"),
        format!(
            "[profiles.public]\nto = \"{}\"\nbranch = \"nightly\"\nsnapshot = true\nignore = \".mdboardignore\"\n",
            public.display()
        ),
    )
    .unwrap();
    std::fs::write(board.join(".mdboardignore"), ".mdboard\ntarget\n").unwrap();
    std::fs::write(board.join("VERSION"), "0.2023.0\n").unwrap();
    git(board, &["init", "-q", "-b", "nightly"]);
    git(board, &["config", "user.name", "Test"]);
    git(board, &["config", "user.email", "test@example.com"]);
    git(
        board,
        &["remote", "add", "origin", origin.to_str().unwrap()],
    );
    git(board, &["add", "-A"]);
    git(board, &["commit", "-qm", "init"]);

    let output = run(
        board,
        &[
            "--actor",
            "owner",
            "push",
            "--confirm-first-push",
            "--authorised-by",
            "owner",
            "--authorization",
            "publish",
        ],
    );
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let receipts = board.join(".mdboard/mirror/receipts");
    assert!(
        std::fs::read_dir(&receipts)
            .map(|entries| entries.count() > 0)
            .unwrap_or(false),
        "no mirror receipt was written"
    );
}
