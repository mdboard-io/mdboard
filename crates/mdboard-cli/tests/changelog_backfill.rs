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
        .args(args)
        .output()
        .expect("run mdboard")
}

const COMPLETED_CARD: &str = r##"---
id: "#0001"
kind: batch
state: completed
title: "Completed batch"
creator: owner
initiator: owner
created_at: 2026-10-24T10:00:00Z
updated_at: 2026-10-24T10:00:00Z
estimate:
  tokens:
    optimistic: 1.0
    realistic: 2.0
    pessimistic: 3.0
    weighted: 2.0
  agent_hours:
    optimistic: 1.0
    realistic: 2.0
    pessimistic: 3.0
    weighted: 2.0
report: "Done."
---

## Intent

A completed batch without a changelog directory.
"##;

#[test]
fn backfill_creates_a_missing_changelog_directory() {
    let dir = copy_fixture();
    std::fs::write(dir.path().join(".mdboard/cards/0001.md"), COMPLETED_CARD).unwrap();
    let changelog = dir.path().join("changelog");
    let _ = std::fs::remove_dir_all(&changelog);

    let dry = run(dir.path(), &["changelog", "backfill"]);
    assert!(
        dry.status.success(),
        "{}",
        String::from_utf8_lossy(&dry.stderr)
    );
    assert!(
        !changelog.exists(),
        "a dry run must not create the directory"
    );

    let apply = run(dir.path(), &["changelog", "backfill", "--apply"]);
    assert!(
        apply.status.success(),
        "{}",
        String::from_utf8_lossy(&apply.stderr)
    );
    let entry = changelog.join("R0001.md");
    assert!(entry.exists(), "backfill did not write the entry");
    let first = std::fs::read_to_string(&entry).unwrap();

    let again = run(dir.path(), &["changelog", "backfill", "--apply"]);
    assert!(again.status.success());
    assert_eq!(std::fs::read_to_string(&entry).unwrap(), first);
}

#[test]
fn changelog_show_filters_bracketed_release_headings() {
    let dir = copy_fixture();
    std::fs::write(
        dir.path().join("CHANGELOG.md"),
        "# Changelog\n\n## [Unreleased]\n\n- pending\n\n## [0.2024.0] - 2026-12-08\n\n- newest\n\n## [0.2022.0] - 2026-01-01\n\n- middle\n\n## [0.2021.0] - 2025-01-01\n\n- oldest\n",
    )
    .unwrap();

    let out = run(
        dir.path(),
        &[
            "changelog",
            "show",
            "--since",
            "0.2021.0",
            "--until",
            "0.2024.0",
        ],
    );
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("newest"), "{stdout}");
    assert!(stdout.contains("middle"), "{stdout}");
    assert!(stdout.contains("oldest"), "{stdout}");
    assert!(!stdout.contains("pending"), "{stdout}");

    let narrow = run(
        dir.path(),
        &[
            "changelog",
            "show",
            "--since",
            "0.2022.0",
            "--until",
            "0.2022.0",
        ],
    );
    assert!(
        narrow.status.success(),
        "{}",
        String::from_utf8_lossy(&narrow.stderr)
    );
    let stdout = String::from_utf8_lossy(&narrow.stdout);
    assert!(stdout.contains("middle"), "{stdout}");
    assert!(!stdout.contains("newest"), "{stdout}");
    assert!(!stdout.contains("oldest"), "{stdout}");
}

#[test]
fn changelog_check_flags_a_private_card_in_a_later_link() {
    let dir = copy_fixture();
    let board = dir.path();
    let card = board.join(".mdboard/cards/0001.md");
    let text = std::fs::read_to_string(&card).unwrap();
    std::fs::write(
        &card,
        text.replacen(
            "kind: proposal\n",
            "kind: proposal\nvisibility: private\n",
            1,
        ),
    )
    .unwrap();
    std::fs::create_dir_all(board.join("changelog")).unwrap();
    std::fs::write(board.join("changelog/R0000.md"), "# public\n").unwrap();
    std::fs::write(board.join("changelog/R0001.md"), "# private\n").unwrap();
    std::fs::write(
        board.join("CHANGELOG.md"),
        "# Changelog\n\n- [public](changelog/R0000.md) and [private](changelog/R0001.md)\n",
    )
    .unwrap();

    let out = run(board, &["changelog", "check"]);
    assert!(!out.status.success());
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("exposes private card #0001"),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn changelog_check_flags_a_missing_later_link() {
    let dir = copy_fixture();
    let board = dir.path();
    std::fs::create_dir_all(board.join("changelog")).unwrap();
    std::fs::write(board.join("changelog/R0000.md"), "# public\n").unwrap();
    std::fs::write(
        board.join("CHANGELOG.md"),
        "# Changelog\n\n- [public](changelog/R0000.md) and [gone](changelog/R9999.md)\n",
    )
    .unwrap();

    let out = run(board, &["changelog", "check"]);
    assert!(!out.status.success());
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("missing file `changelog/R9999.md`"),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn changelog_check_still_accepts_a_public_single_link() {
    let dir = copy_fixture();
    let board = dir.path();
    std::fs::create_dir_all(board.join("changelog")).unwrap();
    std::fs::write(board.join("changelog/R0000.md"), "# public\n").unwrap();
    std::fs::write(
        board.join("CHANGELOG.md"),
        "# Changelog\n\n- [public](changelog/R0000.md)\n",
    )
    .unwrap();

    let out = run(board, &["changelog", "check"]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
}
