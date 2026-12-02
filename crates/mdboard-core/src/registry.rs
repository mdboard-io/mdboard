//! Registry index generation and validation.

use crate::artefact::{ArtefactManifest, ArtefactSource, Language, ProjectType};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

pub const INDEX_TOML: &str = "index.toml";
pub const INDEX_JSON: &str = "index.json";
pub const REGISTRY_SCHEMA: u32 = 1;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegistryEntry {
    pub id: String,
    pub version: String,
    pub description: String,
    pub tags: Vec<String>,
    pub project_types: Vec<ProjectType>,
    pub languages: Vec<Language>,
    pub frameworks: Vec<String>,
    pub source: String,
    pub path: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegistryIndex {
    pub schema: u32,
    #[serde(default, rename = "artefact")]
    pub artefacts: Vec<RegistryEntry>,
}

impl RegistryIndex {
    pub fn scan(root: &Path) -> Result<Self, String> {
        let mut manifests = Vec::new();
        collect(root, &mut manifests)?;
        manifests.sort();
        let mut entries = Vec::new();
        let mut seen = BTreeSet::new();
        for path in manifests {
            let text =
                std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
            let manifest =
                ArtefactManifest::parse(&text).map_err(|e| format!("{}: {e}", path.display()))?;
            manifest
                .validate()
                .map_err(|e| format!("{}: {e}", path.display()))?;
            if !seen.insert(manifest.id.clone()) {
                return Err(format!("duplicate artefact id {}", manifest.id));
            }
            let source = match &manifest.source {
                ArtefactSource::Local { path } => format!("local:{path}"),
                ArtefactSource::Git { url, r#ref, .. } => {
                    format!("git:{url}#{}", r#ref.as_deref().unwrap_or("HEAD"))
                }
                ArtefactSource::Registry { id } => format!("registry:{id}"),
            };
            entries.push(RegistryEntry {
                id: manifest.id,
                version: manifest.version,
                description: manifest.description,
                tags: manifest.tags,
                project_types: manifest.project_types,
                languages: manifest.languages,
                frameworks: manifest.frameworks,
                source,
                path: path
                    .parent()
                    .unwrap_or(root)
                    .strip_prefix(root)
                    .unwrap_or(Path::new("."))
                    .to_string_lossy()
                    .into_owned(),
            });
        }
        Ok(Self {
            schema: REGISTRY_SCHEMA,
            artefacts: entries,
        })
    }

    pub fn to_toml(&self) -> Result<String, String> {
        toml::to_string_pretty(self).map_err(|e| e.to_string())
    }

    pub fn to_json(&self) -> Result<String, String> {
        serde_json::to_string_pretty(self).map_err(|e| e.to_string())
    }

    pub fn write(&self, root: &Path) -> std::io::Result<()> {
        std::fs::write(root.join(INDEX_TOML), self.to_toml().map_err(io_err)?)?;
        std::fs::write(root.join(INDEX_JSON), self.to_json().map_err(io_err)?)?;
        Ok(())
    }

    pub fn check(&self, root: &Path) -> Result<(), String> {
        let expected = self.to_toml()?;
        let path = root.join(INDEX_TOML);
        let actual =
            std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        if expected != actual {
            return Err(format!(
                "{} is stale; run `mdboard artefact index`",
                path.display()
            ));
        }
        Ok(())
    }
}

fn io_err(error: String) -> std::io::Error {
    std::io::Error::new(std::io::ErrorKind::InvalidData, error)
}

fn collect(current: &Path, out: &mut Vec<PathBuf>) -> Result<(), String> {
    let entries = std::fs::read_dir(current).map_err(|e| format!("{}: {e}", current.display()))?;
    for entry in entries {
        let entry = entry.map_err(|e| e.to_string())?;
        let name = entry.file_name();
        if name == ".git" || name == "target" {
            continue;
        }
        let path = entry.path();
        let meta = entry.metadata().map_err(|e| e.to_string())?;
        if meta.is_dir() {
            collect(&path, out)?;
        } else if name == "artefact.toml" {
            out.push(path);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const MANIFEST: &str = r#"
schema = 1
id = "mdboard/book"
version = "1.0.0"
description = "A book"
tags = ["book"]
project_types = ["documentation"]
languages = ["rust"]
outputs = [{ path = "docs/book", format = "mdbook" }]
[source]
type = "local"
path = "templates/book"
"#;

    #[test]
    fn scans_and_writes_index() {
        let dir = tempfile::tempdir().unwrap();
        let artefact = dir.path().join("mdboard/book");
        std::fs::create_dir_all(&artefact).unwrap();
        std::fs::write(artefact.join("artefact.toml"), MANIFEST).unwrap();
        let index = RegistryIndex::scan(dir.path()).unwrap();
        assert_eq!(index.artefacts.len(), 1);
        assert_eq!(index.artefacts[0].id, "mdboard/book");
        index.write(dir.path()).unwrap();
        assert!(dir.path().join(INDEX_TOML).exists());
        assert!(dir.path().join(INDEX_JSON).exists());
        index.check(dir.path()).unwrap();
    }

    #[test]
    fn rejects_duplicate_ids() {
        let dir = tempfile::tempdir().unwrap();
        for target in ["a/book", "b/book"] {
            let path = dir.path().join(target);
            std::fs::create_dir_all(&path).unwrap();
            std::fs::write(
                path.join("artefact.toml"),
                MANIFEST.replace("mdboard/book", "same/name"),
            )
            .unwrap();
        }
        assert!(RegistryIndex::scan(dir.path()).is_err());
    }
}
