//! Git state, path parsing and commit helpers for the 1.0 upstream iteration.
//!
//! Read-only helpers (`state`, `dirty_paths`, `staged_paths`, `head`) do not
//! mutate refs or objects; `git status` may refresh `.git/index` metadata.
//! `commit_all*` stages the whole working tree before committing. Callers that
//! already staged and validated a specific index must use `commit_staged*`.
//!
//! Requires Git 2.24 or newer (`switch`, `--end-of-options` and
//! NUL-delimited porcelain output).

use std::path::Path;
use std::process::Command;

use anyhow::{Context, Result, bail};
use serde::Serialize;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct GitState {
    pub branch: String,
    pub commit: String,
    pub dirty: bool,
}

/// Current branch, commit and dirty state.
pub fn state(root: &Path) -> Result<GitState> {
    Ok(GitState {
        branch: current_branch(root)?,
        commit: head(root)?,
        dirty: is_dirty(root)?,
    })
}

pub fn current_branch(root: &Path) -> Result<String> {
    let output = git_command(root)
        .args(["symbolic-ref", "--quiet", "HEAD"])
        .output()
        .context("cannot run git symbolic-ref")?;
    if !output.status.success() {
        let detail = String::from_utf8_lossy(&output.stderr).trim().to_owned();
        if detail.is_empty() {
            bail!("detached HEAD: check out the upstream branch");
        }
        bail!("cannot determine current branch: {detail}");
    }
    let full = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    let name = full
        .strip_prefix("refs/heads/")
        .ok_or_else(|| anyhow::anyhow!("HEAD resolves to `{full}`, which is not a local branch"))?;
    if name.is_empty() {
        bail!("HEAD resolves to an empty branch name");
    }
    Ok(name.to_owned())
}

pub fn branch_exists(root: &Path, branch: &str) -> Result<bool> {
    git_ok(
        root,
        &[
            "show-ref",
            "--verify",
            "--quiet",
            &format!("refs/heads/{branch}"),
        ],
    )
}

/// Create a local branch at the local branch `from` without switching.
///
/// The start point is a local branch name, resolved as `refs/heads/<from>` so a
/// same-named tag cannot shadow it or redirect the new branch.
pub fn create_branch(root: &Path, branch: &str, from: &str) -> Result<()> {
    for value in [branch, from] {
        if value.trim().is_empty() || value.starts_with('-') {
            bail!("invalid branch name or start point `{value}`");
        }
    }
    if !branch_exists(root, from)? {
        bail!("start point `{from}` is not an existing local branch");
    }
    // `--` keeps option-like names from being interpreted as git options.
    run(
        root,
        &["branch", "--", branch, &format!("refs/heads/{from}")],
    )?;
    Ok(())
}

pub fn branches(root: &Path) -> Result<Vec<String>> {
    let output = run(root, &["for-each-ref", "--format=%(refname)", "refs/heads"])?;
    Ok(output
        .lines()
        .map(str::trim)
        .filter_map(|line| line.strip_prefix("refs/heads/"))
        .filter(|line| !line.is_empty())
        .map(str::to_owned)
        .collect())
}

pub fn head(root: &Path) -> Result<String> {
    run(root, &["rev-parse", "HEAD"])
}

pub fn rev_parse(root: &Path, revision: &str) -> Result<String> {
    run(
        root,
        &["rev-parse", "--verify", "--end-of-options", revision],
    )
}

/// Name of the Git operation awaiting a concluding commit, if any.
pub fn operation_in_progress(root: &Path) -> Result<Option<&'static str>> {
    for (path, label) in [
        ("MERGE_HEAD", "merge"),
        ("CHERRY_PICK_HEAD", "cherry-pick"),
        ("REVERT_HEAD", "revert"),
        ("rebase-merge", "rebase"),
        ("rebase-apply", "rebase"),
    ] {
        if git_path(root, path)?.exists() {
            return Ok(Some(label));
        }
    }
    Ok(None)
}

pub fn is_clean(root: &Path) -> Result<bool> {
    if operation_in_progress(root)?.is_some() {
        return Ok(false);
    }
    Ok(run_bytes(
        root,
        &["status", "--porcelain", "-z", "--untracked-files=all"],
    )?
    .is_empty())
}

pub fn is_dirty(root: &Path) -> Result<bool> {
    Ok(!is_clean(root)?)
}

pub fn dirty_paths(root: &Path) -> Result<Vec<String>> {
    let output = run_bytes(
        root,
        &["status", "--porcelain", "-z", "--untracked-files=all"],
    )?;
    parse_status_z(&output)
}

pub fn switch(root: &Path, branch: &str) -> Result<()> {
    run(root, &["switch", "--", branch])?;
    Ok(())
}

pub fn switch_create(root: &Path, branch: &str) -> Result<()> {
    run(root, &["switch", "-c", branch])?;
    Ok(())
}

pub fn merge_ff_only(root: &Path, branch: &str) -> Result<()> {
    run(
        root,
        &[
            "-c",
            "commit.gpgsign=false",
            "merge",
            "--ff-only",
            "--",
            &format!("refs/heads/{branch}"),
        ],
    )?;
    Ok(())
}

pub fn tag(root: &Path, name: &str) -> Result<()> {
    run(root, &["-c", "tag.gpgSign=false", "tag", "--", name])?;
    Ok(())
}

pub fn tag_exists(root: &Path, name: &str) -> Result<bool> {
    git_ok(
        root,
        &[
            "show-ref",
            "--verify",
            "--quiet",
            &format!("refs/tags/{name}"),
        ],
    )
}

/// Merge a branch with `--no-ff`; abort on conflict and report the files.
pub fn merge_no_ff(root: &Path, branch: &str, message: &str) -> Result<()> {
    let merge_head = git_path(root, "MERGE_HEAD")?;
    let preexisting_merge = merge_head.exists();
    let before = head(root)?;
    let output = git_command(root)
        .args([
            "-c",
            "commit.gpgsign=false",
            "merge",
            "--no-ff",
            "--no-edit",
            "-m",
            message,
            "--",
            &format!("refs/heads/{branch}"),
        ])
        .output()
        .with_context(|| format!("cannot run git merge {branch}"))?;
    if !output.status.success() {
        let conflicts = unmerged_paths(root).unwrap_or_default().join(", ");
        let merging = merge_head.exists() && !preexisting_merge;
        let abort = if merging {
            git_command(root).args(["merge", "--abort"]).output()
        } else {
            Ok(std::process::Output {
                status: std::process::ExitStatus::default(),
                stdout: Vec::new(),
                stderr: Vec::new(),
            })
        };
        let abort_failed = abort
            .as_ref()
            .ok()
            .filter(|abort| !abort.status.success())
            .map(|abort| String::from_utf8_lossy(&abort.stderr).trim().to_owned());
        if conflicts.is_empty() {
            let suffix = abort_failed.as_deref().map_or(String::new(), |error| {
                format!("; merge --abort failed: {error}")
            });
            bail!(
                "git merge {branch} failed: {}{suffix}",
                String::from_utf8_lossy(&output.stderr).trim()
            );
        }
        if let Some(error) = abort_failed {
            bail!(
                "git merge {branch} conflicted in {}; merge --abort also failed: {error}",
                conflicts.replace('\n', ", ")
            );
        }
        let detail = String::from_utf8_lossy(&output.stderr).trim().to_owned();
        let detail = if detail.is_empty() {
            let stdout = String::from_utf8_lossy(&output.stdout).trim().to_owned();
            if stdout.is_empty() {
                "no diagnostic output".to_owned()
            } else {
                stdout
            }
        } else {
            detail
        };
        bail!(
            "git merge {branch} failed (conflicts: {}): {detail}",
            conflicts.replace('\n', ", ")
        );
    }
    if head(root)? == before {
        if git_ok(
            root,
            &[
                "merge-base",
                "--is-ancestor",
                "--",
                &format!("refs/heads/{branch}"),
                "HEAD",
            ],
        )? {
            return Ok(());
        }
        bail!("git merge {branch} succeeded without creating a merge commit");
    }
    Ok(())
}

/// Stage all changes in the working tree.
///
/// Refuses while the index has unmerged entries: `git add -A` would otherwise
/// resolve them by staging the conflict-marker text.
pub fn stage_all(root: &Path) -> Result<()> {
    let unmerged = unmerged_paths(root)?;
    if !unmerged.is_empty() {
        bail!(
            "cannot stage with unresolved conflicts: {}",
            unmerged.join(", ")
        );
    }
    run(root, &["add", "-A"])?;
    Ok(())
}

/// Paths currently staged for the next commit.
pub fn staged_paths(root: &Path) -> Result<Vec<String>> {
    let output = run_bytes(
        root,
        &["diff", "--cached", "--name-status", "-z", "--find-renames"],
    )?;
    parse_name_status_z(&output)
}

/// Stage everything and commit when there is a change.
pub fn commit_all(root: &Path, message: &str) -> Result<bool> {
    commit_all_as(root, message, None, None)
}

/// Stage everything and commit with an optional per-commit identity.
pub fn commit_all_as(
    root: &Path,
    message: &str,
    name: Option<&str>,
    email: Option<&str>,
) -> Result<bool> {
    commit_all_with_identities(root, message, Some((name, email)), Some((name, email)))
}

/// Stage everything and commit with distinct author and committer identities.
///
/// The author describes who made the semantic change; the committer describes
/// the process that wrote the commit. Each identity is `(name, email)` and may
/// be omitted to fall back to Git configuration.
pub fn commit_all_with_identities(
    root: &Path,
    message: &str,
    author: Option<(Option<&str>, Option<&str>)>,
    committer: Option<(Option<&str>, Option<&str>)>,
) -> Result<bool> {
    refuse_resumable_operation(root)?;
    ensure_no_conflicts(root)?;
    stage_all(root)?;
    commit_staged_with_identities(root, message, author, committer)
}

/// Commit only already-staged changes, without re-staging the working tree.
pub fn commit_staged_with_identities(
    root: &Path,
    message: &str,
    author: Option<(Option<&str>, Option<&str>)>,
    committer: Option<(Option<&str>, Option<&str>)>,
) -> Result<bool> {
    refuse_resumable_operation(root)?;
    ensure_no_conflicts(root)?;
    // Only merge, cherry-pick and revert are concluded by a commit. A rebase is
    // continued with `git rebase --continue`, so it must not create a commit here.
    let concluding = matches!(
        operation_in_progress(root)?,
        Some("merge" | "cherry-pick" | "revert")
    );
    if !concluding && git_ok(root, &["diff", "--cached", "--quiet"])? {
        return Ok(false);
    }
    let mut command = git_command(root);
    command.args(["-c", "commit.gpgsign=false", "commit"]);
    if concluding {
        command.arg("--allow-empty");
    }
    command.args(["-m", message]);
    if let Some((name, email)) = author {
        if let Some(name) = name {
            command.env("GIT_AUTHOR_NAME", name);
        }
        if let Some(email) = email {
            command.env("GIT_AUTHOR_EMAIL", email);
        }
    }
    if let Some((name, email)) = committer {
        if let Some(name) = name {
            command.env("GIT_COMMITTER_NAME", name);
        }
        if let Some(email) = email {
            command.env("GIT_COMMITTER_EMAIL", email);
        }
    }
    let output = command.output()?;
    if !output.status.success() {
        bail!(
            "git commit failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    Ok(true)
}

/// Refuse to create a commit inside a rebase or `git am`.
///
/// Both operations replay history: a commit made here would replace the commit
/// being replayed and leave the operation unable to continue.
fn refuse_resumable_operation(root: &Path) -> Result<()> {
    if git_path(root, "rebase-merge")?.exists() {
        bail!(
            "cannot commit during a rebase; resolve the conflict and run `git rebase --continue`"
        );
    }
    if git_path(root, "rebase-apply")?.exists() {
        if git_path(root, "rebase-apply/applying")?.exists() {
            bail!(
                "cannot commit during `git am`; resolve the conflict and run `git am --continue`"
            );
        }
        bail!(
            "cannot commit during a rebase; resolve the conflict and run `git rebase --continue`"
        );
    }
    Ok(())
}

/// Refuse to commit while the index still contains unresolved conflicts.
fn ensure_no_conflicts(root: &Path) -> Result<()> {
    let paths = unmerged_paths(root)?;
    if !paths.is_empty() {
        bail!(
            "cannot commit with unresolved conflicts: {}",
            paths.join(", ")
        );
    }
    Ok(())
}

/// Unmerged index paths, read NUL-delimited so no path (including a
/// whitespace-only one) can be lost to line trimming.
fn unmerged_paths(root: &Path) -> Result<Vec<String>> {
    let output = run_bytes(root, &["diff", "--name-only", "-z", "--diff-filter=U"])?;
    let mut paths = output
        .split(|byte| *byte == 0)
        .filter(|entry| !entry.is_empty())
        .map(|entry| {
            String::from_utf8(entry.to_vec()).context("non-UTF8 unmerged path in git output")
        })
        .collect::<Result<Vec<_>>>()?;
    paths.sort();
    paths.dedup();
    Ok(paths)
}

fn run_bytes(root: &Path, args: &[&str]) -> Result<Vec<u8>> {
    let output = Command::new("git")
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .env_remove("GIT_OBJECT_DIRECTORY")
        .args(args)
        .current_dir(root)
        .output()
        .with_context(|| format!("cannot run git {}", args.join(" ")))?;
    if !output.status.success() {
        bail!(
            "git {} failed: {}",
            args.join(" "),
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    Ok(output.stdout)
}

fn parse_status_z(output: &[u8]) -> Result<Vec<String>> {
    let mut paths = Vec::new();
    let mut entries = output
        .split(|byte| *byte == 0)
        .filter(|entry| !entry.is_empty());
    while let Some(entry) = entries.next() {
        if entry.len() < 4 {
            continue;
        }
        paths.push(String::from_utf8(entry[3..].to_vec()).context("non-UTF8 path in git status")?);
        // Porcelain v1 emits renames/copies in either the index (entry[0]) or
        // the worktree (entry[1]) column; both carry a NUL-terminated source.
        let renamed = matches!(entry[0], b'R' | b'C') || matches!(entry[1], b'R' | b'C');
        if renamed && let Some(source) = entries.next() {
            paths.push(String::from_utf8(source.to_vec()).context("non-UTF8 rename source")?);
        }
    }
    Ok(paths)
}

fn parse_name_status_z(output: &[u8]) -> Result<Vec<String>> {
    let mut paths = Vec::new();
    let mut entries = output
        .split(|byte| *byte == 0)
        .filter(|entry| !entry.is_empty());
    while let Some(status) = entries.next() {
        let Some(path) = entries.next() else { break };
        paths.push(String::from_utf8(path.to_vec()).context("non-UTF8 path in git diff")?);
        if (status.starts_with(b"R") || status.starts_with(b"C"))
            && let Some(source) = entries.next()
        {
            paths.push(
                String::from_utf8(source.to_vec()).context("non-UTF8 rename source in git diff")?,
            );
        }
    }
    Ok(paths)
}

fn git_path(root: &Path, name: &str) -> Result<std::path::PathBuf> {
    let output = git_command(root)
        .args(["rev-parse", "--git-path", name])
        .output()
        .context("cannot resolve git path")?;
    if !output.status.success() {
        bail!(
            "git rev-parse --git-path {name} failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    let path = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    Ok(root.join(path))
}

fn git_command(root: &Path) -> Command {
    let mut command = Command::new("git");
    command
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .env_remove("GIT_OBJECT_DIRECTORY")
        .current_dir(root);
    command
}

fn run(root: &Path, args: &[&str]) -> Result<String> {
    let output = Command::new("git")
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .env_remove("GIT_OBJECT_DIRECTORY")
        .args(args)
        .current_dir(root)
        .output()
        .with_context(|| format!("cannot run git {}", args.join(" ")))?;
    if !output.status.success() {
        bail!(
            "git {} failed: {}",
            args.join(" "),
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

fn git_ok(root: &Path, args: &[&str]) -> Result<bool> {
    let output = Command::new("git")
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .env_remove("GIT_OBJECT_DIRECTORY")
        .args(args)
        .current_dir(root)
        .output()
        .with_context(|| format!("cannot run git {}", args.join(" ")))?;
    match output.status.code() {
        Some(0) => Ok(true),
        Some(1) => Ok(false),
        _ => bail!(
            "git {} failed: {}",
            args.join(" "),
            String::from_utf8_lossy(&output.stderr).trim()
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::{commit_all_with_identities, parse_name_status_z, parse_status_z};
    use std::process::Command;

    #[test]
    fn commit_uses_distinct_author_and_committer() {
        let dir = tempfile::TempDir::new().unwrap();
        Command::new("git")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .args(["init", "-q"])
            .current_dir(dir.path())
            .status()
            .unwrap();
        std::fs::write(dir.path().join("work.txt"), "code\n").unwrap();
        commit_all_with_identities(
            dir.path(),
            "implement",
            Some((Some("Human Owner"), Some("owner@example.com"))),
            Some((Some("Coding Agent"), Some("agent@example.com"))),
        )
        .unwrap();
        let output = Command::new("git")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .args(["log", "-1", "--format=%an|%ae|%cn|%ce"])
            .current_dir(dir.path())
            .output()
            .unwrap();
        assert_eq!(
            String::from_utf8_lossy(&output.stdout).trim(),
            "Human Owner|owner@example.com|Coding Agent|agent@example.com"
        );
    }

    #[test]
    fn parses_nul_status_with_rename_source() {
        let input = b" M a.txt\0R  new.txt\0old.txt\0";
        let paths = parse_status_z(input).unwrap();
        assert_eq!(paths, vec!["a.txt", "new.txt", "old.txt"]);
    }

    #[test]
    fn parses_worktree_column_renames() {
        let paths = parse_status_z(b" R new.txt\0old.txt\0").unwrap();
        assert_eq!(paths, vec!["new.txt", "old.txt"]);
        let short = parse_status_z(b" R b\0a\0").unwrap();
        assert_eq!(short, vec!["b", "a"]);
    }

    #[test]
    fn parses_nul_name_status_with_rename_source() {
        let input = b"M\0a.txt\0R100\0old.txt\0new.txt\0";
        let paths = parse_name_status_z(input).unwrap();
        assert_eq!(paths, vec!["a.txt", "old.txt", "new.txt"]);
    }
}

#[cfg(test)]
mod state_tests {
    use super::*;

    fn repo() -> tempfile::TempDir {
        let dir = tempfile::TempDir::new().unwrap();
        let git = |args: &[&str]| {
            Command::new("git")
                .env("GIT_CONFIG_GLOBAL", "/dev/null")
                .env("GIT_CONFIG_NOSYSTEM", "1")
                .args(args)
                .current_dir(dir.path())
                .status()
                .unwrap();
        };
        git(&["init", "-q", "-b", "main"]);
        git(&["config", "user.name", "Test"]);
        git(&["config", "user.email", "test@example.com"]);
        std::fs::write(dir.path().join("a.txt"), "a\n").unwrap();
        git(&["add", "a.txt"]);
        git(&[
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.com",
            "commit",
            "-qm",
            "init",
        ]);
        dir
    }

    #[test]
    fn reports_branch_and_cleanliness() {
        let dir = repo();
        assert_eq!(current_branch(dir.path()).unwrap(), "main");
        assert_eq!(
            rev_parse(dir.path(), "HEAD").unwrap(),
            head(dir.path()).unwrap()
        );
        assert!(is_clean(dir.path()).unwrap());
        std::fs::write(dir.path().join("b.txt"), "b\n").unwrap();
        assert!(!is_clean(dir.path()).unwrap());
        assert!(
            dirty_paths(dir.path())
                .unwrap()
                .contains(&"b.txt".to_owned())
        );
    }

    #[test]
    fn creates_and_detects_tags() {
        let dir = repo();
        tag(dir.path(), "v0.1.0").unwrap();
        assert!(tag_exists(dir.path(), "v0.1.0").unwrap());
        assert!(!tag_exists(dir.path(), "v9.9.9").unwrap());
    }

    #[test]
    fn missing_tags_are_absent_but_broken_repositories_are_errors() {
        let dir = repo();
        assert!(!tag_exists(dir.path(), "v0.0.0").unwrap());
        let outside = tempfile::TempDir::new().unwrap();
        assert!(tag_exists(outside.path(), "v0.0.0").is_err());
    }

    #[test]
    fn create_branch_rejects_option_like_names() {
        let dir = repo();
        assert!(create_branch(dir.path(), "-D", "main").is_err());
        assert!(create_branch(dir.path(), "feature", "--help").is_err());
        create_branch(dir.path(), "feature", "main").unwrap();
        assert!(branch_exists(dir.path(), "feature").unwrap());
    }

    #[test]
    fn create_branch_uses_the_local_branch_not_a_shadowing_tag() {
        let dir = repo();
        let root = dir.path();
        std::fs::write(root.join("b.txt"), "b\n").unwrap();
        std::process::Command::new("git")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .args(["add", "b.txt"])
            .current_dir(root)
            .status()
            .unwrap();
        let commit = std::process::Command::new("git")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .args([
                "-c",
                "user.name=T",
                "-c",
                "user.email=t@e.com",
                "commit",
                "-qm",
                "b",
            ])
            .current_dir(root)
            .status()
            .unwrap();
        assert!(commit.success());
        // The tag points at the parent commit, so a tag shadow would be visible.
        let tag = std::process::Command::new("git")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .args(["tag", "main", "HEAD~1"])
            .current_dir(root)
            .status()
            .unwrap();
        assert!(tag.success());

        create_branch(root, "newbr", "main").unwrap();
        let branch_tip = rev_parse(root, "refs/heads/newbr").unwrap();
        assert_eq!(branch_tip, head(root).unwrap());
        assert_ne!(branch_tip, rev_parse(root, "refs/tags/main").unwrap());

        // A tag-only start point is refused instead of silently using the tag.
        let tag_only = std::process::Command::new("git")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .args(["tag", "tagstart"])
            .current_dir(root)
            .status()
            .unwrap();
        assert!(tag_only.success());
        assert!(create_branch(root, "stable", "tagstart").is_err());
        assert!(!branch_exists(root, "stable").unwrap());
    }

    #[test]
    fn a_same_named_tag_does_not_change_branch_identity() {
        let dir = repo();
        std::process::Command::new("git")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .args(["tag", "main"])
            .current_dir(dir.path())
            .status()
            .unwrap();
        assert_eq!(current_branch(dir.path()).unwrap(), "main");
        assert!(branches(dir.path()).unwrap().contains(&"main".to_owned()));
        // Merging the already-merged branch must stay a successful no-op.
        merge_no_ff(dir.path(), "main", "noop").unwrap();
    }
}

#[cfg(test)]
mod merge_tests {
    use super::*;

    fn git(dir: &Path, args: &[&str]) {
        let status = Command::new("git")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .args(args)
            .current_dir(dir)
            .status()
            .unwrap();
        assert!(status.success(), "git {args:?}");
    }

    #[test]
    fn conflict_merge_is_aborted_and_cleaned() {
        let dir = tempfile::TempDir::new().unwrap();
        git(dir.path(), &["init", "-q", "-b", "main"]);
        git(dir.path(), &["config", "user.name", "Test"]);
        git(dir.path(), &["config", "user.email", "test@example.com"]);
        std::fs::write(dir.path().join("f.txt"), "base\n").unwrap();
        git(dir.path(), &["add", "f.txt"]);
        git(
            dir.path(),
            &[
                "-c",
                "user.name=T",
                "-c",
                "user.email=t@example.com",
                "commit",
                "-qm",
                "base",
            ],
        );
        git(dir.path(), &["switch", "-qc", "feature"]);
        std::fs::write(dir.path().join("f.txt"), "feature\n").unwrap();
        git(dir.path(), &["commit", "-qam", "feature"]);
        git(dir.path(), &["switch", "-q", "main"]);
        std::fs::write(dir.path().join("f.txt"), "main\n").unwrap();
        git(dir.path(), &["commit", "-qam", "main"]);
        assert!(merge_no_ff(dir.path(), "feature", "merge feature").is_err());
        assert!(!dir.path().join(".git/MERGE_HEAD").exists());
    }
}

#[cfg(test)]
mod operation_state_tests {
    use super::*;
    use std::process::Command;

    fn repo() -> tempfile::TempDir {
        let dir = tempfile::TempDir::new().unwrap();
        git(dir.path(), &["init", "-q", "-b", "main"]);
        git(dir.path(), &["config", "user.name", "Test"]);
        git(dir.path(), &["config", "user.email", "test@example.com"]);
        std::fs::write(dir.path().join("a.txt"), "a\n").unwrap();
        git(dir.path(), &["add", "a.txt"]);
        git(
            dir.path(),
            &[
                "-c",
                "user.name=Test",
                "-c",
                "user.email=test@example.com",
                "commit",
                "-qm",
                "init",
            ],
        );
        dir
    }

    fn git(root: &Path, args: &[&str]) -> std::process::ExitStatus {
        Command::new("git")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .args(args)
            .current_dir(root)
            .status()
            .unwrap()
    }

    fn commit(root: &Path, message: &str) -> bool {
        git(
            root,
            &[
                "-c",
                "user.name=Test",
                "-c",
                "user.email=test@example.com",
                "commit",
                "-qam",
                message,
            ],
        )
        .success()
    }

    #[test]
    fn a_resolved_merge_is_concluded_even_when_the_index_matches_head() {
        let dir = repo();
        let root = dir.path();
        git(root, &["switch", "-q", "-c", "feature"]);
        std::fs::write(root.join("a.txt"), "feature\n").unwrap();
        assert!(commit(root, "feature"));
        git(root, &["switch", "-q", "main"]);
        std::fs::write(root.join("a.txt"), "main\n").unwrap();
        assert!(commit(root, "main"));
        assert!(!git(root, &["merge", "--no-ff", "feature"]).success());
        git(root, &["checkout", "--ours", "a.txt"]);
        git(root, &["add", "a.txt"]);
        assert!(!is_clean(root).unwrap());
        assert_eq!(operation_in_progress(root).unwrap(), Some("merge"));
        assert!(commit_all(root, "merge").unwrap());
        assert_eq!(operation_in_progress(root).unwrap(), None);
        let parents = run(root, &["rev-list", "--parents", "-n1", "HEAD"]).unwrap();
        assert_eq!(parents.split_whitespace().count(), 3, "{parents}");
    }

    #[test]
    fn commits_refuse_unresolved_conflicts() {
        let dir = repo();
        let root = dir.path();
        git(root, &["switch", "-q", "-c", "feature"]);
        std::fs::write(root.join("a.txt"), "feature\n").unwrap();
        assert!(commit(root, "feature"));
        git(root, &["switch", "-q", "main"]);
        std::fs::write(root.join("a.txt"), "main\n").unwrap();
        assert!(commit(root, "main"));
        assert!(!git(root, &["merge", "--no-ff", "feature"]).success());
        let error = commit_all(root, "must refuse").unwrap_err();
        assert!(
            error.to_string().contains("unresolved conflicts"),
            "{error}"
        );
        git(root, &["merge", "--abort"]);
    }

    #[test]
    fn stage_all_refuses_to_resolve_an_unmerged_index() {
        let dir = repo();
        let root = dir.path();
        git(root, &["switch", "-q", "-c", "feature"]);
        std::fs::write(root.join("a.txt"), "feature\n").unwrap();
        assert!(commit(root, "feature"));
        git(root, &["switch", "-q", "main"]);
        std::fs::write(root.join("a.txt"), "main\n").unwrap();
        assert!(commit(root, "main"));
        assert!(!git(root, &["merge", "--no-ff", "feature"]).success());
        let before = head(root).unwrap();
        let error = stage_all(root).unwrap_err();
        assert!(
            error.to_string().contains("unresolved conflicts"),
            "{error}"
        );
        assert!(error.to_string().contains("a.txt"), "{error}");
        assert_eq!(head(root).unwrap(), before);
        assert!(root.join(".git/MERGE_HEAD").exists());
        let working = std::fs::read_to_string(root.join("a.txt")).unwrap();
        assert!(working.contains("<<<<<<<"), "{working}");
    }

    #[test]
    fn the_stage_then_commit_path_refuses_conflicts() {
        let dir = repo();
        let root = dir.path();
        git(root, &["switch", "-q", "-c", "feature"]);
        std::fs::write(root.join("a.txt"), "feature\n").unwrap();
        assert!(commit(root, "feature"));
        git(root, &["switch", "-q", "main"]);
        std::fs::write(root.join("a.txt"), "main\n").unwrap();
        assert!(commit(root, "main"));
        assert!(!git(root, &["merge", "--no-ff", "feature"]).success());
        let before = head(root).unwrap();
        assert!(stage_all(root).is_err());
        let error = commit_staged_with_identities(root, "must refuse", None, None).unwrap_err();
        assert!(
            error.to_string().contains("unresolved conflicts"),
            "{error}"
        );
        assert_eq!(head(root).unwrap(), before);
        assert!(root.join(".git/MERGE_HEAD").exists());
    }

    #[test]
    fn a_rebase_is_not_concluded_by_a_commit() {
        let dir = repo();
        let root = dir.path();
        git(root, &["switch", "-q", "-c", "feature"]);
        std::fs::write(root.join("a.txt"), "feature\n").unwrap();
        assert!(commit(root, "feature"));
        git(root, &["switch", "-q", "main"]);
        std::fs::write(root.join("a.txt"), "main\n").unwrap();
        assert!(commit(root, "main"));
        assert!(!git(root, &["rebase", "feature"]).success());
        git(root, &["checkout", "--ours", "a.txt"]);
        git(root, &["add", "a.txt"]);
        assert_eq!(operation_in_progress(root).unwrap(), Some("rebase"));
        let error = commit_all(root, "must not conclude a rebase").unwrap_err();
        assert!(error.to_string().contains("rebase --continue"), "{error}");
        assert_eq!(operation_in_progress(root).unwrap(), Some("rebase"));
        git(root, &["rebase", "--abort"]);
    }

    #[test]
    fn a_whitespace_only_path_cannot_bypass_the_conflict_guard() {
        let dir = repo();
        let root = dir.path();
        let path = root.join(" ");
        std::fs::write(&path, "base\n").unwrap();
        git(root, &["add", " "]);
        assert!(commit(root, "base"));
        git(root, &["switch", "-q", "-c", "feature"]);
        std::fs::write(&path, "feature\n").unwrap();
        assert!(commit(root, "feature"));
        git(root, &["switch", "-q", "main"]);
        std::fs::write(&path, "main\n").unwrap();
        assert!(commit(root, "main"));
        assert!(!git(root, &["merge", "--no-ff", "feature"]).success());
        let before = head(root).unwrap();
        let error = commit_all(root, "must refuse").unwrap_err();
        assert!(
            error.to_string().contains("unresolved conflicts"),
            "{error}"
        );
        assert!(error.to_string().contains(" "), "{error}");
        assert_eq!(head(root).unwrap(), before);
        assert!(root.join(".git/MERGE_HEAD").exists());
        let working = std::fs::read_to_string(&path).unwrap();
        assert!(working.contains("<<<<<<<"), "{working}");
        git(root, &["merge", "--abort"]);
    }

    #[test]
    fn a_non_empty_rebase_resolution_is_refused() {
        let dir = repo();
        let root = dir.path();
        git(root, &["switch", "-q", "-c", "feature"]);
        std::fs::write(root.join("a.txt"), "feature\n").unwrap();
        assert!(commit(root, "feature"));
        git(root, &["switch", "-q", "main"]);
        std::fs::write(root.join("a.txt"), "main\n").unwrap();
        assert!(commit(root, "main"));
        assert!(!git(root, &["rebase", "feature"]).success());
        std::fs::write(root.join("a.txt"), "resolution\n").unwrap();
        git(root, &["add", "a.txt"]);
        let before = head(root).unwrap();
        let error = commit_all(root, "must not commit in a rebase").unwrap_err();
        assert!(error.to_string().contains("rebase --continue"), "{error}");
        assert_eq!(head(root).unwrap(), before);
        assert_eq!(operation_in_progress(root).unwrap(), Some("rebase"));
        git(root, &["rebase", "--abort"]);
    }

    #[test]
    fn a_staged_resolution_during_git_am_is_refused() {
        let dir = repo();
        let root = dir.path();
        git(root, &["switch", "-q", "-c", "feature"]);
        std::fs::write(root.join("a.txt"), "feature\n").unwrap();
        assert!(commit(root, "feature"));
        let patches = tempfile::TempDir::new().unwrap();
        git(
            root,
            &[
                "format-patch",
                "-q",
                "-1",
                "-o",
                patches.path().to_str().unwrap(),
            ],
        );
        git(root, &["switch", "-q", "main"]);
        std::fs::write(root.join("a.txt"), "main\n").unwrap();
        assert!(commit(root, "main"));
        let patch = std::fs::read_dir(patches.path())
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path();
        assert!(!git(root, &["am", patch.to_str().unwrap()]).success());
        std::fs::write(root.join("a.txt"), "resolution\n").unwrap();
        git(root, &["add", "a.txt"]);
        let before = head(root).unwrap();
        let error = commit_all(root, "must not commit in git am").unwrap_err();
        assert!(error.to_string().contains("git am --continue"), "{error}");
        assert_eq!(head(root).unwrap(), before);
        assert!(root.join(".git/rebase-apply").exists());
        git(root, &["am", "--abort"]);
    }

    #[test]
    fn a_resolved_cherry_pick_is_concluded() {
        let dir = repo();
        let root = dir.path();
        git(root, &["switch", "-q", "-c", "feature"]);
        std::fs::write(root.join("a.txt"), "feature\n").unwrap();
        assert!(commit(root, "feature"));
        let picked = rev_parse(root, "HEAD").unwrap();
        git(root, &["switch", "-q", "main"]);
        std::fs::write(root.join("a.txt"), "main\n").unwrap();
        assert!(commit(root, "main"));
        assert!(!git(root, &["cherry-pick", &picked]).success());
        git(root, &["checkout", "--ours", "a.txt"]);
        git(root, &["add", "a.txt"]);
        assert_eq!(operation_in_progress(root).unwrap(), Some("cherry-pick"));
        assert!(commit_all(root, "cherry-pick").unwrap());
        assert_eq!(operation_in_progress(root).unwrap(), None);
    }
}
