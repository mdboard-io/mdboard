use std::path::Path;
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
    dir
}

fn run(root: &Path, args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_mdboard"))
        .arg("--root")
        .arg(root)
        .args(args)
        .output()
        .unwrap()
}

#[test]
fn owner_cannot_open_upstream() {
    let dir = board();
    let output = run(dir.path(), &["--actor", "owner", "upstream", "open"]);
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("agent writer"), "{stderr}");
    assert!(stderr.contains("--actor agent"), "{stderr}");
}

#[test]
fn invalid_role_writes_nothing() {
    let dir = board();
    let actors = dir.path().join(".mdboard/actors.toml");
    let before = std::fs::read(&actors).unwrap();
    let output = run(
        dir.path(),
        &["--actor", "owner", "role", "set", "owner", "owner"],
    );
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("valid roles"));
    assert_eq!(std::fs::read(&actors).unwrap(), before);
}
