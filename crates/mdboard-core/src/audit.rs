//! Module discovery for the auto-audit programme.

use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiscoveredModule {
    pub name: String,
    pub path: String,
    pub ecosystem: String,
    pub package: String,
}

/// Discover supported project modules below `root`.
pub fn discover(root: &Path) -> std::io::Result<Vec<DiscoveredModule>> {
    let mut modules = Vec::new();
    visit(root, root, &mut modules)?;
    modules.sort_by(|a, b| a.path.cmp(&b.path));

    // Shorten names by the longest common hyphen/underscore prefix.
    let names = modules.iter().map(|m| m.name.clone()).collect::<Vec<_>>();
    let common = common_prefix(&names);
    let mut seen = std::collections::BTreeMap::new();
    for module in &mut modules {
        if !common.is_empty() && module.name.starts_with(&common) {
            let trimmed = module.name[common.len()..]
                .trim_matches(['-', '_'])
                .to_owned();
            if !trimmed.is_empty() {
                module.name = trimmed;
            }
        }
        let count = seen.entry(module.name.clone()).or_insert(0usize);
        *count += 1;
        if *count > 1 {
            module.name = format!("{}-{}", module.name, count);
        }
    }
    Ok(modules)
}

fn visit(root: &Path, current: &Path, out: &mut Vec<DiscoveredModule>) -> std::io::Result<()> {
    let mut entries = std::fs::read_dir(current)?.collect::<Result<Vec<_>, _>>()?;
    entries.sort_by_key(|entry| entry.file_name());
    for entry in entries {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.starts_with('.')
            || matches!(
                name.as_ref(),
                "target" | "node_modules" | "build" | "dist" | "vendor"
            )
        {
            continue;
        }
        let path = entry.path();
        if path.is_dir() {
            visit(root, &path, out)?;
            continue;
        }
        let Some(module) = manifest(root, &path, &name) else {
            continue;
        };
        if !out.iter().any(|existing| existing.path == module.path) {
            out.push(module);
        }
    }
    Ok(())
}

fn manifest(root: &Path, path: &Path, name: &str) -> Option<DiscoveredModule> {
    let rel = path
        .parent()?
        .strip_prefix(root)
        .unwrap_or(Path::new("."))
        .to_string_lossy()
        .into_owned();
    let text = std::fs::read_to_string(path).ok()?;
    let (ecosystem, package) = match name {
        "Cargo.toml" => ("rust", toml_name(&text, "package")?),
        "package.json" => ("js", json_name(&text)?),
        "pyproject.toml" => ("python", toml_name(&text, "project")?),
        "go.mod" => (
            "go",
            text.lines().find_map(|line| {
                line.trim()
                    .strip_prefix("module ")
                    .map(str::trim)
                    .map(str::to_owned)
            })?,
        ),
        "pom.xml" => ("jvm", xml_value(&text, "artifactId")?),
        "build.gradle" => (
            "jvm",
            gradle_name(&text).or_else(|| {
                path.parent()
                    .and_then(Path::file_name)
                    .map(|name| name.to_string_lossy().into_owned())
            })?,
        ),
        "build.gradle.kts" => (
            "kotlin",
            gradle_name(&text).or_else(|| {
                (text.contains("kotlin") || text.contains("org.jetbrains.kotlin")).then(|| {
                    path.parent()
                        .and_then(Path::file_name)
                        .map(|name| name.to_string_lossy().into_owned())
                        .unwrap_or_else(|| "kotlin-module".to_owned())
                })
            })?,
        ),
        _ if name.ends_with(".csproj") => ("dotnet", name.trim_end_matches(".csproj").to_owned()),
        _ => return None,
    };
    let short = package
        .rsplit(['/', ':'])
        .next()
        .unwrap_or(&package)
        .to_owned();
    Some(DiscoveredModule {
        name: short,
        path: rel,
        ecosystem: ecosystem.to_owned(),
        package,
    })
}

fn gradle_name(text: &str) -> Option<String> {
    text.lines().find_map(|line| {
        line.split("rootProject.name")
            .nth(1)
            .and_then(|rest| rest.split('=').nth(1))
            .map(|value| value.trim().trim_matches(['"', '\'', ';']).to_owned())
    })
}

fn toml_name(text: &str, table: &str) -> Option<String> {
    let mut in_table = false;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_table = line == format!("[{table}]");
            continue;
        }
        if in_table && let Some(rest) = line.strip_prefix("name") {
            let value = rest.split('=').nth(1)?.trim();
            return Some(value.trim_matches(['"', '\'']).to_owned());
        }
    }
    None
}

fn json_name(text: &str) -> Option<String> {
    let value = text.split("\"name\"").nth(1)?.split(':').nth(1)?.trim();
    let end = value.find([',', '}'])?;
    Some(value[..end].trim().trim_matches('"').to_owned())
}

fn xml_value(text: &str, tag: &str) -> Option<String> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let value = text.split(&open).nth(1)?.split(&close).next()?.trim();
    Some(value.to_owned())
}

fn common_prefix(names: &[String]) -> String {
    let Some(first) = names.first() else {
        return String::new();
    };
    let mut end = first.len();
    for name in &names[1..] {
        end = end.min(name.len());
        while end > 0 && first[..end] != name[..end] {
            end -= 1;
        }
    }
    let mut cut = end;
    while cut > 0 && !matches!(first.as_bytes()[cut - 1], b'-' | b'_') {
        cut -= 1;
    }
    if cut == 0 {
        String::new()
    } else {
        first[..cut].to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn discovers_rust_and_js_modules() {
        let dir = tempfile::tempdir().unwrap();
        let rust = dir.path().join("crates/example-core");
        std::fs::create_dir_all(&rust).unwrap();
        std::fs::write(
            rust.join("Cargo.toml"),
            "[package]\nname = \"example-core\"\n",
        )
        .unwrap();
        let js = dir.path().join("web/example-ui");
        std::fs::create_dir_all(&js).unwrap();
        std::fs::write(js.join("package.json"), "{\"name\":\"example-ui\"}").unwrap();
        let modules = discover(dir.path()).unwrap();
        assert_eq!(modules.len(), 2);
        assert_eq!(modules[0].ecosystem, "rust");
        assert_eq!(modules[1].ecosystem, "js");
    }

    #[test]
    fn discovers_kotlin_gradle_modules() {
        let dir = tempfile::tempdir().unwrap();
        let module = dir.path().join("services/billing");
        std::fs::create_dir_all(&module).unwrap();
        std::fs::write(module.join("build.gradle.kts"), "plugins { kotlin }\n").unwrap();
        let modules = discover(dir.path()).unwrap();
        assert_eq!(modules.len(), 1);
        assert_eq!(modules[0].ecosystem, "kotlin");
        assert_eq!(modules[0].name, "billing");
    }

    #[test]
    fn ignores_build_trees() {
        let dir = tempfile::tempdir().unwrap();
        let ignored = dir.path().join("target/pkg");
        std::fs::create_dir_all(&ignored).unwrap();
        std::fs::write(
            ignored.join("Cargo.toml"),
            "[package]\nname = \"ignored\"\n",
        )
        .unwrap();
        assert!(discover(dir.path()).unwrap().is_empty());
    }
}
