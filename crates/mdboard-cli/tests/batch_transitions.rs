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

#[test]
fn refine_ids_transitions_many_cards_in_one_invocation() {
    let dir = copy_fixture();
    let board = dir.path();
    std::fs::write(
        board.join(".mdboard/upstream.md"),
        "---\niteration: 1\nstatus: open\nbase: HEAD\nwriter: agent\nlease_expires: 2099-01-01T00:00:00Z\nstarted_at: 2026-01-01T00:00:00Z\n---\n",
    )
    .unwrap();
    git(board, &["init", "-q", "-b", "main"]);
    git(board, &["config", "user.name", "Test"]);
    git(board, &["config", "user.email", "test@example.com"]);
    git(board, &["add", "-A"]);
    git(board, &["commit", "-qm", "base"]);

    for index in 0..24 {
        let title = format!("Batch card {index}");
        let out = run(
            board,
            &[
                "--actor", "agent", "new", "--kind", "proposal", &title, "--body", "batch",
            ],
        );
        assert!(
            out.status.success(),
            "new failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    let out = run(
        board,
        &[
            "--actor",
            "agent",
            "refine",
            "--ids",
            "#0002-#0025",
            "--authorised-by",
            "owner",
            "--authorization",
            "batch refine",
        ],
    );
    assert!(
        out.status.success(),
        "stdout: {}\nstderr: {}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );

    let events = std::fs::read_dir(board.join(".mdboard/events"))
        .unwrap()
        .flatten()
        .filter(|entry| {
            std::fs::read_to_string(entry.path())
                .map(|text| text.contains("action: refine"))
                .unwrap_or(false)
        })
        .count();
    assert_eq!(events, 24, "expected one refine event per card");

    let board_md = std::fs::read_to_string(board.join("BOARD.md")).unwrap();
    for index in 2..=25 {
        assert!(
            board_md.contains(&format!("#{index:04}")),
            "missing #{index:04}"
        );
    }
}
