use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::process::canonical_email;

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
#[serde(deny_unknown_fields)]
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
        let actors: Self = toml::from_str(&text)?;
        actors.validate()?;
        Ok(actors)
    }

    /// Validate the registry, including e-mail identity uniqueness.
    ///
    /// Guardian authority is resolved by comparing an actor's address with the
    /// policy guardian, so two active actors that claim the same address would
    /// both pass guardian-only guards. Every active actor therefore has to own
    /// each of its addresses uniquely. Retired actors keep history and are
    /// exempt from the uniqueness check but still need a valid address.
    pub fn validate(&self) -> Result<()> {
        let mut owners: BTreeMap<String, String> = BTreeMap::new();
        for (id, actor) in &self.actors {
            if actor.display_name.trim().is_empty() {
                return Err(Error::Message(format!(
                    "actor `{id}` has an empty display name"
                )));
            }
            if actor.kind == ActorKind::Agent && actor.role.is_some() {
                return Err(Error::Message(format!(
                    "agent actor `{id}` must not carry a human role"
                )));
            }
            let mut addresses: Vec<&str> = Vec::new();
            if let Some(email) = actor.email.as_deref() {
                addresses.push(email);
            }
            addresses.extend(actor.git_emails.iter().map(String::as_str));
            if let Some(email) = actor.legacy_git_email.as_deref() {
                addresses.push(email);
            }
            for email in addresses {
                let Some(canonical) = canonical_email(email) else {
                    return Err(Error::Message(format!(
                        "actor `{id}` has an invalid e-mail `{email}`"
                    )));
                };
                if actor.retired {
                    continue;
                }
                if let Some(existing) = owners.insert(canonical.clone(), id.clone())
                    && existing != *id
                {
                    return Err(Error::Message(format!(
                        "actors `{existing}` and `{id}` share the e-mail `{canonical}`"
                    )));
                }
            }
        }
        Ok(())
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

    fn load_text(text: &str) -> super::Result<Actors> {
        let mut file = tempfile::NamedTempFile::new().unwrap();
        writeln!(file, "{text}").unwrap();
        Actors::load(file.path())
    }

    #[test]
    fn duplicate_active_actor_emails_are_rejected() {
        let error = load_text(
            r#"
[actors.owner]
kind = "human"
display_name = "Owner"
role = "maintainer"
email = "owner@example.com"

[actors.deputy]
kind = "human"
display_name = "Deputy"
role = "contributor"
email = "owner@example.com"
"#,
        )
        .unwrap_err();
        let message = error.to_string();
        assert!(message.contains("deputy"), "{message}");
        assert!(message.contains("owner"), "{message}");
    }

    #[test]
    fn duplicate_emails_are_case_folded_and_trimmed() {
        let error = load_text(
            r#"
[actors.owner]
kind = "human"
display_name = "Owner"
email = "owner@example.com"

[actors.deputy]
kind = "human"
display_name = "Deputy"
email = " OWNER@Example.com "
"#,
        )
        .unwrap_err();
        assert!(error.to_string().contains("share the e-mail"));
    }

    #[test]
    fn duplicate_git_emails_across_actors_are_rejected() {
        let error = load_text(
            r#"
[actors.owner]
kind = "human"
display_name = "Owner"
git_emails = ["shared@example.com"]

[actors.deputy]
kind = "human"
display_name = "Deputy"
git_emails = ["shared@example.com"]
"#,
        )
        .unwrap_err();
        assert!(error.to_string().contains("shared@example.com"));
    }

    #[test]
    fn invalid_actor_emails_are_rejected() {
        let error = load_text(
            r#"
[actors.owner]
kind = "human"
display_name = "Owner"
email = "not-an-address"
"#,
        )
        .unwrap_err();
        assert!(error.to_string().contains("invalid e-mail"));
    }

    #[test]
    fn a_retired_actor_may_share_an_address_with_its_successor() {
        let actors = load_text(
            r#"
[actors.old]
kind = "human"
display_name = "Old"
retired = true
email = "person@example.com"

[actors.new]
kind = "human"
display_name = "New"
email = "person@example.com"
"#,
        )
        .unwrap();
        assert_eq!(actors.actors.len(), 2);
    }

    #[test]
    fn agent_info_rejects_unknown_fields() {
        let error = load_text(
            r#"
[actors.agent]
kind = "agent"
display_name = "Agent"

[actors.agent.agent]
vendor = "acme"
model = "m1"
context_window = 1000
"#,
        )
        .unwrap_err();
        assert!(error.to_string().contains("unknown field"), "{error}");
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
