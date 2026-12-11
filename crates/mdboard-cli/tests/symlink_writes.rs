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

#[cfg(unix)]
#[test]
fn render_refuses_a_symlinked_view() {
    let dir = copy_fixture();
    let board = dir.path();
    let outside = TempDir::new().unwrap();
    let target = outside.path().join("outside.md");
    std::fs::write(&target, "sentinel\n").unwrap();
    let link = board.join("BOARD.md");
    let _ = std::fs::remove_file(&link);
    std::os::unix::fs::symlink(&target, &link).unwrap();

    let out = run(board, &["render"]);
    assert!(!out.status.success());
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("symlink"),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(std::fs::read_to_string(&target).unwrap(), "sentinel\n");
    assert!(
        std::fs::symlink_metadata(&link)
            .unwrap()
            .file_type()
            .is_symlink()
    );

    std::fs::remove_file(&link).unwrap();
    let rendered = run(board, &["render"]);
    assert!(
        rendered.status.success(),
        "{}",
        String::from_utf8_lossy(&rendered.stderr)
    );
    let check = run(board, &["render", "--check"]);
    assert!(
        check.status.success(),
        "{}",
        String::from_utf8_lossy(&check.stderr)
    );
}

#[cfg(unix)]
#[test]
fn person_add_refuses_a_symlinked_actors_file() {
    let dir = copy_fixture();
    let board = dir.path();
    let outside = TempDir::new().unwrap();
    let target = outside.path().join("actors.toml");
    let original = std::fs::read_to_string(board.join(".mdboard/actors.toml")).unwrap();
    std::fs::write(&target, &original).unwrap();
    let link = board.join(".mdboard/actors.toml");
    std::fs::remove_file(&link).unwrap();
    std::os::unix::fs::symlink(&target, &link).unwrap();

    let out = run(
        board,
        &[
            "--actor",
            "owner",
            "person",
            "add",
            "jane",
            "--display-name",
            "Jane",
            "--role",
            "contributor",
            "--git-email",
            "jane@example.com",
            "--email",
            "jane@example.com",
            "--seats",
            "1",
            "--until",
            "2027-11-02",
            "--authorised-by",
            "owner",
            "--authorization",
            "Add Jane",
        ],
    );
    assert!(!out.status.success());
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("symlink"),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(std::fs::read_to_string(&target).unwrap(), original);
}
