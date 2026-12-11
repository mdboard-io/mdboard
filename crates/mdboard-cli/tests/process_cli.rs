use std::io::Write;
use std::path::Path;
use std::process::{Command, Output};

use tempfile::TempDir;

fn binary() -> &'static str {
    env!("CARGO_BIN_EXE_mdboard")
}

fn run(board: &Path, args: &[&str]) -> Output {
    Command::new(binary())
        .current_dir(board)
        .args(args)
        .output()
        .expect("run mdboard")
}

fn ok(board: &Path, args: &[&str]) -> Output {
    let output = run(board, args);
    assert!(
        output.status.success(),
        "command failed: {args:?}\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    output
}

fn fail(board: &Path, args: &[&str]) -> Output {
    let output = run(board, args);
    assert!(
        !output.status.success(),
        "command unexpectedly succeeded: {args:?}"
    );
    output
}

fn git(board: &Path, args: &[&str]) {
    let output = Command::new("git")
        .current_dir(board)
        .args(args)
        .output()
        .expect("run git");
    assert!(
        output.status.success(),
        "git failed: {args:?}\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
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
    std::fs::OpenOptions::new()
        .append(true)
        .open(board.join("mdboard.toml"))
        .unwrap()
        .write_all(b"\n[quality_gate]\nenabled = false\n")
        .unwrap();
    git(board, &["add", "-A"]);
    git(
        board,
        &[
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.com",
            "commit",
            "-m",
            "init",
        ],
    );
    ok(
        board,
        &["--actor", "agent", "upstream", "start", "--base", "HEAD"],
    );
}

fn to_breakdown(board: &Path) {
    ok(
        board,
        &[
            "--actor",
            "agent",
            "refine",
            "#0001",
            "--authorised-by",
            "owner",
            "--authorization",
            "refine",
        ],
    );
    ok(
        board,
        &[
            "--actor",
            "agent",
            "pitch",
            "#0001",
            "--authorised-by",
            "owner",
            "--authorization",
            "pitch",
        ],
    );
    ok(
        board,
        &[
            "--actor",
            "agent",
            "accept",
            "#0001",
            "--authorised-by",
            "owner",
            "--authorization",
            "accept",
        ],
    );
    ok(
        board,
        &[
            "--actor",
            "agent",
            "estimate",
            "#0001",
            "--tokens-optimistic",
            "1",
            "--tokens-realistic",
            "2",
            "--tokens-pessimistic",
            "3",
            "--agent-hours-optimistic",
            "1",
            "--agent-hours-realistic",
            "2",
            "--agent-hours-pessimistic",
            "3",
        ],
    );
    ok(
        board,
        &[
            "--actor",
            "agent",
            "roadmap",
            "#0001",
            "--authorised-by",
            "owner",
            "--authorization",
            "roadmap",
        ],
    );
    ok(
        board,
        &[
            "--actor",
            "agent",
            "breakdown",
            "#0001",
            "--authorised-by",
            "owner",
            "--authorization",
            "breakdown",
        ],
    );
    ok(
        board,
        &["--actor", "agent", "task", "new", "#0001", "Implement"],
    );
}

#[test]
fn new_board_reaches_completed_and_views_are_current() {
    let dir = TempDir::new().unwrap();
    let board = dir.path();
    init(board);
    to_breakdown(board);
    ok(
        board,
        &[
            "--actor",
            "agent",
            "start",
            "#0001",
            "--authorised-by",
            "owner",
            "--authorization",
            "start",
        ],
    );
    ok(board, &["--actor", "agent", "work", "#0001-01"]);
    let head = String::from_utf8(
        std::process::Command::new("git")
            .args(["-C", board.to_str().unwrap(), "rev-parse", "HEAD"])
            .output()
            .unwrap()
            .stdout,
    )
    .unwrap()
    .trim()
    .to_owned();
    ok(
        board,
        &[
            "--actor",
            "agent",
            "done",
            "#0001-01",
            "--commit",
            head.as_str(),
        ],
    );
    ok(board, &["--actor", "agent", "handover", "#0001"]);
    ok(
        board,
        &[
            "--actor",
            "owner",
            "review",
            "#0001",
            "--reviewer",
            "owner",
            "--authored-by",
            "owner",
            "--verdict",
            "accepted",
            "--force-owner-review",
            "--reason",
            "solo test review",
        ],
    );
    fail(board, &["--actor", "member", "complete", "#0001"]);
    ok(board, &["--actor", "owner", "complete", "#0001"]);
    ok(board, &["check"]);
    ok(board, &["render", "--check"]);

    let schema = ok(board, &["schema"]);
    let schema_text = String::from_utf8_lossy(&schema.stdout);
    assert!(schema_text.contains("\"schema\": 2"));
    let whoami = ok(board, &["whoami"]);
    assert!(String::from_utf8_lossy(&whoami.stdout).contains("agent"));

    let agents = std::fs::read_to_string(board.join("AGENTS.md")).unwrap();
    assert!(agents.contains("You are the **agent**"));
    assert!(!agents.contains("space new"));
    let card = std::fs::read_to_string(board.join(".mdboard/cards/0001.md")).unwrap();
    assert!(card.contains("state: completed"));
    assert!(board.join(".mdboard/reports/R0001.md").exists());
    assert!(board.join("BOARD.md").exists());
    assert!(board.join("ROADMAP.md").exists());
}

#[test]
fn start_is_refused_while_clarification_is_open() {
    let dir = TempDir::new().unwrap();
    let board = dir.path();
    init(board);
    to_breakdown(board);
    ok(
        board,
        &[
            "--actor",
            "agent",
            "meeting",
            "open",
            "breakdown-clarification",
            "--batch",
            "#0001",
            "--trigger",
            "questions",
        ],
    );
    ok(
        board,
        &[
            "--actor",
            "agent",
            "meeting",
            "question",
            "add",
            "M0001-01",
            "Question?",
        ],
    );
    let output = fail(
        board,
        &[
            "--actor",
            "agent",
            "start",
            "#0001",
            "--authorised-by",
            "owner",
            "--authorization",
            "start",
        ],
    );
    assert!(String::from_utf8_lossy(&output.stderr).contains("clarification"));
}

#[test]
fn card_actions_require_an_open_cycle() {
    let dir = TempDir::new().unwrap();
    let board = dir.path();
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
    let output = fail(
        board,
        &[
            "--actor",
            "agent",
            "new",
            "--kind",
            "proposal",
            "One",
            "--initiator",
            "owner",
        ],
    );
    assert!(String::from_utf8_lossy(&output.stderr).contains("no open upstream iteration"));
}

#[test]
fn context_json_exposes_schema_three_governance() {
    let dir = TempDir::new().unwrap();
    init(dir.path());
    let output = ok(dir.path(), &["context", "--json"]);
    let value: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(value["schema"], 3);
    assert_eq!(value["governance"]["max_seats"], 5);
    assert_eq!(value["governance"]["quorum_seats"], 3);
    assert_eq!(
        value["governance"]["guardian"]["email"],
        "owner@example.com"
    );
}

#[test]
fn guardian_and_stakeholder_commands_use_schema_three_config() {
    let dir = TempDir::new().unwrap();
    init(dir.path());
    let output = ok(dir.path(), &["guardian", "show"]);
    assert!(String::from_utf8_lossy(&output.stdout).contains("owner@example.com"));
    let output = ok(dir.path(), &["stakeholder", "list"]);
    assert!(String::from_utf8_lossy(&output.stdout).is_empty());
}

#[test]
fn standing_order_lifecycle_is_reflected_in_runbook_and_context() {
    let dir = TempDir::new().unwrap();
    init(dir.path());
    ok(
        dir.path(),
        &[
            "--actor",
            "agent",
            "order",
            "propose",
            "--title",
            "Minor bump",
            "--instruction",
            "Bump the minor version when the roadmap is complete.",
            "--project",
            "--authorised-by",
            "owner",
            "--authorization",
            "Add standing order",
        ],
    );
    ok(
        dir.path(),
        &[
            "--actor",
            "agent",
            "order",
            "add",
            "SO-0001",
            "--authorised-by",
            "owner",
            "--authorization",
            "Activate standing order",
        ],
    );
    let runbook = String::from_utf8_lossy(&ok(dir.path(), &["runbook"]).stdout).to_string();
    assert!(runbook.contains("Active standing orders"));
    assert!(runbook.contains("SO-0001"));
    let context = ok(dir.path(), &["context", "--json"]);
    let value: serde_json::Value = serde_json::from_slice(&context.stdout).unwrap();
    assert_eq!(value["standing_orders"]["active"], 1);
    ok(dir.path(), &["check"]);
}

#[test]
fn layout_guard_rejects_unknown_and_missing_entries_but_allows_site() {
    let dir = TempDir::new().unwrap();
    init(dir.path());
    ok(dir.path(), &["check"]);

    std::fs::create_dir_all(dir.path().join(".mdboard/topic")).unwrap();
    let output = fail(dir.path(), &["check"]);
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(text.contains("LAYOUT-001"));
    std::fs::remove_dir_all(dir.path().join(".mdboard/topic")).unwrap();

    std::fs::create_dir_all(dir.path().join(".mdboard/site")).unwrap();
    ok(dir.path(), &["check"]);

    std::fs::remove_dir_all(dir.path().join(".mdboard/cards")).unwrap();
    let output = fail(dir.path(), &["check"]);
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(text.contains("LAYOUT-002"));
}

#[test]
fn mirror_copies_a_clean_snapshot_and_excludes_mdboard() {
    let dir = TempDir::new().unwrap();
    init(dir.path());
    git(dir.path(), &["branch", "-m", "nightly"]);
    std::fs::write(dir.path().join("README.md"), "# Public\n").unwrap();
    let target = TempDir::new().unwrap();
    let bare = target.path().join("public.git");
    let status = Command::new("git")
        .args(["init", "-q", "--bare"])
        .arg(&bare)
        .status()
        .unwrap();
    assert!(status.success());
    std::fs::write(
        dir.path().join(".mdboard/mirror.toml"),
        format!(
            "[profiles.public]\nto = {:?}\nbranch = \"main\"\nignore = \".mdboardignore\"\n",
            bare.display().to_string()
        ),
    )
    .unwrap();
    git(dir.path(), &["add", "-A"]);
    git(
        dir.path(),
        &[
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.com",
            "commit",
            "-qm",
            "mirror setup",
        ],
    );
    ok(
        dir.path(),
        &[
            "--actor",
            "agent",
            "mirror",
            "--profile",
            "public",
            "--dry-run",
        ],
    );
    ok(
        dir.path(),
        &[
            "--actor",
            "agent",
            "mirror",
            "--profile",
            "public",
            "--push",
            "--confirm-first-push",
            "--authorised-by",
            "owner",
            "--authorization",
            "Test public mirror",
        ],
    );
    let verify = target.path().join("verify");
    let status = Command::new("git")
        .args(["clone", "-q", "-b", "main"])
        .arg(&bare)
        .arg(&verify)
        .status()
        .unwrap();
    assert!(status.success());
    assert!(verify.join("README.md").is_file());
    assert!(!verify.join(".mdboard").exists());
    assert!(!verify.join(".mdboardignore").exists());
}

#[test]
fn mirror_tag_without_snapshot_is_refused() {
    let dir = TempDir::new().unwrap();
    init(dir.path());
    git(dir.path(), &["branch", "-m", "nightly"]);
    std::fs::write(dir.path().join("README.md"), "# Public\n").unwrap();
    let target = TempDir::new().unwrap();
    let bare = target.path().join("public.git");
    let status = Command::new("git")
        .args(["init", "-q", "--bare"])
        .arg(&bare)
        .status()
        .unwrap();
    assert!(status.success());
    std::fs::write(
        dir.path().join(".mdboard/mirror.toml"),
        format!(
            "[profiles.public]\nto = {:?}\nbranch = \"main\"\nignore = \".mdboardignore\"\n",
            bare.display().to_string()
        ),
    )
    .unwrap();
    git(dir.path(), &["add", "-A"]);
    git(
        dir.path(),
        &[
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.com",
            "commit",
            "-qm",
            "mirror setup",
        ],
    );
    let output = Command::new(env!("CARGO_BIN_EXE_mdboard"))
        .arg("--root")
        .arg(dir.path())
        .args([
            "--actor",
            "agent",
            "mirror",
            "--profile",
            "public",
            "--push",
            "--confirm-first-push",
            "--tag",
            "v0.2023.0",
            "--authorised-by",
            "owner",
            "--authorization",
            "Test public mirror",
        ])
        .output()
        .unwrap();
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("snapshot"), "{stderr}");
    let tags = Command::new("git")
        .args(["ls-remote", "--tags"])
        .arg(&bare)
        .output()
        .unwrap();
    assert!(String::from_utf8_lossy(&tags.stdout).trim().is_empty());
}

#[test]
fn archive_and_unarchive_round_trip() {
    let dir = TempDir::new().unwrap();
    init(dir.path());
    ok(
        dir.path(),
        &[
            "--actor",
            "agent",
            "new",
            "--kind",
            "proposal",
            "Archive me",
        ],
    );
    ok(
        dir.path(),
        &[
            "--actor",
            "agent",
            "archive",
            "#0002",
            "--reason",
            "test card",
            "--authorised-by",
            "owner",
            "--authorization",
            "archive this test card",
        ],
    );
    let archived = String::from_utf8_lossy(&ok(dir.path(), &["archived"]).stdout).to_string();
    assert!(archived.contains("#0002"));
    ok(
        dir.path(),
        &[
            "--actor",
            "agent",
            "unarchive",
            "#0002",
            "--authorised-by",
            "owner",
            "--authorization",
            "restore this card",
        ],
    );
    let archived = String::from_utf8_lossy(&ok(dir.path(), &["archived"]).stdout).to_string();
    assert!(!archived.contains("#0002"));
}

#[test]
fn mirror_never_publishes_a_symlink_from_the_target() {
    let dir = TempDir::new().unwrap();
    init(dir.path());
    git(dir.path(), &["branch", "-m", "nightly"]);
    std::fs::write(dir.path().join("README.md"), "# Public\n").unwrap();
    let target = TempDir::new().unwrap();
    let bare = target.path().join("public.git");
    assert!(
        Command::new("git")
            .args(["init", "-q", "--bare"])
            .arg(&bare)
            .status()
            .unwrap()
            .success()
    );

    // Seed the public branch with a symlink and one regular preserved file.
    let outside = TempDir::new().unwrap();
    let secret = outside.path().join("secret.txt");
    std::fs::write(&secret, "TOP SECRET\n").unwrap();
    let seed = TempDir::new().unwrap();
    git(seed.path(), &["init", "-q", "-b", "main"]);
    git(
        seed.path(),
        &["remote", "add", "origin", bare.to_str().unwrap()],
    );
    std::os::unix::fs::symlink(&secret, seed.path().join("CNAME")).unwrap();
    std::fs::write(seed.path().join("keep.txt"), "keep\n").unwrap();
    git(seed.path(), &["add", "-A"]);
    git(
        seed.path(),
        &[
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.com",
            "commit",
            "-qm",
            "seed",
        ],
    );
    git(seed.path(), &["push", "-q", "origin", "main"]);

    std::fs::write(
        dir.path().join(".mdboard/mirror.toml"),
        format!(
            "[profiles.public]\nto = {:?}\nbranch = \"main\"\nignore = \".mdboardignore\"\nkeep_public = [\"CNAME\", \"keep.txt\"]\n",
            bare.display().to_string()
        ),
    )
    .unwrap();
    git(dir.path(), &["add", "-A"]);
    git(
        dir.path(),
        &[
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.com",
            "commit",
            "-qm",
            "mirror setup",
        ],
    );
    ok(
        dir.path(),
        &[
            "--actor",
            "agent",
            "mirror",
            "--profile",
            "public",
            "--push",
            "--confirm-first-push",
            "--allow-existing",
            "--authorised-by",
            "owner",
            "--authorization",
            "Test public mirror",
        ],
    );

    let verify = target.path().join("verify");
    assert!(
        Command::new("git")
            .args(["clone", "-q", "-b", "main"])
            .arg(&bare)
            .arg(&verify)
            .status()
            .unwrap()
            .success()
    );
    assert!(
        !verify.join("CNAME").exists(),
        "symlink was republished as a regular file"
    );
    assert_eq!(
        std::fs::read_to_string(verify.join("keep.txt")).unwrap(),
        "keep\n"
    );
}

#[test]
fn check_rejects_site_build_directories() {
    let dir = TempDir::new().unwrap();
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/minimal");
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
    copy(&fixture, dir.path());
    let build = dir.path().join(".mdboard/site.build-1-1");
    std::fs::create_dir_all(&build).unwrap();
    std::fs::write(build.join("board.html"), "<html></html>").unwrap();
    std::os::unix::fs::symlink("site.build-1-1", dir.path().join(".mdboard/site")).unwrap();
    let out = run(
        dir.path(),
        &["--root", dir.path().to_str().unwrap(), "check"],
    );
    assert!(!out.status.success(), "the removed site build was accepted");
    assert!(
        String::from_utf8_lossy(&out.stdout).contains("LAYOUT-001"),
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
}

#[test]
fn guardian_collisions_leave_the_config_byte_identical() {
    let dir = TempDir::new().unwrap();
    init(dir.path());
    let config = dir.path().join("mdboard.toml");
    ok(
        dir.path(),
        &[
            "--actor",
            "owner",
            "guardian",
            "co-add",
            "--name",
            "Co Guardian",
            "--email",
            "co@example.com",
        ],
    );
    let before = std::fs::read(&config).unwrap();

    for args in [
        vec![
            "--actor",
            "owner",
            "guardian",
            "co-add",
            "--name",
            "Dup",
            "--email",
            "owner@example.com",
        ],
        vec![
            "--actor",
            "owner",
            "guardian",
            "transfer",
            "--name",
            "Dup",
            "--email",
            "co@example.com",
        ],
    ] {
        let out = run(dir.path(), &args);
        assert!(!out.status.success(), "{args:?} unexpectedly succeeded");
        assert_eq!(std::fs::read(&config).unwrap(), before, "{args:?}");
        ok(dir.path(), &["--actor", "owner", "status"]);
        ok(
            dir.path(),
            &["--root", dir.path().to_str().unwrap(), "check"],
        );
    }
}

#[test]
fn mirror_secret_scan_detects_assignments_after_a_word() {
    let dir = TempDir::new().unwrap();
    init(dir.path());
    git(dir.path(), &["branch", "-m", "nightly"]);
    let assignment = ["export API", "_KEY=", "sk_live_0123456789abcdef"].concat();
    let password = ["let db_password = \"", "hunter2hunter2hunter2", "\""].concat();
    std::fs::write(
        dir.path().join("config.md"),
        format!("{assignment}\n{password}\n"),
    )
    .unwrap();
    let target = TempDir::new().unwrap();
    let bare = target.path().join("public.git");
    assert!(
        Command::new("git")
            .args(["init", "-q", "--bare"])
            .arg(&bare)
            .status()
            .unwrap()
            .success()
    );
    std::fs::write(
        dir.path().join(".mdboard/mirror.toml"),
        format!(
            "[profiles.public]\nto = {:?}\nbranch = \"main\"\nignore = \".mdboardignore\"\n",
            bare.display().to_string()
        ),
    )
    .unwrap();
    git(dir.path(), &["add", "-A"]);
    git(
        dir.path(),
        &[
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.com",
            "commit",
            "-qm",
            "mirror setup",
        ],
    );
    let out = run(
        dir.path(),
        &[
            "--actor",
            "agent",
            "mirror",
            "--profile",
            "public",
            "--push",
            "--confirm-first-push",
            "--authorised-by",
            "owner",
            "--authorization",
            "Test public mirror",
        ],
    );
    assert!(!out.status.success());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("secret finding"), "{stderr}");
}

#[test]
fn init_refuses_an_invalid_owner_email_before_writing() {
    let dir = TempDir::new().unwrap();
    let out = run(
        dir.path(),
        &[
            "init",
            ".",
            "--init-git",
            "--owner-email",
            "not-an-address",
            "--subscription",
            "test",
            "--eur-per-million-tokens",
            "0.21",
            "--no-prompt",
        ],
    );
    assert!(!out.status.success());
    assert!(!dir.path().join("mdboard.toml").exists());
}

#[test]
fn an_actor_cannot_change_the_guardian_address_away() {
    let dir = TempDir::new().unwrap();
    init(dir.path());
    let config = dir.path().join("mdboard.toml");
    let before = std::fs::read(&config).unwrap();
    let out = run(
        dir.path(),
        &[
            "--actor",
            "owner",
            "actor",
            "update",
            "owner",
            "--email",
            "other@example.com",
        ],
    );
    assert!(!out.status.success());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("guardian"), "{stderr}");
    assert_eq!(std::fs::read(&config).unwrap(), before);
}

#[test]
fn labels_can_be_added_queried_removed_and_backfilled() {
    let dir = TempDir::new().unwrap();
    init(dir.path());
    let add = run(
        dir.path(),
        &[
            "--actor",
            "agent",
            "label",
            "add",
            "#0001",
            "needs-design",
            "--instruction",
            "owner asked for this label",
        ],
    );
    assert!(
        add.status.success(),
        "{}",
        String::from_utf8_lossy(&add.stderr)
    );
    let show = run(dir.path(), &["--actor", "agent", "labels", "#0001"]);
    assert!(String::from_utf8_lossy(&show.stdout).contains("needs-design"));
    let query = run(
        dir.path(),
        &["--actor", "agent", "labels", "--label", "needs-design"],
    );
    assert!(String::from_utf8_lossy(&query.stdout).contains("#0001"));
    let remove = run(
        dir.path(),
        &[
            "--actor",
            "agent",
            "label",
            "remove",
            "#0001",
            "needs-design",
            "--instruction",
            "owner asked to remove it",
        ],
    );
    assert!(remove.status.success());
    let show = run(dir.path(), &["--actor", "agent", "labels", "#0001"]);
    assert!(!String::from_utf8_lossy(&show.stdout).contains("needs-design"));
    assert!(
        run(dir.path(), &["--actor", "agent", "label", "backfill"])
            .status
            .success()
    );
    assert!(
        run(dir.path(), &["--actor", "agent", "label", "backfill"])
            .status
            .success()
    );
}

#[test]
fn guardian_repair_recovers_an_orphaned_board() {
    let dir = TempDir::new().unwrap();
    init(dir.path());
    let config = std::fs::read_to_string(dir.path().join("mdboard.toml")).unwrap();
    let orphaned = config.replace(
        "email = \"owner@example.com\"",
        "email = \"orphan@example.com\"",
    );
    std::fs::write(dir.path().join("mdboard.toml"), orphaned).unwrap();
    let check = run(dir.path(), &["check"]);
    assert!(!check.status.success());
    assert!(
        String::from_utf8_lossy(&check.stdout).contains("GUARD-001"),
        "{}",
        String::from_utf8_lossy(&check.stdout)
    );
    let repair = run(
        dir.path(),
        &[
            "--actor",
            "agent",
            "guardian",
            "repair",
            "--email",
            "owner@example.com",
            "--reason",
            "restore the link",
            "--authorised-by",
            "owner",
            "--authorization",
            "repair the guardian",
        ],
    );
    assert!(
        repair.status.success(),
        "{}",
        String::from_utf8_lossy(&repair.stderr)
    );
    let repaired = std::fs::read_to_string(dir.path().join("mdboard.toml")).unwrap();
    assert!(repaired.contains("email = \"owner@example.com\""));
    assert!(run(dir.path(), &["check"]).status.success());
    let again = run(
        dir.path(),
        &[
            "--actor",
            "agent",
            "guardian",
            "repair",
            "--email",
            "owner@example.com",
            "--reason",
            "again",
            "--authorised-by",
            "owner",
            "--authorization",
            "repair",
        ],
    );
    assert!(!again.status.success(), "healthy board accepted a repair");
}

#[test]
fn version_pin_drift_is_reported_and_an_update_plan_applies() {
    let dir = TempDir::new().unwrap();
    init(dir.path());
    let config = std::fs::read_to_string(dir.path().join("mdboard.toml")).unwrap();
    let stale = config
        .lines()
        .map(|line| {
            if line.starts_with("mdboard = ") {
                "mdboard = \"0.1.0\"".to_owned()
            } else {
                line.to_owned()
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
        + "\n";
    std::fs::write(dir.path().join("mdboard.toml"), stale).unwrap();
    let check = run(dir.path(), &["check"]);
    assert!(!check.status.success());
    assert!(
        String::from_utf8_lossy(&check.stdout).contains("VERSION-001"),
        "{}",
        String::from_utf8_lossy(&check.stdout)
    );
    let target = env!("CARGO_PKG_VERSION");
    let plan = run(
        dir.path(),
        &[
            "--actor",
            "agent",
            "update-plan",
            "--to",
            target,
            "--authorised-by",
            "owner",
            "--authorization",
            "apply the planned update",
        ],
    );
    assert!(
        plan.status.success(),
        "{}",
        String::from_utf8_lossy(&plan.stderr)
    );
    let update = run(
        dir.path(),
        &["--actor", "agent", "update", "--accept-migration"],
    );
    assert!(
        update.status.success(),
        "{}",
        String::from_utf8_lossy(&update.stderr)
    );
    let config = std::fs::read_to_string(dir.path().join("mdboard.toml")).unwrap();
    assert!(
        config.contains(&format!("mdboard = \"{target}\"")),
        "{config}"
    );
    let plans = std::fs::read_dir(dir.path().join(".mdboard/updates"))
        .unwrap()
        .flatten()
        .map(|entry| std::fs::read_to_string(entry.path()).unwrap())
        .collect::<Vec<_>>();
    assert!(
        plans
            .iter()
            .any(|plan| plan.contains("status = \"applied\""))
    );
    assert!(run(dir.path(), &["check"]).status.success());
}

#[test]
fn agent_git_env_does_not_override_a_human_author() {
    let dir = TempDir::new().unwrap();
    init(dir.path());
    let actors_path = dir.path().join(".mdboard/actors.toml");
    let actors = std::fs::read_to_string(&actors_path).unwrap().replace(
        "[actors.owner]\n",
        "[actors.owner]\ngit_emails = [\"owner@example.com\"]\ngit_names = [\"Human Owner\"]\n",
    );
    std::fs::write(&actors_path, actors).unwrap();
    std::fs::write(dir.path().join("note.md"), "note\n").unwrap();
    let out = Command::new(binary())
        .current_dir(dir.path())
        .env("MDBOARD_AGENT_GIT_NAME", "Env Agent")
        .env("MDBOARD_AGENT_GIT_EMAIL", "env@example.com")
        .args([
            "--actor",
            "agent",
            "commit",
            "--identity",
            "human",
            "--as",
            "owner",
            "--authorised-by",
            "owner",
            "--authorization",
            "human commit",
            "-m",
            "human commit",
        ])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let log = Command::new("git")
        .current_dir(dir.path())
        .args(["log", "-1", "--format=%an <%ae>"])
        .output()
        .unwrap();
    let author = String::from_utf8_lossy(&log.stdout);
    assert!(!author.contains("Env Agent"), "{author}");
    assert!(!author.contains("env@example.com"), "{author}");
}

#[test]
fn update_plan_rejects_a_non_version_target() {
    let dir = TempDir::new().unwrap();
    init(dir.path());
    let out = run(
        dir.path(),
        &[
            "--actor",
            "agent",
            "update-plan",
            "--to",
            "banana",
            "--authorised-by",
            "owner",
            "--authorization",
            "try",
        ],
    );
    assert!(!out.status.success());
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("not a version"),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let plans = std::fs::read_dir(dir.path().join(".mdboard/updates"))
        .map(|entries| entries.flatten().count())
        .unwrap_or(0);
    assert_eq!(plans, 0, "a plan file was written for an invalid target");

    let config = std::fs::read_to_string(dir.path().join("mdboard.toml")).unwrap();
    let broken = config
        .lines()
        .map(|line| {
            if line.starts_with("mdboard = ") {
                "mdboard = \"banana\""
            } else {
                line
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
        + "\n";
    std::fs::write(dir.path().join("mdboard.toml"), broken).unwrap();
    let check = run(dir.path(), &["check"]);
    assert!(!check.status.success());
    assert!(String::from_utf8_lossy(&check.stdout).contains("VERSION-001"));
}

#[test]
fn metadata_writes_refuse_a_symlinked_mdboard_file() {
    let dir = TempDir::new().unwrap();
    init(dir.path());
    let outside = TempDir::new().unwrap();
    let target = outside.path().join("outside.txt");
    std::fs::write(&target, "untouched\n").unwrap();
    let metadata = dir.path().join("MDBOARD");
    std::fs::remove_file(&metadata).unwrap();
    std::os::unix::fs::symlink(&target, &metadata).unwrap();
    std::fs::write(dir.path().join("note.md"), "note\n").unwrap();
    let out = run(
        dir.path(),
        &["--actor", "agent", "commit", "-m", "symlink guard"],
    );
    assert!(!out.status.success(), "commit followed the MDBOARD symlink");
    assert_eq!(std::fs::read_to_string(&target).unwrap(), "untouched\n");
}

#[test]
fn init_with_an_actor_succeeds_in_an_empty_directory() {
    let dir = TempDir::new().unwrap();
    let out = run(
        dir.path(),
        &[
            "--actor",
            "agent",
            "init",
            ".",
            "--init-git",
            "--upstream",
            "main",
            "--subscription",
            "test",
            "--eur-per-million-tokens",
            "0.21",
            "--no-prompt",
        ],
    );
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(dir.path().join("mdboard.toml").is_file());
}
