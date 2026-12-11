use std::path::Path;
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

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

fn run(board: &Path, args: &[&str], envs: &[(&str, &str)]) -> Output {
    let mut command = Command::new(binary());
    command
        .current_dir(board)
        .env("MDBOARD_OFFLINE", "1")
        .args(args);
    for (key, value) in envs {
        command.env(key, value);
    }
    command.output().expect("run mdboard")
}

#[cfg(unix)]
#[test]
fn the_daemon_is_scoped_to_one_board() {
    let first = copy_fixture();
    let second = copy_fixture();
    let config = std::fs::read_to_string(second.path().join("mdboard.toml"))
        .unwrap()
        .replace("name = \"Owner\"", "name = \"Owner B\"");
    std::fs::write(second.path().join("mdboard.toml"), config).unwrap();

    let socket = first.path().join("mdboard.sock");
    let mut child = Command::new(binary())
        .current_dir(first.path())
        .env("MDBOARD_OFFLINE", "1")
        .args(["serve", "--socket"])
        .arg(&socket)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("start daemon");
    let deadline = Instant::now() + Duration::from_secs(10);
    while !socket.exists() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(socket.exists(), "daemon did not create its socket");

    let socket = socket.to_str().unwrap();
    let stateless = run(first.path(), &["brief"], &[]);
    let daemon = run(first.path(), &["brief"], &[("MDBOARD_SOCKET", socket)]);
    assert!(daemon.status.success());
    assert_eq!(stateless.stdout, daemon.stdout);

    // A client for another project must fall back to its own board, never the
    // daemon's board.
    let other = run(second.path(), &["brief"], &[]);
    let cross = run(second.path(), &["brief"], &[("MDBOARD_SOCKET", socket)]);
    assert!(cross.status.success());
    assert_eq!(cross.stdout, other.stdout);
    assert!(String::from_utf8_lossy(&cross.stdout).contains("Owner B"));

    // A config change must be visible without restarting the daemon.
    let config = std::fs::read_to_string(first.path().join("mdboard.toml"))
        .unwrap()
        .replace("name = \"Owner\"", "name = \"Owner Z\"");
    std::fs::write(first.path().join("mdboard.toml"), config).unwrap();
    let reloaded = run(first.path(), &["brief"], &[("MDBOARD_SOCKET", socket)]);
    assert!(reloaded.status.success());
    assert!(
        String::from_utf8_lossy(&reloaded.stdout).contains("Owner Z"),
        "daemon did not reload after a config change"
    );

    // A second daemon must not steal the live socket.
    let second_daemon = run(second.path(), &["serve", "--socket", socket], &[]);
    assert!(!second_daemon.status.success());
    assert!(
        String::from_utf8_lossy(&second_daemon.stderr).contains("already listening"),
        "{}",
        String::from_utf8_lossy(&second_daemon.stderr)
    );

    // No daemon: the stateless path still works.
    let fallback = run(
        first.path(),
        &["brief"],
        &[("MDBOARD_SOCKET", "/nonexistent/mdboard.sock")],
    );
    assert!(fallback.status.success());

    let _ = child.kill();
    let _ = child.wait();
}
