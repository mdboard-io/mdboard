use std::io::Write;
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
                std::fs::create_dir_all(target.parent().unwrap()).unwrap();
                std::fs::copy(entry.path(), target).unwrap();
            }
        }
    }
    for entry in std::fs::read_dir(&fixture).unwrap().flatten() {
        let target = dir.path().join(entry.file_name());
        if entry.path().is_dir() {
            std::fs::create_dir_all(&target).unwrap();
            walk(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), target).unwrap();
        }
    }
    dir
}
fn run(board: &Path, args: &[&str]) -> Output {
    Command::new(binary())
        .current_dir(board)
        .args(args)
        .output()
        .expect("run")
}
fn ok(board: &Path, args: &[&str]) {
    let out = run(board, args);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn person_add_retire_and_preserve_comments() {
    let dir = copy_fixture();
    let actors = dir.path().join(".mdboard/actors.toml");
    std::fs::OpenOptions::new()
        .append(true)
        .open(&actors)
        .unwrap()
        .write_all(b"\n# keep me\n")
        .unwrap();
    ok(
        dir.path(),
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
    let text = std::fs::read_to_string(&actors).unwrap();
    assert!(text.contains("[actors.jane]"));
    assert!(text.contains("# keep me"));
    ok(
        dir.path(),
        &[
            "--actor",
            "owner",
            "actor-remove",
            "jane",
            "--retire",
            "--authorised-by",
            "owner",
            "--authorization",
            "Retire",
        ],
    );
    assert!(
        std::fs::read_to_string(&actors)
            .unwrap()
            .contains("retired = true")
    );
    let out = run(
        dir.path(),
        &["--actor", "jane", "new", "--kind", "proposal", "blocked"],
    );
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("retired"));

    ok(
        dir.path(),
        &[
            "--actor",
            "owner",
            "person",
            "unretire",
            "jane",
            "--authorised-by",
            "owner",
            "--authorization",
            "Unretire Jane",
        ],
    );
    assert!(
        std::fs::read_to_string(&actors)
            .unwrap()
            .contains("retired = false")
    );
}

#[test]
fn person_git_refuses_an_invalid_registry_and_restores_the_file() {
    let dir = copy_fixture();
    let actors = dir.path().join(".mdboard/actors.toml");
    let before = std::fs::read(&actors).unwrap();

    let invalid = run(
        dir.path(),
        &[
            "--actor",
            "owner",
            "person",
            "git",
            "member",
            "--name",
            "Member",
            "--email",
            "not-an-email",
        ],
    );
    assert!(!invalid.status.success());
    assert_eq!(std::fs::read(&actors).unwrap(), before);
    ok(dir.path(), &["--actor", "owner", "status"]);

    let duplicate = run(
        dir.path(),
        &[
            "--actor",
            "owner",
            "person",
            "git",
            "member",
            "--name",
            "Member",
            "--email",
            "owner@example.com",
        ],
    );
    assert!(!duplicate.status.success());
    assert_eq!(std::fs::read(&actors).unwrap(), before);
    ok(dir.path(), &["--actor", "owner", "status"]);
}

#[test]
fn person_git_stores_a_valid_identity() {
    let dir = copy_fixture();
    ok(
        dir.path(),
        &[
            "--actor",
            "owner",
            "person",
            "git",
            "member",
            "--name",
            "Product member",
            "--email",
            "member@example.com",
        ],
    );
    let text = std::fs::read_to_string(dir.path().join(".mdboard/actors.toml")).unwrap();
    let value: toml::Value = toml::from_str(&text).unwrap();
    assert_eq!(
        value["actors"]["member"]["git_emails"][0].as_str(),
        Some("member@example.com")
    );
    ok(dir.path(), &["--actor", "owner", "status"]);
}

#[test]
fn person_add_refuses_an_agent_as_guardian() {
    let dir = copy_fixture();
    let actors = dir.path().join(".mdboard/actors.toml");
    let config = dir.path().join("mdboard.toml");
    let actors_before = std::fs::read(&actors).unwrap();
    let config_before = std::fs::read(&config).unwrap();

    for flag in ["--guardian", "--co-guardian"] {
        let out = run(
            dir.path(),
            &[
                "--actor",
                "owner",
                "person",
                "add",
                "bot",
                "--display-name",
                "Bot",
                "--kind",
                "agent",
                "--email",
                "bot@example.com",
                flag,
            ],
        );
        assert!(!out.status.success(), "{flag} accepted an agent guardian");
        assert_eq!(std::fs::read(&actors).unwrap(), actors_before);
        assert_eq!(std::fs::read(&config).unwrap(), config_before);
    }
}

#[test]
fn person_add_accepts_a_human_guardian() {
    let dir = copy_fixture();
    ok(
        dir.path(),
        &[
            "--actor",
            "owner",
            "person",
            "add",
            "gina",
            "--display-name",
            "Gina",
            "--role",
            "maintainer",
            "--kind",
            "human",
            "--email",
            "gina@example.com",
            "--guardian",
        ],
    );
    let config = std::fs::read_to_string(dir.path().join("mdboard.toml")).unwrap();
    let value: toml::Value = toml::from_str(&config).unwrap();
    assert_eq!(
        value["guardian"]["email"].as_str(),
        Some("gina@example.com")
    );
}
