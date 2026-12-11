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

    // Shorten names by the longest common hyphen/underscore prefix. A single
    // module has no shared prefix, so its own qualifier must be preserved.
    let names = modules.iter().map(|m| m.name.clone()).collect::<Vec<_>>();
    let common = if names.len() > 1 {
        common_prefix(&names)
    } else {
        String::new()
    };
    let mut used = std::collections::BTreeSet::new();
    for module in &mut modules {
        if !common.is_empty() && module.name.starts_with(&common) {
            let trimmed = module.name[common.len()..]
                .trim_matches(['-', '_'])
                .to_owned();
            if !trimmed.is_empty() {
                module.name = trimmed;
            }
        }
        let base = module.name.clone();
        let mut candidate = base.clone();
        let mut suffix = 2;
        while !used.insert(candidate.clone()) {
            candidate = format!("{base}-{suffix}");
            suffix += 1;
        }
        module.name = candidate;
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
        let file_type = entry.file_type()?;
        if file_type.is_symlink() {
            continue;
        }
        if file_type.is_dir() {
            visit(root, &path, out)?;
            continue;
        }
        if !file_type.is_file()
            || !matches!(
                name.as_ref(),
                "Cargo.toml"
                    | "package.json"
                    | "pyproject.toml"
                    | "go.mod"
                    | "pom.xml"
                    | "build.gradle"
                    | "build.gradle.kts"
            ) && !name.ends_with(".csproj")
        {
            continue;
        }
        let Some(module) = manifest(root, &path, &name) else {
            continue;
        };
        // A directory may legitimately carry several manifests (for example a
        // Cargo workspace member with a package.json); dedupe per manifest.
        if !out.iter().any(|existing| {
            existing.path == module.path
                && existing.package == module.package
                && existing.ecosystem == module.ecosystem
        }) {
            out.push(module);
        }
    }
    Ok(())
}

fn manifest(root: &Path, path: &Path, name: &str) -> Option<DiscoveredModule> {
    let parent = path.parent()?.strip_prefix(root).unwrap_or(Path::new("."));
    let rel = if parent.as_os_str().is_empty() {
        ".".to_owned()
    } else {
        parent.to_string_lossy().into_owned()
    };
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
        "pom.xml" => ("jvm", xml_project_value(&text, "artifactId")?),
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
    let value: toml::Value = toml::from_str(text).ok()?;
    value.get(table)?.get("name")?.as_str().map(str::to_owned)
}

fn json_name(text: &str) -> Option<String> {
    let value: serde_json::Value = serde_json::from_str(text).ok()?;
    value.get("name")?.as_str().map(str::to_owned)
}

fn xml_project_value(text: &str, tag: &str) -> Option<String> {
    let without_parent = if let Some(start) = text.find("<parent>") {
        let end = text[start..].find("</parent>")? + start + "</parent>".len();
        format!("{}{}", &text[..start], &text[end..])
    } else {
        text.to_owned()
    };
    xml_value(&without_parent, tag)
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
    let first_bytes = first.as_bytes();
    let mut end = first_bytes.len();
    for name in &names[1..] {
        let name_bytes = name.as_bytes();
        end = end.min(name_bytes.len());
        while end > 0 && first_bytes[..end] != name_bytes[..end] {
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
    fn same_directory_same_package_in_two_ecosystems_yields_two_modules() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("Cargo.toml"),
            "[package]\nname = \"acme\"\n",
        )
        .unwrap();
        std::fs::write(dir.path().join("package.json"), "{\"name\":\"acme\"}").unwrap();
        let modules = discover(dir.path()).unwrap();
        assert_eq!(modules.len(), 2, "{modules:?}");
    }

    #[test]
    fn a_root_manifest_records_a_dot_path() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("Cargo.toml"),
            "[package]\nname = \"root-crate\"\n",
        )
        .unwrap();
        let modules = discover(dir.path()).unwrap();
        assert_eq!(modules.len(), 1);
        assert_eq!(modules[0].path, ".");
    }

    #[test]
    fn a_directory_with_two_manifests_yields_two_modules() {
        let dir = tempfile::tempdir().unwrap();
        let module = dir.path().join("crates/acme-core");
        std::fs::create_dir_all(&module).unwrap();
        std::fs::write(
            module.join("Cargo.toml"),
            "[package]\nname = \"acme-core\"\n",
        )
        .unwrap();
        std::fs::write(module.join("package.json"), "{\"name\":\"acme-core-ui\"}").unwrap();
        let modules = discover(dir.path()).unwrap();
        assert_eq!(modules.len(), 2, "{modules:?}");
        let ecosystems = modules
            .iter()
            .map(|module| module.ecosystem.as_str())
            .collect::<Vec<_>>();
        assert!(ecosystems.contains(&"rust"));
        assert!(ecosystems.contains(&"js"));
    }

    #[test]
    fn a_single_module_keeps_its_qualified_name() {
        let dir = tempfile::tempdir().unwrap();
        let module = dir.path().join("crates/acme-core");
        std::fs::create_dir_all(&module).unwrap();
        std::fs::write(
            module.join("Cargo.toml"),
            "[package]\nname = \"acme-core\"\n",
        )
        .unwrap();
        let modules = discover(dir.path()).unwrap();
        assert_eq!(modules.len(), 1);
        assert_eq!(modules[0].name, "acme-core");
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

#[cfg(test)]
mod prefix_tests {
    use super::common_prefix;

    #[test]
    fn non_ascii_prefixes_do_not_panic() {
        let value = common_prefix(&["ä-core".to_owned(), "ä-other".to_owned()]);
        assert_eq!(value, "ä-");
    }
}
