use std::path::Path;
use std::process::Command;

fn binary() -> &'static str {
    env!("CARGO_BIN_EXE_mdboard")
}

fn run(args: &[&str]) -> std::process::Output {
    Command::new(binary())
        .args(args)
        .output()
        .expect("run mdboard")
}

#[test]
fn runbook_sections_are_selectable_and_exact() {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/minimal");
    let root = fixture.to_str().unwrap();
    let full = run(&["--root", root, "runbook"]);
    assert!(full.status.success());
    let full = String::from_utf8(full.stdout).unwrap();

    let listed = run(&["--root", root, "runbook", "--list-sections"]);
    assert!(listed.status.success());
    let listed = String::from_utf8(listed.stdout).unwrap();
    assert_eq!(listed.lines().count(), 23);
    assert!(listed.contains("batch-execution — Batch execution"));
    assert!(listed.contains("active-standing-orders — Active standing orders"));

    for line in listed.lines() {
        let (slug, _heading) = line.split_once(" — ").expect("slug — heading");
        let section = run(&["--root", root, "runbook", "--section", slug]);
        assert!(section.status.success(), "section {slug}");
        let text = String::from_utf8(section.stdout).unwrap();
        if slug == "active-standing-orders" && !full.contains("## Active standing orders") {
            assert!(text.is_empty(), "no orders means an empty dynamic section");
            continue;
        }
        assert!(
            full.contains(&text),
            "section {slug} is not an exact span of the full runbook"
        );
        assert!(
            text.starts_with("## "),
            "section {slug} starts at a heading"
        );
    }

    let unknown = run(&["--root", root, "runbook", "--section", "nope"]);
    assert!(!unknown.status.success());
    assert!(String::from_utf8_lossy(&unknown.stderr).contains("unknown section"));
}
