use std::path::Path;
use std::process::Command;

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

fn card(id: &str, kind: &str, state: &str, visibility: &str, parent: &str, extra: &str) -> String {
    format!(
        "---\nid: '{id}'\nkind: {kind}\nstate: {state}\ntitle: 'Title {id}'\nvisibility: {visibility}\nupdated_at: 2026-01-01T00:00:00Z\ncreator: agent\ninitiator: owner\nparent: {parent}\ndepends_on: []\ncode_commits: []\nno_code_reason: null\nchange_type: null\norigin_kind: null\nsource_review: null\n{extra}report: null\nblocked_from: null\nblocked_reason: null\narchived_at: null\narchived_by: null\narchive_reason: null\ncreated_at: 2026-01-01T00:00:00Z\n---\n\n## Body\n"
    )
}

#[test]
fn views_hide_public_children_of_private_batches_and_their_meetings() {
    let dir = copy_fixture();
    let board = dir.path();
    let estimate = "estimate:\n  tokens:\n    optimistic: 3000.0\n    realistic: 5000.0\n    pessimistic: 8000.0\n    weighted: 5166.666666666667\n  agent_hours:\n    optimistic: 0.2\n    realistic: 0.4\n    pessimistic: 0.8\n    weighted: 0.43333333333333335\n";
    std::fs::write(
        board.join(".mdboard/cards/0002.md"),
        card("#0002", "batch", "doing", "private", "null", estimate),
    )
    .unwrap();
    std::fs::write(
        board.join(".mdboard/cards/0002-01.md"),
        card(
            "#0002-01",
            "task",
            "working",
            "public",
            "'#0002'",
            "estimate: null\n",
        ),
    )
    .unwrap();
    std::fs::create_dir_all(board.join(".mdboard/meetings")).unwrap();
    std::fs::write(
        board.join(".mdboard/meetings/M0001-01.md"),
        "---\nid: M0001-01\nkind: handover-review\nstatus: pending\ntrigger: '#0002 entered handover'\ndue: null\nlinked_cards:\n- '#0002'\nquestions: []\ndecision: null\nattendees: []\ncreated_at: 2026-01-01T00:00:00Z\nupdated_at: 2026-01-01T00:00:00Z\n---\n\n## Context\n",
    )
    .unwrap();
    let output = Command::new(binary())
        .current_dir(board)
        .args(["render"])
        .output()
        .expect("render");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let board_md = std::fs::read_to_string(board.join("BOARD.md")).unwrap();
    assert!(!board_md.contains("#0002-01"), "{board_md}");
    assert!(!board_md.contains("M0001-01"), "{board_md}");
}
