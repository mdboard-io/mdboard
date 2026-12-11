use std::path::Path;
use std::process::{Command, Output};
use tempfile::TempDir;

fn bin() -> &'static str {
    env!("CARGO_BIN_EXE_mdboard")
}
fn run(board: &Path, args: &[&str]) -> Output {
    Command::new(bin())
        .current_dir(board)
        .args(args)
        .output()
        .expect("run mdboard")
}
fn ok(board: &Path, args: &[&str]) -> Output {
    let out = run(board, args);
    assert!(
        out.status.success(),
        "{args:?}\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    out
}
fn git(board: &Path, args: &[&str]) {
    assert!(
        Command::new("git")
            .current_dir(board)
            .args(args)
            .status()
            .unwrap()
            .success()
    );
}
fn init(board: &Path) {
    ok(
        board,
        &[
            "init",
            ".",
            "--init-git",
            "--upstream",
            "main",
            "--subscription",
            "test",
            "--eur-per-million-tokens",
            "0.21",
        ],
    );
    git(board, &["config", "user.name", "Test"]);
    git(board, &["config", "user.email", "test@example.com"]);
    git(board, &["add", "-A"]);
    git(board, &["commit", "-qm", "init"]);
    ok(board, &["--actor", "agent", "upstream", "start"]);
    git(board, &["add", "-A"]);
    git(board, &["commit", "-qm", "open"]);
}
#[test]
fn blocks_agent_writes_on_nightly_and_allows_owner_switch() {
    let dir = TempDir::new().unwrap();
    let board = dir.path();
    init(board);
    git(board, &["switch", "-c", "nightly"]);
    let blocked = run(
        board,
        &["--actor", "agent", "new", "--kind", "proposal", "Nope"],
    );
    assert!(!blocked.status.success());
    assert!(String::from_utf8_lossy(&blocked.stderr).contains("implementation must run on `main`"));
    ok(board, &["--actor", "agent", "status"]);
    ok(
        board,
        &[
            "--actor",
            "agent",
            "branch",
            "switch",
            "--authorised-by",
            "owner",
            "--authorization",
            "switch",
        ],
    );
    let branch = Command::new("git")
        .current_dir(board)
        .args(["branch", "--show-current"])
        .output()
        .unwrap();
    assert_eq!(String::from_utf8_lossy(&branch.stdout).trim(), "main");
}

#[test]
fn a_delegated_agent_push_reaches_the_mirror_preflight_on_nightly() {
    let dir = TempDir::new().unwrap();
    let board = dir.path();
    init(board);
    git(board, &["switch", "-qc", "nightly"]);

    let delegated = run(
        board,
        &[
            "--actor",
            "agent",
            "push",
            "--profile",
            "public",
            "--confirm-first-push",
            "--authorised-by",
            "owner",
            "--authorization",
            "publish the nightly mirror",
        ],
    );
    let stderr = String::from_utf8_lossy(&delegated.stderr);
    assert!(
        !delegated.status.success(),
        "push must still need a mirror profile"
    );
    assert!(
        !stderr.contains("implementation must run on"),
        "the branch guard still refuses the delegated push: {stderr}"
    );
    assert!(
        stderr.contains("mirror") || stderr.contains("profile"),
        "push did not reach the mirror preflight: {stderr}"
    );

    let unauthorised = run(
        board,
        &[
            "--actor",
            "agent",
            "push",
            "--profile",
            "public",
            "--confirm-first-push",
        ],
    );
    assert!(!unauthorised.status.success());
    let stderr = String::from_utf8_lossy(&unauthorised.stderr);
    assert!(
        stderr.contains("authoris") || stderr.contains("owner") || stderr.contains("--auth"),
        "unauthorised push was not refused for authorisation: {stderr}"
    );
}

#[test]
fn a_named_authoriser_must_hold_maintainer_authority() {
    let dir = TempDir::new().unwrap();
    let board = dir.path();
    init(board);
    let out = run(
        board,
        &[
            "--actor",
            "owner",
            "push",
            "--profile",
            "public",
            "--confirm-first-push",
            "--authorised-by",
            "ghost",
            "--authorization",
            "publish",
        ],
    );
    assert!(!out.status.success());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("ghost"), "{stderr}");
    assert!(stderr.contains("maintainer or guardian"), "{stderr}");
}

#[test]
fn read_only_queries_are_not_blocked_on_nightly() {
    let dir = TempDir::new().unwrap();
    let board = dir.path();
    init(board);
    git(board, &["switch", "-qc", "nightly"]);
    ok(board, &["--actor", "agent", "rotation", "list"]);
    ok(board, &["--actor", "agent", "order", "list"]);
    ok(board, &["--actor", "agent", "stats"]);
    ok(board, &["--actor", "agent", "guardian", "co-list"]);
    ok(board, &["--actor", "agent", "meeting", "list"]);
    ok(board, &["--actor", "agent", "auto-audit", "status"]);
    ok(board, &["--actor", "agent", "decision", "list", "#0001"]);
}

#[test]
fn delegated_merge_and_release_record_the_authorising_human() {
    let dir = TempDir::new().unwrap();
    let board = dir.path();
    init(board);

    ok(
        board,
        &[
            "--actor",
            "agent",
            "upstream",
            "merge",
            "--authorised-by",
            "owner",
            "--authorization",
            "owner authorised the merge",
        ],
    );
    let merge_event = git_show_containing(board, "main", "action: upstream-merge");
    assert!(merge_event.contains("actor: agent"), "{merge_event}");
    assert!(
        merge_event.contains("authorised_by: owner"),
        "{merge_event}"
    );
    assert!(
        merge_event.contains("authorization: owner authorised the merge"),
        "{merge_event}"
    );

    ok(
        board,
        &[
            "--actor",
            "agent",
            "upstream",
            "release",
            "--authorised-by",
            "owner",
            "--authorization",
            "owner authorised the release",
        ],
    );
    let version = std::fs::read_to_string(board.join("VERSION")).unwrap();
    let tag = format!("v{}", version.trim());
    let notes = git_show(board, "stable", &format!(".mdboard/releases/{tag}.md"));
    assert!(
        notes.contains("- Owner: owner (executed by agent)"),
        "{notes}"
    );
    let release_event = git_show_containing(board, "stable", "action: upstream-release");
    assert!(
        release_event.contains("authorised_by: owner"),
        "{release_event}"
    );
    assert!(
        release_event.contains("authorization: owner authorised the release"),
        "{release_event}"
    );
}

fn git_show(board: &Path, rev: &str, path: &str) -> String {
    let output = Command::new("git")
        .current_dir(board)
        .args(["show", &format!("{rev}:{path}")])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn git_show_containing(board: &Path, rev: &str, needle: &str) -> String {
    let listing = Command::new("git")
        .current_dir(board)
        .args(["ls-tree", "-r", "--name-only", rev])
        .output()
        .unwrap();
    assert!(listing.status.success());
    for path in String::from_utf8_lossy(&listing.stdout).lines() {
        if !path.starts_with(".mdboard/events/") {
            continue;
        }
        if let Ok(output) = Command::new("git")
            .current_dir(board)
            .args(["show", &format!("{rev}:{path}")])
            .output()
            && output.status.success()
        {
            let text = String::from_utf8_lossy(&output.stdout);
            if text.contains(needle) {
                return text.into_owned();
            }
        }
    }
    panic!("no event containing {needle:?} on {rev}");
}

#[test]
fn upstream_close_refuses_from_a_sandbox_branch() {
    let dir = TempDir::new().unwrap();
    let board = dir.path();
    init(board);
    let version_before = std::fs::read_to_string(board.join("VERSION")).unwrap();
    git(board, &["switch", "-c", "sandbox/exp"]);
    let out = run(
        board,
        &[
            "--actor",
            "agent",
            "upstream",
            "close",
            "--authorised-by",
            "owner",
            "--authorization",
            "close from sandbox",
        ],
    );
    assert!(!out.status.success(), "close accepted a sandbox branch");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("must run on the upstream branch"),
        "{stderr}"
    );
    assert_eq!(
        std::fs::read_to_string(board.join("VERSION")).unwrap(),
        version_before
    );
}

#[test]
fn owner_renew_and_clear_keep_the_agent_as_writer() {
    let dir = TempDir::new().unwrap();
    let board = dir.path();
    init(board);
    ok(
        board,
        &["--actor", "owner", "upstream", "renew", "--hours", "1"],
    );
    let status = ok(board, &["upstream", "status"]);
    assert!(
        String::from_utf8_lossy(&status.stdout).contains("writer agent"),
        "{}",
        String::from_utf8_lossy(&status.stdout)
    );
    ok(board, &["--actor", "owner", "upstream", "clear"]);
    let status = ok(board, &["upstream", "status"]);
    assert!(
        String::from_utf8_lossy(&status.stdout).contains("writer agent"),
        "{}",
        String::from_utf8_lossy(&status.stdout)
    );
}
