use std::path::{Path, PathBuf};
use std::process::Command;

fn copy(source: &Path, target: &Path) {
    std::fs::create_dir_all(target).unwrap();
    for entry in std::fs::read_dir(source).unwrap() {
        let entry = entry.unwrap();
        let destination = target.join(entry.file_name());
        if entry.path().is_dir() {
            copy(&entry.path(), &destination);
        } else {
            std::fs::copy(entry.path(), destination).unwrap();
        }
    }
}

fn board() -> tempfile::TempDir {
    let dir = tempfile::TempDir::new().unwrap();
    copy(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/minimal"),
        dir.path(),
    );
    Command::new("git")
        .args(["init", "-q", "-b", "main"])
        .current_dir(dir.path())
        .status()
        .unwrap();
    Command::new("git")
        .args(["config", "user.name", "T"])
        .current_dir(dir.path())
        .status()
        .unwrap();
    Command::new("git")
        .args(["config", "user.email", "t@example.com"])
        .current_dir(dir.path())
        .status()
        .unwrap();
    Command::new("git")
        .args(["add", "."])
        .current_dir(dir.path())
        .status()
        .unwrap();
    Command::new("git")
        .args(["commit", "-qm", "init"])
        .current_dir(dir.path())
        .status()
        .unwrap();
    dir
}

fn run(root: &Path, args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_mdboard"))
        .arg("--root")
        .arg(root)
        .arg("--actor")
        .arg("agent")
        .args(args)
        .output()
        .unwrap()
}

#[test]
fn installed_and_scaffolded_artefacts_keep_check_green() {
    let dir = board();
    let manifest = dir.path().join("plugins/mdboard/local/probe");
    std::fs::create_dir_all(&manifest).unwrap();
    std::fs::write(
        manifest.join("artefact.toml"),
        r#"schema = 1
id = "local/probe"
version = "0.1.0"
description = "probe"
tags = []
project_types = ["documentation"]
languages = []
frameworks = []
prompts = []
references = []
required_for_handover = false

[source]
type = "local"
path = "."

[[outputs]]
path = "docs/probe"
format = "latex"
"#,
    )
    .unwrap();
    let manifest_path = manifest.join("artefact.toml");
    let install = run(
        dir.path(),
        &["artefact", "install", manifest_path.to_str().unwrap()],
    );
    assert!(
        install.status.success(),
        "{}",
        String::from_utf8_lossy(&install.stderr)
    );
    assert!(
        dir.path()
            .join("plugins/mdboard/artefacts.lock.toml")
            .is_file()
    );
    let check = Command::new(env!("CARGO_BIN_EXE_mdboard"))
        .arg("--root")
        .arg(dir.path())
        .arg("check")
        .output()
        .unwrap();
    assert!(
        check.status.success(),
        "{}",
        String::from_utf8_lossy(&check.stderr)
    );
    let new = run(
        dir.path(),
        &[
            "artefact",
            "new",
            "local/research-paper",
            "--description",
            "test",
            "--output",
            "docs/x",
        ],
    );
    assert!(
        new.status.success(),
        "{}",
        String::from_utf8_lossy(&new.stderr)
    );
    let check = Command::new(env!("CARGO_BIN_EXE_mdboard"))
        .arg("--root")
        .arg(dir.path())
        .arg("check")
        .output()
        .unwrap();
    assert!(
        check.status.success(),
        "{}",
        String::from_utf8_lossy(&check.stderr)
    );
    let hierarchical = run(
        dir.path(),
        &[
            "artefact",
            "new",
            "io/mdboard/artefacts/research/technical/intern",
            "--description",
            "hierarchical",
            "--output",
            "docs/hier",
            "--format",
            "latex",
        ],
    );
    assert!(
        hierarchical.status.success(),
        "{}",
        String::from_utf8_lossy(&hierarchical.stderr)
    );
    let list = run(dir.path(), &["artefact", "list"]);
    assert!(list.status.success());
    let listed = String::from_utf8_lossy(&list.stdout);
    assert!(listed.contains("local/probe"), "{listed}");
    assert!(
        listed.contains("io/mdboard/artefacts/research/technical/intern"),
        "{listed}"
    );

    let status = run(dir.path(), &["artefact", "status"]);
    assert!(
        status.status.success(),
        "{}",
        String::from_utf8_lossy(&status.stderr)
    );

    std::fs::create_dir_all(manifest.join("assets")).unwrap();
    std::fs::write(manifest.join("assets/extra.txt"), "changed").unwrap();
    let stale = run(dir.path(), &["artefact", "status"]);
    assert!(!stale.status.success());

    let schema = run(dir.path(), &["artefact", "schema"]);
    assert!(schema.status.success());
    assert!(String::from_utf8_lossy(&schema.stdout).contains("provider/name"));
    let _ = PathBuf::new();
}
