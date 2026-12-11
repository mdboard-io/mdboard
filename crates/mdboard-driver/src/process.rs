//! Loading and writing the schema-3 mdBoard process board.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use mdboard_core::config::{CostConfig, Plugins};
use mdboard_core::process::Branches;
use mdboard_core::process::{
    ApprovalMode, ContextConfig, Event, Guardian, Meeting, MeetingCadence, Order, Policy,
    ProcessCard, QualityGateConfig, ReviewArtifact, RoadmapOverride, RotationsFile,
    StakeholderConfig, UpstreamRecord, Vote,
};
use serde::{Deserialize, Serialize};

/// Default process directory and collection names.
#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct BoardPaths {
    pub root: String,
    pub cards: String,
    pub events: String,
    pub meetings: String,
    pub reviews: String,
    pub reports: String,
    pub votes: String,
    pub orders: String,
    pub attachments: String,
    pub upstream: String,
    pub roadmap_override: String,
}

impl Default for BoardPaths {
    fn default() -> Self {
        Self {
            root: ".mdboard".to_owned(),
            cards: "cards".to_owned(),
            events: "events".to_owned(),
            meetings: "meetings".to_owned(),
            reviews: "reviews".to_owned(),
            reports: "reports".to_owned(),
            votes: "votes".to_owned(),
            orders: "orders".to_owned(),
            attachments: "attachments".to_owned(),
            upstream: "upstream.md".to_owned(),
            roadmap_override: "roadmap-override.md".to_owned(),
        }
    }
}

impl BoardPaths {
    fn validate(&self) -> Result<()> {
        for (label, value) in [
            ("root", &self.root),
            ("cards", &self.cards),
            ("events", &self.events),
            ("meetings", &self.meetings),
            ("reviews", &self.reviews),
            ("reports", &self.reports),
            ("votes", &self.votes),
            ("orders", &self.orders),
            ("attachments", &self.attachments),
            ("upstream", &self.upstream),
            ("roadmap_override", &self.roadmap_override),
        ] {
            if value.trim().is_empty() {
                bail!("board path `{label}` must not be empty");
            }
            let path = Path::new(value);
            if path.is_absolute()
                || path.components().any(|component| {
                    matches!(
                        component,
                        std::path::Component::ParentDir
                            | std::path::Component::CurDir
                            | std::path::Component::RootDir
                            | std::path::Component::Prefix(_)
                    )
                })
            {
                bail!("board path `{label}` must be relative without `.` or `..`: {value}");
            }
        }
        Ok(())
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ProcessConfigFile {
    #[serde(default)]
    mdboard: Option<String>,
    #[serde(default)]
    schema: u32,
    #[serde(default)]
    board: BoardPaths,
    #[serde(default)]
    git: Branches,
    #[serde(default)]
    limits: LimitsFile,
    #[serde(default)]
    approval: ApprovalFile,
    #[serde(default)]
    meetings: MeetingCadence,
    #[serde(default)]
    costs: CostConfig,
    #[serde(default)]
    stakeholders: StakeholderConfig,
    #[serde(default)]
    guardian: Guardian,
    #[serde(default)]
    quality_gate: QualityGateConfig,
    #[serde(default)]
    context: ContextConfig,
    #[serde(default)]
    refinement: mdboard_core::process::RefinementConfig,
    #[serde(default)]
    plugins: Plugins,
    #[serde(default)]
    changelog: ChangelogConfig,
    #[serde(default)]
    review: ReviewConfig,
    #[serde(default)]
    auto_audit: AutoAuditConfig,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct AutoAuditConfig {
    pub enabled: bool,
    pub fix_card_cap: usize,
}

impl Default for AutoAuditConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            fix_card_cap: 20,
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ChangelogConfig {
    pub directory: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ReviewConfig {
    pub four_eyes: bool,
}

impl Default for ReviewConfig {
    fn default() -> Self {
        Self { four_eyes: true }
    }
}

impl Default for ChangelogConfig {
    fn default() -> Self {
        Self {
            directory: "changelog".to_owned(),
        }
    }
}

impl ChangelogConfig {
    fn validate(&self, board_root: &str) -> Result<()> {
        let path = std::path::Path::new(&self.directory);
        let components = path.components().collect::<Vec<_>>();
        let normal = |path: &std::path::Path| {
            path.components()
                .filter_map(|part| match part {
                    std::path::Component::Normal(name) => Some(name.to_owned()),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        let dir_components = normal(path);
        let board_components = normal(std::path::Path::new(board_root));
        let first_is_board = dir_components.starts_with(&board_components);
        if self.directory.trim().is_empty()
            || path.is_absolute()
            || components.is_empty()
            || components
                .iter()
                .any(|part| !matches!(part, std::path::Component::Normal(_)))
            || first_is_board
        {
            bail!(
                "changelog.directory must be a safe relative path outside the board root `{board_root}`"
            );
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct LimitsFile {
    roadmap: u32,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct ApprovalFile {
    mode: ApprovalMode,
}

impl Default for ApprovalFile {
    fn default() -> Self {
        Self {
            mode: ApprovalMode::Chat,
        }
    }
}

impl Default for LimitsFile {
    fn default() -> Self {
        Self { roadmap: 5 }
    }
}

/// A fully loaded 1.0 board.
#[derive(Debug)]
pub struct ProcessLoaded {
    pub root: PathBuf,
    /// Canonical project root; every write must resolve inside it.
    pub canonical_root: PathBuf,
    pub schema: u32,
    pub version: Option<String>,
    pub policy: Policy,
    pub paths: BoardPaths,
    pub changelog: ChangelogConfig,
    pub review: ReviewConfig,
    pub auto_audit: AutoAuditConfig,
    pub cards: Vec<ProcessCard>,
    pub card_paths: BTreeMap<String, PathBuf>,
    pub events: Vec<Event>,
    pub meetings: Vec<Meeting>,
    pub reviews: Vec<ReviewArtifact>,
    pub votes: Vec<Vote>,
    pub orders: Vec<Order>,
    pub rotations: Option<RotationsFile>,
    pub upstream: Option<UpstreamRecord>,
    pub roadmap_override: Option<RoadmapOverride>,
    pub plugins: Plugins,
    config_path: PathBuf,
}

/// A write makes the external snapshot stale; drop it so the next load
/// rebuilds from disk.
fn invalidate_cache(root: &Path) {
    let _ = std::fs::remove_file(crate::cache::cache_path(root));
    crate::cache::bump_generation(root);
}

/// Read and validate the cards directory into memory.
fn load_cards(
    cards_dir: &Path,
    canonical_process_root: &Path,
) -> Result<(Vec<ProcessCard>, BTreeMap<String, PathBuf>)> {
    let mut cards = Vec::new();
    let mut card_paths = BTreeMap::new();
    if cards_dir.exists() {
        let mut entries = fs::read_dir(cards_dir)
            .with_context(|| format!("cannot read {}", cards_dir.display()))?
            .collect::<std::io::Result<Vec<_>>>()?;
        entries.sort_by_key(std::fs::DirEntry::file_name);
        for entry in entries {
            let path = entry.path();
            if !path
                .extension()
                .and_then(|ext| ext.to_str())
                .is_some_and(|ext| ext.eq_ignore_ascii_case("md"))
            {
                continue;
            }
            ensure_read_contained(canonical_process_root, &path)?;
            let card = ProcessCard::load(&path)?;
            let stem = path
                .file_stem()
                .and_then(|stem| stem.to_str())
                .unwrap_or_default();
            if stem != card.id.trim_start_matches('#') {
                bail!(
                    "card file {} does not match card id `{}`",
                    path.display(),
                    card.id
                );
            }
            if card_paths.insert(card.id.clone(), path).is_some() {
                bail!("duplicate card id `{}`", card.id);
            }
            cards.push(card);
        }
    }
    cards.sort_by(|a, b| a.id.cmp(&b.id));
    let by_id: std::collections::HashMap<_, _> = cards
        .iter()
        .map(|card| (card.id.as_str(), card.kind))
        .collect();
    for card in &cards {
        if card.kind == mdboard_core::process::Kind::Task {
            let parent = card
                .parent
                .as_deref()
                .ok_or_else(|| anyhow::anyhow!("task {} has no parent", card.id))?;
            if by_id.get(parent) != Some(&mdboard_core::process::Kind::Batch) {
                bail!("task {} references unknown parent `{parent}`", card.id);
            }
        }
        if card.kind == mdboard_core::process::Kind::Fix {
            for dependency in &card.depends_on {
                match by_id.get(dependency.as_str()) {
                    Some(mdboard_core::process::Kind::Audit) => {}
                    _ => bail!(
                        "fix card {} depends on `{dependency}`, which is not an audit card",
                        card.id
                    ),
                }
            }
        }
    }

    Ok((cards, card_paths))
}

impl ProcessLoaded {
    pub fn load(root: &Path) -> Result<Self> {
        let config_path = root.join("mdboard.toml");
        let text = fs::read_to_string(&config_path)
            .with_context(|| format!("cannot read {}", config_path.display()))?;
        let file: ProcessConfigFile = toml::from_str(&text)
            .with_context(|| format!("cannot parse {}", config_path.display()))?;
        if file.schema != 3 {
            bail!(
                "{} uses schema {}; the governance model requires schema 3",
                config_path.display(),
                file.schema
            );
        }
        let policy = Policy {
            branches: file.git,
            roadmap_limit: file.limits.roadmap,
            approval: file.approval.mode,
            meetings: file.meetings,
            costs: file.costs,
            stakeholders: file.stakeholders,
            guardian: file.guardian,
            quality_gate: file.quality_gate,
            context: file.context,
            refinement: file.refinement,
        };
        policy.validate()?;
        file.board.validate()?;
        file.changelog.validate(&file.board.root)?;

        let process_root = root.join(&file.board.root);
        if !process_root.is_dir() {
            bail!(
                "board root {} is missing or not a directory; run `mdboard init`",
                process_root.display()
            );
        }
        let canonical_root = root
            .canonicalize()
            .with_context(|| format!("cannot resolve project root {}", root.display()))?;
        let canonical_process_root = process_root
            .canonicalize()
            .with_context(|| format!("cannot resolve board root {}", process_root.display()))?;
        if !canonical_process_root.starts_with(&canonical_root) {
            bail!(
                "board root {} resolves outside the project root {}",
                process_root.display(),
                root.display()
            );
        }
        // Every configured collection or record must resolve inside the board;
        // a symlinked cards/events/... directory must not leak outside reads.
        for relative in [
            &file.board.cards,
            &file.board.events,
            &file.board.meetings,
            &file.board.reviews,
            &file.board.reports,
            &file.board.votes,
            &file.board.orders,
            &file.board.attachments,
            &file.board.upstream,
            &file.board.roadmap_override,
        ] {
            let path = process_root.join(relative);
            if path.exists() {
                let canonical = path
                    .canonicalize()
                    .with_context(|| format!("cannot resolve board path {}", path.display()))?;
                if !canonical.starts_with(&canonical_process_root) {
                    bail!(
                        "board path {} resolves outside the board {}",
                        path.display(),
                        process_root.display()
                    );
                }
            }
        }
        let cards_dir = process_root.join(&file.board.cards);
        let events_dir = process_root.join(&file.board.events);
        let cache_path = crate::cache::cache_path(root);
        let fingerprint =
            crate::cache::fingerprint(&process_root, &[cards_dir.clone(), events_dir.clone()])?;
        let cached = crate::cache::BoardCache::read(&cache_path)?;
        let cache_hit = cached
            .as_ref()
            .is_some_and(|cache| cache.is_current(&fingerprint));
        let (cards, card_paths, events) = if let Some(cache) = cached.filter(|_| cache_hit) {
            let card_paths = cache
                .card_paths
                .iter()
                .map(|(id, path)| (id.clone(), process_root.join(path)))
                .collect();
            (cache.cards, card_paths, cache.events)
        } else {
            let (cards, card_paths) = load_cards(&cards_dir, &canonical_process_root)?;
            let events = if crate::packed_events::is_packed(&events_dir) {
                // The event writer still appends one Markdown file per event.
                // Those post-pack events must stay visible alongside the packed
                // segments until the next pack folds them in.
                let mut events = crate::packed_events::read_packed(&events_dir)?;
                let stray = load_dir::<Event>(&events_dir, &canonical_process_root)?;
                let mut seen = events
                    .iter()
                    .map(|event| event.id.clone())
                    .collect::<std::collections::BTreeSet<_>>();
                for event in stray {
                    if seen.insert(event.id.clone()) {
                        events.push(event);
                    }
                }
                events.sort_by(|left, right| left.id.cmp(&right.id));
                events
            } else {
                load_dir::<Event>(&events_dir, &canonical_process_root)?
            };
            let relative = card_paths
                .iter()
                .map(|(id, path)| {
                    (
                        id.clone(),
                        path.strip_prefix(&process_root)
                            .unwrap_or(path)
                            .to_string_lossy()
                            .replace('\\', "/"),
                    )
                })
                .collect();
            let snapshot =
                crate::cache::BoardCache::new(fingerprint, cards.clone(), events.clone(), relative);
            let _ = snapshot.write(&cache_path);
            (cards, card_paths, events)
        };
        let meetings = load_dir::<Meeting>(
            &process_root.join(&file.board.meetings),
            &canonical_process_root,
        )?;
        let reviews = load_dir::<ReviewArtifact>(
            &process_root.join(&file.board.reviews),
            &canonical_process_root,
        )?;
        let votes = load_dir::<Vote>(
            &process_root.join(&file.board.votes),
            &canonical_process_root,
        )?;
        let orders = load_orders(
            &process_root.join(&file.board.orders),
            &canonical_process_root,
        )?;
        for (label, ids) in [
            (
                "event",
                events
                    .iter()
                    .map(|item| item.id.as_str())
                    .collect::<Vec<_>>(),
            ),
            (
                "meeting",
                meetings.iter().map(|item| item.id.as_str()).collect(),
            ),
            (
                "review",
                reviews.iter().map(|item| item.id.as_str()).collect(),
            ),
            ("vote", votes.iter().map(|item| item.id.as_str()).collect()),
            (
                "order",
                orders.iter().map(|item| item.id.as_str()).collect(),
            ),
        ] {
            let mut seen = BTreeSet::new();
            for id in ids {
                if !seen.insert(id) {
                    bail!("duplicate {label} id `{id}`");
                }
            }
        }
        let rotations = load_rotations(&process_root, &canonical_process_root)?;
        let upstream = load_one::<UpstreamRecord>(
            &process_root.join(&file.board.upstream),
            &canonical_process_root,
        )?;
        let roadmap_override = load_one::<RoadmapOverride>(
            &process_root.join(&file.board.roadmap_override),
            &canonical_process_root,
        )?;

        if let Some(record) = &upstream {
            record.validate()?;
        }
        if let Some(record) = &roadmap_override {
            record.validate()?;
        }
        for event in &events {
            event.validate()?;
        }
        for meeting in &meetings {
            meeting.validate()?;
        }
        for review in &reviews {
            review.validate()?;
        }
        for vote in &votes {
            vote.validate()?;
        }
        let mut order_ids = BTreeSet::new();
        let card_ids: BTreeSet<&str> = cards.iter().map(|card| card.id.as_str()).collect();
        for card in &cards {
            if card.kind == mdboard_core::process::Kind::Fix && card.depends_on.len() != 1 {
                bail!("fix card {} must have exactly one dependency", card.id);
            }
            for dependency in &card.depends_on {
                if !card_ids.contains(dependency.as_str()) {
                    bail!(
                        "card {} references unknown dependency `{dependency}`",
                        card.id
                    );
                }
            }
        }
        for card in &cards {
            if let Some(source_review) = &card.source_review
                && !reviews.iter().any(|review| &review.id == source_review)
            {
                bail!(
                    "card {} references unknown source review `{source_review}`",
                    card.id
                );
            }
        }
        let cards_by_id: std::collections::BTreeMap<&str, &mdboard_core::process::ProcessCard> =
            cards.iter().map(|card| (card.id.as_str(), card)).collect();
        for card in &cards {
            if let Some(original) = &card.follows {
                let Some(original_card) = cards_by_id.get(original.as_str()) else {
                    bail!("card {} follows unknown card `{original}`", card.id);
                };
                if !original_card.followed_by.contains(&card.id) {
                    bail!(
                        "card {} follows `{original}` but that card does not list it as a follow-up",
                        card.id
                    );
                }
            }
            for follow_up in &card.followed_by {
                let Some(follow_card) = cards_by_id.get(follow_up.as_str()) else {
                    bail!("card {} lists unknown follow-up `{follow_up}`", card.id);
                };
                if follow_card.follows.as_deref() != Some(card.id.as_str()) {
                    bail!(
                        "card {} lists follow-up `{follow_up}` but that card follows `{}`",
                        card.id,
                        follow_card.follows.as_deref().unwrap_or("nothing")
                    );
                }
            }
            // Follow chains must not cycle.
            let mut seen = std::collections::BTreeSet::new();
            let mut current = card.follows.clone();
            while let Some(id) = current {
                if !seen.insert(id.clone()) {
                    bail!("card {} has a follow-up link cycle through `{id}`", card.id);
                }
                current = cards_by_id
                    .get(id.as_str())
                    .and_then(|next| next.follows.clone());
            }
        }
        for event in &events {
            if let Some(card_id) = &event.card
                && !card_ids.contains(card_id.as_str())
            {
                bail!("event {} references unknown card `{card_id}`", event.id);
            }
            // The kind-agnostic check in Event::validate cannot tell a task
            // transition from a batch one; cross-check the journal against the
            // card kind that owns each event.
            let (Some(card_id), Some(from)) = (&event.card, event.from) else {
                continue;
            };
            let Ok(action) = event.action.parse::<mdboard_core::process::Action>() else {
                continue;
            };
            if !action.is_state_transition() {
                continue;
            }
            let Some(card) = cards.iter().find(|card| &card.id == card_id) else {
                continue;
            };
            if action == mdboard_core::process::Action::Unblock {
                if from != mdboard_core::process::State::Blocked {
                    bail!(
                        "event {} records unblock from `{from}` instead of blocked",
                        event.id
                    );
                }
                continue;
            }
            // A card's kind evolves (proposal -> batch), so match the pair
            // against the card's kind family rather than its current kind alone.
            let legal = event.to.is_some_and(|to| {
                mdboard_core::process::TRANSITIONS.iter().any(|rule| {
                    rule.action == action
                        && rule.from == from
                        && rule.to == to
                        && match card.kind {
                            mdboard_core::process::Kind::Task => {
                                rule.from_kind == mdboard_core::process::Kind::Task
                            }
                            _ => matches!(
                                rule.from_kind,
                                mdboard_core::process::Kind::Proposal
                                    | mdboard_core::process::Kind::Batch
                            ),
                        }
                }) || mdboard_core::process::is_legacy_transition_pair(action, from, to)
            });
            if !legal {
                bail!(
                    "event {} records an illegal `{}` from `{from}` for {} (kind {:?})",
                    event.id,
                    event.action,
                    card.id,
                    card.kind
                );
            }
        }
        for review in &reviews {
            if !card_ids.contains(review.batch.as_str()) {
                bail!(
                    "review {} references unknown card `{}`",
                    review.id,
                    review.batch
                );
            }
        }
        for vote in &votes {
            if !card_ids.contains(vote.card.as_str()) {
                bail!("vote {} references unknown card `{}`", vote.id, vote.card);
            }
        }
        for meeting in &meetings {
            for card in &meeting.linked_cards {
                if !card_ids.contains(card.as_str()) {
                    bail!("meeting {} references unknown card `{card}`", meeting.id);
                }
            }
        }
        for order in &orders {
            order.validate()?;
            if !order_ids.insert(order.id.clone()) {
                bail!("duplicate order id `{}`", order.id);
            }
            for card in &order.scope.cards {
                if !card_ids.contains(card.as_str()) {
                    bail!("order `{}` references unknown card `{card}`", order.id);
                }
            }
        }

        Ok(Self {
            root: root.to_path_buf(),
            canonical_root,
            schema: file.schema,
            version: file.mdboard,
            policy,
            paths: file.board,
            changelog: file.changelog,
            review: file.review,
            auto_audit: file.auto_audit,
            cards,
            card_paths,
            events,
            meetings,
            reviews,
            votes,
            orders,
            rotations,
            upstream,
            roadmap_override,
            plugins: file.plugins,
            config_path,
        })
    }

    #[must_use]
    pub fn process_root(&self) -> PathBuf {
        self.root.join(&self.paths.root)
    }

    #[must_use]
    pub fn cards_dir(&self) -> PathBuf {
        self.process_root().join(&self.paths.cards)
    }

    #[must_use]
    pub fn attachments_root(&self) -> PathBuf {
        self.process_root().join(&self.paths.attachments)
    }

    /// Directory holding one card's attachments.
    ///
    /// Card ids are path segments after stripping the leading `#`; ids with path
    /// separators or parent components are rejected by [`Self::attachment_path`].
    pub fn attachments_dir(&self, id: &str) -> Result<PathBuf> {
        let root = self.attachments_root();
        let canonical_root = if root.exists() {
            let canonical_root = root.canonicalize()?;
            if !canonical_root.starts_with(&self.canonical_root) {
                bail!("attachments root escapes the project root");
            }
            Some(canonical_root)
        } else {
            None
        };
        let candidate = root.join(attachment_slug(id)?);
        if candidate.exists() {
            let resolved = candidate.canonicalize()?;
            if let Some(canonical_root) = canonical_root
                && !resolved.starts_with(&canonical_root)
            {
                bail!(
                    "attachment directory escapes the attachments root: {}",
                    candidate.display()
                );
            }
        }
        Ok(candidate)
    }

    /// Resolve a card attachment name without allowing it to escape the card's
    /// attachment directory.
    pub fn attachment_path(&self, id: &str, name: &str) -> Result<PathBuf> {
        let slug = attachment_slug(id)?;
        if name.trim().is_empty() {
            bail!("attachment name must not be empty");
        }
        let relative = Path::new(name);
        if relative.is_absolute()
            || relative
                .components()
                .any(|part| !matches!(part, std::path::Component::Normal(_)))
        {
            bail!("attachment path must be relative to the card's attachment directory");
        }
        let dir = self.attachments_dir(slug)?;
        let path = dir.join(relative);
        let root = dir.canonicalize().unwrap_or_else(|_| dir.clone());
        if path.exists() {
            let resolved = path.canonicalize()?;
            if !resolved.starts_with(&root) {
                bail!("attachment escapes the card directory: {}", path.display());
            }
        } else if let Some(parent) = path.parent()
            && parent.exists()
        {
            let resolved = parent.canonicalize()?;
            if !resolved.starts_with(&root) {
                bail!(
                    "attachment parent escapes the card directory: {}",
                    parent.display()
                );
            }
        }
        Ok(path)
    }

    /// List files under one card's attachment directory, recursively.
    pub fn attachment_files(&self, id: &str) -> Result<Vec<PathBuf>> {
        if !self.attachments_root().exists() {
            return Ok(Vec::new());
        }
        let dir = self.attachments_dir(id)?;
        if !dir.exists() {
            return Ok(Vec::new());
        }
        let mut files = Vec::new();
        collect_files(&dir, &mut files)?;
        files.sort();
        Ok(files)
    }

    /// Repository-relative prefix for all attachment references.
    #[must_use]
    pub fn attachment_prefix(&self) -> String {
        format!(
            "{}/{}/",
            self.paths.root.trim_end_matches('/'),
            self.paths.attachments.trim_matches('/')
        )
    }

    #[must_use]
    pub fn find(&self, id: &str) -> Option<&ProcessCard> {
        let normalized = if id.starts_with('#') {
            id.to_owned()
        } else {
            format!("#{id}")
        };
        self.cards.iter().find(|card| card.id == normalized)
    }

    pub fn find_mut(&mut self, id: &str) -> Option<&mut ProcessCard> {
        let normalized = if id.starts_with('#') {
            id.to_owned()
        } else {
            format!("#{id}")
        };
        self.cards.iter_mut().find(|card| card.id == normalized)
    }

    pub fn require(&self, id: &str) -> Result<&ProcessCard> {
        self.find(id)
            .with_context(|| format!("card `{id}` not found"))
    }

    pub fn require_mut(&mut self, id: &str) -> Result<&mut ProcessCard> {
        self.find_mut(id)
            .with_context(|| format!("card `{id}` not found"))
    }

    #[must_use]
    pub fn roadmap_count(&self) -> u32 {
        let count = self
            .cards
            .iter()
            .filter(|card| card.kind.is_batch_like() && card.counts_as_roadmap())
            .count();
        u32::try_from(count).unwrap_or(u32::MAX)
    }

    pub fn active_batches(&self) -> impl Iterator<Item = &ProcessCard> {
        self.cards
            .iter()
            .filter(|card| card.kind.is_batch_like() && card.state.is_batch_active())
    }

    /// Active batches in deterministic priority order.
    ///
    /// `doing` is the batch actually being worked on, followed by breakdown
    /// and handover. Roadmap cards are committed but not active. Ties are
    /// ordered by card ID.
    pub fn active_batches_in_priority_order(&self) -> Vec<&ProcessCard> {
        let mut active = self.active_batches().collect::<Vec<_>>();
        active.sort_by_key(|card| {
            let priority = match card.state {
                mdboard_core::process::State::Doing => 0,
                mdboard_core::process::State::Breakdown => 1,
                mdboard_core::process::State::Handover => 2,
                _ => 3,
            };
            (priority, card.id.clone())
        });
        active
    }

    pub fn working_tasks(&self) -> impl Iterator<Item = &ProcessCard> {
        self.cards.iter().filter(|card| {
            card.kind == mdboard_core::process::Kind::Task && card.state.is_task_active()
        })
    }

    #[must_use]
    pub fn roadmap_limit(&self) -> u32 {
        self.policy
            .effective_roadmap_limit(self.roadmap_override.as_ref(), &now())
    }

    #[must_use]
    pub fn estimated_cost_eur(&self) -> f64 {
        let weighted: f64 = self
            .cards
            .iter()
            .filter(|card| card.kind.is_batch_like() && card.counts_as_roadmap())
            .filter_map(|card| card.estimate.as_ref())
            .map(|estimate| estimate.tokens.weighted)
            .sum();
        self.policy.costs.estimated_cost_eur(weighted)
    }

    pub fn is_public(&self, card: &ProcessCard) -> bool {
        if card.visibility == mdboard_core::process::Visibility::Private {
            return false;
        }
        let mut parent = card.parent.as_deref();
        while let Some(id) = parent {
            let Some(parent_card) = self.find(id) else {
                return false;
            };
            if parent_card.visibility == mdboard_core::process::Visibility::Private {
                return false;
            }
            parent = parent_card.parent.as_deref();
        }
        true
    }

    pub fn save_card(&mut self, card: &mut ProcessCard) -> Result<()> {
        invalidate_cache(&self.root);
        card.updated_at = now_precise();
        card.ensure_automatic_labels();
        card.validate()?;
        let path = self
            .card_paths
            .get(&card.id)
            .cloned()
            .unwrap_or_else(|| self.cards_dir().join(card_file_name(&card.id)));
        write_board_text(&self.canonical_root, &path, &card.to_markdown()?)?;
        if !self.card_paths.contains_key(&card.id) {
            self.card_paths.insert(card.id.clone(), path);
            self.cards.push(card.clone());
            self.cards.sort_by(|a, b| a.id.cmp(&b.id));
        } else if let Some(existing) = self.find_mut(&card.id) {
            *existing = card.clone();
        }
        Ok(())
    }

    pub fn create_card(&mut self, mut card: ProcessCard) -> Result<()> {
        invalidate_cache(&self.root);
        if self.card_paths.contains_key(&card.id) {
            bail!("card `{}` already exists", card.id);
        }
        card.ensure_automatic_labels();
        card.validate()?;
        let path = self.cards_dir().join(card_file_name(&card.id));
        if path.exists() {
            bail!("card file {} is already in use", path.display());
        }
        write_board_text(&self.canonical_root, &path, &card.to_markdown()?)?;
        self.card_paths.insert(card.id.clone(), path);
        self.cards.push(card);
        self.cards.sort_by(|a, b| a.id.cmp(&b.id));
        Ok(())
    }

    pub fn write_event(&mut self, event: &Event) -> Result<()> {
        invalidate_cache(&self.root);
        event.validate()?;
        let id = safe_file_id(&event.id)?;
        let path = self
            .process_root()
            .join(&self.paths.events)
            .join(format!("{id}.md"));
        write_board_text(&self.canonical_root, &path, &yaml_markdown(event)?)?;
        if let Some(existing) = self.events.iter_mut().find(|item| item.id == event.id) {
            *existing = event.clone();
        } else {
            self.events.push(event.clone());
        }
        Ok(())
    }

    pub fn write_meeting(&mut self, meeting: &Meeting) -> Result<()> {
        invalidate_cache(&self.root);
        meeting.validate()?;
        let id = safe_file_id(&meeting.id)?;
        let path = self
            .process_root()
            .join(&self.paths.meetings)
            .join(format!("{id}.md"));
        write_board_text(&self.canonical_root, &path, &yaml_markdown(meeting)?)?;
        if let Some(existing) = self.meetings.iter_mut().find(|item| item.id == meeting.id) {
            *existing = meeting.clone();
        } else {
            self.meetings.push(meeting.clone());
        }
        Ok(())
    }

    pub fn write_review(&mut self, review: &ReviewArtifact) -> Result<()> {
        review.validate()?;
        let id = safe_file_id(&review.id)?;
        let path = self
            .process_root()
            .join(&self.paths.reviews)
            .join(format!("{id}.md"));
        write_board_text(&self.canonical_root, &path, &yaml_markdown(review)?)?;
        if let Some(existing) = self.reviews.iter_mut().find(|item| item.id == review.id) {
            *existing = review.clone();
        } else {
            self.reviews.push(review.clone());
        }
        Ok(())
    }

    pub fn write_upstream(&mut self, record: &UpstreamRecord) -> Result<()> {
        record.validate()?;
        let path = self.process_root().join(&self.paths.upstream);
        write_board_text(&self.canonical_root, &path, &yaml_markdown(record)?)?;
        self.upstream = Some(record.clone());
        Ok(())
    }

    pub fn write_roadmap_override(&mut self, record: Option<&RoadmapOverride>) -> Result<()> {
        let path = self.process_root().join(&self.paths.roadmap_override);
        if let Some(record) = record {
            record.validate()?;
            write_board_text(&self.canonical_root, &path, &yaml_markdown(record)?)?;
        } else if path.exists() {
            ensure_contained(&self.canonical_root, &path)?;
            fs::remove_file(&path).with_context(|| format!("cannot remove {}", path.display()))?;
        }
        self.roadmap_override = record.cloned();
        Ok(())
    }

    pub fn write_report(&self, batch: &ProcessCard, body: &str) -> Result<PathBuf> {
        let path = self
            .process_root()
            .join(&self.paths.reports)
            .join(format!("R{}.md", batch.id.trim_start_matches('#')));
        write_board_text(&self.canonical_root, &path, body)?;
        Ok(path)
    }

    pub fn append_changelog(&self, batch: &ProcessCard, _report: &Path) -> Result<()> {
        if !self.is_public(batch) {
            return Ok(());
        }
        // Audit cards are internal verification records, not user-facing changes.
        if batch.kind == mdboard_core::process::Kind::Audit {
            return Ok(());
        }
        let configured = Path::new(&self.changelog.directory);
        if configured.is_absolute()
            || configured.components().any(|component| {
                matches!(
                    component,
                    std::path::Component::ParentDir
                        | std::path::Component::RootDir
                        | std::path::Component::Prefix(_)
                )
            })
        {
            bail!("changelog directory must stay inside the board");
        }
        let directory = self.root.join(configured);
        // Refuse an escaping (possibly symlinked) destination before creating it.
        ensure_contained(&self.canonical_root, &directory.join("entry.md"))?;
        // Resolve the deepest existing ancestor before creating anything, so a
        // destination inside the configured board root is refused untouched.
        let canonical_board = self.process_root().canonicalize()?;
        let mut probe = Some(directory.as_path());
        while let Some(candidate) = probe {
            if candidate.exists() {
                if candidate.canonicalize()?.starts_with(&canonical_board) {
                    bail!("changelog directory must stay outside the board");
                }
                break;
            }
            probe = candidate.parent();
        }
        let entry = directory.join(format!("R{}.md", batch.id.trim_start_matches('#')));
        let path = self.root.join("CHANGELOG.md");
        // Never follow a repository-controlled symlink: a link to an outside
        // file would copy its bytes into the tracked changelog. Check every
        // destination before mutating anything.
        if fs::symlink_metadata(&path)
            .map(|metadata| metadata.file_type().is_symlink())
            .unwrap_or(false)
        {
            bail!("CHANGELOG.md must not be a symlink");
        }
        let mut text = if path.exists() {
            fs::read_to_string(&path)?
        } else {
            "# Changelog\n\n## [Unreleased]\n\n".to_owned()
        };
        if !text.contains("## [Unreleased]") {
            let marker = "# Changelog";
            if let Some(index) = text.find(marker) {
                let insert = index + marker.len();
                text.insert_str(insert, "\n\n## [Unreleased]\n");
            } else {
                text = format!("# Changelog\n\n## [Unreleased]\n\n{text}");
            }
        }
        let summary = batch
            .body
            .lines()
            .map(str::trim)
            .find(|line| !line.is_empty() && !line.starts_with('#'))
            .unwrap_or("Completed.");
        let public = format!(
            "# {}\n\n## Before\n\n{}\n\n## Change\n\n{}\n\n## Now\n\nSee the card report and commit history.\n\n## CLI\n\nSee the card report.\n\n## Source files\n\nSee the card report.\n\n## Verification\n\nSee the card report.\n\n## Limitations\n\nGenerated from card metadata; review the card for details.\n",
            batch.title,
            summary,
            batch.body.trim()
        );
        let entry_existed = entry.exists();
        let created_directory = !directory.exists();
        std::fs::create_dir_all(&directory)?;
        let canonical_directory = directory.canonicalize()?;
        let canonical_board = self.process_root().canonicalize()?;
        if !canonical_directory.starts_with(&self.canonical_root)
            || canonical_directory.starts_with(&canonical_board)
        {
            bail!("changelog directory must stay outside the board");
        }
        write_board_text(&self.canonical_root, &entry, &public)?;
        let category = match batch.change_type.as_deref() {
            Some(value) => value,
            None => match batch.kind {
                mdboard_core::process::Kind::Defect => "Fixed",
                mdboard_core::process::Kind::Proposal => "Changed",
                mdboard_core::process::Kind::Research => "Maintained",
                mdboard_core::process::Kind::Audit | mdboard_core::process::Kind::Fix => "Fixed",
                _ => "Added",
            },
        };
        let title = batch.title.replace('\n', " ");
        let link = format!(
            "{}/{}",
            self.changelog.directory.trim_end_matches('/'),
            entry.file_name().unwrap_or_default().to_string_lossy()
        );
        if text.contains(&format!("({link})")) {
            return Ok(());
        }
        let bullet = format!("- {title} ([{}]({link}))", batch.id);
        let Some(unreleased) = text.find("## [Unreleased]") else {
            write_board_text(&self.canonical_root, &path, &text)?;
            return Ok(());
        };
        let after = unreleased + "## [Unreleased]".len();
        let rest = &text[after..];
        let scope_end = rest
            .find("\n## [")
            .or_else(|| rest.find("\n## "))
            .unwrap_or(rest.len());
        let unreleased_scope = &rest[..scope_end];
        let category_heading = format!("### {category}");
        let mut heading_at = None;
        let mut offset = 0_usize;
        for line in unreleased_scope.split_inclusive('\n') {
            let trimmed = line.trim_end_matches(['\r', '\n']).trim();
            // Accept a qualifier after the category (`### Added (experimental)`)
            // but never a different category (`### Additional notes`).
            let matches = trimmed == category_heading
                || trimmed.strip_prefix(&category_heading).is_some_and(|rest| {
                    rest.starts_with(char::is_whitespace) || rest.starts_with('(')
                });
            if matches {
                heading_at = Some((offset, line.len(), line.ends_with('\n')));
                break;
            }
            offset += line.len();
        }
        if let Some((line_start, line_len, terminated)) = heading_at {
            let insert = after + line_start + line_len;
            let separated = if terminated { "" } else { "\n" };
            text.insert_str(insert, &format!("{separated}{bullet}\n"));
        } else {
            // Insert after the Unreleased heading line, not after the marker,
            // so a qualifier such as ` - planned` stays on the heading line.
            let line_end = text[unreleased..]
                .find('\n')
                .map_or(text.len(), |offset| unreleased + offset + 1);
            let terminator = if text[..line_end].ends_with("\r\n") {
                "\r\n"
            } else if text[..line_end].ends_with('\n') {
                "\n"
            } else {
                ""
            };
            let eol = if terminator.is_empty() {
                "\n"
            } else {
                terminator
            };
            let prefix = if terminator.is_empty() {
                format!("{eol}{eol}")
            } else {
                eol.to_owned()
            };
            text.insert_str(
                line_end,
                &format!("{prefix}{category_heading}{eol}{eol}{bullet}{eol}"),
            );
        }
        if let Err(error) = write_board_text(&self.canonical_root, &path, &text) {
            if !entry_existed {
                let _ = std::fs::remove_file(&entry);
                if created_directory {
                    let _ = std::fs::remove_dir(&directory);
                }
            }
            return Err(error);
        }
        Ok(())
    }

    pub fn next_idea_or_batch_id(&self) -> Result<String> {
        let max = self
            .cards
            .iter()
            .filter(|card| card.kind != mdboard_core::process::Kind::Task)
            .filter_map(|card| card.id.trim_start_matches('#').parse::<u64>().ok())
            .max()
            .unwrap_or(0);
        let next = max
            .checked_add(1)
            .ok_or_else(|| anyhow::anyhow!("idea/batch id space exhausted at {max}"))?;
        Ok(format!("#{next:04}"))
    }

    pub fn next_task_id(&self, parent: &str) -> Result<String> {
        let parent = format!("#{}", parent.trim_start_matches('#'));
        let prefix = format!("{parent}-");
        let max = self
            .cards
            .iter()
            .filter_map(|card| card.id.strip_prefix(&prefix))
            .filter_map(|suffix| suffix.parse::<u64>().ok())
            .max()
            .unwrap_or(0);
        let next = max
            .checked_add(1)
            .ok_or_else(|| anyhow::anyhow!("task id space exhausted for {parent} at {max}"))?;
        Ok(format!("{parent}-{next:02}"))
    }

    pub fn next_meeting_id(&self, batch: &str) -> Result<String> {
        let prefix = format!("M{}-", batch.trim_start_matches('#'));
        let max = self
            .meetings
            .iter()
            .filter_map(|meeting| meeting.id.strip_prefix(&prefix))
            .filter_map(|suffix| suffix.parse::<u64>().ok())
            .max()
            .unwrap_or(0);
        let next = max
            .checked_add(1)
            .ok_or_else(|| anyhow::anyhow!("meeting id space exhausted for {prefix} at {max}"))?;
        Ok(format!("{prefix}{next:02}"))
    }

    pub fn next_review_id(&self, batch: &str, round: u32) -> Result<String> {
        let prefix = format!("RV-{}-{round:02}-", batch.trim_start_matches('#'));
        let max = self
            .reviews
            .iter()
            .filter_map(|review| review.id.strip_prefix(&prefix))
            .filter_map(|suffix| suffix.parse::<u64>().ok())
            .max()
            .unwrap_or(0);
        let next = max
            .checked_add(1)
            .ok_or_else(|| anyhow::anyhow!("review id space exhausted for {prefix} at {max}"))?;
        Ok(format!("{prefix}{next:02}"))
    }

    pub fn next_event_id(&self, action: &str, card: Option<&str>) -> String {
        let stamp = chrono::Utc::now().timestamp_nanos_opt().unwrap_or_default();
        let card = card
            .map(|id| id.trim_start_matches('#').to_owned())
            .unwrap_or_else(|| "board".to_owned());
        let mut candidate = format!("E-{stamp}-{card}-{action}");
        let mut suffix = 1_u32;
        while self.events.iter().any(|event| event.id == candidate) {
            candidate = format!("E-{stamp}-{card}-{action}-{suffix}");
            suffix += 1;
        }
        candidate
    }

    #[must_use]
    pub fn history(&self, id: &str) -> Vec<&Event> {
        let id = format!("#{}", id.trim_start_matches('#'));
        self.events
            .iter()
            .filter(|event| event.card.as_deref() == Some(id.as_str()))
            .collect()
    }

    #[must_use]
    pub fn pending_meetings(&self) -> Vec<&Meeting> {
        self.meetings
            .iter()
            .filter(|meeting| {
                matches!(
                    meeting.status,
                    mdboard_core::process::MeetingStatus::Pending
                        | mdboard_core::process::MeetingStatus::Deferred
                )
            })
            .collect()
    }

    #[must_use]
    pub fn open_clarification_count(&self, batch: &str) -> usize {
        let batch = format!("#{}", batch.trim_start_matches('#'));
        self.meetings
            .iter()
            .filter(|meeting| {
                meeting.kind == mdboard_core::process::MeetingKind::BreakdownClarification
                    && meeting.linked_cards.iter().any(|id| id == &batch)
                    && matches!(
                        meeting.status,
                        mdboard_core::process::MeetingStatus::Pending
                            | mdboard_core::process::MeetingStatus::Deferred
                    )
                    && meeting.questions.iter().any(|question| !question.resolved)
            })
            .count()
    }

    /// The review round of the batch's current handover. Each `handover`
    /// transition opens a new round, and every reviewer of that handover
    /// contributes artifacts to the same round.
    #[must_use]
    pub fn current_review_round(&self, batch: &str) -> u32 {
        let batch = format!("#{}", batch.trim_start_matches('#'));
        let handovers = self
            .events
            .iter()
            .filter(|event| {
                event.card.as_deref() == Some(batch.as_str()) && event.action == "handover"
            })
            .count();
        if handovers > 0 {
            return handovers as u32;
        }
        self.reviews
            .iter()
            .filter(|review| review.batch == batch)
            .map(|review| review.round)
            .max()
            .unwrap_or(1)
    }

    #[must_use]
    pub fn accepted_review_for(&self, batch: &str, initiator: &str) -> Option<&ReviewArtifact> {
        let round = self.current_review_round(batch);
        let batch = format!("#{}", batch.trim_start_matches('#'));
        let latest = self
            .reviews
            .iter()
            .filter(|review| {
                review.batch == batch
                    && review.round == round
                    && self.review_is_current(review, &batch)
            })
            .collect::<Vec<_>>();
        if latest
            .iter()
            .any(|review| review.verdict == mdboard_core::process::Verdict::ChangesRequired)
        {
            return None;
        }
        latest.into_iter().find(|review| {
            // The policy decides four-eyes, not a flag stored in the artifact:
            // a hand-edited review must not be able to relax it.
            review.verdict == mdboard_core::process::Verdict::Accepted
                && (review.reviewer != initiator || review.forced || !self.review.four_eyes)
        })
    }

    fn event_instant(
        event: &mdboard_core::process::Event,
    ) -> Option<chrono::DateTime<chrono::Utc>> {
        chrono::DateTime::parse_from_rfc3339(event.at.trim())
            .ok()
            .map(|at| at.with_timezone(&chrono::Utc))
    }

    fn latest_event_at(&self, action: &str) -> Option<chrono::DateTime<chrono::Utc>> {
        self.events
            .iter()
            .filter(|event| event.action == action)
            .filter_map(Self::event_instant)
            .max()
    }

    /// Number of entries into refine (refine or request-changes), i.e. the
    /// current refinement cycle. Rework starts a fresh questionnaire.
    pub fn refine_cycle(&self, card: &str) -> u32 {
        self.events
            .iter()
            .filter(|event| {
                event.card.as_deref() == Some(card)
                    && event.to == Some(mdboard_core::process::State::Refine)
                    && matches!(event.action.as_str(), "refine" | "request-changes")
            })
            .count() as u32
    }

    fn latest_refine_at(&self, card: &str) -> Option<chrono::DateTime<chrono::Utc>> {
        self.events
            .iter()
            .filter(|event| {
                event.card.as_deref() == Some(card)
                    && event.to == Some(mdboard_core::process::State::Refine)
                    && matches!(event.action.as_str(), "refine" | "request-changes")
            })
            .filter_map(Self::event_instant)
            .max()
    }

    fn questionnaire_event(&self, card: &str, action: &str, cycle: u32) -> bool {
        self.events.iter().any(|event| {
            event.action == action
                && event.card.as_deref() == Some(card)
                && event
                    .metadata
                    .get("cycle")
                    .is_some_and(|value| value.parse::<u32>().ok() == Some(cycle))
        })
    }

    /// Whether the questionnaire policy applies to this refinement cycle.
    pub fn questionnaire_required(&self, card: &mdboard_core::process::ProcessCard) -> bool {
        if !card.kind.is_intent() {
            return false;
        }
        let Some(policy_at) = self.latest_event_at("refinement-policy-enabled") else {
            return false;
        };
        self.latest_refine_at(&card.id)
            .is_some_and(|refined| refined >= policy_at)
    }

    pub fn questionnaire_started(&self, card: &str) -> bool {
        self.questionnaire_event(
            card,
            "refinement-questionnaire-started",
            self.refine_cycle(card),
        )
    }

    pub fn questionnaire_agreed(&self, card: &str) -> bool {
        self.questionnaire_event(
            card,
            "refinement-questionnaire-agreed",
            self.refine_cycle(card),
        )
    }

    /// Total questions recorded by the latest round event.
    pub fn questionnaire_questions(&self, card: &str) -> u32 {
        let cycle = self.refine_cycle(card);
        self.events
            .iter()
            .filter(|event| {
                event.action == "refinement-questionnaire-round"
                    && event.card.as_deref() == Some(card)
                    && event
                        .metadata
                        .get("cycle")
                        .is_some_and(|value| value.parse::<u32>().ok() == Some(cycle))
            })
            .filter_map(|event| event.metadata.get("questions")?.parse::<u32>().ok())
            .max()
            .unwrap_or(0)
    }

    /// A recorded reduction decision, if the agent judged the work trivial.
    pub fn questionnaire_reduced_to(&self, card: &str) -> Option<u32> {
        let cycle = self.refine_cycle(card);
        self.events
            .iter()
            .rev()
            .find(|event| {
                event.action == "refinement-questionnaire-reduced"
                    && event.card.as_deref() == Some(card)
                    && event
                        .metadata
                        .get("cycle")
                        .is_some_and(|value| value.parse::<u32>().ok() == Some(cycle))
            })
            .and_then(|event| event.metadata.get("questions")?.parse::<u32>().ok())
    }

    pub fn questionnaire_complete(&self, card: &str) -> bool {
        if !self.questionnaire_started(card) || !self.questionnaire_agreed(card) {
            return false;
        }
        let questions = self.questionnaire_questions(card);
        questions >= self.policy.refinement.minimum_questions
            || self
                .questionnaire_reduced_to(card)
                .is_some_and(|reduced| reduced > 0)
    }

    /// Whether a review artifact was recorded at or after the batch's latest
    /// handover. A stored `round` label alone cannot prove this: legacy artifacts
    /// can carry a label equal to the handover count while predating the handover.
    fn review_is_current(&self, review: &ReviewArtifact, batch: &str) -> bool {
        let Some(handover) = self
            .events
            .iter()
            .filter(|event| event.action == "handover" && event.card.as_deref() == Some(batch))
            .filter_map(event_instant)
            .max()
        else {
            return true;
        };
        let recorded = self
            .events
            .iter()
            .find(|event| {
                event.action == "review"
                    && event.card.as_deref() == Some(batch)
                    && review_id_from_event(event) == Some(review.id.as_str())
            })
            .and_then(event_instant)
            .or_else(|| {
                chrono::DateTime::parse_from_rfc3339(review.created_at.trim())
                    .ok()
                    .map(|at| at.with_timezone(&chrono::Utc))
            });
        recorded.is_some_and(|recorded| recorded >= handover)
    }

    /// Plan the repair of review artifacts written under the legacy per-artifact
    /// round counter.
    ///
    /// The round of an artifact is the number of `handover` events of its batch
    /// that happened before the artifact was recorded. Events are ordered by the
    /// nanosecond prefix of their id, so a handover and a review written within
    /// the same second still have a defined order; only artifacts whose review
    /// event is missing fall back to `created_at`. Planning never writes, and it
    /// refuses a round it cannot derive unambiguously.
    pub fn plan_review_round_repair(&self) -> Result<ReviewRoundRepair> {
        let mut handovers: BTreeMap<&str, Vec<HandoverMark>> = BTreeMap::new();
        let mut review_events: BTreeMap<&str, ReviewEventMark<'_>> = BTreeMap::new();
        for event in &self.events {
            let Some(card) = event.card.as_deref() else {
                continue;
            };
            match event.action.as_str() {
                "handover" => {
                    handovers.entry(card).or_default().push(HandoverMark {
                        nanoseconds: event_id_nanoseconds(event),
                        at: event_instant(event),
                    });
                }
                "review" => {
                    if let Some(review_id) = review_id_from_event(event) {
                        review_events.insert(
                            review_id,
                            ReviewEventMark {
                                nanoseconds: event_id_nanoseconds(event),
                                at: event_instant(event),
                                card,
                            },
                        );
                    }
                }
                _ => {}
            }
        }

        let mut repair = ReviewRoundRepair::default();
        let mut ambiguous = Vec::new();
        for review in &self.reviews {
            let Some(marks) = handovers.get(review.batch.as_str()) else {
                // Without handover events the current model falls back to the
                // highest recorded round, so there is nothing to derive.
                continue;
            };
            let created = chrono::DateTime::parse_from_rfc3339(review.created_at.trim())
                .with_context(|| format!("review {} has no usable created_at", review.id))?
                .with_timezone(&chrono::Utc);
            let (round, exact) = match review_events.get(review.id.as_str()) {
                // The board recorded the artifact's own event: count the
                // handovers that precede it, in event order.
                Some(mark) if mark.card == review.batch => {
                    let review_at = mark.at.with_context(|| {
                        format!("review event for {} has no usable timestamp", review.id)
                    })?;
                    let mut count = 0u32;
                    let mut same_second = false;
                    for handover in marks {
                        match (mark.nanoseconds, handover.nanoseconds) {
                            // Both sides carry the nanosecond id prefix, so the
                            // order is exact even inside one wall-clock second.
                            (Some(review_ns), Some(handover_ns)) => {
                                if handover_ns < review_ns {
                                    count += 1;
                                }
                            }
                            // A legacy id only has whole-second precision. The
                            // order is unknown when both fall in the same second.
                            _ => {
                                let Some(at) = handover.at else {
                                    same_second = true;
                                    break;
                                };
                                if same_second_of(at, review_at) {
                                    same_second = true;
                                    break;
                                }
                                if at < review_at {
                                    count += 1;
                                }
                            }
                        }
                    }
                    if same_second {
                        ambiguous.push(format!(
                            "review {} and a handover of {} share one wall-clock second; their order is unknown",
                            review.id, review.batch
                        ));
                        continue;
                    }
                    (count, false)
                }
                _ => {
                    // No review event: compare the artifact timestamp with the
                    // handover instants. A handover in the same second makes the
                    // order unknown, so the repair refuses instead of guessing.
                    let mut count = 0u32;
                    let mut at_a_handover = false;
                    let mut same_second = false;
                    for handover in marks {
                        let Some(at) = handover.at else {
                            same_second = true;
                            break;
                        };
                        if at == created {
                            at_a_handover = true;
                        } else if same_second_of(at, created) {
                            same_second = true;
                        }
                        if at <= created {
                            count += 1;
                        }
                    }
                    if same_second {
                        ambiguous.push(format!(
                            "review {} was created in the same wall-clock second as a handover of {}; their order is unknown",
                            review.id, review.batch
                        ));
                        continue;
                    }
                    (count, at_a_handover)
                }
            };
            if round == review.round {
                // Already aligned: nothing to derive, nothing to guess.
                continue;
            }
            if exact {
                ambiguous.push(format!(
                    "review {} was created at the exact instant of a handover of {}",
                    review.id, review.batch
                ));
                continue;
            }
            if round == 0 {
                ambiguous.push(format!(
                    "review {} was created before the first handover of {}",
                    review.id, review.batch
                ));
                continue;
            }
            let blocked = self.reviews.iter().any(|other| {
                other.batch == review.batch
                    && other.round == round
                    && other.verdict == mdboard_core::process::Verdict::ChangesRequired
            });
            if blocked {
                // Moving the artifact would hide a blocking finding behind it;
                // the batch must stay failing.
                repair.kept_failing.push(review.id.clone());
                continue;
            }
            repair.rewrites.push(ReviewRoundRewrite {
                review_id: review.id.clone(),
                batch: review.batch.clone(),
                from: review.round,
                to: round,
                note: format!(
                    "review round migrated from {} to {} (handover round)",
                    review.round, round
                ),
            });
        }
        if !ambiguous.is_empty() {
            bail!(
                "cannot derive review rounds safely; nothing was written:\n- {}",
                ambiguous.join("\n- ")
            );
        }
        Ok(repair)
    }

    /// Apply a planned repair. Only the `round` value and the `migration_note`
    /// change; every other field and every other byte of the artifact is kept.
    pub fn apply_review_round_repair(&self, repair: &ReviewRoundRepair) -> Result<()> {
        for rewrite in &repair.rewrites {
            let original = self
                .reviews
                .iter()
                .find(|review| review.id == rewrite.review_id)
                .with_context(|| {
                    format!("review {} vanished during the repair", rewrite.review_id)
                })?;
            let path = self
                .process_root()
                .join(&self.paths.reviews)
                .join(format!("{}.md", safe_file_id(&rewrite.review_id)?));
            let text = fs::read_to_string(&path)
                .with_context(|| format!("cannot read {}", path.display()))?;
            let patched = patch_review_round(&text, original, rewrite)?;
            write_board_text(&self.canonical_root, &path, &patched)
                .with_context(|| format!("cannot write {}", path.display()))?;
        }
        Ok(())
    }

    /// True when the latest iteration merge has no later cleanup acknowledgement.
    #[must_use]
    pub fn pending_cleanup_prompt(&self) -> bool {
        fn instant(at: &str) -> Option<chrono::DateTime<chrono::Utc>> {
            chrono::DateTime::parse_from_rfc3339(at.trim())
                .ok()
                .map(|value| value.with_timezone(&chrono::Utc))
        }
        let merged = self
            .events
            .iter()
            .filter(|event| event.action == "upstream-merge")
            .filter_map(|event| instant(&event.at))
            .max();
        let Some(merged) = merged else {
            return false;
        };
        let acknowledged = self
            .events
            .iter()
            .filter(|event| event.action == "cleanup-ack")
            .filter_map(|event| instant(&event.at))
            .max();
        acknowledged.is_none_or(|acknowledged| acknowledged < merged)
    }

    pub fn write_vote(&mut self, vote: &Vote) -> Result<()> {
        vote.validate()?;
        let id = safe_file_id(&vote.id)?;
        let path = self
            .process_root()
            .join(&self.paths.votes)
            .join(format!("{id}.md"));
        write_board_text(&self.canonical_root, &path, &yaml_markdown(vote)?)?;
        if let Some(existing) = self.votes.iter_mut().find(|item| item.id == vote.id) {
            *existing = vote.clone();
        } else {
            self.votes.push(vote.clone());
        }
        Ok(())
    }

    #[must_use]
    pub fn latest_vote_for(&self, card: &str) -> Option<&Vote> {
        let card = format!("#{}", card.trim_start_matches('#'));
        self.votes
            .iter()
            .filter(|vote| vote.card == card)
            .max_by_key(|vote| {
                chrono::DateTime::parse_from_rfc3339(&vote.opened_at)
                    .map(|value| value.timestamp_millis())
                    .unwrap_or(i64::MIN)
            })
    }

    pub fn next_vote_id(&self, card: &str) -> Result<String> {
        let prefix = format!("V-{}-", card.trim_start_matches('#'));
        let max = self
            .votes
            .iter()
            .filter_map(|vote| vote.id.strip_prefix(&prefix))
            .filter_map(|suffix| suffix.parse::<u64>().ok())
            .max()
            .unwrap_or(0);
        let next = max
            .checked_add(1)
            .ok_or_else(|| anyhow::anyhow!("vote id space exhausted for {prefix} at {max}"))?;
        Ok(format!("{prefix}{next:02}"))
    }

    pub fn write_order(&mut self, order: &Order) -> Result<()> {
        invalidate_cache(&self.root);
        order.validate()?;
        for card in &order.scope.cards {
            if !self.card_paths.contains_key(card) {
                bail!("order {} references unknown card `{card}`", order.id);
            }
        }
        let id = safe_file_id(&order.id)?;
        let path = self
            .process_root()
            .join(&self.paths.orders)
            .join(format!("{id}.md"));
        write_board_text(&self.canonical_root, &path, &order.to_markdown()?)?;
        if let Some(existing) = self.orders.iter_mut().find(|item| item.id == order.id) {
            *existing = order.clone();
        } else {
            self.orders.push(order.clone());
        }
        Ok(())
    }

    pub fn next_order_id(&self) -> Result<String> {
        let max = self
            .orders
            .iter()
            .filter_map(|order| order.id.strip_prefix("SO-"))
            .filter_map(|value| value.parse::<u32>().ok())
            .max()
            .unwrap_or(0);
        let next = max
            .checked_add(1)
            .ok_or_else(|| anyhow::anyhow!("order id space exhausted at SO-{max}"))?;
        Ok(format!("SO-{next:04}"))
    }

    #[must_use]
    pub fn active_orders(&self) -> Vec<&Order> {
        self.orders
            .iter()
            .filter(|order| order.status == mdboard_core::process::OrderStatus::Active)
            .collect()
    }

    #[must_use]
    pub fn applicable_orders(&self, card: &ProcessCard) -> Vec<&Order> {
        let today = chrono::Utc::now().date_naive().to_string();
        self.orders
            .iter()
            .filter(|order| order.applies_to(card, &today))
            .collect()
    }

    #[must_use]
    pub fn config_path(&self) -> &Path {
        &self.config_path
    }

    #[must_use]
    pub fn card_paths(&self) -> &BTreeMap<String, PathBuf> {
        &self.card_paths
    }

    #[must_use]
    pub fn all_ids(&self) -> BTreeSet<String> {
        self.cards.iter().map(|card| card.id.clone()).collect()
    }
}

/// Refuse to read a file that resolves outside the canonical board root.
///
/// The configured collection directories are checked once, but individual
/// entries (and `rotations.toml`) can be symlinks; canonicalising each opened
/// file keeps a link from leaking an outside file into the board.
fn ensure_read_contained(canonical_root: &Path, path: &Path) -> Result<()> {
    let canonical = path
        .canonicalize()
        .with_context(|| format!("cannot resolve {}", path.display()))?;
    if !canonical.starts_with(canonical_root) {
        bail!(
            "refusing to read {}: it resolves outside the board root {}",
            path.display(),
            canonical_root.display()
        );
    }
    Ok(())
}

fn load_rotations(
    process_root: &Path,
    canonical_process_root: &Path,
) -> Result<Option<RotationsFile>> {
    let path = process_root.join("rotations.toml");
    if !path.exists() {
        return Ok(None);
    }
    ensure_read_contained(canonical_process_root, &path)?;
    let text =
        fs::read_to_string(&path).with_context(|| format!("cannot read {}", path.display()))?;
    let file: RotationsFile =
        toml::from_str(&text).with_context(|| format!("cannot parse {}", path.display()))?;
    if file.schema != 1 {
        bail!("rotations.toml uses unsupported schema {}", file.schema);
    }
    for (key, rotation) in &file.rotations {
        if rotation.title.trim().is_empty()
            || rotation.description.trim().is_empty()
            || rotation.current.trim().is_empty()
        {
            bail!("rotation `{key}` is missing title, description or current holder");
        }
        if rotation.auto_rotate_days == Some(0) {
            bail!("rotation `{key}` auto_rotate_days must be greater than zero");
        }
        let canonical = |email: &str| {
            mdboard_core::process::canonical_email(email).unwrap_or_else(|| email.to_lowercase())
        };
        let mut effective: Vec<String> = file
            .people
            .values()
            .map(|person| canonical(&person.email))
            .filter(|email| {
                !rotation
                    .remove
                    .iter()
                    .any(|removed| &canonical(removed) == email)
            })
            .collect();
        effective.extend(rotation.add.iter().map(|person| canonical(&person.email)));
        if effective.iter().any(|email| email.trim().is_empty()) {
            bail!("rotation `{key}` has an empty participant e-mail");
        }
        let unique: BTreeSet<_> = effective.iter().collect();
        if unique.len() != effective.len() {
            bail!("rotation `{key}` has duplicate participants");
        }
        if !effective
            .iter()
            .any(|email| email == &rotation.current.to_lowercase())
        {
            bail!("rotation `{key}` current holder is not an effective participant");
        }
        for removed in &rotation.remove {
            if rotation
                .add
                .iter()
                .any(|person| person.email.eq_ignore_ascii_case(removed))
            {
                bail!("rotation `{key}` removes and adds `{removed}`");
            }
        }
    }
    Ok(Some(file))
}

fn load_orders(dir: &Path, canonical_process_root: &Path) -> Result<Vec<Order>> {
    if !dir.exists() {
        return Ok(Vec::new());
    }
    let mut orders = Vec::new();
    for entry in fs::read_dir(dir).with_context(|| format!("cannot read {}", dir.display()))? {
        let entry = entry?;
        let path = entry.path();
        let extension = path.extension().and_then(|value| value.to_str());
        match extension {
            Some("md") => {}
            Some(ext) if ext.eq_ignore_ascii_case("md") => bail!(
                "artifact file {} must use a lowercase .md extension",
                path.display()
            ),
            _ => continue,
        }
        ensure_read_contained(canonical_process_root, &path)?;
        let text =
            fs::read_to_string(&path).with_context(|| format!("cannot read {}", path.display()))?;
        let order = Order::parse(&path, &text)?;
        let stem = path
            .file_stem()
            .and_then(|stem| stem.to_str())
            .unwrap_or_default();
        if stem != order.id {
            bail!(
                "artifact file {} does not match id `{}`",
                path.display(),
                order.id
            );
        }
        orders.push(order);
    }
    orders.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(orders)
}

fn load_dir<T>(dir: &Path, canonical_process_root: &Path) -> Result<Vec<T>>
where
    T: for<'de> Deserialize<'de> + Validate,
{
    let mut items = Vec::new();
    if !dir.exists() {
        return Ok(items);
    }
    let mut entries = fs::read_dir(dir)
        .with_context(|| format!("cannot read {}", dir.display()))?
        .collect::<std::io::Result<Vec<_>>>()?;
    entries.sort_by_key(std::fs::DirEntry::file_name);
    for entry in entries {
        let path = entry.path();
        let extension = path.extension().and_then(|ext| ext.to_str());
        match extension {
            Some("md") => {}
            Some(ext) if ext.eq_ignore_ascii_case("md") => bail!(
                "artifact file {} must use a lowercase .md extension",
                path.display()
            ),
            _ => continue,
        }
        ensure_read_contained(canonical_process_root, &path)?;
        let item = load_yaml_markdown::<T>(&path)?;
        if let Some(id) = item.artifact_id() {
            let stem = path
                .file_stem()
                .and_then(|stem| stem.to_str())
                .unwrap_or_default();
            if stem != id {
                bail!("artifact file {} does not match id `{id}`", path.display());
            }
        }
        items.push(item);
    }
    Ok(items)
}

fn load_one<T>(path: &Path, canonical_process_root: &Path) -> Result<Option<T>>
where
    T: for<'de> Deserialize<'de> + Validate,
{
    if !path.exists() {
        return Ok(None);
    }
    ensure_read_contained(canonical_process_root, path)?;
    Ok(Some(load_yaml_markdown::<T>(path)?))
}

trait Validate {
    fn validate(&self) -> mdboard_core::Result<()>;
    /// Id that the artifact's filename must match, when it has one.
    fn artifact_id(&self) -> Option<&str> {
        None
    }
}

impl Validate for Event {
    fn validate(&self) -> mdboard_core::Result<()> {
        Event::validate(self)
    }

    fn artifact_id(&self) -> Option<&str> {
        Some(&self.id)
    }
}

impl Validate for Meeting {
    fn validate(&self) -> mdboard_core::Result<()> {
        Meeting::validate(self)
    }

    fn artifact_id(&self) -> Option<&str> {
        Some(&self.id)
    }
}

impl Validate for ReviewArtifact {
    fn validate(&self) -> mdboard_core::Result<()> {
        ReviewArtifact::validate(self)
    }

    fn artifact_id(&self) -> Option<&str> {
        Some(&self.id)
    }
}

impl Validate for UpstreamRecord {
    fn validate(&self) -> mdboard_core::Result<()> {
        UpstreamRecord::validate(self)
    }
}

impl Validate for Vote {
    fn validate(&self) -> mdboard_core::Result<()> {
        Vote::validate(self)
    }

    fn artifact_id(&self) -> Option<&str> {
        Some(&self.id)
    }
}

impl Validate for RoadmapOverride {
    fn validate(&self) -> mdboard_core::Result<()> {
        RoadmapOverride::validate(self)
    }
}

/// One review artifact whose legacy per-artifact round is rewritten to the
/// handover round in which it was created.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReviewRoundRewrite {
    pub review_id: String,
    pub batch: String,
    pub from: u32,
    pub to: u32,
    pub note: String,
}

/// Plan of a legacy review-round repair. Planning never writes.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ReviewRoundRepair {
    pub rewrites: Vec<ReviewRoundRewrite>,
    /// Artifacts left alone because the derived round already holds a
    /// changes-required artifact; those batches must stay failing.
    pub kept_failing: Vec<String>,
}

fn patch_review_round(
    text: &str,
    original: &ReviewArtifact,
    rewrite: &ReviewRoundRewrite,
) -> Result<String> {
    if original
        .migration_note
        .as_deref()
        .is_some_and(|note| note.contains('\n'))
    {
        bail!(
            "review {} has a multi-line migration_note; refusing to rewrite it",
            rewrite.review_id
        );
    }
    split_front_matter(text)
        .with_context(|| format!("review {} has no YAML front matter", rewrite.review_id))?;
    let eol = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let opening_end = text
        .find('\n')
        .map(|index| index + 1)
        .with_context(|| format!("review {} has no opening delimiter", rewrite.review_id))?;
    let opening = &text[..opening_end];
    let mut cursor = opening_end;
    let closing = loop {
        if cursor >= text.len() {
            bail!("review {} has no closing delimiter", rewrite.review_id);
        }
        let line_end = text[cursor..]
            .find('\n')
            .map(|index| cursor + index + 1)
            .unwrap_or(text.len());
        let line = &text[cursor..line_end];
        if line.trim_end_matches(['\r', '\n']).trim_end() == "---" {
            break cursor..line_end;
        }
        cursor = line_end;
    };
    let front_matter = &text[opening_end..closing.start];
    let note = match original.migration_note.as_deref() {
        Some(existing) => format!("{existing}; {}", rewrite.note),
        None => rewrite.note.clone(),
    };
    let note_line = format!("migration_note: {}", serde_yaml::to_string(&note)?.trim());

    let mut patched_yaml = String::with_capacity(front_matter.len() + note_line.len());
    let mut saw_note = false;
    let mut inserted = false;
    for line in front_matter.split_inclusive('\n') {
        let (content, terminator) = match line.strip_suffix("\r\n") {
            Some(content) => (content, "\r\n"),
            None => match line.strip_suffix('\n') {
                Some(content) => (content, "\n"),
                None => (line, ""),
            },
        };
        if content.starts_with("round:") {
            patched_yaml.push_str(&format!("round: {}{terminator}", rewrite.to));
        } else if content.starts_with("migration_note:") {
            saw_note = true;
            patched_yaml.push_str(&note_line);
            patched_yaml.push_str(terminator);
        } else {
            patched_yaml.push_str(line);
            if !inserted && !saw_note && content.starts_with("created_at:") {
                // Keep the note next to the other metadata when it is new.
                patched_yaml.push_str(&note_line);
                patched_yaml.push_str(if terminator.is_empty() {
                    eol
                } else {
                    terminator
                });
                inserted = true;
            }
        }
    }
    if !saw_note && !inserted {
        bail!("review {} has no created_at line", rewrite.review_id);
    }
    let patched = format!("{opening}{patched_yaml}{}", &text[closing.start..]);
    let (patched_yaml, _) = split_front_matter(&patched)
        .with_context(|| format!("patched review {} lost its front matter", rewrite.review_id))?;
    let parsed: ReviewArtifact = serde_yaml::from_str(&patched_yaml)
        .with_context(|| format!("patched review {} no longer parses", rewrite.review_id))?;
    parsed
        .validate()
        .with_context(|| format!("patched review {} is invalid", rewrite.review_id))?;
    let mut expected = serde_yaml::to_value(original)?;
    let mapping = expected
        .as_mapping_mut()
        .context("review artifact must serialize to a mapping")?;
    mapping.insert(
        serde_yaml::Value::String("round".to_owned()),
        serde_yaml::to_value(rewrite.to)?,
    );
    mapping.insert(
        serde_yaml::Value::String("migration_note".to_owned()),
        serde_yaml::to_value(&note)?,
    );
    if serde_yaml::to_value(&parsed)? != expected {
        bail!(
            "refusing to rewrite review {}: the patch would change more than the round and the note",
            rewrite.review_id
        );
    }
    Ok(patched)
}

#[derive(Debug, Clone, Copy)]
struct HandoverMark {
    nanoseconds: Option<u128>,
    at: Option<chrono::DateTime<chrono::Utc>>,
}

#[derive(Debug, Clone, Copy)]
struct ReviewEventMark<'a> {
    nanoseconds: Option<u128>,
    at: Option<chrono::DateTime<chrono::Utc>>,
    card: &'a str,
}

fn event_instant(event: &Event) -> Option<chrono::DateTime<chrono::Utc>> {
    chrono::DateTime::parse_from_rfc3339(event.at.trim())
        .ok()
        .map(|at| at.with_timezone(&chrono::Utc))
}

fn same_second_of(a: chrono::DateTime<chrono::Utc>, b: chrono::DateTime<chrono::Utc>) -> bool {
    a.timestamp() == b.timestamp()
}

/// The nanosecond prefix of a modern event id, which orders events written
/// within the same second.
///
/// Legacy ids have no prefix; callers must fall back to the whole-second `at`
/// and treat same-second orders as unknown rather than mixing the two clocks.
fn event_id_nanoseconds(event: &Event) -> Option<u128> {
    event.id.strip_prefix("E-")?.split('-').next()?.parse().ok()
}

/// A `review` event names its artifact in the reason: `review RV-…: Verdict`.
fn review_id_from_event(event: &Event) -> Option<&str> {
    let reason = event.reason.as_deref()?;
    let id = reason.strip_prefix("review ")?.split(':').next()?.trim();
    id.starts_with("RV-").then_some(id)
}

fn load_yaml_markdown<T>(path: &Path) -> Result<T>
where
    T: for<'de> Deserialize<'de> + Validate,
{
    let text =
        fs::read_to_string(path).with_context(|| format!("cannot read {}", path.display()))?;
    let (yaml, _) = split_front_matter(&text)
        .with_context(|| format!("missing YAML front matter in {}", path.display()))?;
    let value: T =
        serde_yaml::from_str(&yaml).with_context(|| format!("cannot parse {}", path.display()))?;
    value.validate()?;
    Ok(value)
}

fn yaml_markdown<T: Serialize>(value: &T) -> Result<String> {
    let yaml = serde_yaml::to_string(value)?;
    Ok(format!("---\n{yaml}---\n"))
}

fn split_front_matter(text: &str) -> Option<(String, String)> {
    mdboard_core::process::split_front_matter(Path::new("<inline>"), text).ok()
}

fn safe_file_id(id: &str) -> Result<&str> {
    if id.is_empty()
        || id == "."
        || id == ".."
        || id
            .chars()
            .any(|ch| ch == '/' || ch == '\\' || ch.is_control())
    {
        bail!("invalid id for a board file: `{id}`");
    }
    Ok(id)
}

/// Refuse a path whose deepest existing ancestor resolves outside `root`.
///
/// Checking the existing ancestor before creating any directory means a
/// symlinked intermediate component cannot create directories outside the
/// project, and the final canonical check catches links created in between.
fn ensure_contained(root: &Path, path: &Path) -> Result<()> {
    let canonical_root = root.canonicalize()?;
    let mut probe = path.parent();
    let mut existing = None;
    while let Some(candidate) = probe {
        if candidate.exists() {
            existing = Some(candidate);
            break;
        }
        probe = candidate.parent();
    }
    if let Some(existing) = existing {
        let canonical = existing.canonicalize()?;
        if !canonical.starts_with(&canonical_root) {
            bail!(
                "refusing to write outside the project root: {}",
                path.display()
            );
        }
    }
    Ok(())
}

/// Write a board file atomically, refusing a symlink at the destination and a
/// path that resolves outside the project root.
pub fn write_contained_text(root: &Path, path: &Path, text: &str) -> Result<()> {
    if fs::symlink_metadata(path)
        .map(|metadata| metadata.file_type().is_symlink())
        .unwrap_or(false)
    {
        bail!("refusing to write through the symlink {}", path.display());
    }
    write_board_text(root, path, text)
}

fn write_board_text(root: &Path, path: &Path, text: &str) -> Result<()> {
    ensure_contained(root, path)?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
        let canonical_root = root.canonicalize()?;
        let canonical_parent = parent.canonicalize()?;
        if !canonical_parent.starts_with(&canonical_root) {
            bail!(
                "refusing to write outside the project root: {}",
                path.display()
            );
        }
    }
    write_text(path, text)
}

fn write_text(path: &Path, text: &str) -> Result<()> {
    use std::io::Write as _;
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(0);

    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .with_context(|| format!("cannot create {}", parent.display()))?;
    }
    let tmp = path.with_extension(format!(
        "tmp-{}-{}",
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    let existing_permissions = fs::metadata(path).ok().map(|meta| meta.permissions());
    // `create_new` fails if a file with the temporary name already exists. In
    // that case it belongs to someone else, so it must never be removed.
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&tmp)
        .with_context(|| format!("cannot create {}", tmp.display()))?;
    let result = (|| -> Result<()> {
        file.write_all(text.as_bytes())
            .with_context(|| format!("cannot write {}", tmp.display()))?;
        file.sync_all()
            .with_context(|| format!("cannot sync {}", tmp.display()))?;
        drop(file);
        if let Some(permissions) = existing_permissions {
            fs::set_permissions(&tmp, permissions)?;
        }
        fs::rename(&tmp, path).with_context(|| format!("cannot replace {}", path.display()))?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

fn card_file_name(id: &str) -> String {
    format!("{}.md", id.trim_start_matches('#'))
}

fn attachment_slug(id: &str) -> Result<&str> {
    let slug = id.trim_start_matches('#');
    if slug.is_empty()
        || slug == "."
        || slug == ".."
        || slug
            .chars()
            .any(|ch| ch == '/' || ch == '\\' || ch.is_control())
    {
        bail!("invalid card id `{id}` for attachments");
    }
    Ok(slug)
}

fn collect_files(dir: &Path, files: &mut Vec<PathBuf>) -> Result<()> {
    for entry in fs::read_dir(dir).with_context(|| format!("cannot read {}", dir.display()))? {
        let entry = entry?;
        let path = entry.path();
        let file_type = entry.file_type()?;
        if file_type.is_dir() {
            collect_files(&path, files)?;
        } else if file_type.is_file() {
            files.push(path);
        }
    }
    Ok(())
}

#[must_use]
pub fn now() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
}

/// Millisecond-resolution timestamp for optimistic-concurrency tokens.
#[must_use]
pub fn now_precise() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

#[cfg(test)]
mod auto_audit_tests {
    use super::AutoAuditConfig;

    #[test]
    fn defaults_to_enabled_with_cap_twenty() {
        let config = AutoAuditConfig::default();
        assert!(config.enabled);
        assert_eq!(config.fix_card_cap, 20);
    }
}

#[cfg(test)]
mod behaviour_tests {
    use super::*;

    fn fixture() -> ProcessLoaded {
        ProcessLoaded::load(
            &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/minimal"),
        )
        .expect("load fixture")
    }

    #[test]
    fn id_allocators_start_at_one() {
        let loaded = fixture();
        assert_eq!(loaded.next_task_id("#0001").unwrap(), "#0001-01");
        assert_eq!(loaded.next_vote_id("#0001").unwrap(), "V-0001-01");
        assert_eq!(loaded.next_review_id("#0001", 1).unwrap(), "RV-0001-01-01");
    }

    #[test]
    fn allocators_refuse_to_reuse_the_numeric_maximum() {
        use mdboard_core::process::{
            Meeting, MeetingKind, MeetingStatus, Order, OrderScope, OrderStatus, ReviewArtifact,
            Verdict, Vote, VoteStatus,
        };
        let mut loaded = fixture();
        let max = u64::MAX;
        let created = "2026-01-01T00:00:00Z".to_owned();

        let mut at_max = mdboard_core::process::ProcessCard::new_idea(
            format!("#{max}"),
            "Maximum",
            "owner",
            created.clone(),
        );
        at_max.kind = mdboard_core::process::Kind::Proposal;
        loaded.cards.push(at_max);
        assert!(loaded.next_idea_or_batch_id().is_err());

        let mut task_at_max = mdboard_core::process::ProcessCard::new_idea(
            format!("#0001-{max}"),
            "Maximum task",
            "owner",
            created.clone(),
        );
        task_at_max.kind = mdboard_core::process::Kind::Task;
        loaded.cards.push(task_at_max);
        assert!(loaded.next_task_id("#0001").is_err());

        loaded.meetings.push(Meeting {
            id: format!("M0001-{max:02}"),
            kind: MeetingKind::HandoverReview,
            status: MeetingStatus::Pending,
            trigger: "test".to_owned(),
            due: None,
            linked_cards: vec!["#0001".to_owned()],
            questions: Vec::new(),
            decision: None,
            attendees: Vec::new(),
            created_at: created.clone(),
            updated_at: created.clone(),
        });
        assert!(loaded.next_meeting_id("#0001").is_err());

        loaded.reviews.push(ReviewArtifact {
            id: format!("RV-0001-01-{max:02}"),
            batch: "#0001".to_owned(),
            round: 1,
            reviewer: "owner".to_owned(),
            authored_by: "owner".to_owned(),
            transcribed_by: None,
            verdict: Verdict::Accepted,
            findings: Vec::new(),
            four_eyes: true,
            forced: false,
            migration_note: None,
            created_at: created.clone(),
        });
        assert!(loaded.next_review_id("#0001", 1).is_err());

        loaded.votes.push(Vote {
            id: format!("V-0001-{max:02}"),
            card: "#0001".to_owned(),
            opened_by: "owner".to_owned(),
            opened_at: created.clone(),
            closed_at: None,
            status: VoteStatus::Open,
            quorum_seats: 0,
            allocated_seats: 0,
            counted_seats: 0,
            votes: Vec::new(),
            veto: false,
            veto_by: None,
            veto_reason: None,
            tie_break: None,
            tie_break_by: None,
            tie_break_authorization: None,
            decision: None,
            reason: None,
        });
        assert!(loaded.next_vote_id("#0001").is_err());

        loaded.orders.push(Order {
            id: format!("SO-{:04}", u32::MAX),
            title: "Maximum".to_owned(),
            status: OrderStatus::Active,
            scope: OrderScope {
                project: true,
                ..Default::default()
            },
            instruction: String::new(),
            rationale: String::new(),
            consequences: String::new(),
            authorised_by: "owner".to_owned(),
            authorisation: None,
            created_at: created.clone(),
            updated_at: created,
            history: Vec::new(),
        });
        assert!(loaded.next_order_id().is_err());
    }

    #[test]
    fn draft_fixture_has_no_roadmap_or_active_work() {
        let loaded = fixture();
        assert_eq!(loaded.roadmap_count(), 0);
        assert_eq!(loaded.active_batches().count(), 0);
        assert_eq!(loaded.working_tasks().count(), 0);
    }
}

#[cfg(test)]
mod load_tests {
    use super::*;

    fn copy_tree(source: &Path, target: &Path) {
        std::fs::create_dir_all(target).unwrap();
        for entry in std::fs::read_dir(source).unwrap() {
            let entry = entry.unwrap();
            let destination = target.join(entry.file_name());
            if entry.path().is_dir() {
                copy_tree(&entry.path(), &destination);
            } else {
                std::fs::copy(entry.path(), destination).unwrap();
            }
        }
    }

    #[test]
    fn mismatched_card_filenames_fail_to_load() {
        let dir = tempfile::TempDir::new().unwrap();
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/minimal");
        copy_tree(&fixture, dir.path());
        let original = std::fs::read_to_string(dir.path().join(".mdboard/cards/0001.md")).unwrap();
        std::fs::write(
            dir.path().join(".mdboard/cards/0002.md"),
            original.replace("id: '#0001'", "id: '#0002'"),
        )
        .unwrap();
        let error = ProcessLoaded::load(dir.path()).unwrap_err().to_string();
        assert!(error.contains("does not match card id"), "{error}");
    }

    #[test]
    fn a_case_variant_extension_is_rejected() {
        let dir = tempfile::TempDir::new().unwrap();
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/minimal");
        copy_tree(&fixture, dir.path());
        let meetings = dir.path().join(".mdboard/meetings");
        std::fs::create_dir_all(&meetings).unwrap();
        std::fs::write(meetings.join("M0001-01.MD"), "---\nid: M0001-01\n---\n").unwrap();
        let error = ProcessLoaded::load(dir.path()).unwrap_err().to_string();
        assert!(error.contains("lowercase .md"), "{error}");
    }

    #[test]
    fn mismatched_order_filenames_fail_to_load() {
        let dir = tempfile::TempDir::new().unwrap();
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/minimal");
        copy_tree(&fixture, dir.path());
        let orders = dir.path().join(".mdboard/orders");
        std::fs::create_dir_all(&orders).unwrap();
        std::fs::write(
            orders.join("legacy-order.md"),
            "---\nid: SO-0001\ntitle: Legacy\nstatus: active\nscope:\n  project: true\n  kinds: []\n  states: []\n  cards: []\n  from: null\n  until: null\nhistory: []\nrationale: test\nconsequences: test\nauthorised_by: owner\nauthorisation: test\ncreated_at: 2026-01-01T00:00:00Z\nupdated_at: 2026-01-01T00:00:00Z\n---\n\nBody\n",
        )
        .unwrap();
        let error = ProcessLoaded::load(dir.path()).unwrap_err().to_string();
        assert!(error.contains("does not match id"), "{error}");
    }
}

#[cfg(test)]
mod containment_tests {
    use super::*;

    fn fixture() -> ProcessLoaded {
        ProcessLoaded::load(
            &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/minimal"),
        )
        .expect("load fixture")
    }

    #[cfg(unix)]
    #[test]
    fn attachment_symlink_outside_card_is_rejected() {
        let dir = tempfile::TempDir::new().unwrap();
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/minimal");
        fn copy_tree(source: &Path, target: &Path) {
            std::fs::create_dir_all(target).unwrap();
            for entry in std::fs::read_dir(source).unwrap() {
                let entry = entry.unwrap();
                let destination = target.join(entry.file_name());
                if entry.path().is_dir() {
                    copy_tree(&entry.path(), &destination);
                } else {
                    std::fs::copy(entry.path(), destination).unwrap();
                }
            }
        }
        copy_tree(&fixture, dir.path());
        let card_dir = dir.path().join(".mdboard/attachments/0001");
        std::fs::create_dir_all(&card_dir).unwrap();
        std::os::unix::fs::symlink("/etc/passwd", card_dir.join("evil")).unwrap();
        let loaded = ProcessLoaded::load(dir.path()).unwrap();
        assert!(loaded.attachment_path("#0001", "evil").is_err());
    }

    #[test]
    fn history_accepts_bare_ids() {
        let mut loaded = fixture();
        loaded.events.push(mdboard_core::process::Event {
            id: "E-bare-id-test".to_owned(),
            at: "2026-01-01T00:00:00Z".to_owned(),
            action: "comment".to_owned(),
            card: Some("#0001".to_owned()),
            from: None,
            to: None,
            actor: "owner".to_owned(),
            executor: "owner".to_owned(),
            authorised_by: None,
            authorization: None,
            reason: Some("bare id".to_owned()),
            commit: None,
            metadata: Default::default(),
        });
        let ids = |events: Vec<&mdboard_core::process::Event>| {
            events
                .into_iter()
                .map(|event| event.id.clone())
                .collect::<Vec<_>>()
        };
        let bare = ids(loaded.history("0001"));
        assert!(!bare.is_empty(), "the fixture history is not empty");
        assert_eq!(bare, ids(loaded.history("#0001")));
    }

    #[test]
    fn cleanup_prompt_stays_pending_until_acknowledged() {
        fn event(action: &str, at: &str) -> mdboard_core::process::Event {
            mdboard_core::process::Event {
                id: format!("E-{at}-{action}"),
                at: at.to_owned(),
                action: action.to_owned(),
                card: None,
                from: None,
                to: None,
                actor: "agent".to_owned(),
                executor: "agent".to_owned(),
                authorised_by: None,
                authorization: None,
                reason: None,
                commit: None,
                metadata: Default::default(),
            }
        }
        let mut loaded = fixture();
        assert!(!loaded.pending_cleanup_prompt());
        loaded
            .events
            .push(event("upstream-merge", "2026-01-01T00:00:00Z"));
        assert!(loaded.pending_cleanup_prompt());
        loaded
            .events
            .push(event("cleanup-ack", "2026-01-01T00:01:00Z"));
        assert!(!loaded.pending_cleanup_prompt());
        loaded
            .events
            .push(event("upstream-merge", "2026-01-02T00:00:00Z"));
        assert!(loaded.pending_cleanup_prompt());
    }

    #[test]
    fn cleanup_ack_timestamps_are_compared_as_instants() {
        fn event(action: &str, at: &str) -> mdboard_core::process::Event {
            mdboard_core::process::Event {
                id: format!("E-{at}-{action}"),
                at: at.to_owned(),
                action: action.to_owned(),
                card: None,
                from: None,
                to: None,
                actor: "agent".to_owned(),
                executor: "agent".to_owned(),
                authorised_by: None,
                authorization: None,
                reason: None,
                commit: None,
                metadata: Default::default(),
            }
        }
        let mut loaded = fixture();
        loaded
            .events
            .push(event("upstream-merge", "2026-01-01T00:00:00Z"));
        loaded
            .events
            .push(event("cleanup-ack", "2025-12-31T22:30:00-02:00"));
        assert!(!loaded.pending_cleanup_prompt());
    }

    #[test]
    fn query_apis_accept_bare_ids() {
        let loaded = fixture();
        assert!(loaded.current_review_round("0001") > 0);
        assert_eq!(
            loaded.current_review_round("0001"),
            loaded.current_review_round("#0001")
        );
        assert_eq!(
            loaded.open_clarification_count("0001"),
            loaded.open_clarification_count("#0001")
        );
        assert_eq!(
            loaded
                .accepted_review_for("0001", "owner")
                .map(|review| review.id.clone()),
            loaded
                .accepted_review_for("#0001", "owner")
                .map(|review| review.id.clone())
        );
    }

    fn copy_board(source: &Path, target: &Path) {
        std::fs::create_dir_all(target).unwrap();
        for entry in std::fs::read_dir(source).unwrap() {
            let entry = entry.unwrap();
            let destination = target.join(entry.file_name());
            if entry.path().is_dir() {
                copy_board(&entry.path(), &destination);
            } else {
                std::fs::copy(entry.path(), destination).unwrap();
            }
        }
    }

    #[test]
    fn a_packed_event_directory_loads_through_the_same_model() {
        let dir = tempfile::TempDir::new().unwrap();
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/minimal");
        copy_board(&fixture, dir.path());
        let mut loaded = ProcessLoaded::load(dir.path()).unwrap();
        for index in 0..3 {
            loaded
                .write_event(&Event {
                    id: format!("E-packed-{index}"),
                    at: "2026-01-01T00:00:00Z".to_owned(),
                    action: "estimate".to_owned(),
                    card: Some("#0001".to_owned()),
                    from: None,
                    to: None,
                    actor: "agent".to_owned(),
                    executor: "agent".to_owned(),
                    authorised_by: None,
                    authorization: None,
                    reason: None,
                    commit: None,
                    metadata: Default::default(),
                })
                .unwrap();
        }
        let events = loaded.events.clone();
        let events_dir = loaded.process_root().join(&loaded.paths.events);
        crate::packed_events::write_packed(&events_dir, &events).unwrap();
        for entry in std::fs::read_dir(&events_dir).unwrap().flatten() {
            if entry.path().extension().and_then(|ext| ext.to_str()) == Some("md") {
                std::fs::remove_file(entry.path()).unwrap();
            }
        }
        let _ = std::fs::remove_file(crate::cache::cache_path(dir.path()));
        crate::cache::bump_generation(dir.path());
        let reloaded = ProcessLoaded::load(dir.path()).unwrap();
        assert!(crate::packed_events::is_packed(&events_dir));
        assert_eq!(reloaded.events.len(), events.len());
        assert_eq!(reloaded.events[0].id, events[0].id);
        crate::packed_events::verify_packed(&events_dir).unwrap();

        // A post-pack write lands as one Markdown file; the loader must merge it
        // with the packed segments instead of hiding it.
        let mut after = ProcessLoaded::load(dir.path()).unwrap();
        after
            .write_event(&Event {
                id: "E-after-pack".to_owned(),
                at: "2026-01-02T00:00:00Z".to_owned(),
                action: "estimate".to_owned(),
                card: Some("#0001".to_owned()),
                from: None,
                to: None,
                actor: "agent".to_owned(),
                executor: "agent".to_owned(),
                authorised_by: None,
                authorization: None,
                reason: None,
                commit: None,
                metadata: Default::default(),
            })
            .unwrap();
        let merged = ProcessLoaded::load(dir.path()).unwrap();
        assert!(
            merged.events.iter().any(|event| event.id == "E-after-pack"),
            "post-pack event was hidden"
        );
        assert_eq!(merged.events.len(), events.len() + 1);
    }

    #[cfg(unix)]
    #[test]
    fn a_symlinked_board_root_outside_the_project_is_rejected() {
        let dir = tempfile::TempDir::new().unwrap();
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/minimal");
        copy_board(&fixture, dir.path());
        let outside = tempfile::TempDir::new().unwrap();
        std::fs::rename(dir.path().join(".mdboard"), outside.path().join("board")).unwrap();
        std::os::unix::fs::symlink(outside.path().join("board"), dir.path().join(".mdboard"))
            .unwrap();
        assert!(ProcessLoaded::load(dir.path()).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn a_symlinked_card_entry_outside_the_board_is_refused() {
        let dir = tempfile::TempDir::new().unwrap();
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/minimal");
        copy_board(&fixture, dir.path());
        let outside = tempfile::TempDir::new().unwrap();
        let external = outside.path().join("0001.md");
        std::fs::copy(dir.path().join(".mdboard/cards/0001.md"), &external).unwrap();
        std::fs::remove_file(dir.path().join(".mdboard/cards/0001.md")).unwrap();
        std::os::unix::fs::symlink(&external, dir.path().join(".mdboard/cards/0001.md")).unwrap();
        let error = ProcessLoaded::load(dir.path()).unwrap_err().to_string();
        assert!(error.contains("resolves outside"), "{error}");
    }

    #[cfg(unix)]
    #[test]
    fn a_symlinked_rotations_file_outside_the_board_is_refused() {
        let dir = tempfile::TempDir::new().unwrap();
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/minimal");
        copy_board(&fixture, dir.path());
        let outside = tempfile::TempDir::new().unwrap();
        let external = outside.path().join("rotations.toml");
        std::fs::write(&external, "schema = 1\n").unwrap();
        std::os::unix::fs::symlink(&external, dir.path().join(".mdboard/rotations.toml")).unwrap();
        let error = ProcessLoaded::load(dir.path()).unwrap_err().to_string();
        assert!(error.contains("resolves outside"), "{error}");
    }

    #[cfg(unix)]
    #[test]
    fn a_symlinked_collection_directory_cannot_receive_writes() {
        let dir = tempfile::TempDir::new().unwrap();
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/minimal");
        copy_board(&fixture, dir.path());
        let reports = dir.path().join(".mdboard/reports");
        std::fs::create_dir_all(&reports).unwrap();
        let loaded = ProcessLoaded::load(dir.path()).unwrap();
        std::fs::remove_dir_all(&reports).unwrap();
        let outside = tempfile::TempDir::new().unwrap();
        std::os::unix::fs::symlink(outside.path(), &reports).unwrap();
        let card = loaded.cards[0].clone();
        assert!(loaded.write_report(&card, "body").is_err());
        assert_eq!(std::fs::read_dir(outside.path()).unwrap().count(), 0);
    }

    #[test]
    fn audit_cards_do_not_write_a_changelog_entry() {
        let dir = tempfile::TempDir::new().unwrap();
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/minimal");
        copy_board(&fixture, dir.path());
        let loaded = ProcessLoaded::load(dir.path()).unwrap();
        let mut card = loaded.cards[0].clone();
        card.kind = mdboard_core::process::Kind::Audit;
        loaded.append_changelog(&card, Path::new("")).unwrap();
        assert!(!dir.path().join("CHANGELOG.md").exists());
        assert!(!dir.path().join("changelog").exists());
    }

    #[cfg(unix)]
    #[test]
    fn a_symlinked_collection_directory_outside_the_board_is_rejected() {
        let dir = tempfile::TempDir::new().unwrap();
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/minimal");
        copy_board(&fixture, dir.path());
        let outside = tempfile::TempDir::new().unwrap();
        std::fs::rename(
            dir.path().join(".mdboard/cards"),
            outside.path().join("cards"),
        )
        .unwrap();
        std::os::unix::fs::symlink(
            outside.path().join("cards"),
            dir.path().join(".mdboard/cards"),
        )
        .unwrap();
        assert!(ProcessLoaded::load(dir.path()).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn changelog_read_does_not_follow_an_outside_symlink() {
        let dir = tempfile::TempDir::new().unwrap();
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/minimal");
        copy_board(&fixture, dir.path());
        let outside = tempfile::TempDir::new().unwrap();
        let secret = outside.path().join("secret");
        std::fs::write(&secret, "SECRET\n").unwrap();
        std::os::unix::fs::symlink(&secret, dir.path().join("CHANGELOG.md")).unwrap();
        let loaded = ProcessLoaded::load(dir.path()).unwrap();
        let card = loaded.cards[0].clone();
        assert!(loaded.append_changelog(&card, Path::new("")).is_err());
        assert!(
            !dir.path().join("CHANGELOG.md").is_file()
                || std::fs::symlink_metadata(dir.path().join("CHANGELOG.md"))
                    .unwrap()
                    .file_type()
                    .is_symlink()
        );
        assert_eq!(std::fs::read_to_string(&secret).unwrap(), "SECRET\n");
        assert!(
            !dir.path().join("changelog").exists(),
            "the changelog directory was created before the symlink refusal"
        );
        assert!(
            !dir.path().join("changelog/R0001.md").exists(),
            "an entry was written before the symlink refusal"
        );
    }

    #[test]
    fn a_qualified_category_heading_is_kept_intact() {
        let dir = tempfile::TempDir::new().unwrap();
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/minimal");
        copy_board(&fixture, dir.path());
        std::fs::write(
            dir.path().join("CHANGELOG.md"),
            "# Changelog\n\n## [Unreleased]\n\n### Added (experimental)\n\n- an older bullet\n\n## [1.0.0]\n\n- released\n",
        )
        .unwrap();
        let loaded = ProcessLoaded::load(dir.path()).unwrap();
        let mut card = loaded.cards[0].clone();
        card.change_type = Some("Added".to_owned());
        loaded.append_changelog(&card, Path::new("")).unwrap();
        let text = std::fs::read_to_string(dir.path().join("CHANGELOG.md")).unwrap();
        assert!(text.contains("### Added (experimental)\n- "), "{text}");
        assert!(text.contains("- an older bullet"), "{text}");
        assert!(!text.contains("(experimental)- "), "{text}");
    }

    #[test]
    fn a_qualified_unreleased_heading_is_kept_intact() {
        for (label, changelog, eol) in [
            (
                "lf",
                "# Changelog\n\n## [Unreleased] - planned\n\n## [1.0.0]\n\n- released\n",
                "\n",
            ),
            (
                "crlf",
                "# Changelog\r\n\r\n## [Unreleased] - planned\r\n\r\n## [1.0.0]\r\n\r\n- released\r\n",
                "\r\n",
            ),
        ] {
            let dir = tempfile::TempDir::new().unwrap();
            let fixture =
                Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/minimal");
            copy_board(&fixture, dir.path());
            std::fs::write(dir.path().join("CHANGELOG.md"), changelog).unwrap();
            let loaded = ProcessLoaded::load(dir.path()).unwrap();
            let mut card = loaded.cards[0].clone();
            card.change_type = Some("Added".to_owned());
            loaded.append_changelog(&card, Path::new("")).unwrap();
            let text = std::fs::read_to_string(dir.path().join("CHANGELOG.md")).unwrap();
            assert!(
                text.contains(&format!("## [Unreleased] - planned{eol}")),
                "{label}: {text}"
            );
            let heading = "## [Unreleased] - planned";
            let after = &text[text.find(heading).unwrap() + heading.len()..];
            assert!(
                after.starts_with(&format!("{eol}{eol}### Added{eol}{eol}- ")),
                "{label}: {after}"
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn changelog_cannot_be_symlinked_into_the_board() {
        let dir = tempfile::TempDir::new().unwrap();
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/minimal");
        copy_board(&fixture, dir.path());
        std::os::unix::fs::symlink(".mdboard", dir.path().join("changelog")).unwrap();
        let loaded = ProcessLoaded::load(dir.path()).unwrap();
        let card = loaded.cards[0].clone();
        assert!(loaded.append_changelog(&card, Path::new("")).is_err());
        assert!(!dir.path().join(".mdboard/R0001.md").exists());
    }

    #[cfg(unix)]
    #[test]
    fn changelog_cannot_escape_to_an_outside_symlink() {
        let dir = tempfile::TempDir::new().unwrap();
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/minimal");
        copy_board(&fixture, dir.path());
        let outside = tempfile::TempDir::new().unwrap();
        std::os::unix::fs::symlink(outside.path(), dir.path().join("changelog")).unwrap();
        let loaded = ProcessLoaded::load(dir.path()).unwrap();
        let card = loaded.cards[0].clone();
        assert!(loaded.append_changelog(&card, Path::new("")).is_err());
        assert_eq!(std::fs::read_dir(outside.path()).unwrap().count(), 0);
    }

    #[test]
    fn artifact_filename_must_match_its_id() {
        let dir = tempfile::TempDir::new().unwrap();
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/minimal");
        copy_board(&fixture, dir.path());
        let events = dir.path().join(".mdboard/events");
        std::fs::create_dir_all(&events).unwrap();
        std::fs::write(
            events.join("E-1-test.md"),
            "---\nid: E-2-test\nat: 2026-01-01T00:00:00Z\naction: new\nactor: agent\nexecutor: agent\n---\n\nbody\n",
        )
        .unwrap();
        let error = ProcessLoaded::load(dir.path()).unwrap_err().to_string();
        assert!(error.contains("does not match id"), "{error}");
    }

    #[test]
    fn a_nested_board_root_inside_the_project_still_loads() {
        let dir = tempfile::TempDir::new().unwrap();
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/minimal");
        copy_board(&fixture, dir.path());
        std::fs::rename(dir.path().join(".mdboard"), dir.path().join("board")).unwrap();
        let config = std::fs::read_to_string(dir.path().join("mdboard.toml")).unwrap();
        std::fs::write(
            dir.path().join("mdboard.toml"),
            config.replace("root = \".mdboard\"", "root = \"board\""),
        )
        .unwrap();
        assert!(ProcessLoaded::load(dir.path()).is_ok());
    }
}

#[cfg(test)]
mod review_policy_tests {
    use super::*;
    use mdboard_core::process::{ReviewArtifact, Verdict};

    fn loaded_with_review(reviewer: &str, four_eyes: bool) -> ProcessLoaded {
        let mut loaded = ProcessLoaded::load(
            &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/minimal"),
        )
        .expect("load fixture");
        loaded.reviews.push(ReviewArtifact {
            id: "RV-0001-01-01".to_owned(),
            batch: "#0001".to_owned(),
            round: 1,
            reviewer: reviewer.to_owned(),
            authored_by: "member".to_owned(),
            transcribed_by: None,
            verdict: Verdict::Accepted,
            findings: Vec::new(),
            four_eyes,
            forced: false,
            migration_note: None,
            created_at: "2026-01-01T00:00:00Z".to_owned(),
        });
        loaded
    }

    #[test]
    fn a_hand_edited_four_eyes_flag_cannot_relax_the_policy() {
        let loaded = loaded_with_review("owner", false);
        assert!(loaded.review.four_eyes);
        assert!(loaded.accepted_review_for("#0001", "owner").is_none());
    }

    #[test]
    fn an_independent_reviewer_is_still_accepted() {
        let loaded = loaded_with_review("member", false);
        assert!(loaded.accepted_review_for("#0001", "owner").is_some());
    }
}

#[cfg(test)]
mod changelog_config_tests {
    use super::*;

    #[test]
    fn changelog_directory_cannot_enter_the_board() {
        for directory in [".mdboard", "./.mdboard", ".mdboard/changelog", ".mdboard/"] {
            let config = ChangelogConfig {
                directory: directory.to_owned(),
            };
            assert!(
                config.validate(".mdboard").is_err(),
                "{directory} was accepted"
            );
        }
        let config = ChangelogConfig {
            directory: "changelog".to_owned(),
        };
        config.validate(".mdboard").unwrap();
        assert!(
            ChangelogConfig {
                directory: "board/changelog".to_owned(),
            }
            .validate("board")
            .is_err()
        );
        assert!(
            ChangelogConfig {
                directory: "config/changelog".to_owned(),
            }
            .validate("config/board")
            .is_ok()
        );
        assert!(
            ChangelogConfig {
                directory: "config/board/changelog".to_owned(),
            }
            .validate("config/board")
            .is_err()
        );
    }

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

    #[test]
    fn a_custom_board_root_rejects_an_inside_changelog_at_load() {
        let dir = tempfile::TempDir::new().unwrap();
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/minimal");
        copy(&fixture, dir.path());
        std::fs::rename(dir.path().join(".mdboard"), dir.path().join("board")).unwrap();
        let config = std::fs::read_to_string(dir.path().join("mdboard.toml")).unwrap();
        let config = config.replace("root = \".mdboard\"", "root = \"board\"")
            + "\n[changelog]\ndirectory = \"board/changelog\"\n";
        std::fs::write(dir.path().join("mdboard.toml"), config).unwrap();
        let error = ProcessLoaded::load(dir.path()).unwrap_err().to_string();
        assert!(error.contains("board root"), "{error}");
    }

    #[cfg(unix)]
    #[test]
    fn a_symlinked_inside_board_changelog_creates_nothing() {
        let dir = tempfile::TempDir::new().unwrap();
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/minimal");
        copy(&fixture, dir.path());
        std::os::unix::fs::symlink(".mdboard/cards", dir.path().join("changelog")).unwrap();
        let config = std::fs::read_to_string(dir.path().join("mdboard.toml")).unwrap()
            + "\n[changelog]\ndirectory = \"changelog/sub\"\n";
        std::fs::write(dir.path().join("mdboard.toml"), config).unwrap();
        let loaded = ProcessLoaded::load(dir.path()).unwrap();
        let card = loaded.cards[0].clone();
        assert!(loaded.append_changelog(&card, Path::new("")).is_err());
        assert!(!dir.path().join(".mdboard/cards/sub").exists());
    }
}

#[cfg(test)]
mod review_round_repair_tests {
    use super::*;
    use mdboard_core::process::Verdict;

    fn fixture() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/legacy-rounds")
    }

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

    fn loaded_copy(dir: &Path) -> ProcessLoaded {
        copy(&fixture(), dir);
        ProcessLoaded::load(dir).expect("load the legacy-rounds fixture")
    }

    fn review<'a>(loaded: &'a ProcessLoaded, id: &str) -> &'a ReviewArtifact {
        loaded
            .reviews
            .iter()
            .find(|review| review.id == id)
            .expect("fixture review")
    }

    #[test]
    fn the_legacy_round_is_derived_from_the_review_event_and_only_round_and_note_change() {
        let dir = tempfile::TempDir::new().unwrap();
        let loaded = loaded_copy(dir.path());
        let before = review(&loaded, "RV-0001-02-01").clone();
        assert_eq!(before.round, 1, "fixture must start on the legacy round");

        let repair = loaded.plan_review_round_repair().unwrap();
        assert_eq!(repair.rewrites.len(), 1);
        assert_eq!(repair.rewrites[0].review_id, "RV-0001-02-01");
        assert_eq!(repair.rewrites[0].from, 1);
        assert_eq!(repair.rewrites[0].to, 2);
        assert!(repair.kept_failing.is_empty());

        loaded.apply_review_round_repair(&repair).unwrap();

        let reloaded = ProcessLoaded::load(dir.path()).unwrap();
        let after = review(&reloaded, "RV-0001-02-01");
        assert_eq!(after.round, 2);
        assert_eq!(after.verdict, before.verdict);
        assert_eq!(after.reviewer, before.reviewer);
        assert_eq!(after.authored_by, before.authored_by);
        assert_eq!(after.transcribed_by, before.transcribed_by);
        assert_eq!(after.findings.len(), before.findings.len());
        assert_eq!(after.created_at, before.created_at);
        assert_eq!(after.four_eyes, before.four_eyes);
        assert_eq!(after.forced, before.forced);
        let note = after.migration_note.as_deref().expect("migration note");
        assert!(note.contains("review round migrated from 1 to 2"), "{note}");
        assert!(
            note.contains("solo test review"),
            "existing note kept: {note}"
        );
    }

    #[test]
    fn the_patch_preserves_crlf_and_closing_delimiter_whitespace() {
        let dir = tempfile::TempDir::new().unwrap();
        let loaded = loaded_copy(dir.path());
        let original = review(&loaded, "RV-0001-02-01").clone();
        let rewrite = ReviewRoundRewrite {
            review_id: original.id.clone(),
            batch: original.batch.clone(),
            from: original.round,
            to: 2,
            note: "review round migrated from 1 to 2 (handover round)".to_owned(),
        };
        let path = dir.path().join(".mdboard/reviews/RV-0001-02-01.md");
        let lf = std::fs::read_to_string(&path).unwrap();
        let crlf = lf.replace("\r\n", "\n").replace('\n', "\r\n");
        let with_whitespace = crlf.replacen("\r\n---\r\n", "\r\n---   \r\n", 1);
        assert!(with_whitespace.contains("---   \r\n"));

        let patched = patch_review_round(&with_whitespace, &original, &rewrite).unwrap();
        assert!(
            !patched.replace("\r\n", "").contains('\n'),
            "CRLF must be kept"
        );
        assert!(patched.contains("---   \r\n"), "closer bytes must be kept");
        assert!(patched.contains("round: 2\r\n"));
        assert!(patched.ends_with("\r\n"));
    }

    #[test]
    fn a_second_plan_after_the_rewrite_is_empty() {
        let dir = tempfile::TempDir::new().unwrap();
        let loaded = loaded_copy(dir.path());
        let repair = loaded.plan_review_round_repair().unwrap();
        loaded.apply_review_round_repair(&repair).unwrap();

        let again = ProcessLoaded::load(dir.path())
            .unwrap()
            .plan_review_round_repair()
            .unwrap();
        assert!(again.rewrites.is_empty());
        assert!(again.kept_failing.is_empty());
    }

    #[test]
    fn an_already_aligned_board_writes_nothing() {
        let dir = tempfile::TempDir::new().unwrap();
        let mut loaded = loaded_copy(dir.path());
        for review in &mut loaded.reviews {
            if review.round == 1 {
                review.round = 2;
            }
        }
        let repair = loaded.plan_review_round_repair().unwrap();
        assert!(repair.rewrites.is_empty());
    }

    #[test]
    fn a_round_that_already_holds_changes_required_is_left_failing() {
        let dir = tempfile::TempDir::new().unwrap();
        let mut loaded = loaded_copy(dir.path());
        let mut blocker = review(&loaded, "RV-0001-02-01").clone();
        blocker.id = "RV-0001-09-01".to_owned();
        blocker.round = 2;
        blocker.verdict = Verdict::ChangesRequired;
        blocker.findings.clear();
        blocker.migration_note = None;
        blocker.created_at = "2026-12-05T23:59:59Z".to_owned();
        loaded.reviews.push(blocker);

        let repair = loaded.plan_review_round_repair().unwrap();
        assert!(repair.rewrites.is_empty(), "must not claim acceptance");
        assert_eq!(repair.kept_failing, vec!["RV-0001-02-01".to_owned()]);
    }

    #[test]
    fn an_artifact_created_before_the_first_handover_is_refused() {
        let dir = tempfile::TempDir::new().unwrap();
        let mut loaded = loaded_copy(dir.path());
        loaded.events.retain(|event| event.action != "review");
        for review in &mut loaded.reviews {
            review.created_at = "2026-01-01T00:00:00Z".to_owned();
        }
        let error = loaded.plan_review_round_repair().unwrap_err().to_string();
        assert!(error.contains("before the first handover"), "{error}");
        assert!(error.contains("nothing was written"), "{error}");
    }

    #[test]
    fn rework_after_enforcement_requires_a_questionnaire() {
        let dir = tempfile::TempDir::new().unwrap();
        let mut loaded = loaded_copy(dir.path());
        loaded.events.clear();
        let event = |id: &str, action: &str, at: &str| mdboard_core::process::Event {
            id: id.to_owned(),
            at: at.to_owned(),
            action: action.to_owned(),
            card: Some("#0001".to_owned()),
            from: Some(mdboard_core::process::State::Pitch),
            to: Some(mdboard_core::process::State::Refine),
            actor: "owner".to_owned(),
            executor: "owner".to_owned(),
            authorised_by: None,
            authorization: None,
            reason: None,
            commit: None,
            metadata: Default::default(),
        };
        loaded.events.push(mdboard_core::process::Event {
            id: "E-policy".to_owned(),
            at: "2026-01-01T00:00:00Z".to_owned(),
            action: "refinement-policy-enabled".to_owned(),
            card: None,
            from: None,
            to: None,
            actor: "agent".to_owned(),
            executor: "agent".to_owned(),
            authorised_by: None,
            authorization: None,
            reason: None,
            commit: None,
            metadata: Default::default(),
        });
        loaded
            .events
            .push(event("E-old", "refine", "2025-12-01T00:00:00Z"));
        let mut card = loaded.find("#0001").unwrap().clone();
        card.kind = mdboard_core::process::Kind::Proposal;
        assert!(!loaded.questionnaire_required(&card));
        loaded
            .events
            .push(event("E-rework", "request-changes", "2026-01-02T00:00:00Z"));
        assert!(
            loaded.questionnaire_required(&card),
            "rework after enforcement must require a questionnaire"
        );
    }

    #[test]
    fn rework_starts_a_fresh_questionnaire_cycle() {
        let dir = tempfile::TempDir::new().unwrap();
        let mut loaded = loaded_copy(dir.path());
        loaded.events.clear();
        for action in ["refine", "request-changes"] {
            loaded.events.push(mdboard_core::process::Event {
                id: format!("E-{action}"),
                at: "2026-01-01T00:00:00Z".to_owned(),
                action: action.to_owned(),
                card: Some("#0001".to_owned()),
                from: Some(mdboard_core::process::State::Pitch),
                to: Some(mdboard_core::process::State::Refine),
                actor: "owner".to_owned(),
                executor: "owner".to_owned(),
                authorised_by: None,
                authorization: None,
                reason: None,
                commit: None,
                metadata: Default::default(),
            });
        }
        assert_eq!(loaded.refine_cycle("#0001"), 2);
    }

    #[test]
    fn an_accepted_review_that_predates_the_latest_handover_is_not_current() {
        use mdboard_core::process::ReviewArtifact;

        let dir = tempfile::TempDir::new().unwrap();
        let mut loaded = loaded_copy(dir.path());
        loaded.events.retain(|event| event.action != "review");
        let review = |id: &str, round: u32, verdict: Verdict, created_at: &str| ReviewArtifact {
            id: id.to_owned(),
            batch: "#0001".to_owned(),
            round,
            reviewer: "owner".to_owned(),
            authored_by: "owner".to_owned(),
            transcribed_by: None,
            verdict,
            findings: Vec::new(),
            four_eyes: true,
            forced: true,
            migration_note: None,
            created_at: created_at.to_owned(),
        };
        loaded.reviews = vec![
            review(
                "RV-0001-01-01",
                1,
                Verdict::ChangesRequired,
                "2026-12-05T23:54:19Z",
            ),
            review(
                "RV-0001-02-01",
                2,
                Verdict::Accepted,
                "2026-12-05T23:54:20Z",
            ),
        ];
        // The latest fixture handover is at 23:54:21Z, so the accepted artifact
        // was recorded before the round it claims.
        assert!(loaded.accepted_review_for("#0001", "owner").is_none());
        loaded.reviews[1].created_at = "2026-12-05T23:54:22Z".to_owned();
        assert!(loaded.accepted_review_for("#0001", "owner").is_some());
    }

    #[test]
    fn a_same_second_legacy_handover_makes_the_order_unknown() {
        use mdboard_core::process::{Event, ReviewArtifact, State};

        let dir = tempfile::TempDir::new().unwrap();
        let mut loaded = loaded_copy(dir.path());
        loaded
            .events
            .retain(|event| event.action != "handover" && event.action != "review");
        let handover = |id: &str| Event {
            id: id.to_owned(),
            at: "2026-01-01T00:00:00Z".to_owned(),
            action: "handover".to_owned(),
            card: Some("#0001".to_owned()),
            from: Some(State::Doing),
            to: Some(State::Handover),
            actor: "agent".to_owned(),
            executor: "agent".to_owned(),
            authorised_by: None,
            authorization: None,
            reason: None,
            commit: None,
            metadata: Default::default(),
        };
        loaded
            .events
            .push(handover("E-1767225600123456789-0001-handover"));
        loaded
            .events
            .push(handover("E-20260101T000000Z-0001-handover"));
        let mut review_event = handover("E-1767225600200000000-0001-review");
        review_event.action = "review".to_owned();
        review_event.from = None;
        review_event.to = None;
        review_event.reason = Some("review RV-0001-01-01: Accepted".to_owned());
        loaded.events.push(review_event);
        loaded.reviews = vec![ReviewArtifact {
            id: "RV-0001-01-01".to_owned(),
            batch: "#0001".to_owned(),
            round: 1,
            reviewer: "owner".to_owned(),
            authored_by: "owner".to_owned(),
            transcribed_by: None,
            verdict: Verdict::Accepted,
            findings: Vec::new(),
            four_eyes: true,
            forced: false,
            migration_note: None,
            created_at: "2026-01-01T00:00:00.200Z".to_owned(),
        }];

        let error = loaded.plan_review_round_repair().unwrap_err().to_string();
        assert!(error.contains("wall-clock second"), "{error}");
        assert!(loaded.accepted_review_for("#0001", "owner").is_none());
    }

    #[test]
    fn an_equal_timestamp_without_a_review_event_is_refused() {
        let dir = tempfile::TempDir::new().unwrap();
        let mut loaded = loaded_copy(dir.path());
        loaded.events.retain(|event| event.action != "review");
        for review in &mut loaded.reviews {
            review.created_at = "2026-12-05T23:54:21Z".to_owned();
        }
        let error = loaded.plan_review_round_repair().unwrap_err().to_string();
        assert!(error.contains("exact instant of a handover"), "{error}");
    }
}

#[cfg(test)]
mod legacy_handover_event_tests {
    use super::*;
    use mdboard_core::process::{ReviewArtifact, Verdict};

    #[test]
    fn legacy_handover_event_ids_still_derive_the_round() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/minimal");
        let mut loaded = ProcessLoaded::load(&root).unwrap();
        loaded.events.push(mdboard_core::process::Event {
            // Legacy id without the nanosecond prefix.
            id: "E-20260101T000000Z-0001-handover".to_owned(),
            at: "2026-01-01T00:00:00Z".to_owned(),
            action: "handover".to_owned(),
            card: Some("#0001".to_owned()),
            from: None,
            to: None,
            actor: "agent".to_owned(),
            executor: "agent".to_owned(),
            authorised_by: None,
            authorization: None,
            reason: None,
            commit: None,
            metadata: Default::default(),
        });
        loaded.reviews.push(ReviewArtifact {
            id: "RV-0001-01-01".to_owned(),
            batch: "#0001".to_owned(),
            round: 2,
            reviewer: "owner".to_owned(),
            authored_by: "owner".to_owned(),
            transcribed_by: None,
            verdict: Verdict::Accepted,
            findings: Vec::new(),
            four_eyes: true,
            forced: false,
            migration_note: None,
            created_at: "2026-01-01T00:05:00Z".to_owned(),
        });
        let repair = loaded.plan_review_round_repair().unwrap();
        assert!(
            repair
                .rewrites
                .iter()
                .any(|rewrite| rewrite.review_id == "RV-0001-01-01" && rewrite.to == 1),
            "legacy handover id was ignored: {:?}",
            repair.rewrites
        );
    }
}
