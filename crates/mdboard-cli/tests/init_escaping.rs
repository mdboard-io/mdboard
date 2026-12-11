use std::path::Path;
use std::process::Command;

use tempfile::TempDir;

fn binary() -> &'static str {
    env!("CARGO_BIN_EXE_mdboard")
}

#[test]
fn subscription_is_escaped_exactly_once() {
    let dir = TempDir::new().unwrap();
    let output = Command::new(binary())
        .current_dir(dir.path())
        .args([
            "init",
            ".",
            "--init-git",
            "--subscription",
            "Pro\"Plan\\x",
            "--eur-per-million-tokens",
            "0.21",
            "--no-prompt",
        ])
        .output()
        .expect("run mdboard init");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let path = Path::new(dir.path()).join("mdboard.toml");
    let text = std::fs::read_to_string(&path).unwrap();
    let value: toml::Value = toml::from_str(&text).unwrap();
    assert_eq!(
        value["costs"]["subscription"].as_str(),
        Some("Pro\"Plan\\x"),
        "{text}"
    );
}

#[test]
fn control_characters_round_trip_through_toml() {
    let dir = TempDir::new().unwrap();
    let control = "A\u{1}B";
    let output = Command::new(binary())
        .current_dir(dir.path())
        .args([
            "init",
            ".",
            "--init-git",
            "--subscription",
            control,
            "--owner-name",
            control,
            "--owner-email",
            "owner\u{2}@example.com",
            "--agent-git-name",
            control,
            "--agent-git-email",
            "agent\u{3}@example.com",
            "--no-prompt",
        ])
        .output()
        .expect("run mdboard init");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );

    let config: toml::Value =
        toml::from_str(&std::fs::read_to_string(dir.path().join("mdboard.toml")).unwrap()).unwrap();
    assert_eq!(config["costs"]["subscription"].as_str(), Some(control));
    assert_eq!(config["guardian"]["name"].as_str(), Some(control));
    assert_eq!(
        config["guardian"]["email"].as_str(),
        Some("owner\u{2}@example.com")
    );

    let actors: toml::Value =
        toml::from_str(&std::fs::read_to_string(dir.path().join(".mdboard/actors.toml")).unwrap())
            .unwrap();
    assert_eq!(
        actors["actors"]["owner"]["display_name"].as_str(),
        Some(control)
    );
    assert_eq!(
        actors["actors"]["agent"]["git_emails"][0].as_str(),
        Some("agent\u{3}@example.com")
    );
}
