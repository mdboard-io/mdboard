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

#[test]
fn compact_context_and_brief_carry_the_fields() {
    let board = copy_fixture();
    let context = run(board.path(), &["context", "--compact"]);
    assert!(context.status.success());
    let context = String::from_utf8(context.stdout).unwrap();
    for marker in [
        "- iteration:",
        "- roadmap:",
        "- governance:",
        "- ssh:",
        "- active:",
        "- working:",
        "- needs:",
    ] {
        assert!(context.contains(marker), "context compact misses {marker}");
    }

    let brief = run(board.path(), &["brief", "--compact"]);
    assert!(brief.status.success());
    let brief = String::from_utf8(brief.stdout).unwrap();
    for marker in [
        "- active:",
        "- working:",
        "- needs you:",
        "- roadmap:",
        "- governance:",
        "- ssh:",
    ] {
        assert!(brief.contains(marker), "brief compact misses {marker}");
    }

    let full_brief = run(board.path(), &["brief"]);
    assert!(full_brief.stdout.len() > brief.len());

    for args in [
        ["brief", "--compact", "--json"],
        ["context", "--compact", "--json"],
    ] {
        let output = run(board.path(), &args);
        assert!(!output.status.success(), "{args:?} must be rejected");
        assert!(
            String::from_utf8_lossy(&output.stderr).contains("--compact is text-only"),
            "{args:?} error: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
}
