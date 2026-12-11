use std::path::Path;
use std::process::Command;

use tempfile::TempDir;

fn binary() -> &'static str {
    env!("CARGO_BIN_EXE_mdboard")
}

fn copy_fixture() -> TempDir {
    let dir = TempDir::new().unwrap();
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/minimal");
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

fn run(board: &Path, args: &[&str]) -> std::process::Output {
    Command::new(binary())
        .current_dir(board)
        .env("MDBOARD_OFFLINE", "1")
        .args(args)
        .output()
        .expect("run mdboard")
}

fn event_lines(output: &str) -> Vec<&str> {
    output
        .lines()
        .filter(|line| line.starts_with("- "))
        .collect()
}

#[test]
fn history_limit_and_since_filter_the_tail() {
    let board = copy_fixture();
    let git = |args: &[&str]| {
        let status = Command::new("git")
            .current_dir(board.path())
            .args(args)
            .status()
            .expect("git");
        assert!(status.success(), "git {args:?}");
    };
    git(&["init", "-q"]);
    git(&["config", "user.name", "Test"]);
    git(&["config", "user.email", "test@example.com"]);
    git(&["checkout", "-q", "-b", "main"]);
    git(&["add", "-A"]);
    git(&["commit", "-qm", "init"]);
    let started = run(board.path(), &["--actor", "agent", "upstream", "start"]);
    assert!(
        started.status.success(),
        "{}",
        String::from_utf8_lossy(&started.stderr)
    );
    let created = run(
        board.path(),
        &[
            "--actor",
            "owner",
            "new",
            "--kind",
            "proposal",
            "History filter test",
            "--body",
            "x",
            "--json",
        ],
    );
    assert!(
        created.status.success(),
        "{}",
        String::from_utf8_lossy(&created.stderr)
    );
    let card: serde_json::Value = serde_json::from_slice(&created.stdout).unwrap();
    let id = card["id"].as_str().unwrap().to_owned();
    let refined = run(board.path(), &["--actor", "owner", "refine", &id]);
    assert!(
        refined.status.success(),
        "{}",
        String::from_utf8_lossy(&refined.stderr)
    );

    let full = run(board.path(), &["history", &id]);
    let full = String::from_utf8(full.stdout).unwrap();
    let lines = event_lines(&full);
    assert_eq!(lines.len(), 2);

    let limited = run(board.path(), &["history", &id, "-n", "1"]);
    let limited = String::from_utf8(limited.stdout).unwrap();
    assert_eq!(event_lines(&limited), vec![*lines.last().unwrap()]);

    let past = run(
        board.path(),
        &["history", &id, "--since", "2000-01-01T00:00:00Z"],
    );
    assert_eq!(
        event_lines(&String::from_utf8(past.stdout).unwrap()).len(),
        2
    );

    let future = run(
        board.path(),
        &["history", &id, "--since", "2100-01-01T00:00:00Z"],
    );
    assert!(event_lines(&String::from_utf8(future.stdout).unwrap()).is_empty());

    let zero = run(board.path(), &["history", &id, "-n", "0"]);
    assert!(event_lines(&String::from_utf8(zero.stdout).unwrap()).is_empty());

    let bad = run(board.path(), &["history", &id, "--since", "nope"]);
    assert!(!bad.status.success());
    assert!(String::from_utf8_lossy(&bad.stderr).contains("invalid --since"));
}
