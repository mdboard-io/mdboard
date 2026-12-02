//! Artefact manifests: the declarative contract for project-supporting material.

use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::path::{Component, Path};
use thiserror::Error;

/// Current manifest schema version.
pub const ARTEFACT_SCHEMA: u32 = 1;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProjectType {
    Library,
    Cli,
    Service,
    WebApp,
    Documentation,
    Infrastructure,
    Data,
    Desktop,
    Embedded,
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Language {
    Rust,
    TypeScript,
    JavaScript,
    Python,
    Go,
    Java,
    Kotlin,
    C,
    Cpp,
    CSharp,
    Ruby,
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ArtefactSource {
    Local {
        path: String,
    },
    Git {
        url: String,
        #[serde(default)]
        r#ref: Option<String>,
        #[serde(default)]
        subdir: Option<String>,
    },
    Registry {
        id: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArtefactOutput {
    pub path: String,
    pub format: String,
    #[serde(default)]
    pub generator: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArtefactPrompt {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub purpose: String,
    pub body: String,
    #[serde(default)]
    pub variables: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArtefactReference {
    pub title: String,
    #[serde(default)]
    pub path: Option<String>,
    #[serde(default)]
    pub url: Option<String>,
    pub source: String,
    pub licence: String,
    #[serde(default)]
    pub retrieved_at: Option<String>,
    #[serde(default)]
    pub hash: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArtefactManifest {
    pub schema: u32,
    pub id: String,
    pub version: String,
    pub description: String,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub project_types: Vec<ProjectType>,
    #[serde(default)]
    pub languages: Vec<Language>,
    #[serde(default)]
    pub frameworks: Vec<String>,
    pub source: ArtefactSource,
    pub outputs: Vec<ArtefactOutput>,
    #[serde(default)]
    pub prompts: Vec<ArtefactPrompt>,
    #[serde(default)]
    pub references: Vec<ArtefactReference>,
    #[serde(default)]
    pub required_for_handover: bool,
}

#[derive(Debug, Error)]
pub enum ArtefactError {
    #[error("unsupported artefact schema {0}")]
    Schema(u32),
    #[error("artefact id must be provider/name")]
    Id,
    #[error("artefact version must be semantic version")]
    Version,
    #[error("artefact description must not be empty")]
    Description,
    #[error("artefact tag `{0}` must be lowercase kebab-case, at most 32 characters")]
    Tag(String),
    #[error("too many artefact tags (maximum 20)")]
    Tags,
    #[error("artefact output path `{0}` must be project-relative without traversal")]
    Output(String),
    #[error("artefact output format must not be empty")]
    Format,
    #[error("artefact must declare at least one output")]
    Outputs,
    #[error("prompt id `{0}` must be lowercase kebab-case and unique")]
    Prompt(String),
    #[error("prompt `{0}` has an empty body")]
    PromptBody(String),
    #[error("reference `{0}` must declare a path or URL")]
    Reference(String),
    #[error("reference `{0}` requires source and licence")]
    ReferenceAttribution(String),
}

impl ArtefactManifest {
    pub fn parse(input: &str) -> Result<Self, toml::de::Error> {
        toml::from_str(input)
    }

    pub fn validate(&self) -> Result<(), ArtefactError> {
        if self.schema != ARTEFACT_SCHEMA {
            return Err(ArtefactError::Schema(self.schema));
        }
        let mut parts = self.id.split('/');
        let provider = parts.next().unwrap_or_default();
        let name = parts.next().unwrap_or_default();
        if provider.is_empty() || name.is_empty() || parts.next().is_some() {
            return Err(ArtefactError::Id);
        }
        let version = self.version.split('.').collect::<Vec<_>>();
        if version.len() != 3 || version.iter().any(|part| part.parse::<u64>().is_err()) {
            return Err(ArtefactError::Version);
        }
        if self.description.trim().is_empty() {
            return Err(ArtefactError::Description);
        }
        if self.tags.len() > 20 {
            return Err(ArtefactError::Tags);
        }
        let mut seen = BTreeSet::new();
        for tag in &self.tags {
            let valid = !tag.is_empty()
                && tag.len() <= 32
                && tag
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
                && !tag.starts_with('-')
                && !tag.ends_with('-');
            if !valid || !seen.insert(tag) {
                return Err(ArtefactError::Tag(tag.clone()));
            }
        }
        let mut prompts = BTreeSet::new();
        for prompt in &self.prompts {
            let valid = !prompt.id.is_empty()
                && prompt
                    .id
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
                && !prompt.id.starts_with('-')
                && !prompt.id.ends_with('-');
            if !valid || !prompts.insert(prompt.id.clone()) {
                return Err(ArtefactError::Prompt(prompt.id.clone()));
            }
            if prompt.body.trim().is_empty() {
                return Err(ArtefactError::PromptBody(prompt.id.clone()));
            }
        }
        for reference in &self.references {
            if reference.path.is_none() && reference.url.is_none() {
                return Err(ArtefactError::Reference(reference.title.clone()));
            }
            if reference.source.trim().is_empty() || reference.licence.trim().is_empty() {
                return Err(ArtefactError::ReferenceAttribution(reference.title.clone()));
            }
        }
        if self.outputs.is_empty() {
            return Err(ArtefactError::Outputs);
        }
        for output in &self.outputs {
            let path = Path::new(&output.path);
            if path.is_absolute()
                || path.components().any(|component| {
                    matches!(
                        component,
                        Component::ParentDir | Component::RootDir | Component::Prefix(_)
                    )
                })
            {
                return Err(ArtefactError::Output(output.path.clone()));
            }
            if output.format.trim().is_empty() {
                return Err(ArtefactError::Format);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MANIFEST: &str = r#"
schema = 1
id = "mdboard/book"
version = "1.0.0"
description = "A book"
tags = ["book", "docs"]
project_types = ["documentation"]
languages = ["rust"]
outputs = [{ path = "docs/book", format = "mdbook" }]

[source]
type = "local"
path = "templates/book"
"#;

    #[test]
    fn valid_manifest_round_trips() {
        let manifest = ArtefactManifest::parse(MANIFEST).unwrap();
        manifest.validate().unwrap();
        assert_eq!(manifest.id, "mdboard/book");
    }

    #[test]
    fn rejects_traversal_and_bad_tags() {
        let mut manifest = ArtefactManifest::parse(MANIFEST).unwrap();
        manifest.outputs[0].path = "../outside".to_owned();
        assert!(manifest.validate().is_err());
        manifest.outputs[0].path = "docs/book".to_owned();
        manifest.tags = vec!["Bad Tag".to_owned()];
        assert!(manifest.validate().is_err());
    }
}

/// A resolved artefact entry in `.mdboard/artefacts.lock.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LockedArtefact {
    pub id: String,
    pub version: String,
    pub source: String,
    #[serde(default)]
    pub commit: Option<String>,
    pub hash: String,
    #[serde(default)]
    pub path: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArtefactLock {
    #[serde(default = "lock_schema")]
    pub schema: u32,
    #[serde(default, rename = "artefact")]
    pub artefacts: Vec<LockedArtefact>,
}

fn lock_schema() -> u32 {
    1
}

pub const LOCK_PATH: &str = ".mdboard/artefacts.lock.toml";

impl ArtefactLock {
    pub fn load(root: &Path) -> std::io::Result<Self> {
        let path = root.join(LOCK_PATH);
        if !path.exists() {
            return Ok(Self {
                schema: 1,
                artefacts: Vec::new(),
            });
        }
        let text = std::fs::read_to_string(path)?;
        toml::from_str(&text)
            .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidData, error))
    }

    pub fn save(&self, root: &Path) -> std::io::Result<()> {
        let path = root.join(LOCK_PATH);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let text = toml::to_string_pretty(self)
            .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidData, error))?;
        std::fs::write(path, text)
    }

    pub fn upsert(&mut self, entry: LockedArtefact) {
        self.artefacts.retain(|item| item.id != entry.id);
        self.artefacts.push(entry);
        self.artefacts.sort_by(|a, b| a.id.cmp(&b.id));
        self.schema = 1;
    }
}

fn cache_root() -> std::path::PathBuf {
    if let Some(path) = std::env::var_os("XDG_CACHE_HOME") {
        return std::path::PathBuf::from(path).join("mdboard/artefacts");
    }
    if let Some(home) = std::env::var_os("HOME") {
        return std::path::PathBuf::from(home).join(".cache/mdboard/artefacts");
    }
    std::env::temp_dir().join("mdboard-artefacts")
}

const MAX_ARTEFACT_FILE: u64 = 25 * 1024 * 1024;

fn scan_secret(name: &str, bytes: &[u8]) -> Result<(), std::io::Error> {
    let text = String::from_utf8_lossy(bytes);
    let lower = text.to_ascii_lowercase();
    let suspicious = lower.contains("-----begin rsa private key-----")
        || lower.contains("-----begin openssh private key-----")
        || lower.contains("aws_secret_access_key")
        || lower.contains("ghp_")
        || lower.contains("github_pat_")
        || lower.contains("sk-live-")
        || lower.contains("xoxb-");
    if suspicious {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!("possible secret in {name}"),
        ));
    }
    Ok(())
}

fn hash_tree(root: &Path) -> std::io::Result<String> {
    use sha2::{Digest, Sha256};
    fn visit(root: &Path, current: &Path, hasher: &mut Sha256) -> std::io::Result<()> {
        let mut entries = std::fs::read_dir(current)?.collect::<Result<Vec<_>, _>>()?;
        entries.sort_by_key(|entry| entry.file_name());
        for entry in entries {
            let path = entry.path();
            let metadata = std::fs::symlink_metadata(&path)?;
            if metadata.file_type().is_symlink() {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    format!("symlink not allowed: {}", path.display()),
                ));
            }
            let relative = path.strip_prefix(root).unwrap_or(&path).to_string_lossy();
            if metadata.is_dir() {
                if entry.file_name() == ".git" {
                    continue;
                }
                hasher.update(relative.as_bytes());
                visit(root, &path, hasher)?;
            } else if metadata.is_file() {
                if metadata.len() > MAX_ARTEFACT_FILE {
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::InvalidData,
                        format!("file exceeds 25 MiB: {}", path.display()),
                    ));
                }
                let bytes = std::fs::read(&path)?;
                scan_secret(&relative, &bytes)?;
                hasher.update(relative.as_bytes());
                hasher.update(bytes);
            }
        }
        Ok(())
    }
    let mut hasher = Sha256::new();
    visit(root, root, &mut hasher)?;
    Ok(format!("{:x}", hasher.finalize()))
}

/// Install an artefact source and return its locked entry.
pub fn install(
    root: &Path,
    manifest_path: &Path,
    manifest: &ArtefactManifest,
) -> std::io::Result<LockedArtefact> {
    manifest
        .validate()
        .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidData, error))?;
    let source_root = match &manifest.source {
        ArtefactSource::Local { path } => {
            let candidate = Path::new(path);
            let resolved = if candidate.is_absolute() {
                candidate.to_path_buf()
            } else {
                manifest_path
                    .parent()
                    .unwrap_or_else(|| Path::new("."))
                    .join(candidate)
            };
            resolved.canonicalize()?
        }
        ArtefactSource::Git { url, r#ref, subdir } => {
            let destination = cache_root().join(manifest.id.replace('/', "-"));
            let _ = std::fs::remove_dir_all(&destination);
            std::fs::create_dir_all(destination.parent().unwrap_or_else(|| Path::new(".")))?;
            let mut command = std::process::Command::new("git");
            command.args(["clone", "--quiet", "--depth", "1"]);
            if let Some(reference) = r#ref {
                command.args(["--branch", reference]);
            }
            command.arg(url).arg(&destination);
            let status = command.status()?;
            if !status.success() {
                return Err(std::io::Error::other(format!("git clone failed for {url}")));
            }
            match subdir {
                Some(subdir) => {
                    let candidate = destination.join(subdir);
                    candidate.canonicalize()?
                }
                None => destination,
            }
        }
        ArtefactSource::Registry { id } => {
            return Err(std::io::Error::new(
                std::io::ErrorKind::Unsupported,
                format!("registry source {id} not installed yet"),
            ));
        }
    };
    let hash = hash_tree(&source_root)?;
    let commit = match &manifest.source {
        ArtefactSource::Git { .. } => {
            let output = std::process::Command::new("git")
                .args([
                    "-C",
                    source_root.to_string_lossy().as_ref(),
                    "rev-parse",
                    "HEAD",
                ])
                .output()?;
            if !output.status.success() {
                None
            } else {
                Some(String::from_utf8_lossy(&output.stdout).trim().to_owned())
            }
        }
        _ => None,
    };
    let source = match &manifest.source {
        ArtefactSource::Local { path } => format!("local:{path}"),
        ArtefactSource::Git { url, r#ref, .. } => {
            format!("git:{url}#{}", r#ref.as_deref().unwrap_or("HEAD"))
        }
        ArtefactSource::Registry { id } => format!("registry:{id}"),
    };
    let entry = LockedArtefact {
        id: manifest.id.clone(),
        version: manifest.version.clone(),
        source,
        commit,
        hash,
        path: Some(source_root.to_string_lossy().into_owned()),
    };
    let mut lock = ArtefactLock::load(root)?;
    lock.upsert(entry.clone());
    lock.save(root)?;
    Ok(entry)
}

#[cfg(test)]
mod provision_tests {
    use super::*;

    #[test]
    fn local_install_locks_hash_and_is_repeatable() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let source = root.join("templates/book");
        std::fs::create_dir_all(&source).unwrap();
        std::fs::write(source.join("README.md"), "book").unwrap();
        let manifest_path = root.join("artefact.toml");
        let manifest = ArtefactManifest {
            schema: 1,
            id: "mdboard/book".into(),
            version: "1.0.0".into(),
            description: "A book".into(),
            tags: vec!["book".into()],
            project_types: vec![ProjectType::Documentation],
            languages: vec![Language::Rust],
            frameworks: vec![],
            source: ArtefactSource::Local {
                path: "templates/book".into(),
            },
            outputs: vec![ArtefactOutput {
                path: "docs/book".into(),
                format: "mdbook".into(),
                generator: None,
            }],
            prompts: vec![],
            references: vec![],
            required_for_handover: false,
        };
        std::fs::create_dir_all(root.join(".mdboard")).unwrap();
        let first = install(root, &manifest_path, &manifest).unwrap();
        let second = install(root, &manifest_path, &manifest).unwrap();
        assert_eq!(first.hash, second.hash);
        let lock = ArtefactLock::load(root).unwrap();
        assert_eq!(lock.artefacts.len(), 1);
        assert_eq!(lock.artefacts[0].id, "mdboard/book");
        assert_eq!(lock.verify()[0].1, Freshness::Fresh);
        std::fs::write(source.join("leak.txt"), "ghp_0123456789").unwrap();
        assert!(install(root, &manifest_path, &manifest).is_err());
        std::fs::remove_file(source.join("leak.txt")).unwrap();
        std::fs::write(source.join("README.md"), "changed").unwrap();
        assert_eq!(lock.verify()[0].1, Freshness::Stale);
        std::fs::remove_dir_all(&source).unwrap();
        assert_eq!(lock.verify()[0].1, Freshness::Missing);
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Freshness {
    Fresh,
    Stale,
    Missing,
}

impl ArtefactLock {
    /// Compare locked entries with their current local paths.
    pub fn verify(&self) -> Vec<(String, Freshness)> {
        self.artefacts
            .iter()
            .map(|entry| {
                let state = match &entry.path {
                    Some(path) if Path::new(path).is_dir() => match hash_tree(Path::new(path)) {
                        Ok(hash) if hash == entry.hash => Freshness::Fresh,
                        Ok(_) => Freshness::Stale,
                        Err(_) => Freshness::Missing,
                    },
                    _ => Freshness::Missing,
                };
                (entry.id.clone(), state)
            })
            .collect()
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArtefactOverrides {
    #[serde(default)]
    pub prompt: std::collections::BTreeMap<String, String>,
    #[serde(default)]
    pub reference: std::collections::BTreeMap<String, String>,
}

pub const OVERRIDE_FILE: &str = "local/overrides.toml";

impl ArtefactOverrides {
    pub fn load(manifest_path: &Path) -> std::io::Result<Self> {
        let path = manifest_path
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .join(OVERRIDE_FILE);
        if !path.exists() {
            return Ok(Self::default());
        }
        toml::from_str(&std::fs::read_to_string(path)?)
            .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidData, error))
    }

    pub fn save(&self, manifest_path: &Path) -> std::io::Result<()> {
        let path = manifest_path
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .join(OVERRIDE_FILE);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(
            path,
            toml::to_string_pretty(self)
                .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidData, error))?,
        )
    }
}
