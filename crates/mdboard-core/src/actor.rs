use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::error::Result;

/// Whether an actor is a human or an agent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ActorKind {
    Human,
    Agent,
}

/// The single highest capability role of a human actor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum HumanRole {
    Observer,
    Contributor,
    Reviewer,
    Maintainer,
}

impl HumanRole {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Observer => "observer",
            Self::Contributor => "contributor",
            Self::Reviewer => "reviewer",
            Self::Maintainer => "maintainer",
        }
    }
}

impl std::str::FromStr for HumanRole {
    type Err = String;
    fn from_str(value: &str) -> std::result::Result<Self, Self::Err> {
        match value.trim().to_ascii_lowercase().as_str() {
            "observer" => Ok(Self::Observer),
            "contributor" => Ok(Self::Contributor),
            "reviewer" => Ok(Self::Reviewer),
            "maintainer" => Ok(Self::Maintainer),
            other => Err(format!("invalid human role `{other}`")),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentInfo {
    pub vendor: String,
    pub model: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Actor {
    pub kind: ActorKind,
    pub display_name: String,
    #[serde(default)]
    pub role: Option<HumanRole>,

    #[serde(default)]
    pub on_behalf_of: Option<String>,
    #[serde(default)]
    pub handles: BTreeMap<String, String>,
    #[serde(default)]
    pub git_emails: Vec<String>,
    #[serde(default)]
    pub git_names: Vec<String>,
    #[serde(default)]
    pub agent: Option<AgentInfo>,
    #[serde(default)]
    pub retired: bool,
    #[serde(default)]
    pub email: Option<String>,
    #[serde(default)]
    pub organisation: Option<String>,
    /// Legacy single-value Git name accepted only for migration.
    #[serde(default, rename = "git_name", skip_serializing)]
    pub legacy_git_name: Option<String>,
    /// Legacy single-value Git e-mail accepted only for migration.
    #[serde(default, rename = "git_email", skip_serializing)]
    pub legacy_git_email: Option<String>,
}

impl Actor {
    #[must_use]
    pub fn has_role(&self, role: &str) -> bool {
        self.role.is_some_and(|value| value.as_str() == role)
    }

    #[must_use]
    pub fn role_names(&self) -> Vec<String> {
        self.role
            .map(|role| vec![role.as_str().to_owned()])
            .unwrap_or_default()
    }

    #[must_use]
    pub fn role_at_least(&self, required: HumanRole) -> bool {
        self.role.is_some_and(|value| value >= required)
    }
}

/// The optional `actors.toml` identity registry.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Actors {
    #[serde(default)]
    pub actors: BTreeMap<String, Actor>,
}

impl Actors {
    pub fn load(path: &Path) -> Result<Self> {
        let text = std::fs::read_to_string(path)?;
        Ok(toml::from_str(&text)?)
    }

    pub fn load_optional(path: &Path) -> Result<Self> {
        if path.exists() {
            Self::load(path)
        } else {
            Ok(Self::default())
        }
    }

    #[must_use]
    pub fn get(&self, id: &str) -> Option<&Actor> {
        self.actors.get(id)
    }
}

#[cfg(test)]
mod tests {
    use super::Actors;
    use std::io::Write;

    #[test]
    fn parses_actor_registry() {
        let mut file = tempfile::NamedTempFile::new().unwrap();
        writeln!(
            file,
            r#"
[actors.marcus]
kind = "human"
display_name = "Marcus"
role = "maintainer"
git_emails = ["marcus@example.com"]
"#
        )
        .unwrap();
        let actors = Actors::load(file.path()).unwrap();
        let actor = actors.get("marcus").unwrap();
        assert!(actor.has_role("maintainer"));
        assert_eq!(actor.git_emails.len(), 1);
    }

    #[test]
    fn legacy_singular_git_fields_load_but_do_not_serialize() {
        let mut file = tempfile::NamedTempFile::new().unwrap();
        writeln!(
            file,
            r#"[actors.old]
kind = "human"
display_name = "Old"
role = "maintainer"
git_name = "Old Name"
git_email = "old@example.com"
"#
        )
        .unwrap();
        let actors = Actors::load(file.path()).unwrap();
        let actor = actors.get("old").unwrap();
        assert_eq!(actor.legacy_git_name.as_deref(), Some("Old Name"));
        assert_eq!(actor.legacy_git_email.as_deref(), Some("old@example.com"));
        let serialized = toml::to_string(actor).unwrap();
        assert!(!serialized.contains("git_name ="));
        assert!(!serialized.contains("git_email ="));
    }
}
