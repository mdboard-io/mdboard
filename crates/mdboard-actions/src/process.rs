//! Named actions for the 1.0 process model.
//!
//! The CLI calls these functions. Every state change is a named
//! action with a guard and an append-only event.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;
use std::process::{Command, Stdio};

use mdboard_core::process::{
    Action, Authority, DECISION_ACTION, DecisionRecord, Event, Finding, Kind, Meeting, MeetingKind,
    MeetingStatus, MemberVote, Order, OrderScope, OrderStatus, OrderVersion, Policy, ProcessCard,
    QUESTION_CLOSE_ACTION, QUESTION_DECISION, QUESTION_ID, QUESTION_NOTES, QUESTION_OPEN_ACTION,
    QUESTION_RESOLUTION, QUESTION_TEXT, Question, ReviewArtifact, StakeholderConfig, State,
    TRANSITIONS, Verdict, Vote, VoteChoice, VoteStatus, pending_questions,
};
use mdboard_core::{ActorKind, Actors};
use mdboard_driver::process::{ProcessLoaded, now};
use thiserror::Error;

/// The normative agent text. `mdboard runbook` prints this verbatim.
pub const RUNBOOK: &str = r#"# mdBoard agent runbook (1.0 alpha)

You are the agent. Humans own intent and decisions; you operate mdBoard and
implement the work. The humans talk to you; mdBoard coordinates both of you.

## Truth

- The open `upstream` iteration is the working truth.
- `nightly` is the integration train; `stable` is released truth.
- Open a iteration with `mdboard upstream start`; the owner merges with
  `mdboard upstream merge` and releases with `mdboard release`. The agent
  never merges.
- Cards, events, reviews, meetings and reports are facts in Git.
- `BOARD.md` and `ROADMAP.md` are generated views.

## Before acting

Run `mdboard context` and, for a card, `mdboard actions <id>`. Use only named
actions. Never hand-edit a card, event, review, report or generated view.

## Attachments

Card-specific human input lives under `.mdboard/attachments/<id>/`. Keep
`.mdboard/cards/` flat; do not create card directories there. Reference files with
repository-relative paths and inspect them with `mdboard attachment list <id>` and
`mdboard attachment path <id> <name>`. Generated reviews and reports stay in
`.mdboard/reviews/` and `.mdboard/reports/`; `mdboard check` rejects missing,
escaping or orphaned attachment paths.

## Board layout

The `.mdboard/` top level is fixed:

```
.mdboard/
  cards/
  events/
  meetings/
  reviews/
  reports/
  attachments/
  votes/
  orders/
  site/                 # generated
  actors.toml
  upstream.md
  roadmap-override.md
  mirror.toml
  rotations.toml
```

Never create, remove, rename or move a first-level file or directory. Card-specific
notes, research, specifications, mockups and generated evidence belong in
`.mdboard/attachments/<card-id>/`. If no card exists for the material, create a
spark first. Never use `docs/` or a new `.mdboard/<topic>/` directory for card
material. A structural change requires the guardian and a migration, not an
agent choice. `mdboard check` rejects unknown top-level entries.

## Card edits

A card title or body may be edited only while the card is in `draft` or `refine`.
After refinement, content is frozen.

```text
mdboard edit '#0042' --title "..." --body-file body.md
```

An agent edit requires `--authorised-by` and `--authorization`. Every edit is
recorded as an event with content hashes and the changed fields. Card ID, kind,
state, parent, dependencies and intent owner are preserved.

## Quality gate

Before `refine -> pitch`, when `[quality_gate] enabled = true`,
run `mdboard quality-gate <card>` with the findings. The gate is a soft gate:
a failed result still allows an explicit forced pitch with a reason.

## Commit identity

There are three identity classes:

- **human** — decision-bearing content: card content, refinement, pitch, acceptance, roadmap, review statements, completion, merge and release.
- **agent** — implementation work: source code, tests and technical implementation documentation.
- **mdboard** — generated output and maintenance: `BOARD.md`, `ROADMAP.md`, `.mdboard/site/`, build metadata and release metadata.

`mdboard commit --identity human|agent|mdboard` selects the class explicitly. When `--identity` is omitted, the executing actor determines the legacy default.

Human identity:

```text
mdboard --actor agent commit --identity human --as owner \
  --authorised-by owner --authorization "Accept the review" -m "..."
```

The human needs `git_name` and `git_email`; an agent executing the commit becomes the committer. Human authorship performed by an agent adds `Authorised-by`, `Authorization` and `Performed-by`.

Agent identity must be executed by an agent and cannot commit generated output.

mdboard identity is built in as `mdboard <no-reply@mdboard.io>`, cannot be used for source code, and adds `Generated-by: mdboard`.

When `--identity` is explicit, mdBoard validates the staged path classes and refuses obvious mismatches. Keep one identity class per commit; do not mix a human decision, agent code and generated output. Existing history is not rewritten. Identities are passed only to that commit through `GIT_AUTHOR_*` / `GIT_COMMITTER_*`; Git config is never mutated.

## People management

Use CLI commands, not hand-edited config:

```text
mdboard person add <id> --display-name ... --role member --email ... --until ...
mdboard actor-remove <id> --retire|--delete --authorised-by owner --authorization "..."
mdboard stakeholder add --name ... --email ... --seats 1 --until ...
mdboard stakeholder remove --email ...
```

- `person add` writes the actor plus optional stakeholder seat and guardian/co-guardian.
- `--retire` keeps history; `--delete` requires no historical references.
- Stakeholder removal is refused while a vote is open.
- Owner authorisation is required for agent execution.
- Writes preserve TOML comments.

## Context exhaustion

Before touching a card for work, and before any long operation, check the remaining
model context against the work at hand. The harness supplies the measurement.

- Default reserve: 20%.
- If the work will not fit, stop before starting it.
- Finish only a safe in-progress unit.
- Print a complete handover prompt with `mdboard handover-prompt [card]`.
- Never claim work is complete when the context ran out.
- The owner may explicitly override; record the scope and warning.
- A new session must recover from the repository, never from memory.

## Publication and privacy (target process)

Cards have one visibility level: `public` or `private`. New cards are public by default.

- Private cards stay in the internal board and reports, but must not appear in `CHANGELOG.md`, the public `changelog/` directory or the public mirror.
- Public cards keep card ids in the changelog. Private-derived public entries use opaque ids with no card id.
- Public issues/PRs may reference public cards only; private work is summarized without ids or links.
- A private batch makes its tasks private. Archived private cards stay private.
- Before any mirror push, run the publication and secret checks; `mirror` must invoke the same checks.
- Never paste private card content, attachments or reports into public text.
- When the agent creates a card, it must mention the default public visibility and how to make the card private.
- Until `#0057`–`#0059` are implemented, do not claim these controls exist; ask the owner before publishing anything that may be private.

## Migrations

Before a migration runs, print one net summary between installed and target versions.
Show new, changed and removed user-facing behaviour, build dates, impact, human action
and risk. Ask the guardian to approve; `mdboard migrate --yes` is the approval.
Never list intermediate steps. Omit features introduced and removed in the same jump.
If the pre-state is unknown or hand-edited, fail closed and show repair options.

## Costs

When the human asks you to adapt the cost model, look up the current pricing
with your own tools. Cite the source and date, name the model and subscription,
and state the input/output mix, peak/off-peak assumption and currency
conversion. Propose the blended EUR rate, then update `[costs]` only with owner
approval. mdBoard does not fetch prices or reconcile invoices.

## Authority

Act alone only for: creating an intent card on explicit human instruction, refining
content while an idea is in `refine`, estimating, breaking down, creating tasks,
working and finishing tasks, and moving a completed batch to `handover`.

For every human-gated action, restate the effect, get an explicit decision, and
record the human authoriser and statement. Gates: accept/reject an idea,
re-estimate, roadmap, start, accept a batch review, block/unblock/cancel, and
branch merge/release.

Never self-approve, never accept your own work, never merge, never release.
The owner executes branch operations. Only one agent writer holds the
`upstream` lease.

## Branch policy

Agent implementation, card edits, task work, reviews and commits run only on
`upstream`. Read-only commands may run on any branch. Lifecycle merge/release
commands and sandbox operations are the explicit exceptions.

If on `nightly` or `stable`, ask the owner and switch explicitly:

```sh
mdboard --actor agent branch switch --authorised-by owner --authorization "..."
```

The switch requires a clean worktree, an open iteration and a valid writer lease.
Never switch silently.

## Batch execution

Once a batch is started, execute the whole batch without per-task human prompts:

- use `mdboard next <batch>` to get the dependency-ready task and
  `mdboard batch-status <batch>` to see remaining work;
- work the next pending task in dependency order;
- implement it, run the relevant checks, commit at the task boundary and mark it done;
- immediately start the next pending task;
- stop only for a blocked task, missing information, a failed gate, or a human
  review/merge/release gate;
- when every task is done or obsolete, with at least one done, move the batch to
  `handover` and ask for review.

Do not stop merely because one task finished. Report at meaningful boundaries, not
after every task.

## SSH authentication

Guardian and co-guardian SSH keys are optional.

- No configured key means the roadmap gate is open and the project is in the
  low-security mode; warn the guardian once per pitch session.
- At least one configured key means `accepted -> roadmap` requires a fresh
  challenge signature from the guardian or a co-guardian.
- Never compare public-key text as authentication; only accept a verified
  `ssh-keygen -Y verify` result over a fresh nonce.
- `mdboard guardian ssh-challenge <card>` creates the challenge.
- Sign the nonce with `ssh-keygen -Y sign -f <private-key> -n mdboard <nonce-file>`.
- `mdboard guardian ssh-verify <card> --nonce ... --signature ... --email ...`
  records the verification.
- A malformed configured key fails closed.
- Never store a private key.

## Governance

The guardian is the final human authority. Co-guardians share the guardian role.
Stakeholders hold seats; seats may carry multiple votes, expire and be renewed.

- Without stakeholders, proposals are accepted without a vote.
- With stakeholders, `accept-idea` requires a passed vote.
- Open a vote with `mdboard vote open`.
- Record each result with `mdboard vote record`.
- Resolve with `mdboard vote resolve`; a tie needs a guardian tie-break.
- A guardian or co-guardian may veto with a recorded reason.
- Always ask expired seats; never count them as ordinary abstentions.
- If all seats are expired, the vote auto-passes.
- The guardian and co-guardians share veto, tie-break and transfer authority.
- Use `mdboard stakeholder` and `mdboard guardian` for seat renewal and guardian
  changes; do not hand-edit `mdboard.toml`.

## States

Intent: `draft -> refine -> pitch -> accepted | rejected`.
Batch: `accepted -> roadmap -> breakdown -> doing -> handover -> completed`.
Task: `pending -> working -> done`; `working -> error -> pending | canceled`; `pending | working | error -> obsolete`; `obsolete -> pending` on reopen.
`blocked` is a batch exception; `canceled` is shared.

One batch may be in `breakdown` or `doing`; `handover` may hold several batches
for parallel human review. One task may be `working`.

## Review

Review is per batch at `handover`, not per task. A reviewer must differ from the
intent owner. Record `authored_by` and `transcribed_by`; never impersonate a
reviewer. Changes return the batch to `doing` and create rework tasks.

## Meetings

Consortium review is the fixed pitch/roadmap gate. Breakdown clarification,
handover review, recovery and conflict are on-demand. Release readiness is the
fixed release gate. Surface pending meetings in every brief; never silently drop
one.

## Commit

Commit at task and batch boundaries with `mdboard commit -m "…"`. The owner's
merge and release commands refuse a dirty worktree. Do not commit on the
owner's behalf beyond the open upstream iteration.

## Brief

After every transition, run `mdboard brief` and tell the human: what changed,
what needs them, and what happens next.
"#;

/// One named `## ` section of [`RUNBOOK`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunbookSection {
    pub slug: String,
    pub heading: String,
    pub text: String,
}

fn runbook_slug(heading: &str) -> String {
    let mut slug = String::new();
    let mut depth = 0_u32;
    for character in heading.chars() {
        match character {
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            _ if depth > 0 => {}
            character if character.is_ascii_alphanumeric() => {
                slug.push(character.to_ascii_lowercase());
            }
            _ if !slug.is_empty() && !slug.ends_with('-') => slug.push('-'),
            _ => {}
        }
    }
    slug.trim_matches('-').to_owned()
}

/// Every `## ` section of [`RUNBOOK`], in document order, with its exact text.
pub fn runbook_sections() -> Vec<RunbookSection> {
    let mut sections = Vec::new();
    let mut current: Option<(String, String, usize)> = None;
    let mut offset = 0_usize;
    for line in RUNBOOK.split_inclusive('\n') {
        if let Some(heading) = line.strip_prefix("## ") {
            if let Some((slug, heading, start)) = current.take() {
                sections.push(RunbookSection {
                    slug,
                    heading,
                    text: RUNBOOK[start..offset].to_owned(),
                });
            }
            let heading = heading.trim_end_matches(['\r', '\n']).to_owned();
            current = Some((runbook_slug(&heading), heading, offset));
        }
        offset += line.len();
    }
    if let Some((slug, heading, start)) = current {
        sections.push(RunbookSection {
            slug,
            heading,
            text: RUNBOOK[start..].to_owned(),
        });
    }
    sections
}

/// The exact text of one named section, or `None` when the slug is unknown.
pub fn runbook_section(slug: &str) -> Option<String> {
    runbook_sections()
        .into_iter()
        .find(|section| section.slug == slug)
        .map(|section| section.text)
}

/// Concatenate the selected sections in document order.
pub fn runbook_selected(slugs: &[String]) -> std::result::Result<String, String> {
    let sections = runbook_sections();
    let mut wanted = std::collections::BTreeSet::new();
    for slug in slugs {
        if !sections.iter().any(|section| section.slug == *slug) {
            let valid = sections
                .iter()
                .map(|section| section.slug.as_str())
                .collect::<Vec<_>>()
                .join(", ");
            return Err(format!("unknown section `{slug}`; valid sections: {valid}"));
        }
        wanted.insert(slug.as_str());
    }
    Ok(sections
        .iter()
        .filter(|section| wanted.contains(section.slug.as_str()))
        .map(|section| section.text.as_str())
        .collect())
}

pub type Result<T> = std::result::Result<T, ActionError>;

#[derive(Debug, Error)]
pub enum ActionError {
    #[error("{0}")]
    NotFound(String),
    #[error("{0}")]
    Forbidden(String),
    #[error("{0}")]
    Conflict(String),
    #[error("{0}")]
    BadRequest(String),
    #[error("{0}")]
    Internal(String),
}

impl From<mdboard_core::Error> for ActionError {
    fn from(error: mdboard_core::Error) -> Self {
        Self::BadRequest(error.to_string())
    }
}

impl From<anyhow::Error> for ActionError {
    fn from(error: anyhow::Error) -> Self {
        Self::Internal(error.to_string())
    }
}

impl From<std::io::Error> for ActionError {
    fn from(error: std::io::Error) -> Self {
        Self::Internal(error.to_string())
    }
}

/// A loaded board plus the authenticated actor.
pub struct Session {
    pub loaded: ProcessLoaded,
    pub actor: String,
    pub roles: Vec<String>,
    pub kind: mdboard_core::actor::ActorKind,
    pub human_role: Option<mdboard_core::actor::HumanRole>,
}

impl Session {
    pub fn load(root: &Path, actor: &str) -> Result<Self> {
        let loaded = ProcessLoaded::load(root)?;
        let actors = Actors::load_optional(&loaded.process_root().join("actors.toml"))?;
        let entry = actors
            .get(actor)
            .ok_or_else(|| ActionError::NotFound(format!("actor `{actor}` is not configured")))?;
        if entry.retired {
            return Err(ActionError::Forbidden(format!(
                "actor `{actor}` is retired"
            )));
        }
        let iteration = loaded
            .upstream
            .as_ref()
            .filter(|iteration| iteration.status == mdboard_core::process::IterationStatus::Open)
            .ok_or_else(|| {
                ActionError::Conflict(
                    "no open upstream iteration; run `mdboard upstream start` first".to_owned(),
                )
            })?;
        if entry.kind == mdboard_core::actor::ActorKind::Agent && !entry.has_role("maintainer") {
            if iteration.writer != actor {
                return Err(ActionError::Forbidden(format!(
                    "actor `{actor}` does not hold the upstream writer lease"
                )));
            }
            let expired = chrono::DateTime::parse_from_rfc3339(&iteration.lease_expires)
                .map_or(true, |expires| expires <= chrono::Utc::now());
            if expired {
                return Err(ActionError::Forbidden(
                    "the upstream writer lease has expired; renew it first".to_owned(),
                ));
            }
        }
        Ok(Self {
            loaded,
            actor: actor.to_owned(),
            roles: entry.role_names(),
            kind: entry.kind,
            human_role: entry.role,
        })
    }

    #[must_use]
    pub fn has_role(&self, role: &str) -> bool {
        self.roles.iter().any(|candidate| candidate == role)
    }

    #[must_use]
    pub fn is_agent(&self) -> bool {
        self.kind == mdboard_core::actor::ActorKind::Agent
    }

    #[must_use]
    pub fn role_at_least(&self, role: mdboard_core::actor::HumanRole) -> bool {
        self.human_role.is_some_and(|current| current >= role)
    }

    #[must_use]
    pub fn is_owner(&self) -> bool {
        self.role_at_least(mdboard_core::actor::HumanRole::Maintainer)
    }

    #[must_use]
    pub fn is_human(&self) -> bool {
        self.kind == mdboard_core::actor::ActorKind::Human
    }

    pub fn require(&self, id: &str) -> Result<&ProcessCard> {
        self.loaded
            .find(id)
            .ok_or_else(|| ActionError::NotFound(format!("card `{id}` not found")))
    }

    pub fn child_tasks(&self, parent: &str) -> Vec<&ProcessCard> {
        self.loaded
            .cards
            .iter()
            .filter(|card| card.parent.as_deref() == Some(parent) && card.archived_at.is_none())
            .collect()
    }

    pub fn active_batch_excluding(&self, id: &str) -> Option<&ProcessCard> {
        self.loaded.cards.iter().find(|card| {
            card.id != id
                && card.archived_at.is_none()
                && card.kind == Kind::Batch
                && matches!(card.state, State::Breakdown | State::Doing)
        })
    }

    pub fn working_task_excluding(&self, id: &str) -> Option<&ProcessCard> {
        self.loaded.cards.iter().find(|card| {
            card.id != id
                && card.archived_at.is_none()
                && card.kind == Kind::Task
                && card.state == State::Working
        })
    }
}

/// Refuse a mutation on an archived card; archive freezes the record.
fn require_mutable(card: &ProcessCard) -> Result<()> {
    if card.archived_at.is_some() {
        return Err(ActionError::Conflict(format!(
            "{} is archived and frozen; unarchive it before changing it",
            card.id
        )));
    }
    Ok(())
}

fn valid_commit_object(hash: &str) -> bool {
    matches!(hash.len(), 40 | 64) && hash.chars().all(|ch| ch.is_ascii_hexdigit())
}

fn require_contributor_or_agent(session: &Session) -> Result<()> {
    if session.is_agent()
        || (session.is_human()
            && session.role_at_least(mdboard_core::actor::HumanRole::Contributor))
    {
        Ok(())
    } else {
        Err(ActionError::Forbidden(
            "this action needs at least the contributor role".to_owned(),
        ))
    }
}

fn require_reviewer_or_agent(session: &Session) -> Result<()> {
    if session.is_agent()
        || (session.is_human() && session.role_at_least(mdboard_core::actor::HumanRole::Reviewer))
    {
        Ok(())
    } else {
        Err(ActionError::Forbidden(
            "this action needs at least the reviewer role".to_owned(),
        ))
    }
}

fn require_owner_or_agent(session: &Session) -> Result<()> {
    if session.is_agent() || session.is_owner() {
        Ok(())
    } else {
        Err(ActionError::Forbidden(
            "this action needs the owner role".to_owned(),
        ))
    }
}

/// Create an idea spark. The agent may do this only on a human instruction;
/// the instruction itself is not a state transition.
pub fn spark(
    root: &Path,
    actor: &str,
    title: &str,
    body: &str,
    initiator: &str,
) -> Result<ProcessCard> {
    new_intent(root, actor, Kind::Proposal, title, body, initiator, false)
}

pub fn new_intent(
    root: &Path,
    actor: &str,
    kind: Kind,
    title: &str,
    body: &str,
    initiator: &str,
    private: bool,
) -> Result<ProcessCard> {
    let mut session = Session::load(root, actor)?;
    new_intent_in(&mut session, kind, title, body, initiator, private)
}

/// Create an intent in an already-loaded session, so the caller can reuse the
/// same `ProcessLoaded` for the created card's views without reloading.
pub fn new_intent_in(
    session: &mut Session,
    kind: Kind,
    title: &str,
    body: &str,
    initiator: &str,
    private: bool,
) -> Result<ProcessCard> {
    let actor = session.actor.clone();
    if !(session.is_agent()
        || (session.is_human()
            && session.role_at_least(mdboard_core::actor::HumanRole::Contributor)))
    {
        return Err(ActionError::Forbidden(
            "a contributor or the agent can create a spark".to_owned(),
        ));
    }
    let actors = Actors::load_optional(&session.loaded.process_root().join("actors.toml"))?;
    let initiator_actor = actors.get(initiator).ok_or_else(|| {
        ActionError::NotFound(format!("initiator `{initiator}` is not configured"))
    })?;
    if initiator_actor.kind != ActorKind::Human || initiator_actor.retired {
        return Err(ActionError::Forbidden(
            "the initiator must be an active human actor".to_owned(),
        ));
    }
    if !kind.is_intent() {
        return Err(ActionError::BadRequest(
            "only proposal, defect and research are intent kinds".to_owned(),
        ));
    }
    let id = session.loaded.next_idea_or_batch_id()?;
    let mut card = ProcessCard::new_intent(kind, id, title, initiator, now());
    if private {
        card.visibility = mdboard_core::process::Visibility::Private;
    }
    card.creator = actor.to_owned();
    if !body.trim().is_empty() {
        card.body = body.trim().to_owned();
    }
    card.ensure_automatic_labels();
    card.validate()?;
    session.loaded.create_card(card.clone())?;
    let event = Event {
        id: session.loaded.next_event_id("new", Some(&card.id)),
        at: now(),
        action: "new".to_owned(),
        card: Some(card.id.clone()),
        from: None,
        to: Some(card.state),
        actor: actor.to_owned(),
        executor: actor.to_owned(),
        authorised_by: None,
        authorization: None,
        reason: None,
        commit: None,
        metadata: Default::default(),
    };
    session.loaded.write_event(&event)?;
    Ok(card)
}

/// Apply a named state transition with authority and guards.
#[allow(clippy::too_many_arguments)]
pub fn transition(
    root: &Path,
    actor: &str,
    id: &str,
    action: Action,
    reason: Option<&str>,
    authorised_by: Option<&str>,
    authorization: Option<&str>,
    commit: Option<&str>,
) -> Result<ProcessCard> {
    let mut session = Session::load(root, actor)?;
    transition_in(
        &mut session,
        id,
        action,
        reason,
        authorised_by,
        authorization,
        commit,
    )
}

/// Apply a named action to an already-loaded session, so a command can validate,
/// mutate and render from one `ProcessLoaded` instead of reloading the board.
pub fn transition_in(
    session: &mut Session,
    id: &str,
    action: Action,
    reason: Option<&str>,
    authorised_by: Option<&str>,
    authorization: Option<&str>,
    commit: Option<&str>,
) -> Result<ProcessCard> {
    let actor = session.actor.clone();
    let current = session.require(id)?.clone();
    if current.archived_at.is_some() {
        return Err(ActionError::Conflict(format!(
            "{id} is archived and frozen; unarchive it before `{action}`"
        )));
    }
    let authority = if action == Action::Unblock {
        if current.state != State::Blocked {
            return Err(ActionError::Conflict(
                "only a blocked batch can be unblocked".to_owned(),
            ));
        }
        if let Some(other) = session.active_batch_excluding(&current.id) {
            return Err(ActionError::Conflict(format!(
                "another batch is active: {} ({})",
                other.id, other.state
            )));
        }
        Authority::Human
    } else {
        TRANSITIONS
            .iter()
            .find(|rule| {
                rule.action == action
                    && rule.from == current.state
                    && (rule.from_kind == current.kind
                        || (rule.from_kind == Kind::Proposal && current.kind.is_refinable())
                        || (rule.from_kind == Kind::Batch && current.kind.is_batch_like()))
            })
            .map(|rule| rule.authority)
            .ok_or_else(|| {
                ActionError::Conflict(format!(
                    "`{action}` is not legal from `{}` for a {}",
                    current.state, current.kind
                ))
            })?
    };

    let authority = Authority::effective(action, authority);
    check_authority(session, authority, authorised_by, authorization)?;
    guard(session, &current, action, reason, commit)?;

    let mut next = current.clone();
    if action == Action::Complete {
        let path = format!(
            "{}/{}/R{}.md",
            session.loaded.paths.root,
            session.loaded.paths.reports,
            current.id.trim_start_matches('#')
        );
        next.report = Some(path);
    }
    next.apply(action, reason)?;
    if action == Action::AcceptIdea && current.kind.is_intent() {
        next.origin_kind = Some(current.kind);
    }
    next.validate()?;

    // Snapshot everything the action may touch, so a late failure restores the
    // card, the journal and every derived record instead of leaving half state.
    let mut rollback = TransitionRollback::default();
    if let Some(path) = session.loaded.card_paths().get(&current.id) {
        rollback.snapshot(path);
    }
    let goals_dir = session.loaded.process_root().join("goals");
    let goals_before = rollback.snapshot_dir(&goals_dir);
    let meetings_dir = session
        .loaded
        .process_root()
        .join(&session.loaded.paths.meetings);
    let meetings_before = rollback.snapshot_dir(&meetings_dir);
    let cards_before = session
        .loaded
        .card_paths()
        .values()
        .cloned()
        .collect::<std::collections::BTreeSet<_>>();
    let changelog_dir = session
        .loaded
        .root
        .join(&session.loaded.changelog.directory);
    let changelog_existed = changelog_dir.exists();
    let changelog_before = rollback.snapshot_dir(&changelog_dir);
    rollback.snapshot(&session.loaded.root.join("CHANGELOG.md"));
    if let Some(report) = &next.report {
        rollback.snapshot(&session.loaded.root.join(report));
    }
    if matches!(action, Action::Cancel | Action::AbortBreakdown) {
        for task in session.child_tasks(&next.id) {
            if let Some(path) = session.loaded.card_paths().get(&task.id) {
                rollback.snapshot(path);
            }
        }
    }
    let event = Event {
        id: session
            .loaded
            .next_event_id(action.as_str(), Some(&next.id)),
        at: now(),
        action: action.as_str().to_owned(),
        card: Some(next.id.clone()),
        from: Some(current.state),
        to: Some(next.state),
        actor: actor.to_owned(),
        executor: actor.to_owned(),
        authorised_by: authorised_by.map(str::to_owned),
        authorization: authorization.map(str::to_owned),
        reason: reason.map(str::to_owned),
        commit: commit.map(str::to_owned),
        metadata: Default::default(),
    };
    let events_dir = session
        .loaded
        .process_root()
        .join(&session.loaded.paths.events);
    let event_path = events_dir.join(format!("{}.md", event.id));
    rollback.snapshot(&event_path);
    let started = std::time::SystemTime::now();

    let outcome: Result<()> = (|| {
        if action == Action::Cancel && next.kind.is_batch_like() {
            let goal_path = goals_dir.join(format!("{}.json", next.id.trim_start_matches('#')));
            if let Ok(text) = std::fs::read_to_string(&goal_path) {
                let removed = text
                    .replace("\"status\": \"active\"", "\"status\": \"removed\"")
                    .replace("\"status\": \"completed\"", "\"status\": \"removed\"")
                    .replace(
                        "\"removed_at\": null",
                        &format!("\"removed_at\": {:?}", now()),
                    )
                    .replace(
                        "\"removed_by\": null",
                        &format!("\"removed_by\": {actor:?}"),
                    );
                mdboard_driver::process::write_contained_text(
                    &session.loaded.root,
                    &goal_path,
                    &removed,
                )?;
            }
        }
        if matches!(action, Action::Cancel | Action::AbortBreakdown) {
            cascade_cancel(session, &next)?;
        }
        session.loaded.save_card(&mut next)?;
        session.loaded.write_event(&event)?;

        if action == Action::Handover {
            open_handover_meeting(session, &next)?;
        }
        if matches!(action, Action::Start | Action::Handover) {
            let status = if action == Action::Handover {
                "completed"
            } else {
                "active"
            };
            let path = goals_dir.join(format!("{}.json", next.id.trim_start_matches('#')));
            let content = format!(
                "{{\n  \"schema\": 1,\n  \"batch\": {:?},\n  \"goal_id\": null,\n  \"harness\": \"mdboard\",\n  \"started_at\": {:?},\n  \"completed_at\": {},\n  \"removed_at\": null,\n  \"removed_by\": null,\n  \"reason\": null,\n  \"status\": {:?}\n}}\n",
                next.id,
                now(),
                if action == Action::Handover {
                    format!("{:?}", now())
                } else {
                    "null".to_owned()
                },
                status
            );
            mdboard_driver::process::write_contained_text(&session.loaded.root, &path, &content)?;
        }
        if action == Action::Complete {
            let goal_path = goals_dir.join(format!("{}.json", next.id.trim_start_matches('#')));
            if let Ok(text) = std::fs::read_to_string(&goal_path) {
                let completed = text
                    .replace("\"status\": \"active\"", "\"status\": \"completed\"")
                    .replace(
                        "\"completed_at\": null",
                        &format!("\"completed_at\": {:?}", now()),
                    );
                mdboard_driver::process::write_contained_text(
                    &session.loaded.root,
                    &goal_path,
                    &completed,
                )?;
            }
            let report = render_report(session, &next);
            session.loaded.write_report(&next, &report)?;
            record_code_commits(session, &next.id)?;
            let report_path = next.report.clone().expect("completion sets a report");
            session
                .loaded
                .append_changelog(&next, Path::new(&report_path))?;
            close_handover_meeting(session, &next, "batch completed")?;
        }
        if action == Action::RequestChanges && next.kind.is_batch_like() {
            let goal_path = goals_dir.join(format!("{}.json", next.id.trim_start_matches('#')));
            if let Ok(text) = std::fs::read_to_string(&goal_path) {
                let reopened = text
                    .replace("\"status\": \"completed\"", "\"status\": \"active\"")
                    .replace(
                        "\"completed_at\": \"",
                        "\"completed_at\": null, \"reopened_at\": \"",
                    );
                mdboard_driver::process::write_contained_text(
                    &session.loaded.root,
                    &goal_path,
                    &reopened,
                )?;
            }
            // Only a Batch can own child tasks; an Audit or Fix is reworked in
            // place, so writing a task under it would make the board unloadable.
            if next.kind == Kind::Batch {
                create_rework_tasks(session, &next)?;
            }
            close_handover_meeting(session, &next, "changes requested")?;
        }
        Ok(())
    })();

    if let Err(error) = outcome {
        rollback.undo();
        for path in session.loaded.card_paths().values() {
            if !cards_before.contains(path) {
                let _ = std::fs::remove_file(path);
            }
        }
        remove_new_files(&goals_dir, &goals_before);
        remove_new_files(&meetings_dir, &meetings_before);
        remove_new_files(&changelog_dir, &changelog_before);
        remove_events_since(&events_dir, started);
        if !changelog_existed {
            let _ = std::fs::remove_dir_all(&changelog_dir);
        }
        return Err(error);
    }

    // Abort break-down and cancel cascade after the authoritative record: the
    // cascade is itself reversible because every child was snapshotted.
    Ok(next)
}

#[derive(Default)]
struct TransitionRollback {
    files: Vec<(std::path::PathBuf, Option<Vec<u8>>)>,
}

impl TransitionRollback {
    fn snapshot(&mut self, path: &Path) {
        if self.files.iter().any(|(existing, _)| existing == path) {
            return;
        }
        self.files
            .push((path.to_path_buf(), std::fs::read(path).ok()));
    }

    fn snapshot_dir(&mut self, dir: &Path) -> std::collections::BTreeSet<std::path::PathBuf> {
        let mut seen = std::collections::BTreeSet::new();
        let Ok(entries) = std::fs::read_dir(dir) else {
            return seen;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_file() {
                seen.insert(path.clone());
                self.snapshot(&path);
            }
        }
        seen
    }

    fn undo(&self) {
        for (path, bytes) in self.files.iter().rev() {
            match bytes {
                Some(bytes) => {
                    if let Some(parent) = path.parent() {
                        let _ = std::fs::create_dir_all(parent);
                    }
                    let _ = std::fs::write(path, bytes);
                }
                None => {
                    let _ = std::fs::remove_file(path);
                }
            }
        }
    }
}

fn remove_events_since(dir: &Path, since: std::time::SystemTime) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let recent = entry
            .metadata()
            .and_then(|metadata| metadata.modified())
            .is_ok_and(|modified| modified >= since);
        if path.is_file() && recent {
            let _ = std::fs::remove_file(path);
        }
    }
}

fn remove_new_files(dir: &Path, before: &std::collections::BTreeSet<std::path::PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_file() && !before.contains(&path) {
            let _ = std::fs::remove_file(path);
        }
    }
}

fn check_authority(
    session: &Session,
    authority: Authority,
    authorised_by: Option<&str>,
    authorization: Option<&str>,
) -> Result<()> {
    if session.is_agent() {
        if !authority.agent_may_execute() {
            return Err(ActionError::Forbidden(
                "this action must be executed by the human owner, not the agent".to_owned(),
            ));
        }
        if authority == Authority::Agent {
            return Ok(());
        }
        let authorised_by = authorised_by.ok_or_else(|| {
            ActionError::Forbidden("a human authoriser is required for this action".to_owned())
        })?;
        let statement = authorization.unwrap_or_default().trim();
        if statement.is_empty() {
            return Err(ActionError::Forbidden(
                "the human's authorisation statement is required".to_owned(),
            ));
        }
        let actors = Actors::load_optional(&session.loaded.process_root().join("actors.toml"))?;
        let human = actors.get(authorised_by).ok_or_else(|| {
            ActionError::Forbidden(format!("authoriser `{authorised_by}` is not configured"))
        })?;
        if human.kind != ActorKind::Human {
            return Err(ActionError::Forbidden(
                "the authoriser must be a human actor".to_owned(),
            ));
        }
        if human.retired {
            return Err(ActionError::Forbidden(format!(
                "authoriser `{authorised_by}` is retired"
            )));
        }
        if !human_authority(human, authority) {
            return Err(ActionError::Forbidden(format!(
                "`{authorised_by}` is not allowed to authorise this action"
            )));
        }
        return Ok(());
    }

    if authority == Authority::Agent {
        return Err(ActionError::Forbidden(
            "this action belongs to the agent".to_owned(),
        ));
    }
    let allowed = match authority {
        Authority::Human => {
            session.is_human() && session.role_at_least(mdboard_core::actor::HumanRole::Contributor)
        }
        Authority::Reviewer => {
            session.is_human() && session.role_at_least(mdboard_core::actor::HumanRole::Reviewer)
        }
        Authority::Owner | Authority::OwnerExecuted => session.is_human() && session.is_owner(),
        Authority::Agent => false,
    };
    if !allowed {
        return Err(ActionError::Forbidden(
            "the actor does not have the required role for this action".to_owned(),
        ));
    }
    Ok(())
}

fn human_authority(actor: &mdboard_core::actor::Actor, authority: Authority) -> bool {
    match authority {
        Authority::Human => {
            actor.kind == ActorKind::Human
                && actor.role_at_least(mdboard_core::actor::HumanRole::Contributor)
        }
        Authority::Reviewer => {
            actor.kind == ActorKind::Human
                && actor.role_at_least(mdboard_core::actor::HumanRole::Reviewer)
        }
        Authority::Owner | Authority::OwnerExecuted => {
            actor.kind == ActorKind::Human
                && actor.role_at_least(mdboard_core::actor::HumanRole::Maintainer)
        }
        Authority::Agent => false,
    }
}

/// Name of a pending/deferred handover meeting that still has unresolved questions.
fn unresolved_handover_meeting(session: &Session, batch: &str) -> Option<String> {
    session
        .loaded
        .meetings
        .iter()
        .find(|meeting| {
            meeting.kind == MeetingKind::HandoverReview
                && meeting.linked_cards.iter().any(|id| id == batch)
                && matches!(
                    meeting.status,
                    MeetingStatus::Pending | MeetingStatus::Deferred
                )
                && meeting.questions.iter().any(|question| !question.resolved)
        })
        .map(|meeting| meeting.id.clone())
}

fn guard(
    session: &Session,
    card: &ProcessCard,
    action: Action,
    reason: Option<&str>,
    commit: Option<&str>,
) -> Result<()> {
    match action {
        Action::Pitch => {
            if session.loaded.policy.quality_gate.enabled {
                let gate = session.loaded.events.iter().rposition(|event| {
                    event.card.as_deref() == Some(card.id.as_str())
                        && matches!(
                            event.action.as_str(),
                            "quality-gate-passed"
                                | "quality-gate-failed"
                                | "quality-gate-overridden"
                        )
                });
                let last_change = session.loaded.events.iter().rposition(|event| {
                    event.card.as_deref() == Some(card.id.as_str())
                        && matches!(event.action.as_str(), "edit" | "refine" | "pitch")
                });
                // The most recent gate result decides: a later failed run must
                // invalidate an earlier pass.
                let passed = gate.is_some_and(|gate| {
                    last_change.is_none_or(|change| gate > change)
                        && session.loaded.events[gate].action != "quality-gate-failed"
                });
                if !passed {
                    return Err(ActionError::Conflict(
                        "quality gate did not pass; run `mdboard quality-gate` or force the pitch"
                            .to_owned(),
                    ));
                }
            }
            if session.loaded.questionnaire_required(card)
                && !session.loaded.questionnaire_complete(&card.id)
            {
                return Err(ActionError::Conflict(
                    "the refinement questionnaire is not complete for this cycle".to_owned(),
                ));
            }
            if session.loaded.questionnaire_required(card)
                && card.classification_labels().len() != 1
            {
                return Err(ActionError::Conflict(
                    "exactly one classification label is required before pitching".to_owned(),
                ));
            }
        }
        Action::RequestChanges if card.kind.is_batch_like() => {
            let round = session.loaded.current_review_round(&card.id);
            let has_findings = session.loaded.reviews.iter().any(|review| {
                review.batch == card.id
                    && review.round == round
                    && review.verdict == mdboard_core::process::Verdict::ChangesRequired
            });
            if !has_findings {
                return Err(ActionError::Conflict(
                    "request-changes requires a changes-required review".to_owned(),
                ));
            }
            if let Some(id) = unresolved_handover_meeting(session, &card.id) {
                return Err(ActionError::Conflict(format!(
                    "meeting {id} still has unresolved questions"
                )));
            }
            if let Some(other) = session.active_batch_excluding(&card.id) {
                return Err(ActionError::Conflict(format!(
                    "another batch is active: {} ({})",
                    other.id, other.state
                )));
            }
        }
        Action::AcceptIdea => {
            // Every stakeholder-governed intent kind needs the vote; only the
            // internal audit/fix kinds are exempt.
            if card.kind.is_intent() && !session.loaded.policy.stakeholders.members.is_empty() {
                let latest_vote = session.loaded.latest_vote_for(&card.id);
                let latest_pitch = session.loaded.events.iter().rposition(|event| {
                    event.action == "pitch" && event.card.as_deref() == Some(card.id.as_str())
                });
                let passed = latest_vote.is_some_and(|vote| {
                    vote.status == VoteStatus::Passed
                        && latest_pitch
                            .is_some_and(|pitch| vote.opened_at >= session.loaded.events[pitch].at)
                });
                if !passed {
                    return Err(ActionError::Conflict(
                        "a current passed stakeholder vote is required before acceptance"
                            .to_owned(),
                    ));
                }
            }
        }
        Action::Roadmap => {
            if card.estimate.is_none() {
                return Err(ActionError::Conflict(
                    "a batch needs an estimate before it can enter the roadmap".to_owned(),
                ));
            }
            if session.loaded.roadmap_count() >= session.loaded.roadmap_limit() {
                return Err(ActionError::Conflict(format!(
                    "the roadmap is full ({} of {})",
                    session.loaded.roadmap_count(),
                    session.loaded.roadmap_limit()
                )));
            }
            if has_ssh_keys(&session.loaded) && !ssh_ready(&session.loaded, &card.id) {
                return Err(ActionError::Conflict(
                    "SSH authentication is configured; run `mdboard guardian ssh-challenge` and `ssh-verify` before roadmap"
                        .to_owned(),
                ));
            }
        }
        Action::Unroadmap => {
            if session
                .child_tasks(&card.id)
                .iter()
                .any(|task| task.state != State::Canceled)
            {
                return Err(ActionError::Conflict(
                    "remove tasks from the batch before unroading it".to_owned(),
                ));
            }
        }
        Action::Breakdown => {
            if card.estimate.is_none() {
                return Err(ActionError::Conflict(
                    "a batch needs an estimate before breakdown".to_owned(),
                ));
            }
            if let Some(other) = session.active_batch_excluding(&card.id) {
                return Err(ActionError::Conflict(format!(
                    "another batch is active: {} ({})",
                    other.id, other.state
                )));
            }
        }
        Action::Start => {
            if card.kind == Kind::Audit {
                if !session.loaded.events.iter().any(|event| {
                    event.card.as_deref() == Some(card.id.as_str())
                        && event.action == "audit-prompt-read"
                }) {
                    return Err(ActionError::Conflict(
                        "run `mdboard audit prompt <id>` before starting the audit".to_owned(),
                    ));
                }
            } else if card.kind == Kind::Batch {
                if !session
                    .child_tasks(&card.id)
                    .iter()
                    .any(|task| task.state == State::Pending)
                {
                    return Err(ActionError::Conflict(
                        "create at least one pending task before starting".to_owned(),
                    ));
                }
                if session.loaded.open_clarification_count(&card.id) > 0 {
                    return Err(ActionError::Conflict(
                        "the breakdown clarification is still open".to_owned(),
                    ));
                }
            }
        }
        Action::Handover => {
            if card.kind == Kind::Batch {
                let tasks = session
                    .loaded
                    .cards
                    .iter()
                    .filter(|task| task.parent.as_deref() == Some(card.id.as_str()))
                    .collect::<Vec<_>>();
                if tasks.is_empty()
                    || tasks
                        .iter()
                        .filter(|task| task.archived_at.is_none())
                        .any(|task| {
                            !matches!(task.state, State::Done | State::Obsolete | State::Canceled)
                        })
                    || !tasks.iter().any(|task| task.state == State::Done)
                {
                    return Err(ActionError::Conflict(
                        "all tasks must be done or obsolete, with at least one done, before handover"
                            .to_owned(),
                    ));
                }
            }
        }
        Action::Obsolete => {
            if reason.unwrap_or_default().trim().is_empty() {
                return Err(ActionError::Conflict(
                    "a reason is required for obsolete".to_owned(),
                ));
            }
            if let Some(parent) = card.parent.as_deref() {
                let parent = session.require(parent)?;
                if parent.state != State::Doing {
                    return Err(ActionError::Conflict(
                        "the parent batch is not doing; use unblock or request-changes first"
                            .to_owned(),
                    ));
                }
            }
        }
        Action::ReopenTask => {
            if reason.unwrap_or_default().trim().is_empty() {
                return Err(ActionError::Conflict(
                    "a reason is required for reopen-task".to_owned(),
                ));
            }
            let Some(parent_id) = card.parent.as_deref() else {
                return Err(ActionError::Conflict("task has no parent".to_owned()));
            };
            let parent = session.require(parent_id)?;
            if matches!(
                parent.state,
                State::Completed | State::Canceled | State::Obsolete
            ) {
                return Err(ActionError::Conflict(format!(
                    "parent batch {parent_id} is {}; create a follow-up instead of reopening the task",
                    parent.state
                )));
            }
        }
        Action::Work => {
            let parent = card
                .parent
                .as_deref()
                .ok_or_else(|| ActionError::Conflict("task has no parent".to_owned()))?;
            let parent = session.require(parent)?;
            if parent.state != State::Doing {
                return Err(ActionError::Conflict(
                    "the parent batch is not doing".to_owned(),
                ));
            }
            if let Some(other) = session.working_task_excluding(&card.id) {
                return Err(ActionError::Conflict(format!(
                    "another task is already working: {}",
                    other.id
                )));
            }
            for dependency in &card.depends_on {
                let dependency = session.require(dependency)?;
                if !matches!(dependency.state, State::Done | State::Obsolete) {
                    return Err(ActionError::Conflict(format!(
                        "dependency {} is not done or obsolete",
                        dependency.id
                    )));
                }
            }
        }
        Action::Done => {
            if commit.unwrap_or_default().trim().is_empty() {
                return Err(ActionError::Conflict(
                    "done requires the task commit".to_owned(),
                ));
            }
        }
        Action::Complete => {
            if session.loaded.cards.iter().any(|task| {
                task.parent.as_deref() == Some(card.id.as_str())
                    && task.archived_at.is_none()
                    && !matches!(task.state, State::Done | State::Obsolete | State::Canceled)
            }) {
                return Err(ActionError::Conflict(
                    "every child task must be done, obsolete or canceled before completion"
                        .to_owned(),
                ));
            }
            if let Some(id) = unresolved_handover_meeting(session, &card.id) {
                return Err(ActionError::Conflict(format!(
                    "meeting {id} still has unresolved questions"
                )));
            }
            if session
                .loaded
                .accepted_review_for(&card.id, &card.initiator)
                .is_none()
            {
                return Err(ActionError::Conflict(
                    "an independent accepted review is required".to_owned(),
                ));
            }
        }
        Action::Cancel | Action::Block if reason.unwrap_or_default().trim().is_empty() => {
            return Err(ActionError::Conflict(
                "a reason is required for this action".to_owned(),
            ));
        }
        _ => {}
    }
    Ok(())
}

fn cascade_cancel(session: &mut Session, batch: &ProcessCard) -> Result<()> {
    if batch.kind != Kind::Batch {
        return Ok(());
    }
    let children: Vec<String> = session
        .child_tasks(&batch.id)
        .into_iter()
        .filter(|task| matches!(task.state, State::Pending | State::Working | State::Error))
        .map(|task| task.id.clone())
        .collect();
    for id in children {
        let mut task = session
            .loaded
            .find(&id)
            .cloned()
            .ok_or_else(|| ActionError::NotFound(id.clone()))?;
        let previous = task.state;
        task.state = State::Canceled;
        task.validate()?;
        session.loaded.save_card(&mut task)?;
        let event = Event {
            id: session.loaded.next_event_id("cancel", Some(&task.id)),
            at: now(),
            action: "cancel".to_owned(),
            card: Some(task.id.clone()),
            from: Some(previous),
            to: Some(State::Canceled),
            actor: session.actor.clone(),
            executor: session.actor.clone(),
            authorised_by: None,
            authorization: None,
            reason: Some(format!("parent {} canceled", batch.id)),
            commit: None,
            metadata: Default::default(),
        };
        session.loaded.write_event(&event)?;
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub fn estimate(
    root: &Path,
    actor: &str,
    id: &str,
    tokens: (f64, f64, f64),
    agent_hours: (f64, f64, f64),
    reestimate: bool,
    reason: Option<&str>,
    authorised_by: Option<&str>,
    authorization: Option<&str>,
) -> Result<ProcessCard> {
    let mut session = Session::load(root, actor)?;
    estimate_in(
        &mut session,
        id,
        tokens,
        agent_hours,
        reestimate,
        reason,
        authorised_by,
        authorization,
    )
}

/// Estimate a batch-like card in an already-loaded session.
#[allow(clippy::too_many_arguments)]
pub fn estimate_in(
    session: &mut Session,
    id: &str,
    tokens: (f64, f64, f64),
    agent_hours: (f64, f64, f64),
    reestimate: bool,
    reason: Option<&str>,
    authorised_by: Option<&str>,
    authorization: Option<&str>,
) -> Result<ProcessCard> {
    let actor = session.actor.clone();
    if session.is_agent() {
        if reestimate {
            let authorised_by = authorised_by.ok_or_else(|| {
                ActionError::Forbidden("re-estimation needs an owner authoriser".to_owned())
            })?;
            if authorized_human(session, authorised_by, authorization, true)? {
                // okay
            }
        }
    } else if !session.is_owner() {
        return Err(ActionError::Forbidden(
            "only the owner or the agent can estimate".to_owned(),
        ));
    }
    let card = session.require(id)?.clone();
    require_mutable(&card)?;
    if !card.kind.is_batch_like() {
        return Err(ActionError::BadRequest(
            "only batch-like cards carry estimates".to_owned(),
        ));
    }
    if card.estimate.is_some() && !reestimate {
        return Err(ActionError::Conflict(
            "an estimate already exists; use --reestimate with owner authorisation".to_owned(),
        ));
    }
    let mut next = card.clone();
    next.set_estimate(mdboard_core::process::Estimate::from_parts(
        tokens,
        agent_hours,
    ));
    next.validate()?;
    let event = Event {
        id: session
            .loaded
            .next_event_id(if reestimate { "reestimate" } else { "estimate" }, Some(id)),
        at: now(),
        action: if reestimate { "reestimate" } else { "estimate" }.to_owned(),
        card: Some(next.id.clone()),
        from: Some(next.state),
        to: Some(next.state),
        actor: actor.to_owned(),
        executor: actor.to_owned(),
        authorised_by: authorised_by.map(str::to_owned),
        authorization: authorization.map(str::to_owned),
        reason: reason.map(str::to_owned),
        commit: None,
        metadata: Default::default(),
    };
    session.loaded.write_event(&event)?;
    session.loaded.save_card(&mut next)?;
    Ok(next)
}

fn authorized_human(
    session: &Session,
    authorised_by: &str,
    authorization: Option<&str>,
    owner_only: bool,
) -> Result<bool> {
    if authorization.unwrap_or_default().trim().is_empty() {
        return Err(ActionError::Forbidden(
            "the human's authorisation statement is required".to_owned(),
        ));
    }
    let actors = Actors::load_optional(&session.loaded.process_root().join("actors.toml"))?;
    let actor = actors
        .get(authorised_by)
        .ok_or_else(|| ActionError::NotFound(format!("actor `{authorised_by}` not found")))?;
    if actor.kind != ActorKind::Human || actor.retired {
        return Err(ActionError::Forbidden(
            "the authoriser must be an active human".to_owned(),
        ));
    }
    if owner_only && !actor.role_at_least(mdboard_core::actor::HumanRole::Maintainer) {
        return Err(ActionError::Forbidden(
            "the owner must authorise this action".to_owned(),
        ));
    }
    Ok(true)
}

pub fn task_new(
    root: &Path,
    actor: &str,
    parent: &str,
    title: &str,
    body: &str,
    depends_on: &[String],
) -> Result<ProcessCard> {
    let mut session = Session::load(root, actor)?;
    task_new_in(&mut session, parent, title, body, depends_on)
}

/// Create a task during breakdown in an already-loaded session.
pub fn task_new_in(
    session: &mut Session,
    parent: &str,
    title: &str,
    body: &str,
    depends_on: &[String],
) -> Result<ProcessCard> {
    let actor = session.actor.clone();
    if !(session.is_agent()
        || (session.is_human()
            && session.role_at_least(mdboard_core::actor::HumanRole::Contributor)))
    {
        return Err(ActionError::Forbidden("not allowed".to_owned()));
    }
    let parent_card = session.require(parent)?.clone();
    if parent_card.kind != Kind::Batch || parent_card.state != State::Breakdown {
        return Err(ActionError::Conflict(
            "tasks can only be created during breakdown".to_owned(),
        ));
    }
    for dependency in depends_on {
        let card = session
            .loaded
            .find(dependency)
            .ok_or_else(|| ActionError::NotFound(format!("dependency `{dependency}` not found")))?;
        if card.kind != Kind::Task || card.parent.as_deref() != Some(parent) {
            return Err(ActionError::Conflict(format!(
                "dependency `{dependency}` must be a task in the same batch"
            )));
        }
    }
    let mut seen = std::collections::BTreeSet::new();
    for dependency in depends_on {
        if !seen.insert(dependency) {
            return Err(ActionError::Conflict(format!(
                "duplicate dependency `{dependency}`"
            )));
        }
    }
    let id = session.loaded.next_task_id(parent)?;
    let mut task = ProcessCard::new_task(id, parent, title, &parent_card.initiator, now());
    task.visibility = parent_card.visibility;
    task.creator = actor.to_owned();
    task.depends_on = depends_on.to_vec();
    if !body.trim().is_empty() {
        task.body = body.trim().to_owned();
    }
    task.validate()?;
    session.loaded.create_card(task.clone())?;
    let event = Event {
        id: session.loaded.next_event_id("task-new", Some(&task.id)),
        at: now(),
        action: "task-new".to_owned(),
        card: Some(task.id.clone()),
        from: None,
        to: Some(task.state),
        actor: actor.to_owned(),
        executor: actor.to_owned(),
        authorised_by: None,
        authorization: None,
        reason: None,
        commit: None,
        metadata: Default::default(),
    };
    session.loaded.write_event(&event)?;
    Ok(task)
}

#[allow(clippy::too_many_arguments)]
fn today() -> String {
    chrono::Utc::now().date_naive().to_string()
}

/// Compare two e-mail identities after trim and Unicode case-folding.
fn same_email(a: &str, b: &str) -> bool {
    match (
        mdboard_core::process::canonical_email(a),
        mdboard_core::process::canonical_email(b),
    ) {
        (Some(a), Some(b)) => a == b,
        _ => false,
    }
}

fn is_guardian(session: &Session, actor: &str) -> bool {
    let actors = Actors::load_optional(&session.loaded.process_root().join("actors.toml")).ok();
    let Some(entry) = actors.as_ref().and_then(|actors| actors.get(actor)) else {
        return false;
    };
    if entry.kind != ActorKind::Human || entry.retired {
        return false;
    }
    let Some(email) = entry.email.as_deref() else {
        return false;
    };
    let guardian = &session.loaded.policy.guardian;
    same_email(email, &guardian.email)
        || guardian
            .co_guardians
            .iter()
            .any(|co| same_email(email, &co.email))
}

fn vote_authority(
    session: &Session,
    actor: &str,
    authorised_by: Option<&str>,
    authorization: Option<&str>,
) -> Result<()> {
    // Guardian and co-guardians hold veto and tie-break authority by office,
    // regardless of their human role ladder position.
    if is_guardian(session, actor) {
        return Ok(());
    }
    check_authority(session, Authority::Reviewer, authorised_by, authorization)
}

fn latest_open_vote(session: &Session, card: &str) -> Result<Vote> {
    session
        .loaded
        .latest_vote_for(card)
        .filter(|vote| vote.status == VoteStatus::Open)
        .cloned()
        .ok_or_else(|| ActionError::Conflict(format!("no open vote for {card}")))
}

fn sync_expired(vote: &mut Vote, stakeholders: &StakeholderConfig) {
    let now = today();
    for member in &stakeholders.members {
        if now.as_str() > member.seat_until.as_str() {
            if let Some(existing) = vote
                .votes
                .iter_mut()
                .find(|item| same_email(&item.email, &member.email))
            {
                existing.choice = VoteChoice::Expired;
                existing.recorded_by = Some("system".to_owned());
                existing.recorded_at = Some(now.clone());
            } else {
                vote.votes.push(MemberVote {
                    name: member.name.clone(),
                    email: member.email.clone(),
                    seats: member.seats,
                    choice: VoteChoice::Expired,
                    recorded_by: Some("system".to_owned()),
                    recorded_at: Some(now.clone()),
                });
            }
        }
    }
    vote.allocated_seats = stakeholders.total_seats();
}

fn write_vote(
    session: &mut Session,
    vote: &Vote,
    actor: &str,
    authorised_by: Option<&str>,
    authorization: Option<&str>,
) -> Result<()> {
    session.loaded.write_vote(vote)?;
    let event = Event {
        id: session.loaded.next_event_id("vote", Some(&vote.card)),
        at: now(),
        action: "vote".to_owned(),
        card: Some(vote.card.clone()),
        from: None,
        to: None,
        actor: actor.to_owned(),
        executor: actor.to_owned(),
        authorised_by: authorised_by.map(str::to_owned),
        authorization: authorization.map(str::to_owned),
        reason: Some(format!("{}: {:?}", vote.id, vote.status)),
        commit: None,
        metadata: Default::default(),
    };
    session.loaded.write_event(&event)?;
    Ok(())
}

pub fn open_vote(
    root: &Path,
    actor: &str,
    card_id: &str,
    authorised_by: Option<&str>,
    authorization: Option<&str>,
) -> Result<Vote> {
    let mut session = Session::load(root, actor)?;
    let card = session.require(card_id)?.clone();
    require_mutable(&card)?;
    if !card.kind.is_intent() || card.state != State::Pitch {
        return Err(ActionError::Conflict(
            "a vote can only be opened for a pitched card".to_owned(),
        ));
    }
    vote_authority(&session, actor, authorised_by, authorization)?;
    if session
        .loaded
        .latest_vote_for(card_id)
        .is_some_and(|vote| vote.status == VoteStatus::Open)
    {
        return Err(ActionError::Conflict(format!(
            "a vote is already open for {card_id}"
        )));
    }
    let mut vote = Vote {
        id: session.loaded.next_vote_id(card_id)?,
        card: card.id.clone(),
        opened_by: actor.to_owned(),
        opened_at: now(),
        closed_at: None,
        status: VoteStatus::Open,
        quorum_seats: session.loaded.policy.stakeholders.quorum_seats,
        allocated_seats: session.loaded.policy.stakeholders.total_seats(),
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
    };
    sync_expired(&mut vote, &session.loaded.policy.stakeholders);
    session.loaded.write_vote(&vote)?;
    let event = Event {
        id: session.loaded.next_event_id("vote-open", Some(card_id)),
        at: now(),
        action: "vote-open".to_owned(),
        card: Some(card_id.to_owned()),
        from: Some(card.state),
        to: Some(card.state),
        actor: actor.to_owned(),
        executor: actor.to_owned(),
        authorised_by: authorised_by.map(str::to_owned),
        authorization: authorization.map(str::to_owned),
        reason: None,
        commit: None,
        metadata: std::collections::BTreeMap::from([("vote".to_owned(), vote.id.clone())]),
    };
    session.loaded.write_event(&event)?;
    Ok(vote)
}

pub fn record_vote(
    root: &Path,
    actor: &str,
    card_id: &str,
    email: &str,
    choice: VoteChoice,
    authorised_by: Option<&str>,
    authorization: Option<&str>,
) -> Result<Vote> {
    let mut session = Session::load(root, actor)?;
    vote_authority(&session, actor, authorised_by, authorization)?;
    require_mutable(session.require(card_id)?)?;
    if choice == VoteChoice::Expired {
        return Err(ActionError::BadRequest(
            "expired seats are set by the system, not recorded as a ballot".to_owned(),
        ));
    }
    let mut vote = latest_open_vote(&session, card_id)?;
    sync_expired(&mut vote, &session.loaded.policy.stakeholders);
    let member = session
        .loaded
        .policy
        .stakeholders
        .members
        .iter()
        .find(|member| same_email(&member.email, email))
        .ok_or_else(|| ActionError::NotFound(format!("stakeholder `{email}` not found")))?;
    if today() > member.seat_until {
        return Err(ActionError::Conflict(format!(
            "stakeholder `{email}` has an expired seat"
        )));
    }
    let entry = MemberVote {
        name: member.name.clone(),
        email: member.email.clone(),
        seats: member.seats,
        choice,
        recorded_by: Some(actor.to_owned()),
        recorded_at: Some(now()),
    };
    if let Some(existing) = vote
        .votes
        .iter_mut()
        .find(|item| same_email(&item.email, email))
    {
        *existing = entry;
    } else {
        vote.votes.push(entry);
    }
    vote.counted_seats = vote
        .votes
        .iter()
        .filter(|item| {
            matches!(
                item.choice,
                VoteChoice::Approve | VoteChoice::Reject | VoteChoice::Abstain
            )
        })
        .try_fold(0u32, |total, item| total.checked_add(item.seats))
        .ok_or_else(|| ActionError::Conflict("vote seat count overflows".to_owned()))?;
    vote.validate()?;
    write_vote(&mut session, &vote, actor, authorised_by, authorization)?;
    Ok(vote)
}

pub fn veto_vote(
    root: &Path,
    actor: &str,
    card_id: &str,
    reason: &str,
    authorised_by: Option<&str>,
    authorization: Option<&str>,
) -> Result<Vote> {
    if reason.trim().is_empty() {
        return Err(ActionError::Conflict(
            "a veto reason is required".to_owned(),
        ));
    }
    let mut session = Session::load(root, actor)?;
    require_mutable(session.require(card_id)?)?;
    if !is_guardian(&session, actor) {
        require_reviewer_or_agent(&session)?;
    }
    let actor_is_guardian = is_guardian(&session, actor);
    let (veto_by, recorded_by, statement) = match authorised_by {
        Some(authorised) => {
            if !is_guardian(&session, authorised) {
                return Err(ActionError::Forbidden(
                    "only the guardian or a co-guardian may veto".to_owned(),
                ));
            }
            let statement = authorization.unwrap_or_default().trim();
            if statement.is_empty() {
                return Err(ActionError::Forbidden(
                    "the guardian's authorisation statement is required".to_owned(),
                ));
            }
            (authorised.to_owned(), Some(authorised), Some(statement))
        }
        None => {
            if !actor_is_guardian {
                return Err(ActionError::Forbidden(
                    "a veto by a delegate needs a guardian authoriser".to_owned(),
                ));
            }
            (actor.to_owned(), None, None)
        }
    };
    let mut vote = latest_open_vote(&session, card_id)?;
    vote.veto = true;
    vote.veto_by = Some(veto_by.clone());
    vote.veto_reason = Some(reason.to_owned());
    vote.status = VoteStatus::Vetoed;
    vote.closed_at = Some(now());
    vote.reason = Some(reason.to_owned());
    write_vote(&mut session, &vote, actor, recorded_by, statement)?;
    Ok(vote)
}

pub fn resolve_vote(
    root: &Path,
    actor: &str,
    card_id: &str,
    tie_break: Option<VoteChoice>,
    authorised_by: Option<&str>,
    authorization: Option<&str>,
) -> Result<Vote> {
    let mut session = Session::load(root, actor)?;
    vote_authority(&session, actor, authorised_by, authorization)?;
    require_mutable(session.require(card_id)?)?;
    // A tie-break is a guardian decision. A delegate must carry the guardian's
    // authoriser *and* their statement, and the vote records who decided.
    let tie_break_provenance = if tie_break.is_some() {
        match authorised_by {
            Some(authorised) => {
                if !is_guardian(&session, authorised) {
                    return Err(ActionError::Forbidden(
                        "only the guardian or a co-guardian may authorise a tie-break".to_owned(),
                    ));
                }
                let statement = authorization.unwrap_or_default().trim();
                if statement.is_empty() {
                    return Err(ActionError::Forbidden(
                        "the guardian's authorisation statement is required for a delegated tie-break"
                            .to_owned(),
                    ));
                }
                (authorised.to_owned(), Some(statement.to_owned()))
            }
            None => {
                if !is_guardian(&session, actor) {
                    return Err(ActionError::Forbidden(
                        "only the guardian or a co-guardian may break a tie".to_owned(),
                    ));
                }
                (actor.to_owned(), None)
            }
        }
    } else {
        (String::new(), None)
    };
    let mut vote = latest_open_vote(&session, card_id)?;
    sync_expired(&mut vote, &session.loaded.policy.stakeholders);
    let members = session.loaded.policy.stakeholders.members.clone();
    if members.is_empty() {
        vote.status = VoteStatus::Passed;
        vote.decision = Some("no stakeholders: unanimous approval".to_owned());
        vote.closed_at = Some(now());
    } else {
        let missing: Vec<_> = members
            .iter()
            .filter(|member| {
                !vote
                    .votes
                    .iter()
                    .any(|item| same_email(&item.email, &member.email))
            })
            .map(|member| member.email.clone())
            .collect();
        let expired: u32 = vote
            .votes
            .iter()
            .filter(|item| item.choice == VoteChoice::Expired)
            .map(|item| item.seats)
            .sum();
        let counted: u32 = vote
            .votes
            .iter()
            .filter(|item| {
                matches!(
                    item.choice,
                    VoteChoice::Approve | VoteChoice::Reject | VoteChoice::Abstain
                )
            })
            .map(|item| item.seats)
            .sum();
        vote.allocated_seats = members.iter().map(|member| member.seats).sum();
        vote.counted_seats = counted;
        let available = vote.allocated_seats.saturating_sub(expired);
        let effective_quorum = vote.quorum_seats.min(available);
        // An undecided outcome stays open so ballots can be completed or the
        // guardian can break the tie later; only a decision closes the vote.
        let mut decided = true;
        if vote.veto {
            vote.status = VoteStatus::Vetoed;
        } else if available == 0 {
            vote.status = VoteStatus::Passed;
            vote.decision = Some("all seats expired: automatic approval".to_owned());
        } else if !missing.is_empty() {
            vote.status = VoteStatus::Open;
            vote.reason = Some(format!("missing results: {}", missing.join(", ")));
            decided = false;
        } else if counted < effective_quorum {
            vote.status = VoteStatus::Open;
            vote.reason = Some(format!(
                "quorum not met: {counted} of {effective_quorum} seats"
            ));
            decided = false;
        } else {
            let approve: u32 = vote
                .votes
                .iter()
                .filter(|item| item.choice == VoteChoice::Approve)
                .map(|item| item.seats)
                .sum();
            let reject: u32 = vote
                .votes
                .iter()
                .filter(|item| item.choice == VoteChoice::Reject)
                .map(|item| item.seats)
                .sum();
            if approve * 2 > available {
                vote.status = VoteStatus::Passed;
                vote.decision = Some("seat majority approved".to_owned());
            } else if reject * 2 > available {
                vote.status = VoteStatus::Rejected;
                vote.decision = Some("seat majority rejected".to_owned());
            } else if let Some(choice) = tie_break {
                vote.tie_break = Some(choice);
                vote.tie_break_by = Some(tie_break_provenance.0.clone());
                vote.tie_break_authorization = tie_break_provenance.1.clone();
                match choice {
                    VoteChoice::Approve => vote.status = VoteStatus::Passed,
                    VoteChoice::Reject => vote.status = VoteStatus::Rejected,
                    _ => {
                        vote.status = VoteStatus::Open;
                        vote.reason = Some("tie-break must approve or reject".to_owned());
                        decided = false;
                    }
                }
                vote.decision = Some(format!("guardian tie-break: {choice:?}"));
            } else {
                vote.status = VoteStatus::Open;
                vote.reason = Some("tie or no majority; guardian tie-break required".to_owned());
                decided = false;
            }
        }
        if decided {
            vote.closed_at = Some(now());
        }
    }
    write_vote(&mut session, &vote, actor, authorised_by, authorization)?;
    Ok(vote)
}

pub fn close_vote_unresolved(
    root: &Path,
    actor: &str,
    card_id: &str,
    reason: &str,
    authorised_by: Option<&str>,
    authorization: Option<&str>,
) -> Result<Vote> {
    let mut session = Session::load(root, actor)?;
    vote_authority(&session, actor, authorised_by, authorization)?;
    require_mutable(session.require(card_id)?)?;
    let mut vote = latest_open_vote(&session, card_id)?;
    vote.status = VoteStatus::Unresolved;
    vote.closed_at = Some(now());
    vote.reason = Some(reason.to_owned());
    write_vote(&mut session, &vote, actor, authorised_by, authorization)?;
    Ok(vote)
}

#[allow(clippy::too_many_arguments)]
fn write_order_event(
    session: &mut Session,
    order: &Order,
    action: &str,
    actor: &str,
    reason: Option<&str>,
) -> Result<()> {
    let event = Event {
        id: session.loaded.next_event_id(action, None),
        at: now(),
        action: action.to_owned(),
        card: None,
        from: None,
        to: None,
        actor: actor.to_owned(),
        executor: actor.to_owned(),
        authorised_by: Some(order.authorised_by.clone()),
        authorization: order.authorisation.clone(),
        reason: reason.map(str::to_owned),
        commit: None,
        metadata: Default::default(),
    };
    session.loaded.write_event(&event)?;
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub fn propose_order(
    root: &Path,
    actor: &str,
    title: &str,
    instruction: &str,
    scope: OrderScope,
    rationale: &str,
    consequences: &str,
    authorised_by: Option<&str>,
    authorization: Option<&str>,
) -> Result<Order> {
    let mut session = Session::load(root, actor)?;
    check_authority(&session, Authority::Owner, authorised_by, authorization)?;
    let id = session.loaded.next_order_id()?;
    let at = now();
    let order = Order {
        id,
        title: title.to_owned(),
        status: OrderStatus::Draft,
        scope,
        instruction: instruction.to_owned(),
        rationale: rationale.to_owned(),
        consequences: consequences.to_owned(),
        authorised_by: authorised_by.unwrap_or(actor).to_owned(),
        authorisation: authorization.map(str::to_owned),
        created_at: at.clone(),
        updated_at: at,
        history: Vec::new(),
    };
    order.validate()?;
    session.loaded.write_order(&order)?;
    write_order_event(&mut session, &order, "order-propose", actor, None)?;
    Ok(order)
}

pub fn add_order(
    root: &Path,
    actor: &str,
    id: &str,
    authorised_by: Option<&str>,
    authorization: Option<&str>,
) -> Result<Order> {
    let mut session = Session::load(root, actor)?;
    check_authority(&session, Authority::Owner, authorised_by, authorization)?;
    let mut order = session
        .loaded
        .orders
        .iter()
        .find(|order| order.id == id)
        .cloned()
        .ok_or_else(|| ActionError::NotFound(format!("order `{id}` not found")))?;
    if order.status != OrderStatus::Draft {
        return Err(ActionError::Conflict(
            "only a draft order can be added".to_owned(),
        ));
    }
    order.status = OrderStatus::Active;
    order.updated_at = now();
    order.authorised_by = authorised_by.unwrap_or(actor).to_owned();
    order.authorisation = authorization.map(str::to_owned);
    session.loaded.write_order(&order)?;
    write_order_event(&mut session, &order, "order-add", actor, None)?;
    Ok(order)
}

pub fn amend_order(
    root: &Path,
    actor: &str,
    id: &str,
    instruction: &str,
    reason: &str,
    authorised_by: Option<&str>,
    authorization: Option<&str>,
) -> Result<Order> {
    if instruction.trim().is_empty() || reason.trim().is_empty() {
        return Err(ActionError::Conflict(
            "amendment instruction and reason are required".to_owned(),
        ));
    }
    let mut session = Session::load(root, actor)?;
    check_authority(&session, Authority::Owner, authorised_by, authorization)?;
    let mut order = session
        .loaded
        .orders
        .iter()
        .find(|order| order.id == id)
        .cloned()
        .ok_or_else(|| ActionError::NotFound(format!("order `{id}` not found")))?;
    if order.status != OrderStatus::Active {
        return Err(ActionError::Conflict(
            "only an active order can be amended".to_owned(),
        ));
    }
    let at = now();
    order.history.push(OrderVersion {
        at: at.clone(),
        by: actor.to_owned(),
        instruction: order.instruction.clone(),
        status: order.status,
        reason: Some(reason.to_owned()),
    });
    order.instruction = instruction.to_owned();
    order.updated_at = at;
    order.authorised_by = authorised_by.unwrap_or(actor).to_owned();
    order.authorisation = authorization.map(str::to_owned);
    session.loaded.write_order(&order)?;
    write_order_event(&mut session, &order, "order-amend", actor, Some(reason))?;
    Ok(order)
}

pub fn retire_order(
    root: &Path,
    actor: &str,
    id: &str,
    reason: &str,
    authorised_by: Option<&str>,
    authorization: Option<&str>,
) -> Result<Order> {
    if reason.trim().is_empty() {
        return Err(ActionError::Conflict(
            "a retirement reason is required".to_owned(),
        ));
    }
    let mut session = Session::load(root, actor)?;
    check_authority(&session, Authority::Owner, authorised_by, authorization)?;
    let mut order = session
        .loaded
        .orders
        .iter()
        .find(|order| order.id == id)
        .cloned()
        .ok_or_else(|| ActionError::NotFound(format!("order `{id}` not found")))?;
    if order.status == OrderStatus::Retired {
        return Err(ActionError::Conflict(format!(
            "order `{id}` is already retired"
        )));
    }
    let at = now();
    order.history.push(OrderVersion {
        at: at.clone(),
        by: actor.to_owned(),
        instruction: order.instruction.clone(),
        status: order.status,
        reason: Some(reason.to_owned()),
    });
    order.status = OrderStatus::Retired;
    order.updated_at = at;
    order.authorised_by = authorised_by.unwrap_or(actor).to_owned();
    order.authorisation = authorization.map(str::to_owned);
    session.loaded.write_order(&order)?;
    write_order_event(&mut session, &order, "order-retire", actor, Some(reason))?;
    Ok(order)
}

#[must_use]
pub fn has_ssh_keys(loaded: &ProcessLoaded) -> bool {
    loaded.policy.guardian.ssh_key.is_some()
        || loaded
            .policy
            .guardian
            .co_guardians
            .iter()
            .any(|co| co.ssh_key.is_some())
}

/// True when the card's latest SSH challenge has a matching verification.
/// A verification for an older challenge (or for another card) does not count.
fn ssh_ready(loaded: &ProcessLoaded, card_id: &str) -> bool {
    let latest_challenge = loaded
        .events
        .iter()
        .filter(|event| event.action == "ssh-challenge" && event.card.as_deref() == Some(card_id))
        .max_by(|left, right| left.at.cmp(&right.at));
    let Some(nonce) = latest_challenge.and_then(|event| event.reason.as_deref()) else {
        return false;
    };
    loaded.events.iter().any(|event| {
        event.action == "ssh-verified"
            && event.card.as_deref() == Some(card_id)
            && event.metadata.get("nonce").map(String::as_str) == Some(nonce)
    })
}

fn ssh_key_for<'a>(loaded: &'a ProcessLoaded, email: &str) -> Option<(&'a str, Option<&'a str>)> {
    if same_email(&loaded.policy.guardian.email, email) {
        return loaded
            .policy
            .guardian
            .ssh_key
            .as_deref()
            .map(|key| (key, loaded.policy.guardian.ssh_fingerprint.as_deref()));
    }
    loaded
        .policy
        .guardian
        .co_guardians
        .iter()
        .find(|co| same_email(&co.email, email))
        .and_then(|co| {
            co.ssh_key
                .as_deref()
                .map(|key| (key, co.ssh_fingerprint.as_deref()))
        })
}

pub fn ssh_challenge(root: &Path, actor: &str, card_id: &str) -> Result<String> {
    let mut session = Session::load(root, actor)?;
    session.require(card_id)?;
    let nonce = format!("{}-{}", now(), session.loaded.events.len());
    let event = Event {
        id: session.loaded.next_event_id("ssh-challenge", Some(card_id)),
        at: now(),
        action: "ssh-challenge".to_owned(),
        card: Some(card_id.to_owned()),
        from: None,
        to: None,
        actor: actor.to_owned(),
        executor: actor.to_owned(),
        authorised_by: None,
        authorization: None,
        reason: Some(nonce.clone()),
        commit: None,
        metadata: Default::default(),
    };
    session.loaded.write_event(&event)?;
    Ok(nonce)
}

pub fn verify_ssh_signature(
    root: &Path,
    actor: &str,
    card_id: &str,
    nonce: &str,
    signature: &Path,
    email: &str,
) -> Result<()> {
    let mut session = Session::load(root, actor)?;
    session.require(card_id)?;
    let challenge = session
        .loaded
        .events
        .iter()
        .find(|event| {
            event.action == "ssh-challenge"
                && event.card.as_deref() == Some(card_id)
                && event.reason.as_deref() == Some(nonce)
        })
        .ok_or_else(|| ActionError::NotFound("SSH challenge not found".to_owned()))?;
    if session.loaded.events.iter().any(|event| {
        event.action == "ssh-verified"
            && event.card.as_deref() == Some(card_id)
            && event.metadata.get("nonce").map(String::as_str) == Some(nonce)
    }) {
        return Err(ActionError::Conflict(
            "SSH challenge already used".to_owned(),
        ));
    }
    let (public_key, fingerprint) = ssh_key_for(&session.loaded, email)
        .ok_or_else(|| ActionError::Forbidden(format!("no SSH key configured for `{email}`")))?;
    let dir = tempfile::tempdir()?;
    let nonce_path = dir.path().join("nonce");
    let allowed_path = dir.path().join("allowed_signers");
    fs::write(&nonce_path, nonce)?;
    fs::write(&allowed_path, format!("{email} {public_key}\n"))?;
    let output = Command::new("ssh-keygen")
        .args(["-Y", "verify", "-f"])
        .arg(&allowed_path)
        .args(["-I", email, "-n", "mdboard", "-s"])
        .arg(signature)
        .stdin(Stdio::from(fs::File::open(&nonce_path)?))
        .output();
    let output =
        output.map_err(|error| ActionError::Internal(format!("ssh-keygen failed: {error}")))?;
    if !output.status.success() {
        return Err(ActionError::Forbidden(format!(
            "SSH signature verification failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        )));
    }
    let mut metadata = std::collections::BTreeMap::new();
    metadata.insert("nonce".to_owned(), nonce.to_owned());
    metadata.insert("email".to_owned(), email.to_owned());
    if let Some(fingerprint) = fingerprint {
        metadata.insert("fingerprint".to_owned(), fingerprint.to_owned());
    }
    let event = Event {
        id: session.loaded.next_event_id("ssh-verified", Some(card_id)),
        at: now(),
        action: "ssh-verified".to_owned(),
        card: Some(card_id.to_owned()),
        from: None,
        to: None,
        actor: actor.to_owned(),
        executor: actor.to_owned(),
        authorised_by: Some(email.to_owned()),
        authorization: Some("SSH challenge signature".to_owned()),
        reason: Some(format!("verified {nonce} ({})", challenge.id)),
        commit: None,
        metadata,
    };
    session.loaded.write_event(&event)?;
    Ok(())
}

pub fn override_quality_gate(
    root: &Path,
    actor: &str,
    card_id: &str,
    reason: &str,
    authorised_by: Option<&str>,
    authorization: Option<&str>,
) -> Result<()> {
    let mut session = Session::load(root, actor)?;
    if !session.is_agent() {
        return Err(ActionError::Forbidden(
            "only the agent records the override".to_owned(),
        ));
    }
    let reason = reason.trim();
    if session.loaded.policy.quality_gate.require_override_reason && reason.is_empty() {
        return Err(ActionError::Conflict(
            "an override reason is required".to_owned(),
        ));
    }
    let reason = if reason.is_empty() {
        "forced pitch"
    } else {
        reason
    };
    let authorised_by = authorised_by.ok_or_else(|| {
        ActionError::Forbidden("quality-gate override needs a human authoriser".to_owned())
    })?;
    authorized_human(&session, authorised_by, authorization, true)?;
    let card = session.require(card_id)?.clone();
    let event = Event {
        id: session
            .loaded
            .next_event_id("quality-gate-overridden", Some(card_id)),
        at: now(),
        action: "quality-gate-overridden".to_owned(),
        card: Some(card_id.to_owned()),
        from: Some(card.state),
        to: Some(card.state),
        actor: actor.to_owned(),
        executor: actor.to_owned(),
        authorised_by: Some(authorised_by.to_owned()),
        authorization: authorization.map(str::to_owned),
        reason: Some(reason.to_owned()),
        commit: None,
        metadata: Default::default(),
    };
    session.loaded.write_event(&event)?;
    Ok(())
}

/// Edit a card title or body only while it is a draft or in refinement.
#[allow(clippy::too_many_arguments)]
pub fn edit_card(
    root: &Path,
    actor: &str,
    id: &str,
    title: Option<&str>,
    body: Option<&str>,
    authorised_by: Option<&str>,
    authorization: Option<&str>,
    expected_updated_at: Option<&str>,
) -> Result<ProcessCard> {
    use sha2::{Digest, Sha256};

    let mut session = Session::load(root, actor)?;
    if !(session.is_agent()
        || (session.is_human()
            && session.role_at_least(mdboard_core::actor::HumanRole::Contributor)))
    {
        return Err(ActionError::Forbidden(
            "a contributor or the agent can edit a card".to_owned(),
        ));
    }
    check_authority(&session, Authority::Human, authorised_by, authorization)?;
    let mut card = session.require(id)?.clone();
    require_mutable(&card)?;
    if let Some(expected) = expected_updated_at
        && card.updated_at != expected
    {
        return Err(ActionError::Conflict(format!(
            "card `{id}` changed since the edit was prepared; re-read and retry"
        )));
    }
    if !matches!(card.state, State::Draft | State::Refine) {
        return Err(ActionError::Conflict(format!(
            "card `{id}` is {state}; title and content edits are only allowed in draft or refine",
            state = card.state
        )));
    }
    if title.is_none() && body.is_none() {
        return Err(ActionError::BadRequest(
            "edit requires --title, --body-file or both".to_owned(),
        ));
    }
    if title.is_some_and(|title| title.trim().is_empty()) {
        return Err(ActionError::BadRequest(
            "card title must not be empty".to_owned(),
        ));
    }
    if body.is_some_and(|body| {
        body.trim_start()
            .lines()
            .next()
            .is_some_and(|line| line.trim() == "---")
    }) {
        return Err(ActionError::BadRequest(
            "body-file must contain the card body only; remove the YAML frontmatter".to_owned(),
        ));
    }

    let before_title = card.title.clone();
    let before_body = card.body.clone();
    if let Some(title) = title {
        card.title = title.trim().to_owned();
    }
    if let Some(body) = body {
        card.body = body.trim().to_owned();
    }
    if card.title == before_title && card.body == before_body {
        return Ok(card);
    }

    let hash = |value: &str| format!("{:x}", Sha256::digest(value.as_bytes()));
    let metadata = [
        ("title_before_sha256".to_owned(), hash(&before_title)),
        ("title_after_sha256".to_owned(), hash(&card.title)),
        ("body_before_sha256".to_owned(), hash(&before_body)),
        ("body_after_sha256".to_owned(), hash(&card.body)),
    ]
    .into_iter()
    .collect::<std::collections::BTreeMap<_, _>>();

    let event = Event {
        id: session.loaded.next_event_id("edit", Some(id)),
        at: now(),
        action: "edit".to_owned(),
        card: Some(id.to_owned()),
        from: Some(card.state),
        to: Some(card.state),
        actor: actor.to_owned(),
        executor: actor.to_owned(),
        authorised_by: authorised_by.map(str::to_owned),
        authorization: authorization.map(str::to_owned),
        reason: None,
        commit: None,
        metadata,
    };
    session.loaded.write_event(&event)?;
    session.loaded.save_card(&mut card)?;
    Ok(card)
}

/// Change a card's public/private visibility and reconcile its changelog entry.
pub fn set_visibility(
    root: &Path,
    actor: &str,
    id: &str,
    visibility: mdboard_core::process::Visibility,
    authorised_by: Option<&str>,
    authorization: Option<&str>,
) -> Result<ProcessCard> {
    let mut session = Session::load(root, actor)?;
    check_authority(&session, Authority::Owner, authorised_by, authorization)?;
    let mut card = session.require(id)?.clone();
    require_mutable(&card)?;
    let previous = card.visibility;
    if previous == visibility
        && !(visibility == mdboard_core::process::Visibility::Private
            && session.loaded.root.join("CHANGELOG.md").is_file())
    {
        return Ok(card);
    }
    card.visibility = visibility;
    let changelog = session.loaded.root.join("CHANGELOG.md");
    if std::fs::symlink_metadata(&changelog)
        .map(|metadata| metadata.file_type().is_symlink())
        .unwrap_or(false)
    {
        return Err(ActionError::Conflict(
            "CHANGELOG.md must not be a symlink".to_owned(),
        ));
    }
    let card_path = session.loaded.card_paths().get(id).cloned();
    let card_bytes = card_path.as_ref().and_then(|path| std::fs::read(path).ok());
    let changelog_bytes = std::fs::read(&changelog).ok();
    let entry = session
        .loaded
        .root
        .join(&session.loaded.changelog.directory)
        .join(format!("R{}.md", id.trim_start_matches('#')));
    let entry_bytes = std::fs::read(&entry).ok();
    let outcome: Result<()> = (|| {
        if changelog.is_file() {
            let text = std::fs::read_to_string(&changelog)?;
            let entry_link = format!("R{}.md", id.trim_start_matches('#'));
            let filtered = text
                .lines()
                .filter(|line| !line.contains(&entry_link))
                .collect::<Vec<_>>()
                .join("\n");
            mdboard_driver::process::write_contained_text(
                &session.loaded.root,
                &changelog,
                &(filtered + "\n"),
            )?;
        }
        if visibility == mdboard_core::process::Visibility::Private {
            if entry.is_file() {
                std::fs::remove_file(&entry)?;
            }
        } else if previous != visibility && card.state == State::Completed {
            session.loaded.append_changelog(&card, Path::new(""))?;
        }
        let event = Event {
            id: session.loaded.next_event_id("visibility", Some(id)),
            at: now(),
            action: "visibility".to_owned(),
            card: Some(id.to_owned()),
            from: Some(card.state),
            to: Some(card.state),
            actor: actor.to_owned(),
            executor: actor.to_owned(),
            authorised_by: authorised_by.map(str::to_owned),
            authorization: authorization.map(str::to_owned),
            reason: None,
            commit: None,
            metadata: [
                (
                    "previous".to_owned(),
                    format!("{previous:?}").to_lowercase(),
                ),
                (
                    "current".to_owned(),
                    format!("{visibility:?}").to_lowercase(),
                ),
            ]
            .into_iter()
            .collect(),
        };
        session.loaded.write_event(&event)?;
        if previous != visibility {
            session.loaded.save_card(&mut card)?;
        }
        Ok(())
    })();
    if let Err(error) = outcome {
        // A refused switch must leave the card, CHANGELOG and entry untouched.
        if let (Some(path), Some(bytes)) = (&card_path, &card_bytes) {
            let _ = std::fs::write(path, bytes);
        }
        match &changelog_bytes {
            Some(bytes) => {
                let _ = std::fs::write(&changelog, bytes);
            }
            None => {
                let _ = std::fs::remove_file(&changelog);
            }
        }
        match &entry_bytes {
            Some(bytes) => {
                if let Some(parent) = entry.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                let _ = std::fs::write(&entry, bytes);
            }
            None => {
                let _ = std::fs::remove_file(&entry);
            }
        }
        return Err(error);
    }
    Ok(card)
}

pub fn archive_card(
    root: &Path,
    actor: &str,
    id: &str,
    reason: Option<&str>,
    authorised_by: Option<&str>,
    authorization: Option<&str>,
) -> Result<ProcessCard> {
    let mut session = Session::load(root, actor)?;
    check_authority(&session, Authority::Owner, authorised_by, authorization)?;
    let mut card = session.require(id)?.clone();
    if card.archived_at.is_some() {
        return Err(ActionError::Conflict(format!("{id} is already archived")));
    }
    if session
        .loaded
        .latest_vote_for(id)
        .is_some_and(|vote| vote.status == mdboard_core::process::VoteStatus::Open)
    {
        return Err(ActionError::Conflict(format!(
            "card `{id}` has an open vote; resolve it before archiving"
        )));
    }
    if card.kind.is_batch_like() && card.counts_as_roadmap() {
        return Err(ActionError::Conflict(
            "a batch with committed roadmap work must be resolved before archiving".to_owned(),
        ));
    }
    if card.kind == Kind::Task
        && !matches!(card.state, State::Done | State::Canceled | State::Obsolete)
    {
        return Err(ActionError::Conflict(format!(
            "a {} task cannot be archived; only done, canceled or obsolete tasks are terminal",
            card.state
        )));
    }
    if session
        .child_tasks(&card.id)
        .iter()
        .any(|task| !matches!(task.state, State::Done | State::Canceled | State::Obsolete))
    {
        return Err(ActionError::Conflict(
            "a card with active children cannot be archived".to_owned(),
        ));
    }
    card.archived_at = Some(now());
    card.archived_by = Some(actor.to_owned());
    card.archive_reason = reason.map(str::to_owned);
    card.updated_at = now();
    let event = Event {
        id: session.loaded.next_event_id("archive", Some(id)),
        at: now(),
        action: "archive".to_owned(),
        card: Some(id.to_owned()),
        from: Some(card.state),
        to: Some(card.state),
        actor: actor.to_owned(),
        executor: actor.to_owned(),
        authorised_by: authorised_by.map(str::to_owned),
        authorization: authorization.map(str::to_owned),
        reason: reason.map(str::to_owned),
        commit: None,
        metadata: Default::default(),
    };
    session.loaded.write_event(&event)?;
    session.loaded.save_card(&mut card)?;
    Ok(card)
}

pub fn unarchive_card(
    root: &Path,
    actor: &str,
    id: &str,
    authorised_by: Option<&str>,
    authorization: Option<&str>,
) -> Result<ProcessCard> {
    let mut session = Session::load(root, actor)?;
    check_authority(&session, Authority::Owner, authorised_by, authorization)?;
    let mut card = session.require(id)?.clone();
    if card.archived_at.is_none() {
        return Err(ActionError::Conflict(format!("{id} is not archived")));
    }
    card.archived_at = None;
    card.archived_by = None;
    card.archive_reason = None;
    card.updated_at = now();
    let event = Event {
        id: session.loaded.next_event_id("unarchive", Some(id)),
        at: now(),
        action: "unarchive".to_owned(),
        card: Some(id.to_owned()),
        from: Some(card.state),
        to: Some(card.state),
        actor: actor.to_owned(),
        executor: actor.to_owned(),
        authorised_by: authorised_by.map(str::to_owned),
        authorization: authorization.map(str::to_owned),
        reason: None,
        commit: None,
        metadata: Default::default(),
    };
    session.loaded.write_event(&event)?;
    session.loaded.save_card(&mut card)?;
    Ok(card)
}

pub fn record_quality_gate(
    root: &Path,
    actor: &str,
    card_id: &str,
    passed: bool,
    findings: &[String],
) -> Result<()> {
    let mut session = Session::load(root, actor)?;
    if !session.is_agent() {
        return Err(ActionError::Forbidden(
            "the quality gate is run by the agent".to_owned(),
        ));
    }
    let card = session.require(card_id)?.clone();
    require_mutable(&card)?;
    if !card.kind.is_refinable()
        || !matches!(card.state, State::Draft | State::Refine | State::Pitch)
    {
        return Err(ActionError::Conflict(
            "the quality gate runs on a draft or refine intent card".to_owned(),
        ));
    }
    let mut metadata = std::collections::BTreeMap::new();
    metadata.insert(
        "result".to_owned(),
        if passed {
            "passed".to_owned()
        } else {
            "failed".to_owned()
        },
    );
    metadata.insert("findings".to_owned(), findings.len().to_string());
    if !findings.is_empty() {
        let dir = session.loaded.attachments_dir(card_id)?;
        let text = findings.join("\n\n");
        mdboard_driver::process::write_contained_text(
            &session.loaded.root,
            &dir.join("quality-gate.md"),
            &text,
        )?;
        metadata.insert("attachment".to_owned(), "quality-gate.md".to_owned());
    }
    let action = if passed {
        "quality-gate-passed"
    } else {
        "quality-gate-failed"
    };
    let event = Event {
        id: session.loaded.next_event_id(action, Some(card_id)),
        at: now(),
        action: action.to_owned(),
        card: Some(card_id.to_owned()),
        from: Some(card.state),
        to: Some(card.state),
        actor: actor.to_owned(),
        executor: actor.to_owned(),
        authorised_by: None,
        authorization: None,
        reason: findings.first().cloned(),
        commit: None,
        metadata,
    };
    session.loaded.write_event(&event)?;
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub fn review(
    root: &Path,
    actor: &str,
    batch: &str,
    reviewer: &str,
    authored_by: &str,
    verdict: Verdict,
    findings: &[(String, String)],
    round: u32,
    force_owner_review: bool,
    force_reason: Option<&str>,
) -> Result<ReviewArtifact> {
    let mut session = Session::load(root, actor)?;
    review_in(
        &mut session,
        batch,
        reviewer,
        authored_by,
        verdict,
        findings,
        round,
        force_owner_review,
        force_reason,
    )
}

/// Record a review in an already-loaded session.
#[allow(clippy::too_many_arguments)]
pub fn review_in(
    session: &mut Session,
    batch: &str,
    reviewer: &str,
    authored_by: &str,
    verdict: Verdict,
    findings: &[(String, String)],
    round: u32,
    force_owner_review: bool,
    force_reason: Option<&str>,
) -> Result<ReviewArtifact> {
    let actor = session.actor.clone();
    require_reviewer_or_agent(session)?;
    let card = session.require(batch)?.clone();
    let expected_round = session.loaded.current_review_round(&card.id);
    if round != expected_round {
        return Err(ActionError::BadRequest(format!(
            "review round must be {expected_round}, got {round}"
        )));
    }
    if !card.kind.is_batch_like() || card.state != State::Handover {
        return Err(ActionError::Conflict(
            "reviews are recorded while the batch is in handover".to_owned(),
        ));
    }
    let actors = Actors::load_optional(&session.loaded.process_root().join("actors.toml"))?;
    let reviewer_actor = actors.get(reviewer).ok_or_else(|| {
        ActionError::Forbidden(format!("reviewer `{reviewer}` is not configured"))
    })?;
    if reviewer_actor.kind != ActorKind::Human || reviewer_actor.retired {
        return Err(ActionError::Forbidden(
            "the reviewer must be an active human".to_owned(),
        ));
    }
    if !reviewer_actor.role_at_least(mdboard_core::actor::HumanRole::Reviewer) {
        return Err(ActionError::Forbidden(
            "the reviewer must hold at least the reviewer role".to_owned(),
        ));
    }
    let author_actor = actors.get(authored_by).ok_or_else(|| {
        ActionError::Forbidden(format!("author `{authored_by}` is not configured"))
    })?;
    if author_actor.kind != ActorKind::Human || author_actor.retired {
        return Err(ActionError::Forbidden(
            "the author must be an active human".to_owned(),
        ));
    }
    if force_owner_review {
        if !session.is_owner() {
            return Err(ActionError::Forbidden(
                "only the owner can force a review".to_owned(),
            ));
        }
        if force_reason.unwrap_or("").trim().is_empty() {
            return Err(ActionError::BadRequest(
                "forced owner review requires a reason".to_owned(),
            ));
        }
    } else {
        if reviewer == card.initiator && session.loaded.review.four_eyes {
            return Err(ActionError::Forbidden(
                "four-eyes review requires a different human reviewer".to_owned(),
            ));
        }
        let owner_self_allowed = !session.loaded.review.four_eyes && reviewer == card.initiator;
        if !reviewer_actor.role_at_least(mdboard_core::actor::HumanRole::Reviewer)
            && !owner_self_allowed
        {
            return Err(ActionError::Forbidden(
                "reviewer role is required".to_owned(),
            ));
        }
        // A human may author the verdict they submit; four-eyes is enforced
        // separately against the batch initiator.
    }
    let id = session.loaded.next_review_id(batch, round)?;
    let artifact = ReviewArtifact {
        id,
        batch: batch.to_owned(),
        round,
        reviewer: reviewer.to_owned(),
        authored_by: authored_by.to_owned(),
        transcribed_by: (reviewer != actor).then(|| actor.to_owned()),
        verdict,
        findings: findings
            .iter()
            .map(|(id, text)| Finding {
                id: id.clone(),
                text: text.clone(),
            })
            .collect(),
        four_eyes: session.loaded.review.four_eyes || force_owner_review,
        forced: force_owner_review,
        migration_note: force_reason.map(str::to_owned),
        created_at: now(),
    };
    artifact.validate()?;
    session.loaded.write_review(&artifact)?;
    let event = Event {
        id: session.loaded.next_event_id("review", Some(batch)),
        at: now(),
        action: "review".to_owned(),
        card: Some(batch.to_owned()),
        from: Some(card.state),
        to: Some(card.state),
        actor: actor.to_owned(),
        executor: actor.to_owned(),
        authorised_by: None,
        authorization: None,
        reason: Some(format!("review {}: {:?}", artifact.id, artifact.verdict)),
        commit: None,
        metadata: Default::default(),
    };
    session.loaded.write_event(&event)?;
    if artifact.verdict == Verdict::Accepted {
        record_code_commits(session, batch)?;
        if let Some(card) = session.loaded.find(batch)
            && card.code_commits.is_empty()
            && card.no_code_reason.is_none()
        {
            let warning = Event {
                id: session.loaded.next_event_id("no-code-warning", Some(batch)),
                at: now(),
                action: "no-code-warning".to_owned(),
                card: Some(batch.to_owned()),
                from: Some(card.state),
                to: Some(card.state),
                actor: actor.to_owned(),
                executor: actor.to_owned(),
                authorised_by: None,
                authorization: None,
                reason: Some(
                    "accepted review has no code commits and no no-code reason".to_owned(),
                ),
                commit: None,
                metadata: Default::default(),
            };
            session.loaded.write_event(&warning)?;
        }
    }
    Ok(artifact)
}

fn create_rework_tasks(session: &mut Session, batch: &ProcessCard) -> Result<()> {
    let round = session.loaded.current_review_round(&batch.id);
    let reviews = session
        .loaded
        .reviews
        .iter()
        .filter(|review| {
            review.batch == batch.id
                && review.round == round
                && review.verdict == Verdict::ChangesRequired
        })
        .cloned()
        .collect::<Vec<_>>();
    if reviews.is_empty() {
        return Ok(());
    }
    for review in &reviews {
        for finding in &review.findings {
            let id = session.loaded.next_task_id(&batch.id)?;
            let mut task = ProcessCard::new_task(
                id,
                &batch.id,
                format!("Rework: {}", finding.text),
                &batch.initiator,
                now(),
            );
            task.creator = session.actor.clone();
            task.visibility = batch.visibility;
            task.source_review = Some(review.id.clone());
            task.body = format!("## Finding\n\n{}: {}\n", finding.id, finding.text);
            task.validate()?;
            let task_id = task.id.clone();
            session.loaded.create_card(task)?;
            let event = Event {
                id: session.loaded.next_event_id("new-task", Some(&task_id)),
                at: now(),
                action: "new-task".to_owned(),
                card: Some(task_id),
                from: None,
                to: Some(State::Pending),
                actor: session.actor.clone(),
                executor: session.actor.clone(),
                authorised_by: None,
                authorization: None,
                reason: Some(format!("rework from {}", review.id)),
                commit: None,
                metadata: Default::default(),
            };
            session.loaded.write_event(&event)?;
        }
    }
    Ok(())
}

pub fn meeting_open(
    root: &Path,
    actor: &str,
    kind: MeetingKind,
    batch: &str,
    trigger: &str,
) -> Result<Meeting> {
    let mut session = Session::load(root, actor)?;
    if !(session.is_agent()
        || (session.is_human() && session.role_at_least(mdboard_core::actor::HumanRole::Reviewer)))
    {
        return Err(ActionError::Forbidden(
            "a reviewer or maintainer opens a meeting".to_owned(),
        ));
    }
    let card = session.require(batch)?.clone();
    if card.kind != Kind::Batch {
        return Err(ActionError::BadRequest(
            "meetings link to batches".to_owned(),
        ));
    }
    let id = session.loaded.next_meeting_id(batch)?;
    let meeting = Meeting {
        id,
        kind,
        status: MeetingStatus::Pending,
        trigger: trigger.to_owned(),
        due: None,
        linked_cards: vec![batch.to_owned()],
        questions: Vec::new(),
        decision: None,
        attendees: Vec::new(),
        created_at: now(),
        updated_at: now(),
    };
    meeting.validate()?;
    session.loaded.write_meeting(&meeting)?;
    record_meeting_event(&mut session, actor, &meeting, "meeting-open")?;
    Ok(meeting)
}

pub fn meeting_question(root: &Path, actor: &str, meeting_id: &str, text: &str) -> Result<Meeting> {
    let mut session = Session::load(root, actor)?;
    if !(session.is_agent()
        || (session.is_human() && session.role_at_least(mdboard_core::actor::HumanRole::Reviewer)))
    {
        return Err(ActionError::Forbidden(
            "a reviewer or maintainer asks a meeting question".to_owned(),
        ));
    }
    let mut meeting = session
        .loaded
        .meetings
        .iter()
        .find(|meeting| meeting.id == meeting_id)
        .cloned()
        .ok_or_else(|| ActionError::NotFound(meeting_id.to_owned()))?;
    if !matches!(
        meeting.status,
        MeetingStatus::Pending | MeetingStatus::Deferred
    ) {
        return Err(ActionError::Conflict(
            "questions can only be added to an open meeting".to_owned(),
        ));
    }
    let seq = meeting.questions.len() + 1;
    meeting.questions.push(Question {
        id: format!("Q{seq}"),
        text: text.to_owned(),
        resolved: false,
    });
    meeting.updated_at = now();
    meeting.validate()?;
    session.loaded.write_meeting(&meeting)?;
    record_meeting_event(&mut session, actor, &meeting, "meeting-question")?;
    Ok(meeting)
}

pub fn meeting_resolve(
    root: &Path,
    actor: &str,
    meeting_id: &str,
    question_id: &str,
) -> Result<Meeting> {
    let mut session = Session::load(root, actor)?;
    if !session.is_human() || (!session.is_owner() && !is_guardian(&session, actor)) {
        return Err(ActionError::Forbidden(
            "a maintainer or guardian must resolve a meeting question".to_owned(),
        ));
    }
    let mut meeting = session
        .loaded
        .meetings
        .iter()
        .find(|meeting| meeting.id == meeting_id)
        .cloned()
        .ok_or_else(|| ActionError::NotFound(meeting_id.to_owned()))?;
    if !matches!(
        meeting.status,
        MeetingStatus::Pending | MeetingStatus::Deferred
    ) {
        return Err(ActionError::Conflict(
            "questions can only be resolved on an open meeting".to_owned(),
        ));
    }
    let question = meeting
        .questions
        .iter_mut()
        .find(|question| question.id == question_id)
        .ok_or_else(|| ActionError::NotFound(question_id.to_owned()))?;
    question.resolved = true;
    meeting.updated_at = now();
    meeting.validate()?;
    session.loaded.write_meeting(&meeting)?;
    record_meeting_event(&mut session, actor, &meeting, "meeting-resolve")?;
    Ok(meeting)
}

fn record_meeting_event(
    session: &mut Session,
    actor: &str,
    meeting: &Meeting,
    action: &str,
) -> Result<()> {
    let event = Event {
        id: session.loaded.next_event_id(action, Some(&meeting.id)),
        at: now(),
        action: action.to_owned(),
        card: None,
        from: None,
        to: None,
        actor: actor.to_owned(),
        executor: actor.to_owned(),
        authorised_by: None,
        authorization: None,
        reason: None,
        commit: None,
        metadata: std::collections::BTreeMap::from([("meeting".to_owned(), meeting.id.clone())]),
    };
    session.loaded.write_event(&event)?;
    Ok(())
}

pub fn meeting_accept(root: &Path, actor: &str, meeting_id: &str) -> Result<Meeting> {
    let mut session = Session::load(root, actor)?;
    if !session.is_human() || (!session.is_owner() && !is_guardian(&session, actor)) {
        return Err(ActionError::Forbidden(
            "a maintainer or guardian accepts a meeting gate".to_owned(),
        ));
    }
    let mut meeting = session
        .loaded
        .meetings
        .iter()
        .find(|meeting| meeting.id == meeting_id)
        .cloned()
        .ok_or_else(|| ActionError::NotFound(meeting_id.to_owned()))?;
    if !matches!(
        meeting.status,
        MeetingStatus::Pending | MeetingStatus::Deferred
    ) {
        return Err(ActionError::Conflict(
            "only a pending meeting can be accepted".to_owned(),
        ));
    }
    if meeting.questions.iter().any(|question| !question.resolved) {
        return Err(ActionError::Conflict(
            "resolve the meeting questions before accepting".to_owned(),
        ));
    }
    meeting.status = MeetingStatus::Accepted;
    meeting.decision = Some("accepted".to_owned());
    meeting.updated_at = now();
    meeting.validate()?;
    session.loaded.write_meeting(&meeting)?;
    record_meeting_event(&mut session, actor, &meeting, "meeting-accept")?;
    Ok(meeting)
}

pub fn meeting_defer(root: &Path, actor: &str, meeting_id: &str, until: &str) -> Result<Meeting> {
    let mut session = Session::load(root, actor)?;
    if !session.is_human() || (!session.is_owner() && !is_guardian(&session, actor)) {
        return Err(ActionError::Forbidden(
            "a maintainer or guardian must defer a meeting".to_owned(),
        ));
    }
    let mut meeting = session
        .loaded
        .meetings
        .iter()
        .find(|meeting| meeting.id == meeting_id)
        .cloned()
        .ok_or_else(|| ActionError::NotFound(meeting_id.to_owned()))?;
    if !matches!(
        meeting.status,
        MeetingStatus::Pending | MeetingStatus::Deferred
    ) {
        return Err(ActionError::Conflict(
            "only a pending meeting can be deferred".to_owned(),
        ));
    }
    meeting.status = MeetingStatus::Deferred;
    meeting.due = Some(until.to_owned());
    meeting.updated_at = now();
    meeting.validate()?;
    session.loaded.write_meeting(&meeting)?;
    record_meeting_event(&mut session, actor, &meeting, "meeting-defer")?;
    Ok(meeting)
}

pub fn meeting_dismiss(
    root: &Path,
    actor: &str,
    meeting_id: &str,
    reason: &str,
) -> Result<Meeting> {
    if reason.trim().is_empty() {
        return Err(ActionError::BadRequest("a reason is required".to_owned()));
    }
    let mut session = Session::load(root, actor)?;
    if !session.is_human() || (!session.is_owner() && !is_guardian(&session, actor)) {
        return Err(ActionError::Forbidden(
            "a maintainer or guardian must dismiss a meeting".to_owned(),
        ));
    }
    let mut meeting = session
        .loaded
        .meetings
        .iter()
        .find(|meeting| meeting.id == meeting_id)
        .cloned()
        .ok_or_else(|| ActionError::NotFound(meeting_id.to_owned()))?;
    if !matches!(
        meeting.status,
        MeetingStatus::Pending | MeetingStatus::Deferred
    ) {
        return Err(ActionError::Conflict(
            "only a pending meeting can be dismissed".to_owned(),
        ));
    }
    meeting.status = MeetingStatus::Dismissed;
    meeting.decision = Some(reason.to_owned());
    meeting.updated_at = now();
    meeting.validate()?;
    session.loaded.write_meeting(&meeting)?;
    record_meeting_event(&mut session, actor, &meeting, "meeting-dismiss")?;
    Ok(meeting)
}

#[must_use]
pub fn legal_actions(card: &ProcessCard) -> Vec<Action> {
    card.legal_actions()
}

#[must_use]
pub fn action_authority(action: Action, kind: Kind, state: State) -> Option<Authority> {
    if action == Action::Unblock {
        return (kind.is_batch_like() && state == State::Blocked).then_some(Authority::Owner);
    }
    TRANSITIONS
        .iter()
        .find(|rule| {
            rule.action == action
                && rule.from == state
                && (rule.from_kind == kind
                    || (rule.from_kind == Kind::Proposal && kind.is_refinable())
                    || (rule.from_kind == Kind::Batch && kind.is_batch_like()))
        })
        .map(|rule| Authority::effective(action, rule.authority))
}

#[must_use]
pub fn all_cards(loaded: &ProcessLoaded) -> &[ProcessCard] {
    &loaded.cards
}

#[must_use]
pub fn open_meetings(loaded: &ProcessLoaded) -> Vec<&Meeting> {
    loaded
        .meetings
        .iter()
        .filter(|meeting| {
            matches!(
                meeting.status,
                MeetingStatus::Pending | MeetingStatus::Deferred
            )
        })
        .collect()
}

#[must_use]
pub fn policy(loaded: &ProcessLoaded) -> &Policy {
    &loaded.policy
}

#[must_use]
pub fn ids(loaded: &ProcessLoaded) -> BTreeSet<String> {
    loaded.cards.iter().map(|card| card.id.clone()).collect()
}

fn open_handover_meeting(session: &mut Session, batch: &ProcessCard) -> Result<()> {
    let already_open = session.loaded.meetings.iter().any(|meeting| {
        meeting.kind == MeetingKind::HandoverReview
            && meeting.linked_cards.iter().any(|id| id == &batch.id)
            && matches!(
                meeting.status,
                MeetingStatus::Pending | MeetingStatus::Deferred
            )
    });
    if already_open {
        return Ok(());
    }
    let id = session.loaded.next_meeting_id(&batch.id)?;
    let meeting = Meeting {
        id,
        kind: MeetingKind::HandoverReview,
        status: MeetingStatus::Pending,
        trigger: format!("{} entered handover", batch.id),
        due: None,
        linked_cards: vec![batch.id.clone()],
        questions: Vec::new(),
        decision: None,
        attendees: Vec::new(),
        created_at: now(),
        updated_at: now(),
    };
    meeting.validate()?;
    session.loaded.write_meeting(&meeting)?;
    Ok(())
}

fn close_handover_meeting(
    session: &mut Session,
    batch: &ProcessCard,
    decision: &str,
) -> Result<()> {
    let mut meetings = session
        .loaded
        .meetings
        .iter()
        .filter(|meeting| {
            meeting.kind == MeetingKind::HandoverReview
                && meeting.linked_cards.iter().any(|id| id == &batch.id)
                && matches!(
                    meeting.status,
                    MeetingStatus::Pending | MeetingStatus::Deferred
                )
        })
        .cloned()
        .collect::<Vec<_>>();
    if let Some(open) = meetings
        .iter()
        .find(|meeting| meeting.questions.iter().any(|question| !question.resolved))
    {
        return Err(ActionError::Conflict(format!(
            "meeting {} still has unresolved questions",
            open.id
        )));
    }
    for meeting in &mut meetings {
        meeting.status = MeetingStatus::Accepted;
        meeting.decision = Some(decision.to_owned());
        meeting.updated_at = now();
        meeting.validate()?;
        session.loaded.write_meeting(meeting)?;
        record_meeting_event(session, &session.actor.clone(), meeting, "meeting-close")?;
    }
    Ok(())
}

fn render_report(session: &Session, batch: &ProcessCard) -> String {
    let tasks = session.child_tasks(&batch.id);
    let reviews = session
        .loaded
        .reviews
        .iter()
        .filter(|review| review.batch == batch.id)
        .collect::<Vec<_>>();
    let mut report = String::new();
    report.push_str(&format!("# {} report\n\n", batch.id));
    report.push_str(&format!("**Batch:** {} — {}\n\n", batch.id, batch.title));
    report.push_str(&format!("**Intent owner:** {}\n\n", batch.initiator));
    report.push_str(batch.body.trim());
    report.push_str("\n\n## Tasks\n\n");
    for task in tasks {
        report.push_str(&format!(
            "- {} — {} ({})\n",
            task.id, task.title, task.state
        ));
    }
    report.push_str("\n## Review\n\n");
    for review in reviews {
        report.push_str(&format!(
            "- {} by {} ({:?}), round {}\n",
            review.id, review.reviewer, review.verdict, review.round
        ));
        for finding in &review.findings {
            report.push_str(&format!("  - {}: {}\n", finding.id, finding.text));
        }
    }
    if !batch.code_commits.is_empty() {
        report.push_str("\n## Code commits\n\n");
        for commit in &batch.code_commits {
            report.push_str(&format!(
                "- `{}` — {}{}\n",
                commit.hash,
                commit.subject,
                if commit.shared { " (shared)" } else { "" }
            ));
        }
    }
    report.push_str("\n## Estimate\n\n");
    if let Some(estimate) = &batch.estimate {
        report.push_str(&format!(
            "- Tokens: {:.0} weighted\n- Agent hours: {:.2} weighted\n",
            estimate.tokens.weighted, estimate.agent_hours.weighted
        ));
    }
    report
}

/// Fast-track a refined intent to the roadmap for a solo owner.
pub fn fast_track(
    root: &Path,
    actor: &str,
    id: &str,
    estimates: (f64, f64, f64, f64, f64, f64),
) -> Result<ProcessCard> {
    let mut session = Session::load(root, actor)?;
    let mut card = session.require(id)?.clone();
    require_mutable(&card)?;
    if !session.is_owner() {
        return Err(ActionError::Forbidden(
            "fast-track requires the owner".to_owned(),
        ));
    }
    if session.loaded.review.four_eyes {
        return Err(ActionError::Forbidden(
            "fast-track is disabled while four_eyes is enabled".to_owned(),
        ));
    }
    let humans = Actors::load_optional(&session.loaded.process_root().join("actors.toml"))?
        .actors
        .into_iter()
        .filter(|(_, actor)| actor.kind == ActorKind::Human && !actor.retired)
        .collect::<Vec<_>>();
    if humans.len() != 1
        || humans[0].0 != actor
        || !humans[0]
            .1
            .role_at_least(mdboard_core::actor::HumanRole::Maintainer)
    {
        return Err(ActionError::Forbidden(
            "fast-track requires exactly one active human owner".to_owned(),
        ));
    }
    if !session.loaded.policy.guardian.co_guardians.is_empty()
        || !session.loaded.policy.stakeholders.members.is_empty()
    {
        return Err(ActionError::Forbidden(
            "fast-track requires no co-guardians or stakeholder members".to_owned(),
        ));
    }
    if card.state != State::Refine || !card.kind.is_intent() {
        return Err(ActionError::Conflict(
            "fast-track requires a refined intent card".to_owned(),
        ));
    }
    let gate = session.loaded.events.iter().rposition(|event| {
        event.card.as_deref() == Some(id)
            && matches!(
                event.action.as_str(),
                "quality-gate-passed" | "quality-gate-failed" | "quality-gate-overridden"
            )
    });
    let last_change = session.loaded.events.iter().rposition(|event| {
        event.card.as_deref() == Some(id)
            && matches!(event.action.as_str(), "edit" | "refine" | "pitch")
    });
    let passed = gate.is_some_and(|gate| {
        last_change.is_none_or(|change| gate > change)
            && session.loaded.events[gate].action != "quality-gate-failed"
    });
    if session.loaded.policy.quality_gate.enabled && !passed {
        return Err(ActionError::Conflict(
            "quality gate must pass before fast-track".to_owned(),
        ));
    }
    let estimate = mdboard_core::process::Estimate::from_parts(
        (estimates.0, estimates.1, estimates.2),
        (estimates.3, estimates.4, estimates.5),
    );
    if session.loaded.roadmap_count() >= session.loaded.roadmap_limit() {
        return Err(ActionError::Conflict(
            "the roadmap limit is reached; complete or cancel in-flight work first".to_owned(),
        ));
    }
    if has_ssh_keys(&session.loaded) && !ssh_ready(&session.loaded, id) {
        return Err(ActionError::Conflict(
            "SSH authentication is configured; run `mdboard guardian ssh-challenge` and `ssh-verify` before fast-track"
                .to_owned(),
        ));
    }
    let original = card.clone();
    card.kind = Kind::Batch;
    card.state = State::Roadmap;
    card.set_estimate(estimate.clone());
    card.validate()?;
    session.loaded.save_card(&mut card)?;
    let event = Event {
        id: session.loaded.next_event_id("fast-track", Some(id)),
        at: now(),
        action: "fast-track".to_owned(),
        card: Some(id.to_owned()),
        from: Some(State::Refine),
        to: Some(State::Roadmap),
        actor: actor.to_owned(),
        executor: actor.to_owned(),
        authorised_by: None,
        authorization: None,
        reason: Some("solo-owner fast-track; pitch and accept skipped".to_owned()),
        commit: None,
        metadata: std::collections::BTreeMap::from([
            (
                "tokens_weighted".to_owned(),
                estimate.tokens.weighted.to_string(),
            ),
            (
                "agent_hours_weighted".to_owned(),
                estimate.agent_hours.weighted.to_string(),
            ),
        ]),
    };
    if let Err(error) = session.loaded.write_event(&event) {
        // Restore the pre-call card so a failed record cannot leave a
        // roadmap batch with no history.
        let mut restore = original;
        restore.updated_at = now();
        let _ = session.loaded.save_card(&mut restore);
        return Err(error.into());
    }
    Ok(card)
}

/// Record a decision together with the alternatives that were offered.
pub fn record_decision(
    root: &Path,
    actor: &str,
    card_id: &str,
    record: &DecisionRecord,
    authorised_by: Option<&str>,
    authorization: Option<&str>,
) -> Result<Event> {
    let mut session = Session::load(root, actor)?;
    require_contributor_or_agent(&session)?;
    let card = session.require(card_id)?.clone();
    if !record.agent_default {
        let by = authorised_by.ok_or_else(|| {
            ActionError::Forbidden("a human decision needs an authoriser".to_owned())
        })?;
        authorized_human(&session, by, authorization, false)?;
    } else if let Some(by) = authorised_by {
        authorized_human(&session, by, authorization, false)?;
    }
    let event = Event {
        id: session.loaded.next_event_id(DECISION_ACTION, Some(card_id)),
        at: now(),
        action: DECISION_ACTION.to_owned(),
        card: Some(card_id.to_owned()),
        from: Some(card.state),
        to: Some(card.state),
        actor: actor.to_owned(),
        executor: actor.to_owned(),
        authorised_by: authorised_by.map(str::to_owned),
        authorization: authorization.map(str::to_owned),
        reason: None,
        commit: None,
        metadata: record.metadata(),
    };
    event.validate()?;
    session.loaded.write_event(&event)?;
    Ok(event)
}

/// Open a question and return the event that records it.
pub fn open_question(
    root: &Path,
    actor: &str,
    card_id: &str,
    question_id: &str,
    text: &str,
) -> Result<Event> {
    let mut session = Session::load(root, actor)?;
    require_contributor_or_agent(&session)?;
    let card = session.require(card_id)?.clone();
    let mut metadata = std::collections::BTreeMap::new();
    metadata.insert(QUESTION_ID.to_owned(), question_id.to_owned());
    metadata.insert(QUESTION_TEXT.to_owned(), text.to_owned());
    let event = Event {
        id: session
            .loaded
            .next_event_id(QUESTION_OPEN_ACTION, Some(card_id)),
        at: now(),
        action: QUESTION_OPEN_ACTION.to_owned(),
        card: Some(card_id.to_owned()),
        from: Some(card.state),
        to: Some(card.state),
        actor: actor.to_owned(),
        executor: actor.to_owned(),
        authorised_by: None,
        authorization: None,
        reason: None,
        commit: None,
        metadata,
    };
    event.validate()?;
    session.loaded.write_event(&event)?;
    Ok(event)
}

/// Close an open question with a resolution.
pub fn close_question(
    root: &Path,
    actor: &str,
    card_id: &str,
    question_id: &str,
    resolution: &str,
    notes: Option<&str>,
    decision: Option<&str>,
) -> Result<Event> {
    let mut session = Session::load(root, actor)?;
    require_contributor_or_agent(&session)?;
    let card = session.require(card_id)?.clone();
    let open = pending_questions(&session.loaded.events)
        .into_iter()
        .any(|event| {
            event.card.as_deref() == Some(card_id)
                && event
                    .metadata
                    .get(QUESTION_ID)
                    .is_some_and(|id| id == question_id)
        });
    if !open {
        return Err(ActionError::Conflict(format!(
            "question {question_id} is not open on {card_id}"
        )));
    }
    let mut metadata = std::collections::BTreeMap::new();
    metadata.insert(QUESTION_ID.to_owned(), question_id.to_owned());
    metadata.insert(QUESTION_RESOLUTION.to_owned(), resolution.to_owned());
    if let Some(notes) = notes {
        metadata.insert(QUESTION_NOTES.to_owned(), notes.to_owned());
    }
    if let Some(decision) = decision {
        metadata.insert(QUESTION_DECISION.to_owned(), decision.to_owned());
    }
    let event = Event {
        id: session
            .loaded
            .next_event_id(QUESTION_CLOSE_ACTION, Some(card_id)),
        at: now(),
        action: QUESTION_CLOSE_ACTION.to_owned(),
        card: Some(card_id.to_owned()),
        from: Some(card.state),
        to: Some(card.state),
        actor: actor.to_owned(),
        executor: actor.to_owned(),
        authorised_by: None,
        authorization: None,
        reason: None,
        commit: None,
        metadata,
    };
    event.validate()?;
    session.loaded.write_event(&event)?;
    Ok(event)
}

#[allow(clippy::items_after_test_module)]
#[cfg(test)]
mod flow_tests {
    use super::*;
    use std::fs;
    use tempfile::TempDir;

    fn board() -> TempDir {
        let dir = TempDir::new().unwrap();
        for path in ["cards", "events", "meetings", "reviews", "reports"] {
            fs::create_dir_all(dir.path().join(".mdboard").join(path)).unwrap();
        }
        fs::write(
            dir.path().join("mdboard.toml"),
            r#"mdboard = "1.0.00"
schema = 3

[git]
remote = "origin"
stable = "stable"
nightly = "nightly"
upstream = "main"

[limits]
roadmap = 5

[approval]
mode = "chat"

[meetings]
consortium = "weekly"
release = "biweekly"

[costs]
subscription = "test"
eur_per_million_tokens = 0.21

[quality_gate]
enabled = false
"#,
        )
        .unwrap();
        fs::write(
            dir.path().join(".mdboard/actors.toml"),
            r#"[actors.owner]
kind = "human"
display_name = "Owner"
role = "maintainer"

[actors.member]
kind = "human"
display_name = "Member"
role = "reviewer"

[actors.agent]
kind = "agent"
display_name = "Agent"
"#,
        )
        .unwrap();
        fs::write(
            dir.path().join(".mdboard/upstream.md"),
            "---\niteration: 1\nstatus: open\nbase: HEAD\nwriter: agent\nlease_expires: 2099-01-01T00:00:00Z\nstarted_at: 2026-10-24T10:00:00Z\n---\n",
        )
        .unwrap();
        dir
    }

    fn auth() -> (&'static str, &'static str) {
        ("owner", "approved")
    }

    #[test]
    fn audit_flow_creates_fix_cards_with_mdboard_identity() {
        let dir = board();
        let root = dir.path();
        let module = mdboard_core::audit::DiscoveredModule {
            name: "demo".into(),
            path: "demo".into(),
            ecosystem: "rust".into(),
            package: "demo".into(),
        };
        let audit = create_audit(root, "agent", &module, "owner").unwrap();
        assert_eq!(audit.kind, Kind::Audit);
        assert_eq!(audit.state, State::Pitch);
        assert_eq!(audit.creator, "agent");
        record_prompt_read(root, "agent", &audit.id).unwrap();
        transition(
            root,
            "owner",
            &audit.id,
            Action::AcceptIdea,
            None,
            None,
            None,
            None,
        )
        .unwrap();
        transition(
            root,
            "owner",
            &audit.id,
            Action::Roadmap,
            None,
            None,
            None,
            None,
        )
        .unwrap();
        transition(
            root,
            "owner",
            &audit.id,
            Action::Breakdown,
            None,
            None,
            None,
            None,
        )
        .unwrap();
        transition(
            root,
            "owner",
            &audit.id,
            Action::Start,
            None,
            None,
            None,
            None,
        )
        .unwrap();
        let fix = create_fix(
            root,
            "agent",
            &audit.id,
            "Replacement overcounts",
            "## Finding\n\nFinding: demo-001\n",
        )
        .unwrap();
        assert_eq!(fix.kind, Kind::Fix);
        assert_eq!(fix.state, State::Refine);
        assert_eq!(fix.creator, "agent");
        assert_eq!(fix.depends_on, vec![audit.id.clone()]);
        let again = create_fix(
            root,
            "agent",
            &audit.id,
            "Replacement overcounts",
            "## Finding\n\nFinding: demo-001\n",
        )
        .unwrap();
        assert_eq!(
            again.id, fix.id,
            "re-running the audit must not duplicate a fix"
        );
        let loaded = ProcessLoaded::load(root).unwrap();
        assert_eq!(
            loaded
                .cards
                .iter()
                .filter(|card| card.kind == Kind::Fix && card.depends_on == vec![audit.id.clone()])
                .count(),
            1
        );
        let events = ProcessLoaded::load(root).unwrap().events;
        assert!(
            events
                .iter()
                .any(|event| event.action == "audit-prompt-read" && event.executor == "agent")
        );
        assert!(
            events
                .iter()
                .any(|event| event.action == "new-fix" && event.executor == "mdboard")
        );
    }

    #[test]
    fn complete_happy_path_records_report_and_changelog() {
        let dir = board();
        let root = dir.path();
        let card = spark(root, "agent", "CSV export", "", "owner").unwrap();
        let id = card.id.clone();
        let (by, statement) = auth();
        transition(
            root,
            "agent",
            &id,
            Action::Refine,
            None,
            Some(by),
            Some(statement),
            None,
        )
        .unwrap();
        transition(
            root,
            "agent",
            &id,
            Action::Pitch,
            None,
            Some(by),
            Some(statement),
            None,
        )
        .unwrap();
        transition(
            root,
            "agent",
            &id,
            Action::AcceptIdea,
            None,
            Some(by),
            Some(statement),
            None,
        )
        .unwrap();
        estimate(
            root,
            "agent",
            &id,
            (1.0, 2.0, 3.0),
            (1.0, 2.0, 3.0),
            false,
            None,
            None,
            None,
        )
        .unwrap();
        transition(
            root,
            "agent",
            &id,
            Action::Roadmap,
            None,
            Some(by),
            Some(statement),
            None,
        )
        .unwrap();
        transition(
            root,
            "agent",
            &id,
            Action::Breakdown,
            None,
            Some(by),
            Some(statement),
            None,
        )
        .unwrap();
        let task = task_new(root, "agent", &id, "Implement", "", &[]).unwrap();
        transition(
            root,
            "agent",
            &id,
            Action::Start,
            None,
            Some(by),
            Some(statement),
            None,
        )
        .unwrap();
        transition(
            root,
            "agent",
            &task.id,
            Action::Work,
            None,
            None,
            None,
            None,
        )
        .unwrap();
        transition(
            root,
            "agent",
            &task.id,
            Action::Done,
            None,
            None,
            None,
            Some("deadbeef"),
        )
        .unwrap();
        transition(root, "agent", &id, Action::Handover, None, None, None, None).unwrap();
        review(
            root,
            "owner",
            &id,
            "member",
            "owner",
            Verdict::Accepted,
            &[],
            1,
            false,
            None,
        )
        .unwrap();
        let completed =
            transition(root, "owner", &id, Action::Complete, None, None, None, None).unwrap();
        assert_eq!(completed.state, State::Completed);
        assert!(root.join(".mdboard/reports/R0001.md").exists());
        assert!(root.join("CHANGELOG.md").exists());
    }

    #[test]
    fn start_requires_an_accepted_clarification() {
        let dir = board();
        let root = dir.path();
        let card = spark(root, "agent", "Clarify me", "", "owner").unwrap();
        let id = card.id.clone();
        let (by, statement) = auth();
        transition(
            root,
            "agent",
            &id,
            Action::Refine,
            None,
            Some(by),
            Some(statement),
            None,
        )
        .unwrap();
        transition(
            root,
            "agent",
            &id,
            Action::Pitch,
            None,
            Some(by),
            Some(statement),
            None,
        )
        .unwrap();
        transition(
            root,
            "agent",
            &id,
            Action::AcceptIdea,
            None,
            Some(by),
            Some(statement),
            None,
        )
        .unwrap();
        estimate(
            root,
            "agent",
            &id,
            (1.0, 2.0, 3.0),
            (1.0, 2.0, 3.0),
            false,
            None,
            None,
            None,
        )
        .unwrap();
        transition(
            root,
            "agent",
            &id,
            Action::Roadmap,
            None,
            Some(by),
            Some(statement),
            None,
        )
        .unwrap();
        transition(
            root,
            "agent",
            &id,
            Action::Breakdown,
            None,
            Some(by),
            Some(statement),
            None,
        )
        .unwrap();
        task_new(root, "agent", &id, "Task", "", &[]).unwrap();
        let meeting =
            meeting_open(root, "agent", MeetingKind::BreakdownClarification, &id, "Q").unwrap();
        meeting_question(root, "agent", &meeting.id, "Question?").unwrap();
        let error = transition(
            root,
            "agent",
            &id,
            Action::Start,
            None,
            Some(by),
            Some(statement),
            None,
        )
        .unwrap_err();
        assert!(error.to_string().contains("clarification"));
    }
    fn to_doing(root: &Path) -> String {
        let card = spark(root, "agent", "Work", "", "owner").unwrap();
        let id = card.id.clone();
        let (by, statement) = auth();
        transition(
            root,
            "agent",
            &id,
            Action::Refine,
            None,
            Some(by),
            Some(statement),
            None,
        )
        .unwrap();
        transition(
            root,
            "agent",
            &id,
            Action::Pitch,
            None,
            Some(by),
            Some(statement),
            None,
        )
        .unwrap();
        transition(
            root,
            "agent",
            &id,
            Action::AcceptIdea,
            None,
            Some(by),
            Some(statement),
            None,
        )
        .unwrap();
        estimate(
            root,
            "agent",
            &id,
            (1.0, 2.0, 3.0),
            (1.0, 2.0, 3.0),
            false,
            None,
            None,
            None,
        )
        .unwrap();
        transition(
            root,
            "agent",
            &id,
            Action::Roadmap,
            None,
            Some(by),
            Some(statement),
            None,
        )
        .unwrap();
        transition(
            root,
            "agent",
            &id,
            Action::Breakdown,
            None,
            Some(by),
            Some(statement),
            None,
        )
        .unwrap();
        task_new(root, "agent", &id, "Task", "", &[]).unwrap();
        transition(
            root,
            "agent",
            &id,
            Action::Start,
            None,
            Some(by),
            Some(statement),
            None,
        )
        .unwrap();
        id
    }

    #[test]
    fn cancel_cascades_to_nonterminal_tasks() {
        let dir = board();
        let root = dir.path();
        let id = to_doing(root);
        transition(
            root,
            "owner",
            &id,
            Action::Cancel,
            Some("superseded"),
            None,
            None,
            None,
        )
        .unwrap();
        let loaded = ProcessLoaded::load(root).unwrap();
        assert_eq!(loaded.find(&id).unwrap().state, State::Canceled);
        assert_eq!(loaded.find("#0001-01").unwrap().state, State::Canceled);
    }

    #[test]
    fn unblock_returns_to_the_recorded_state() {
        let dir = board();
        let root = dir.path();
        let id = to_doing(root);
        transition(
            root,
            "owner",
            &id,
            Action::Block,
            Some("waiting"),
            None,
            None,
            None,
        )
        .unwrap();
        assert_eq!(
            ProcessLoaded::load(root).unwrap().find(&id).unwrap().state,
            State::Blocked
        );
        transition(root, "owner", &id, Action::Unblock, None, None, None, None).unwrap();
        assert_eq!(
            ProcessLoaded::load(root).unwrap().find(&id).unwrap().state,
            State::Doing
        );
    }
    #[test]
    fn request_changes_creates_a_rework_task() {
        let dir = board();
        let root = dir.path();
        let id = to_doing(root);
        transition(
            root,
            "agent",
            "#0001-01",
            Action::Work,
            None,
            None,
            None,
            None,
        )
        .unwrap();
        transition(
            root,
            "agent",
            "#0001-01",
            Action::Done,
            None,
            None,
            None,
            Some("abc"),
        )
        .unwrap();
        transition(root, "agent", &id, Action::Handover, None, None, None, None).unwrap();
        review(
            root,
            "owner",
            &id,
            "member",
            "owner",
            Verdict::ChangesRequired,
            &[("F1".to_owned(), "Fix it".to_owned())],
            1,
            false,
            None,
        )
        .unwrap();
        transition(
            root,
            "owner",
            &id,
            Action::RequestChanges,
            Some("fix it"),
            None,
            None,
            None,
        )
        .unwrap();
        let loaded = ProcessLoaded::load(root).unwrap();
        assert_eq!(loaded.find(&id).unwrap().state, State::Doing);
        let rework = loaded.find("#0001-02").unwrap();
        assert_eq!(rework.source_review.as_deref(), Some("RV-0001-01-01"));
        assert_eq!(rework.state, State::Pending);
    }

    #[test]
    fn a_failed_quality_gate_rerun_invalidates_an_earlier_pass() {
        let dir = board();
        let root = dir.path();
        let config = std::fs::read_to_string(root.join("mdboard.toml"))
            .unwrap()
            .replace("enabled = false", "enabled = true");
        std::fs::write(root.join("mdboard.toml"), config).unwrap();
        let card = spark(root, "agent", "Idea", "", "owner").unwrap();
        let id = card.id.clone();
        transition(
            root,
            "agent",
            &id,
            Action::Refine,
            None,
            Some("owner"),
            Some("approved"),
            None,
        )
        .unwrap();
        record_quality_gate(root, "agent", &id, true, &[]).unwrap();
        record_quality_gate(root, "agent", &id, false, &[]).unwrap();
        let error = transition(
            root,
            "owner",
            &id,
            Action::Pitch,
            None,
            Some("owner"),
            Some("approved"),
            None,
        )
        .unwrap_err();
        assert!(error.to_string().contains("quality gate"), "{error}");
        record_quality_gate(root, "agent", &id, true, &[]).unwrap();
        transition(
            root,
            "owner",
            &id,
            Action::Pitch,
            None,
            Some("owner"),
            Some("approved"),
            None,
        )
        .unwrap();
    }

    #[test]
    fn quality_gate_override_requires_a_human_authoriser() {
        let dir = board();
        let root = dir.path();
        let card = spark(root, "agent", "Idea", "", "owner").unwrap();
        let id = card.id.clone();
        transition(
            root,
            "agent",
            &id,
            Action::Refine,
            None,
            Some("owner"),
            Some("approved"),
            None,
        )
        .unwrap();
        record_quality_gate(root, "agent", &id, false, &[]).unwrap();
        assert!(override_quality_gate(root, "agent", &id, "ship it", None, None).is_err());
        override_quality_gate(
            root,
            "agent",
            &id,
            "ship it",
            Some("owner"),
            Some("approved"),
        )
        .unwrap();
        transition(
            root,
            "owner",
            &id,
            Action::Pitch,
            None,
            Some("owner"),
            Some("approved"),
            None,
        )
        .unwrap();
    }

    #[test]
    fn meeting_questions_and_resolutions_respect_meeting_status() {
        let dir = board();
        let root = dir.path();
        let card = spark(root, "agent", "Work", "", "owner").unwrap();
        let now = mdboard_driver::process::now();
        let meeting = Meeting {
            id: "M0001-01".to_owned(),
            kind: MeetingKind::HandoverReview,
            status: MeetingStatus::Pending,
            trigger: "handover".to_owned(),
            due: None,
            linked_cards: vec![card.id.clone()],
            questions: Vec::new(),
            decision: None,
            attendees: Vec::new(),
            created_at: now.clone(),
            updated_at: now.clone(),
        };
        ProcessLoaded::load(root)
            .unwrap()
            .write_meeting(&meeting)
            .unwrap();
        meeting_question(root, "agent", "M0001-01", "why?").unwrap();
        meeting_resolve(root, "owner", "M0001-01", "Q1").unwrap();
        let mut loaded = ProcessLoaded::load(root).unwrap();
        assert!(
            loaded
                .events
                .iter()
                .any(|event| event.action == "meeting-question"),
            "question event missing"
        );
        let mut closed = loaded
            .meetings
            .iter()
            .find(|meeting| meeting.id == "M0001-01")
            .cloned()
            .unwrap();
        closed.status = MeetingStatus::Accepted;
        closed.decision = Some("done".to_owned());
        closed.updated_at = mdboard_driver::process::now();
        loaded.write_meeting(&closed).unwrap();
        assert!(meeting_question(root, "agent", "M0001-01", "again").is_err());
        assert!(meeting_resolve(root, "owner", "M0001-01", "Q1").is_err());
    }

    #[test]
    fn adding_an_order_requires_authorisation_and_records_an_event() {
        let dir = board();
        let root = dir.path();
        let now = mdboard_driver::process::now();
        let order = Order {
            id: "SO-0001".to_owned(),
            title: "Security first".to_owned(),
            status: OrderStatus::Draft,
            scope: mdboard_core::process::OrderScope {
                project: true,
                ..Default::default()
            },
            instruction: "Prefer security.".to_owned(),
            rationale: "Standing order.".to_owned(),
            consequences: String::new(),
            authorised_by: "owner".to_owned(),
            authorisation: None,
            created_at: now.clone(),
            updated_at: now,
            history: Vec::new(),
        };
        let mut loaded = ProcessLoaded::load(root).unwrap();
        loaded.write_order(&order).unwrap();
        assert!(add_order(root, "agent", "SO-0001", None, None).is_err());
        let active = add_order(root, "agent", "SO-0001", Some("owner"), Some("adopt it")).unwrap();
        assert_eq!(active.status, OrderStatus::Active);
        let loaded = ProcessLoaded::load(root).unwrap();
        assert!(
            loaded
                .events
                .iter()
                .any(|event| event.action == "order-add")
        );
    }

    fn handed_over(root: &Path) -> String {
        let id = to_doing(root);
        transition(
            root,
            "agent",
            "#0001-01",
            Action::Work,
            None,
            None,
            None,
            None,
        )
        .unwrap();
        transition(
            root,
            "agent",
            "#0001-01",
            Action::Done,
            None,
            None,
            None,
            Some("abc"),
        )
        .unwrap();
        transition(root, "agent", &id, Action::Handover, None, None, None, None).unwrap();
        id
    }

    #[test]
    fn complete_refuses_an_unresolved_handover_meeting_without_committing() {
        let dir = board();
        let root = dir.path();
        let id = handed_over(root);
        let now = mdboard_driver::process::now();
        let meeting = Meeting {
            id: "M0001-01".to_owned(),
            kind: MeetingKind::HandoverReview,
            status: MeetingStatus::Pending,
            trigger: "handover".to_owned(),
            due: None,
            linked_cards: vec![id.clone()],
            questions: vec![Question {
                id: "Q1".to_owned(),
                text: "why?".to_owned(),
                resolved: false,
            }],
            decision: None,
            attendees: Vec::new(),
            created_at: now.clone(),
            updated_at: now,
        };
        ProcessLoaded::load(root)
            .unwrap()
            .write_meeting(&meeting)
            .unwrap();
        let error =
            transition(root, "owner", &id, Action::Complete, None, None, None, None).unwrap_err();
        assert!(
            error.to_string().contains("unresolved questions"),
            "{error}"
        );
        let loaded = ProcessLoaded::load(root).unwrap();
        assert_eq!(loaded.find(&id).unwrap().state, State::Handover);
    }

    #[test]
    fn two_reviewers_share_one_handover_round() {
        let dir = board();
        let root = dir.path();
        let id = handed_over(root);
        review(
            root,
            "owner",
            &id,
            "member",
            "owner",
            Verdict::Accepted,
            &[],
            1,
            false,
            None,
        )
        .unwrap();
        review(
            root,
            "owner",
            &id,
            "owner",
            "owner",
            Verdict::Accepted,
            &[],
            1,
            true,
            Some("owner review"),
        )
        .unwrap();
        let loaded = ProcessLoaded::load(root).unwrap();
        assert_eq!(loaded.current_review_round(&id), 1);
        assert!(loaded.accepted_review_for(&id, "owner").is_some());
        transition(root, "owner", &id, Action::Complete, None, None, None, None).unwrap();
    }

    #[test]
    fn a_review_author_must_be_an_active_human() {
        let dir = board();
        let root = dir.path();
        let id = handed_over(root);
        let error = review(
            root,
            "owner",
            &id,
            "member",
            "agent",
            Verdict::Accepted,
            &[],
            1,
            false,
            None,
        )
        .unwrap_err();
        assert!(error.to_string().contains("active human"), "{error}");
    }

    #[test]
    fn a_changes_required_artifact_blocks_completion_in_the_same_round() {
        let dir = board();
        let root = dir.path();
        let id = handed_over(root);
        review(
            root,
            "owner",
            &id,
            "member",
            "owner",
            Verdict::ChangesRequired,
            &[("F1".to_owned(), "Fix it".to_owned())],
            1,
            false,
            None,
        )
        .unwrap();
        review(
            root,
            "owner",
            &id,
            "owner",
            "owner",
            Verdict::Accepted,
            &[],
            1,
            true,
            Some("owner review"),
        )
        .unwrap();
        let error =
            transition(root, "owner", &id, Action::Complete, None, None, None, None).unwrap_err();
        assert!(error.to_string().contains("accepted review"));
        transition(
            root,
            "owner",
            &id,
            Action::RequestChanges,
            Some("fix"),
            None,
            None,
            None,
        )
        .unwrap();
        let loaded = ProcessLoaded::load(root).unwrap();
        assert_eq!(
            loaded.find("#0001-02").unwrap().source_review.as_deref(),
            Some("RV-0001-01-01")
        );
    }

    #[test]
    fn a_new_handover_opens_the_next_round() {
        let dir = board();
        let root = dir.path();
        let id = handed_over(root);
        review(
            root,
            "owner",
            &id,
            "member",
            "owner",
            Verdict::ChangesRequired,
            &[("F1".to_owned(), "Fix it".to_owned())],
            1,
            false,
            None,
        )
        .unwrap();
        transition(
            root,
            "owner",
            &id,
            Action::RequestChanges,
            Some("fix"),
            None,
            None,
            None,
        )
        .unwrap();
        transition(
            root,
            "agent",
            "#0001-02",
            Action::Work,
            None,
            None,
            None,
            None,
        )
        .unwrap();
        transition(
            root,
            "agent",
            "#0001-02",
            Action::Done,
            None,
            None,
            None,
            Some("def"),
        )
        .unwrap();
        transition(root, "agent", &id, Action::Handover, None, None, None, None).unwrap();
        let loaded = ProcessLoaded::load(root).unwrap();
        assert_eq!(loaded.current_review_round(&id), 2);
        assert!(loaded.accepted_review_for(&id, "owner").is_none());
        review(
            root,
            "owner",
            &id,
            "member",
            "owner",
            Verdict::Accepted,
            &[],
            1,
            false,
            None,
        )
        .unwrap_err();
        review(
            root,
            "owner",
            &id,
            "member",
            "owner",
            Verdict::Accepted,
            &[],
            2,
            false,
            None,
        )
        .unwrap();
        transition(root, "owner", &id, Action::Complete, None, None, None, None).unwrap();
    }

    fn accepted_batch(root: &std::path::Path) -> String {
        let id = spark(root, "agent", "Batch", "", "owner").unwrap().id;
        for action in [Action::Refine, Action::Pitch] {
            transition(
                root,
                "agent",
                &id,
                action,
                None,
                Some("owner"),
                Some("approved"),
                None,
            )
            .unwrap();
        }
        transition(
            root,
            "owner",
            &id,
            Action::AcceptIdea,
            None,
            None,
            None,
            None,
        )
        .unwrap();
        id
    }

    #[test]
    fn an_archived_card_is_frozen() {
        let dir = board();
        let root = dir.path();
        let id = spark(root, "agent", "Stale", "", "owner").unwrap().id;
        for action in [Action::Refine, Action::Pitch] {
            transition(
                root,
                "agent",
                &id,
                action,
                None,
                Some("owner"),
                Some("approved"),
                None,
            )
            .unwrap();
        }
        let archived = archive_card(root, "owner", &id, Some("stale"), None, None).unwrap();
        assert!(archived.archived_at.is_some());
        assert!(archived.legal_actions().is_empty());
        let error = transition(
            root,
            "owner",
            &id,
            Action::AcceptIdea,
            None,
            None,
            None,
            None,
        )
        .unwrap_err();
        assert!(matches!(error, ActionError::Conflict(_)));
        assert!(error.to_string().contains("archived"));
        let loaded = ProcessLoaded::load(root).unwrap();
        assert_eq!(loaded.find(&id).unwrap().state, State::Pitch);
    }

    #[cfg(unix)]
    #[test]
    fn a_symlinked_changelog_is_refused_by_visibility() {
        let dir = board();
        let root = dir.path();
        let outside = tempfile::TempDir::new().unwrap();
        let target = outside.path().join("outside.md");
        std::fs::write(&target, "outside bytes\n").unwrap();
        std::os::unix::fs::symlink(&target, root.join("CHANGELOG.md")).unwrap();
        let id = spark(root, "agent", "Card", "", "owner").unwrap().id;
        let error = set_visibility(
            root,
            "owner",
            &id,
            mdboard_core::process::Visibility::Private,
            None,
            None,
        )
        .unwrap_err();
        assert!(matches!(error, ActionError::Conflict(_)), "{error}");
        assert_eq!(std::fs::read_to_string(&target).unwrap(), "outside bytes\n");
        let loaded = ProcessLoaded::load(root).unwrap();
        assert_eq!(
            loaded.find(&id).unwrap().visibility,
            mdboard_core::process::Visibility::Public,
            "the refused switch persisted the private visibility"
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_symlinked_goal_marker_is_refused_by_start() {
        let dir = board();
        let root = dir.path();
        let batch = accepted_batch(root);
        estimate(
            root,
            "owner",
            &batch,
            (1000.0, 2000.0, 3000.0),
            (1.0, 2.0, 3.0),
            false,
            None,
            None,
            None,
        )
        .unwrap();
        transition(
            root,
            "owner",
            &batch,
            Action::Roadmap,
            None,
            None,
            None,
            None,
        )
        .unwrap();
        transition(
            root,
            "owner",
            &batch,
            Action::Breakdown,
            None,
            None,
            None,
            None,
        )
        .unwrap();
        task_new(root, "owner", &batch, "Task", "", &[]).unwrap();
        let goals = root.join(".mdboard/goals");
        std::fs::create_dir_all(&goals).unwrap();
        let outside = tempfile::TempDir::new().unwrap();
        let target = outside.path().join("goal.json");
        std::fs::write(&target, "{}").unwrap();
        let name = format!("{}.json", batch.trim_start_matches('#'));
        std::os::unix::fs::symlink(&target, goals.join(name)).unwrap();
        let error =
            transition(root, "owner", &batch, Action::Start, None, None, None, None).unwrap_err();
        assert!(
            matches!(error, ActionError::Conflict(_) | ActionError::Internal(_)),
            "{error}"
        );
        assert_eq!(std::fs::read_to_string(&target).unwrap(), "{}");
        let loaded = ProcessLoaded::load(root).unwrap();
        let card = loaded.find(&batch).unwrap();
        assert_eq!(card.state, State::Breakdown, "start was half-applied");
        assert_eq!(card.kind, Kind::Batch);
        assert!(
            !loaded.events.iter().any(|event| {
                event.card.as_deref() == Some(batch.as_str()) && event.action == "start"
            }),
            "a start event survived the rollback"
        );
    }

    fn handover_batch_for_failure(root: &std::path::Path) -> String {
        let batch = accepted_batch(root);
        estimate(
            root,
            "owner",
            &batch,
            (1000.0, 2000.0, 3000.0),
            (1.0, 2.0, 3.0),
            false,
            None,
            None,
            None,
        )
        .unwrap();
        for action in [Action::Roadmap, Action::Breakdown] {
            transition(root, "owner", &batch, action, None, None, None, None).unwrap();
        }
        let task = task_new(root, "owner", &batch, "Task", "", &[]).unwrap().id;
        transition(root, "owner", &batch, Action::Start, None, None, None, None).unwrap();
        transition(root, "agent", &task, Action::Work, None, None, None, None).unwrap();
        transition(
            root,
            "agent",
            &task,
            Action::Done,
            None,
            None,
            None,
            Some("0123456789abcdef0123456789abcdef01234567"),
        )
        .unwrap();
        // The start transaction wrote a goal marker; the failure tests below
        // need a clean handover state before injecting their own fault.
        transition(
            root,
            "agent",
            &batch,
            Action::Handover,
            None,
            None,
            None,
            None,
        )
        .unwrap();
        batch
    }

    #[test]
    fn request_changes_on_a_fix_card_keeps_the_board_loadable() {
        let dir = board();
        let root = dir.path();
        let module = mdboard_core::audit::DiscoveredModule {
            name: "demo".into(),
            path: "demo".into(),
            ecosystem: "rust".into(),
            package: "demo".into(),
        };
        let audit = create_audit(root, "agent", &module, "owner").unwrap();
        record_prompt_read(root, "agent", &audit.id).unwrap();
        let mut loaded = ProcessLoaded::load(root).unwrap();
        let mut fix = mdboard_core::process::ProcessCard::new_idea(
            "#0099",
            "Fix: demo",
            "owner",
            "2026-01-01T00:00:00Z",
        );
        fix.kind = Kind::Fix;
        fix.state = State::Handover;
        fix.depends_on = vec![audit.id.clone()];
        fix.set_estimate(mdboard_core::process::Estimate::from_parts(
            (1.0, 2.0, 3.0),
            (1.0, 2.0, 3.0),
        ));
        loaded.save_card(&mut fix).unwrap();
        review(
            root,
            "member",
            &fix.id,
            "member",
            "owner",
            mdboard_core::process::Verdict::ChangesRequired,
            &[("F1".to_owned(), "rework".to_owned())],
            1,
            false,
            None,
        )
        .unwrap();
        transition(
            root,
            "owner",
            &fix.id,
            Action::RequestChanges,
            Some("rework"),
            None,
            None,
            None,
        )
        .unwrap();
        let loaded = ProcessLoaded::load(root).unwrap();
        assert_eq!(loaded.find(&fix.id).unwrap().state, State::Doing);
        assert!(
            !loaded
                .cards
                .iter()
                .any(|card| card.parent.as_deref() == Some(fix.id.as_str())),
            "a task was written under a Fix card"
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_failed_completion_restores_handover() {
        let dir = board();
        let root = dir.path();
        let batch = handover_batch_for_failure(root);
        let outside = tempfile::TempDir::new().unwrap();
        let target = outside.path().join("changelog.md");
        std::fs::write(&target, "outside\n").unwrap();
        std::os::unix::fs::symlink(&target, root.join("CHANGELOG.md")).unwrap();
        let before = std::fs::read(
            root.join(".mdboard/cards")
                .join(format!("{}.md", batch.trim_start_matches('#'))),
        )
        .unwrap();
        let error = transition(
            root,
            "owner",
            &batch,
            Action::Complete,
            None,
            None,
            None,
            None,
        )
        .unwrap_err();
        assert!(
            matches!(error, ActionError::Conflict(_) | ActionError::Internal(_)),
            "{error}"
        );
        assert_eq!(
            std::fs::read(
                root.join(".mdboard/cards")
                    .join(format!("{}.md", batch.trim_start_matches('#')))
            )
            .unwrap(),
            before
        );
        let loaded = ProcessLoaded::load(root).unwrap();
        assert_eq!(loaded.find(&batch).unwrap().state, State::Handover);
        assert!(!loaded.events.iter().any(|event| {
            event.card.as_deref() == Some(batch.as_str()) && event.action == "complete"
        }));
        assert!(
            !root
                .join(".mdboard/reports")
                .join(format!("R{}.md", batch.trim_start_matches('#')))
                .exists()
        );
        assert_eq!(std::fs::read_to_string(&target).unwrap(), "outside\n");
    }

    #[cfg(unix)]
    #[test]
    fn a_failed_handover_meeting_leaves_doing() {
        let dir = board();
        let root = dir.path();
        let batch = accepted_batch(root);
        estimate(
            root,
            "owner",
            &batch,
            (1000.0, 2000.0, 3000.0),
            (1.0, 2.0, 3.0),
            false,
            None,
            None,
            None,
        )
        .unwrap();
        for action in [Action::Roadmap, Action::Breakdown] {
            transition(root, "owner", &batch, action, None, None, None, None).unwrap();
        }
        let task = task_new(root, "owner", &batch, "Task", "", &[]).unwrap().id;
        transition(root, "owner", &batch, Action::Start, None, None, None, None).unwrap();
        transition(root, "agent", &task, Action::Work, None, None, None, None).unwrap();
        transition(
            root,
            "agent",
            &task,
            Action::Done,
            None,
            None,
            None,
            Some("0123456789abcdef0123456789abcdef01234567"),
        )
        .unwrap();
        // Inject a failure when the handover meeting is written.
        let meetings = root.join(".mdboard/meetings");
        let mut permissions = std::fs::metadata(&meetings).unwrap().permissions();
        std::os::unix::fs::PermissionsExt::set_mode(&mut permissions, 0o555);
        std::fs::set_permissions(&meetings, permissions).unwrap();
        let result = transition(
            root,
            "agent",
            &batch,
            Action::Handover,
            None,
            None,
            None,
            None,
        );
        let mut permissions = std::fs::metadata(&meetings).unwrap().permissions();
        std::os::unix::fs::PermissionsExt::set_mode(&mut permissions, 0o755);
        std::fs::set_permissions(&meetings, permissions).unwrap();
        assert!(result.is_err());
        let loaded = ProcessLoaded::load(root).unwrap();
        assert_eq!(loaded.find(&batch).unwrap().state, State::Doing);
        assert!(!loaded.events.iter().any(|event| {
            event.card.as_deref() == Some(batch.as_str()) && event.action == "handover"
        }));
        assert!(
            !loaded
                .meetings
                .iter()
                .any(|meeting| meeting.linked_cards.iter().any(|id| id == &batch)),
            "a meeting survived the rollback"
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_failed_request_changes_removes_rework_tasks() {
        let dir = board();
        let root = dir.path();
        let batch = handover_batch_for_failure(root);
        review(
            root,
            "owner",
            &batch,
            "owner",
            "owner",
            mdboard_core::process::Verdict::ChangesRequired,
            &[("F1".to_owned(), "rework".to_owned())],
            1,
            true,
            Some("solo owner review"),
        )
        .unwrap();
        let cards_before = std::fs::read_dir(root.join(".mdboard/cards"))
            .unwrap()
            .flatten()
            .count();
        let meetings = root.join(".mdboard/meetings");
        let mut permissions = std::fs::metadata(&meetings).unwrap().permissions();
        std::os::unix::fs::PermissionsExt::set_mode(&mut permissions, 0o555);
        std::fs::set_permissions(&meetings, permissions).unwrap();
        let result = transition(
            root,
            "owner",
            &batch,
            Action::RequestChanges,
            Some("rework"),
            None,
            None,
            None,
        );
        let mut permissions = std::fs::metadata(&meetings).unwrap().permissions();
        std::os::unix::fs::PermissionsExt::set_mode(&mut permissions, 0o755);
        std::fs::set_permissions(&meetings, permissions).unwrap();
        assert!(result.is_err());
        let loaded = ProcessLoaded::load(root).unwrap();
        assert_eq!(loaded.find(&batch).unwrap().state, State::Handover);
        assert_eq!(
            std::fs::read_dir(root.join(".mdboard/cards"))
                .unwrap()
                .flatten()
                .count(),
            cards_before,
            "rework tasks survived the rollback"
        );
        assert!(!loaded.events.iter().any(|event| {
            event.card.as_deref() == Some(batch.as_str()) && event.action == "request-changes"
        }));
    }

    fn solo_board() -> tempfile::TempDir {
        let dir = board();
        let root = dir.path();
        std::fs::write(
            root.join(".mdboard/actors.toml"),
            r#"[actors.owner]
kind = "human"
display_name = "Owner"
role = "maintainer"

[actors.agent]
kind = "agent"
display_name = "Agent"
"#,
        )
        .unwrap();
        let mut config = std::fs::read_to_string(root.join("mdboard.toml")).unwrap();
        config.push_str("\n[review]\nfour_eyes = false\n");
        std::fs::write(root.join("mdboard.toml"), config).unwrap();
        dir
    }

    #[test]
    fn the_questionnaire_gates_pitch_and_checks_format() {
        let dir = board();
        let root = dir.path();
        let mut config = std::fs::read_to_string(root.join("mdboard.toml")).unwrap();
        config.push_str("\n[refinement]\nminimum_questions = 2\n");
        std::fs::write(root.join("mdboard.toml"), config).unwrap();
        enable_questionnaires(root, "agent").unwrap();
        let id = spark(root, "agent", "Card", "", "owner").unwrap().id;
        transition(root, "owner", &id, Action::Refine, None, None, None, None).unwrap();
        assert!(
            transition(root, "owner", &id, Action::Pitch, None, None, None, None).is_err(),
            "pitch passed without a questionnaire"
        );
        questionnaire_start(root, "agent", &id).unwrap();
        assert!(
            questionnaire_agree(
                root,
                "agent",
                &id,
                "premature",
                "story",
                "too early",
                false,
                Some("owner"),
                Some("owner agreed"),
            )
            .is_err(),
            "agreement passed before the minimum was met"
        );
        assert!(
            ProcessLoaded::load(root)
                .unwrap()
                .find(&id)
                .unwrap()
                .classification()
                .is_none(),
            "a refused agreement persisted the classification"
        );
        assert!(
            questionnaire_round(root, "agent", &id, "### Q1. What?\nRecommendation: a\n").is_err()
        );
        let total = questionnaire_round(
            root,
            "agent",
            &id,
            "### Q1. What?\nAlternatives: a, b\nRecommendation: a\n\n### Q2. Why?\nAlternatives: c, d\nRecommendation: c\n",
        )
        .unwrap();
        assert_eq!(total, 2);
        let total = questionnaire_round(
            root,
            "agent",
            &id,
            "### Q3. Follow-up?\nAlternatives: yes, no\nRecommendation: no\n",
        )
        .unwrap();
        assert_eq!(total, 3, "round counts must accumulate within the cycle");
        questionnaire_agree(
            root,
            "agent",
            &id,
            "we agree",
            "story",
            "user-facing behaviour with independent value",
            false,
            Some("owner"),
            Some("owner agreed"),
        )
        .unwrap();
        let loaded = ProcessLoaded::load(root).unwrap();
        assert_eq!(loaded.find(&id).unwrap().classification(), Some("story"));
        assert!(remove_label(root, "agent", &id, "story", "try").is_err());
        assert!(add_label(root, "agent", &id, "epic", "try").is_err());
        transition(root, "owner", &id, Action::Pitch, None, None, None, None).unwrap();
        let loaded = ProcessLoaded::load(root).unwrap();
        assert!(loaded.questionnaire_complete(&id));
    }

    #[test]
    fn obsolete_tasks_cannot_be_reopened_in_a_closed_batch() {
        let dir = board();
        let root = dir.path();
        let batch = accepted_batch(root);
        estimate(
            root,
            "owner",
            &batch,
            (1.0, 2.0, 3.0),
            (1.0, 2.0, 3.0),
            false,
            None,
            None,
            None,
        )
        .unwrap();
        for action in [Action::Roadmap, Action::Breakdown] {
            transition(root, "owner", &batch, action, None, None, None, None).unwrap();
        }
        let task = task_new(root, "owner", &batch, "Task", "", &[]).unwrap().id;
        transition(root, "owner", &batch, Action::Start, None, None, None, None).unwrap();
        transition(
            root,
            "agent",
            &task,
            Action::Obsolete,
            Some("dropped"),
            None,
            None,
            None,
        )
        .unwrap();
        transition(
            root,
            "owner",
            &batch,
            Action::Cancel,
            Some("closed"),
            None,
            None,
            None,
        )
        .unwrap();
        assert!(
            transition(
                root,
                "agent",
                &task,
                Action::ReopenTask,
                Some("try"),
                None,
                None,
                None,
            )
            .is_err()
        );
    }

    #[test]
    fn complete_refuses_a_task_reopened_during_handover() {
        let dir = board();
        let root = dir.path();
        let batch = accepted_batch(root);
        estimate(
            root,
            "owner",
            &batch,
            (1.0, 2.0, 3.0),
            (1.0, 2.0, 3.0),
            false,
            None,
            None,
            None,
        )
        .unwrap();
        for action in [Action::Roadmap, Action::Breakdown] {
            transition(root, "owner", &batch, action, None, None, None, None).unwrap();
        }
        let done = task_new(root, "owner", &batch, "Done task", "", &[])
            .unwrap()
            .id;
        let dropped = task_new(root, "owner", &batch, "Dropped task", "", &[])
            .unwrap()
            .id;
        transition(root, "owner", &batch, Action::Start, None, None, None, None).unwrap();
        transition(root, "agent", &done, Action::Work, None, None, None, None).unwrap();
        transition(
            root,
            "agent",
            &done,
            Action::Done,
            None,
            None,
            None,
            Some("0123456789abcdef0123456789abcdef01234567"),
        )
        .unwrap();
        transition(
            root,
            "agent",
            &dropped,
            Action::Obsolete,
            Some("no longer needed"),
            None,
            None,
            None,
        )
        .unwrap();
        transition(
            root,
            "agent",
            &batch,
            Action::Handover,
            None,
            None,
            None,
            None,
        )
        .unwrap();

        // Reopen the obsolete task while the batch waits for review.
        transition(
            root,
            "agent",
            &dropped,
            Action::ReopenTask,
            Some("the work is needed again"),
            None,
            None,
            None,
        )
        .unwrap();
        let events_before = ProcessLoaded::load(root).unwrap().events.len();

        let error = transition(
            root,
            "owner",
            &batch,
            Action::Complete,
            None,
            None,
            None,
            None,
        )
        .unwrap_err();
        assert!(error.to_string().contains("child task"), "{error}");
        let loaded = ProcessLoaded::load(root).unwrap();
        assert_eq!(loaded.find(&batch).unwrap().state, State::Handover);
        assert!(loaded.find(&batch).unwrap().report.is_none());
        assert_eq!(
            loaded.events.len(),
            events_before,
            "completion wrote events"
        );
        assert!(!loaded.events.iter().any(|event| {
            event.card.as_deref() == Some(batch.as_str()) && event.action == "complete"
        }));
        assert_eq!(loaded.find(&dropped).unwrap().state, State::Pending);

        // Return the reopened task to a terminal state; completion is legal again.
        transition(
            root,
            "owner",
            &dropped,
            Action::Cancel,
            Some("superseded by the follow-up"),
            None,
            None,
            None,
        )
        .unwrap();
        review(
            root,
            "owner",
            &batch,
            "member",
            "owner",
            Verdict::Accepted,
            &[],
            1,
            false,
            None,
        )
        .unwrap();
        review(
            root,
            "owner",
            &batch,
            "owner",
            "owner",
            Verdict::Accepted,
            &[],
            1,
            true,
            Some("owner review"),
        )
        .unwrap();
        transition(
            root,
            "owner",
            &batch,
            Action::Complete,
            None,
            None,
            None,
            None,
        )
        .unwrap();
        let loaded = ProcessLoaded::load(root).unwrap();
        assert_eq!(loaded.find(&batch).unwrap().state, State::Completed);
        assert!(
            loaded
                .cards
                .iter()
                .filter(|task| task.parent.as_deref() == Some(batch.as_str()))
                .all(|task| matches!(task.state, State::Done | State::Obsolete | State::Canceled))
        );
    }

    #[test]
    fn questionnaire_enforcement_cannot_be_reenabled() {
        let dir = board();
        let root = dir.path();
        enable_questionnaires(root, "agent").unwrap();
        assert!(enable_questionnaires(root, "agent").is_err());
    }

    #[test]
    fn a_reduced_questionnaire_needs_explicit_human_acceptance() {
        let dir = board();
        let root = dir.path();
        let mut config = std::fs::read_to_string(root.join("mdboard.toml")).unwrap();
        config.push_str("\n[refinement]\nminimum_questions = 5\n");
        std::fs::write(root.join("mdboard.toml"), config).unwrap();
        enable_questionnaires(root, "agent").unwrap();
        let id = spark(root, "agent", "Card", "", "owner").unwrap().id;
        transition(root, "owner", &id, Action::Refine, None, None, None, None).unwrap();
        questionnaire_start(root, "agent", &id).unwrap();
        questionnaire_round(
            root,
            "agent",
            &id,
            "### Q1. Only?\nAlternatives: a, b\nRecommendation: a\n",
        )
        .unwrap();
        questionnaire_reduce(root, "agent", &id, 1, "trivial").unwrap();
        let agree = |accept: bool| {
            questionnaire_agree(
                root,
                "agent",
                &id,
                "agreed",
                "task",
                "trivial",
                accept,
                Some("owner"),
                Some("owner agreed"),
            )
        };
        assert!(agree(false).is_err(), "reduction accepted without a flag");
        agree(true).unwrap();
    }

    #[test]
    fn archived_cards_cannot_be_split() {
        let dir = board();
        let root = dir.path();
        let id = spark(root, "agent", "Card", "", "owner").unwrap().id;
        transition(root, "owner", &id, Action::Refine, None, None, None, None).unwrap();
        archive_card(root, "owner", &id, Some("archived"), None, None).unwrap();
        assert!(split_card(root, "agent", &id, "T", "B", "x").is_err());
    }

    #[test]
    fn promoting_a_defect_drops_its_automatic_bug_label() {
        let dir = board();
        let root = dir.path();
        let defect = new_intent(
            root,
            "agent",
            Kind::Defect,
            "Broken",
            "Body",
            "owner",
            false,
        )
        .unwrap();
        assert!(defect.labels.contains(&"bug".to_owned()));
        transition(
            root,
            "owner",
            &defect.id,
            Action::Refine,
            None,
            None,
            None,
            None,
        )
        .unwrap();
        transition(
            root,
            "owner",
            &defect.id,
            Action::Pitch,
            None,
            None,
            None,
            None,
        )
        .unwrap();
        transition(
            root,
            "owner",
            &defect.id,
            Action::AcceptIdea,
            None,
            None,
            None,
            None,
        )
        .unwrap();
        let loaded = ProcessLoaded::load(root).unwrap();
        let promoted = loaded.find(&defect.id).unwrap();
        assert_eq!(promoted.kind, Kind::Batch);
        assert!(
            !promoted.labels.contains(&"bug".to_owned()),
            "{:?}",
            promoted.labels
        );
    }

    #[test]
    fn follow_ups_inherit_the_source_visibility() {
        let dir = board();
        let root = dir.path();
        let original = accepted_batch(root);
        estimate(
            root,
            "owner",
            &original,
            (1.0, 2.0, 3.0),
            (1.0, 2.0, 3.0),
            false,
            None,
            None,
            None,
        )
        .unwrap();
        transition(
            root,
            "owner",
            &original,
            Action::Roadmap,
            None,
            None,
            None,
            None,
        )
        .unwrap();
        set_visibility(
            root,
            "owner",
            &original,
            mdboard_core::process::Visibility::Private,
            None,
            None,
        )
        .unwrap();
        let follow = create_follow_up(root, "agent", &original, "T", "B", "x").unwrap();
        assert_eq!(
            follow.visibility,
            mdboard_core::process::Visibility::Private
        );
    }

    #[test]
    fn an_archived_audit_does_not_block_a_new_one() {
        let dir = board();
        let root = dir.path();
        let module = mdboard_core::audit::DiscoveredModule {
            name: "demo".into(),
            path: "demo".into(),
            ecosystem: "rust".into(),
            package: "demo".into(),
        };
        let first = create_audit(root, "agent", &module, "owner").unwrap();
        archive_card(root, "owner", &first.id, Some("superseded"), None, None).unwrap();
        let second = create_audit(root, "agent", &module, "owner").unwrap();
        assert_ne!(first.id, second.id);
    }

    #[test]
    fn an_archived_done_task_still_allows_handover() {
        let dir = board();
        let root = dir.path();
        let batch = accepted_batch(root);
        estimate(
            root,
            "owner",
            &batch,
            (1.0, 2.0, 3.0),
            (1.0, 2.0, 3.0),
            false,
            None,
            None,
            None,
        )
        .unwrap();
        for action in [Action::Roadmap, Action::Breakdown] {
            transition(root, "owner", &batch, action, None, None, None, None).unwrap();
        }
        let task = task_new(root, "owner", &batch, "Task", "", &[]).unwrap().id;
        transition(root, "owner", &batch, Action::Start, None, None, None, None).unwrap();
        transition(root, "agent", &task, Action::Work, None, None, None, None).unwrap();
        transition(
            root,
            "agent",
            &task,
            Action::Done,
            None,
            None,
            None,
            Some("0123456789abcdef0123456789abcdef01234567"),
        )
        .unwrap();
        archive_card(root, "owner", &task, Some("archived"), None, None).unwrap();
        transition(
            root,
            "agent",
            &batch,
            Action::Handover,
            None,
            None,
            None,
            None,
        )
        .unwrap();
        let loaded = ProcessLoaded::load(root).unwrap();
        assert_eq!(loaded.find(&batch).unwrap().state, State::Handover);
    }

    #[test]
    fn only_full_commit_objects_reach_git() {
        assert!(valid_commit_object(&"a".repeat(40)));
        assert!(valid_commit_object(&"b".repeat(64)));
        assert!(!valid_commit_object("--output=/tmp/x"));
        assert!(!valid_commit_object("abc"));
        assert!(!valid_commit_object(""));
    }

    #[test]
    fn follow_ups_link_both_ways_and_load() {
        let dir = board();
        let root = dir.path();
        let original = accepted_batch(root);
        estimate(
            root,
            "owner",
            &original,
            (1.0, 2.0, 3.0),
            (1.0, 2.0, 3.0),
            false,
            None,
            None,
            None,
        )
        .unwrap();
        transition(
            root,
            "owner",
            &original,
            Action::Roadmap,
            None,
            None,
            None,
            None,
        )
        .unwrap();
        let follow = create_follow_up(
            root,
            "agent",
            &original,
            "Follow-up: adjust scope",
            "## Intent\n\nAdjust the scope.",
            "owner requested a change",
        )
        .unwrap();
        assert_eq!(follow.follows.as_deref(), Some(original.as_str()));
        assert_eq!(follow.state, State::Refine);
        let loaded = ProcessLoaded::load(root).unwrap();
        assert!(
            loaded
                .find(&original)
                .unwrap()
                .followed_by
                .contains(&follow.id)
        );
        assert_eq!(
            loaded.find(&follow.id).unwrap().follows.as_deref(),
            Some(original.as_str())
        );
        assert!(loaded.events.iter().any(|event| {
            event.action == "follow-up-created" && event.card.as_deref() == Some(original.as_str())
        }));
        assert_eq!(loaded.refine_cycle(&follow.id), 1);

        let draft = spark(root, "agent", "Draft", "", "owner").unwrap().id;
        assert!(
            create_follow_up(root, "agent", &draft, "T", "B", "x").is_err(),
            "a draft card accepted a follow-up"
        );
    }

    #[test]
    fn a_huge_card_can_be_split_into_a_linked_follow_up() {
        let dir = board();
        let root = dir.path();
        let id = spark(root, "agent", "Huge", "", "owner").unwrap().id;
        transition(root, "owner", &id, Action::Refine, None, None, None, None).unwrap();
        let part = split_card(
            root,
            "agent",
            &id,
            "Part one",
            "## Intent\n\nPart one.",
            "the questionnaire showed the card is too large",
        )
        .unwrap();
        assert_eq!(part.follows.as_deref(), Some(id.as_str()));
        assert_eq!(part.state, State::Refine);
        let loaded = ProcessLoaded::load(root).unwrap();
        assert!(loaded.find(&id).unwrap().followed_by.contains(&part.id));
        assert_eq!(
            loaded.find(&part.id).unwrap().follows.as_deref(),
            Some(id.as_str())
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_failed_refine_event_on_split_leaves_the_board_loadable() {
        let dir = board();
        let root = dir.path();
        let id = spark(root, "agent", "Huge", "", "owner").unwrap().id;
        transition(root, "owner", &id, Action::Refine, None, None, None, None).unwrap();
        let before = ProcessLoaded::load(root).unwrap();
        let original_path = before.card_paths().get(&id).cloned().unwrap();
        let original_bytes = std::fs::read(&original_path).unwrap();
        let cards_before = std::fs::read_dir(root.join(".mdboard/cards"))
            .unwrap()
            .flatten()
            .count();
        let events_before = std::fs::read_dir(root.join(".mdboard/events"))
            .unwrap()
            .flatten()
            .count();

        let events = root.join(".mdboard/events");
        let mut permissions = std::fs::metadata(&events).unwrap().permissions();
        std::os::unix::fs::PermissionsExt::set_mode(&mut permissions, 0o555);
        std::fs::set_permissions(&events, permissions).unwrap();
        let result = split_card(
            root,
            "agent",
            &id,
            "Part one",
            "## Intent\n\nPart one.",
            "the card is too large",
        );
        let mut permissions = std::fs::metadata(&events).unwrap().permissions();
        std::os::unix::fs::PermissionsExt::set_mode(&mut permissions, 0o755);
        std::fs::set_permissions(&events, permissions).unwrap();

        assert!(
            result.is_err(),
            "the split reported success without an event"
        );
        let loaded = ProcessLoaded::load(root).unwrap();
        assert!(
            loaded.find(&id).unwrap().followed_by.is_empty(),
            "a one-sided follow-up link survived the rollback"
        );
        assert_eq!(
            std::fs::read_dir(root.join(".mdboard/cards"))
                .unwrap()
                .flatten()
                .count(),
            cards_before,
            "an orphan split card survived the rollback"
        );
        assert_eq!(
            std::fs::read_dir(root.join(".mdboard/events"))
                .unwrap()
                .flatten()
                .count(),
            events_before,
            "a refine event survived the rollback"
        );
        assert_eq!(
            std::fs::read(&original_path).unwrap(),
            original_bytes,
            "the original card changed"
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_failed_refine_event_on_follow_up_leaves_the_board_loadable() {
        let dir = board();
        let root = dir.path();
        let original = accepted_batch(root);
        estimate(
            root,
            "owner",
            &original,
            (1.0, 2.0, 3.0),
            (1.0, 2.0, 3.0),
            false,
            None,
            None,
            None,
        )
        .unwrap();
        transition(
            root,
            "owner",
            &original,
            Action::Roadmap,
            None,
            None,
            None,
            None,
        )
        .unwrap();
        let before = ProcessLoaded::load(root).unwrap();
        let original_path = before.card_paths().get(&original).cloned().unwrap();
        let original_bytes = std::fs::read(&original_path).unwrap();
        let cards_before = std::fs::read_dir(root.join(".mdboard/cards"))
            .unwrap()
            .flatten()
            .count();
        let events_before = std::fs::read_dir(root.join(".mdboard/events"))
            .unwrap()
            .flatten()
            .count();

        let events = root.join(".mdboard/events");
        let mut permissions = std::fs::metadata(&events).unwrap().permissions();
        std::os::unix::fs::PermissionsExt::set_mode(&mut permissions, 0o555);
        std::fs::set_permissions(&events, permissions).unwrap();
        let result = create_follow_up(root, "agent", &original, "T", "B", "x");
        let mut permissions = std::fs::metadata(&events).unwrap().permissions();
        std::os::unix::fs::PermissionsExt::set_mode(&mut permissions, 0o755);
        std::fs::set_permissions(&events, permissions).unwrap();

        assert!(
            result.is_err(),
            "the follow-up reported success without an event"
        );
        let loaded = ProcessLoaded::load(root).unwrap();
        assert!(
            loaded.find(&original).unwrap().followed_by.is_empty(),
            "a one-sided follow-up link survived the rollback"
        );
        assert_eq!(
            std::fs::read_dir(root.join(".mdboard/cards"))
                .unwrap()
                .flatten()
                .count(),
            cards_before,
            "an orphan follow-up card survived the rollback"
        );
        assert_eq!(
            std::fs::read_dir(root.join(".mdboard/events"))
                .unwrap()
                .flatten()
                .count(),
            events_before,
            "a refine event survived the rollback"
        );
        assert_eq!(
            std::fs::read(&original_path).unwrap(),
            original_bytes,
            "the original card changed"
        );
    }

    #[test]
    fn manual_labels_can_be_added_and_removed() {
        let dir = board();
        let root = dir.path();
        let id = spark(root, "agent", "Card", "", "owner").unwrap().id;
        add_label(
            root,
            "agent",
            &id,
            "needs-design",
            "owner asked for a label",
        )
        .unwrap();
        let loaded = ProcessLoaded::load(root).unwrap();
        assert_eq!(loaded.find(&id).unwrap().labels, vec!["needs-design"]);
        remove_label(
            root,
            "agent",
            &id,
            "needs-design",
            "owner asked to remove it",
        )
        .unwrap();
        let loaded = ProcessLoaded::load(root).unwrap();
        assert!(loaded.find(&id).unwrap().labels.is_empty());
        assert!(loaded.events.iter().any(|event| {
            event.action == "label-added" && event.card.as_deref() == Some(id.as_str())
        }));
    }

    #[test]
    fn automatic_labels_are_immutable() {
        let dir = board();
        let root = dir.path();
        let module = mdboard_core::audit::DiscoveredModule {
            name: "demo".into(),
            path: "demo".into(),
            ecosystem: "rust".into(),
            package: "demo".into(),
        };
        let audit = create_audit(root, "agent", &module, "owner").unwrap();
        assert!(audit.labels.contains(&"audit".to_owned()));
        assert!(
            remove_label(root, "agent", &audit.id, "audit", "try").is_err(),
            "automatic label was removable"
        );
        assert!(
            add_label(root, "agent", &audit.id, "fix", "try").is_err(),
            "reserved label was addable"
        );
    }

    #[test]
    fn request_changes_cannot_create_a_second_active_batch() {
        let dir = board();
        let root = dir.path();
        let second = handover_batch_for_failure(root);
        review(
            root,
            "owner",
            &second,
            "owner",
            "owner",
            mdboard_core::process::Verdict::ChangesRequired,
            &[("F1".to_owned(), "rework".to_owned())],
            1,
            true,
            Some("solo"),
        )
        .unwrap();
        let active = accepted_batch(root);
        estimate(
            root,
            "owner",
            &active,
            (1.0, 2.0, 3.0),
            (1.0, 2.0, 3.0),
            false,
            None,
            None,
            None,
        )
        .unwrap();
        for action in [Action::Roadmap, Action::Breakdown] {
            transition(root, "owner", &active, action, None, None, None, None).unwrap();
        }
        task_new(root, "owner", &active, "Task", "", &[]).unwrap();
        transition(
            root,
            "owner",
            &active,
            Action::Start,
            None,
            None,
            None,
            None,
        )
        .unwrap();
        let error = transition(
            root,
            "owner",
            &second,
            Action::RequestChanges,
            Some("rework"),
            None,
            None,
            None,
        )
        .unwrap_err();
        assert!(matches!(error, ActionError::Conflict(_)), "{error}");
        let loaded = ProcessLoaded::load(root).unwrap();
        assert_eq!(loaded.find(&second).unwrap().state, State::Handover);
    }

    #[test]
    fn completion_records_human_git_attribution() {
        let dir = board();
        let root = dir.path();
        let git = |args: &[&str]| {
            assert!(
                std::process::Command::new("git")
                    .args(args)
                    .current_dir(root)
                    .status()
                    .unwrap()
                    .success(),
                "git {args:?}"
            );
        };
        git(&["init", "-q"]);
        std::fs::write(root.join("README.md"), "attribution\n").unwrap();
        git(&["add", "README.md"]);
        git(&[
            "-c",
            "user.name=Human",
            "-c",
            "user.email=human@example.com",
            "commit",
            "-qm",
            "fix #0001 attribution",
        ]);
        let batch = accepted_batch(root);
        let mut session = Session::load(root, "owner").unwrap();
        record_code_commits(&mut session, &batch).unwrap();
        let commits = &session.loaded.find(&batch).unwrap().code_commits;
        assert!(
            commits
                .iter()
                .any(|commit| commit.subject.contains("attribution")),
            "{commits:?}"
        );
    }

    #[test]
    fn an_unreadable_repository_keeps_recorded_commits() {
        let dir = board();
        let root = dir.path();
        let batch = accepted_batch(root);
        let mut session = Session::load(root, "agent").unwrap();
        let mut card = session.loaded.find(&batch).unwrap().clone();
        card.code_commits = vec![mdboard_core::process::CodeCommit {
            hash: "a".repeat(40),
            subject: "recorded".to_owned(),
            authored_at: "2026-01-01T00:00:00Z".to_owned(),
            shared: false,
            superseded_by: None,
        }];
        session.loaded.save_card(&mut card).unwrap();
        record_code_commits(&mut session, &batch).unwrap();
        assert_eq!(session.loaded.find(&batch).unwrap().code_commits.len(), 1);
    }

    #[test]
    fn the_quality_gate_runs_on_audit_and_fix_cards() {
        let dir = board();
        let root = dir.path();
        let module = mdboard_core::audit::DiscoveredModule {
            name: "demo".into(),
            path: "demo".into(),
            ecosystem: "rust".into(),
            package: "demo".into(),
        };
        let audit = create_audit(root, "agent", &module, "owner").unwrap();
        record_quality_gate(root, "agent", &audit.id, true, &[]).unwrap();
    }

    #[test]
    fn the_override_reason_policy_is_enforced() {
        let dir = board();
        let root = dir.path();
        let id = spark(root, "agent", "Gate", "", "owner").unwrap().id;
        transition(root, "owner", &id, Action::Refine, None, None, None, None).unwrap();
        assert!(
            override_quality_gate(root, "agent", &id, "  ", Some("owner"), Some("ok")).is_err()
        );

        let mut config = std::fs::read_to_string(root.join("mdboard.toml")).unwrap();
        config = config.replace(
            "[quality_gate]\nenabled = false",
            "[quality_gate]\nenabled = false\nrequire_override_reason = false",
        );
        std::fs::write(root.join("mdboard.toml"), config).unwrap();
        override_quality_gate(root, "agent", &id, "  ", Some("owner"), Some("ok")).unwrap();
    }

    #[test]
    fn fast_track_of_a_refined_intent_is_legal_and_atomic() {
        let dir = solo_board();
        let root = dir.path();
        let id = spark(root, "agent", "Fast", "", "owner").unwrap().id;
        transition(root, "owner", &id, Action::Refine, None, None, None, None).unwrap();
        let card = fast_track(root, "owner", &id, (1000.0, 2000.0, 3000.0, 1.0, 2.0, 3.0)).unwrap();
        assert_eq!(card.kind, Kind::Batch);
        assert_eq!(card.state, State::Roadmap);
        assert!(card.estimate.is_some());
        let loaded = ProcessLoaded::load(root).unwrap();
        let events: Vec<_> = loaded
            .events
            .iter()
            .filter(|event| event.card.as_deref() == Some(id.as_str()))
            .map(|event| event.action.as_str())
            .collect();
        assert!(events.contains(&"fast-track"), "{events:?}");
        assert!(!events.contains(&"accept-idea"), "{events:?}");

        // A failed journal write must not leave the card mutated.
        let failed = solo_board();
        let root = failed.path();
        let id = spark(root, "agent", "Fast", "", "owner").unwrap().id;
        transition(root, "owner", &id, Action::Refine, None, None, None, None).unwrap();
        let events_dir = root.join(".mdboard/events");
        let mut permissions = std::fs::metadata(&events_dir).unwrap().permissions();
        std::os::unix::fs::PermissionsExt::set_mode(&mut permissions, 0o555);
        std::fs::set_permissions(&events_dir, permissions).unwrap();
        let error =
            fast_track(root, "owner", &id, (1000.0, 2000.0, 3000.0, 1.0, 2.0, 3.0)).unwrap_err();
        let mut permissions = std::fs::metadata(&events_dir).unwrap().permissions();
        std::os::unix::fs::PermissionsExt::set_mode(&mut permissions, 0o755);
        std::fs::set_permissions(&events_dir, permissions).unwrap();
        assert!(matches!(error, ActionError::Internal(_)), "{error}");
        let loaded = ProcessLoaded::load(root).unwrap();
        let card = loaded.find(&id).unwrap();
        assert_eq!(card.state, State::Refine);
        assert_eq!(card.kind, Kind::Proposal);
        assert!(card.estimate.is_none());
        assert!(!loaded.events.iter().any(
            |event| event.card.as_deref() == Some(id.as_str()) && event.action == "fast-track"
        ));
    }

    #[test]
    fn only_terminal_tasks_can_be_archived() {
        let dir = board();
        let root = dir.path();
        let batch = accepted_batch(root);
        let mut loaded = ProcessLoaded::load(root).unwrap();
        let mut ids = Vec::new();
        for state in [
            State::Pending,
            State::Working,
            State::Error,
            State::Done,
            State::Canceled,
            State::Obsolete,
        ] {
            let id = loaded.next_task_id(&batch).unwrap();
            let mut task = mdboard_core::process::ProcessCard::new_task(
                &id,
                &batch,
                "Task",
                "owner",
                "2026-01-01T00:00:00Z",
            );
            task.state = state;
            loaded.save_card(&mut task).unwrap();
            ids.push((state, id));
        }
        for (state, id) in ids {
            let result = archive_card(root, "owner", &id, None, None, None);
            match state {
                State::Done | State::Canceled | State::Obsolete => {
                    assert!(result.is_ok(), "{state} should be archivable: {result:?}");
                }
                _ => {
                    let error = result.unwrap_err();
                    assert!(
                        matches!(error, ActionError::Conflict(_)),
                        "{state}: {error}"
                    );
                }
            }
        }
    }

    #[test]
    fn a_legacy_archived_task_does_not_block_handover() {
        let dir = board();
        let root = dir.path();
        let batch = accepted_batch(root);
        estimate(
            root,
            "owner",
            &batch,
            (1000.0, 2000.0, 3000.0),
            (1.0, 2.0, 3.0),
            false,
            None,
            None,
            None,
        )
        .unwrap();
        transition(
            root,
            "owner",
            &batch,
            Action::Roadmap,
            None,
            None,
            None,
            None,
        )
        .unwrap();
        transition(
            root,
            "owner",
            &batch,
            Action::Breakdown,
            None,
            None,
            None,
            None,
        )
        .unwrap();
        let task = task_new(root, "owner", &batch, "Real task", "", &[])
            .unwrap()
            .id;
        transition(root, "owner", &batch, Action::Start, None, None, None, None).unwrap();
        transition(root, "agent", &task, Action::Work, None, None, None, None).unwrap();
        transition(
            root,
            "agent",
            &task,
            Action::Done,
            None,
            None,
            None,
            Some("0123456789abcdef0123456789abcdef01234567"),
        )
        .unwrap();

        let mut loaded = ProcessLoaded::load(root).unwrap();
        let stale_id = loaded.next_task_id(&batch).unwrap();
        let mut stale = mdboard_core::process::ProcessCard::new_task(
            &stale_id,
            &batch,
            "Legacy stale task",
            "owner",
            "2026-01-01T00:00:00Z",
        );
        stale.archived_at = Some("2026-01-01T00:00:00Z".to_owned());
        loaded.save_card(&mut stale).unwrap();

        transition(
            root,
            "agent",
            &batch,
            Action::Handover,
            None,
            None,
            None,
            None,
        )
        .unwrap();
        let loaded = ProcessLoaded::load(root).unwrap();
        assert_eq!(loaded.find(&batch).unwrap().state, State::Handover);
    }

    #[test]
    fn archived_cards_cannot_be_edited_estimated_or_retagged() {
        let dir = board();
        let root = dir.path();
        let card_path = |id: &str| {
            root.join(".mdboard/cards")
                .join(format!("{}.md", id.trim_start_matches('#')))
        };

        let draft = spark(root, "agent", "Frozen draft", "", "owner")
            .unwrap()
            .id;
        add_label(root, "agent", &draft, "needs-design", "owner asked").unwrap();
        archive_card(root, "owner", &draft, Some("stale"), None, None).unwrap();
        let before = std::fs::read(card_path(&draft)).unwrap();
        let error = edit_card(
            root,
            "owner",
            &draft,
            Some("Changed"),
            None,
            None,
            None,
            None,
        )
        .unwrap_err();
        assert!(matches!(error, ActionError::Conflict(_)));
        assert_eq!(std::fs::read(card_path(&draft)).unwrap(), before);
        assert!(record_quality_gate(root, "agent", &draft, true, &[]).is_err());
        assert_eq!(std::fs::read(card_path(&draft)).unwrap(), before);
        assert!(
            set_visibility(
                root,
                "owner",
                &draft,
                mdboard_core::process::Visibility::Private,
                None,
                None
            )
            .is_err()
        );
        assert_eq!(std::fs::read(card_path(&draft)).unwrap(), before);
        let error = add_label(root, "agent", &draft, "extra-label", "try").unwrap_err();
        assert!(matches!(error, ActionError::Conflict(_)));
        assert_eq!(std::fs::read(card_path(&draft)).unwrap(), before);
        let error = remove_label(root, "agent", &draft, "needs-design", "try").unwrap_err();
        assert!(matches!(error, ActionError::Conflict(_)));
        assert_eq!(std::fs::read(card_path(&draft)).unwrap(), before);

        let batch = accepted_batch(root);
        archive_card(root, "owner", &batch, Some("stale"), None, None).unwrap();
        let before = std::fs::read(card_path(&batch)).unwrap();
        let error = estimate(
            root,
            "owner",
            &batch,
            (1000.0, 2000.0, 3000.0),
            (1.0, 2.0, 3.0),
            false,
            None,
            None,
            None,
        )
        .unwrap_err();
        assert!(matches!(error, ActionError::Conflict(_)));
        assert_eq!(std::fs::read(card_path(&batch)).unwrap(), before);

        // Voting is frozen too: a pitched card archived before its vote cannot
        // open, veto, resolve or close a vote.
        let pitched = spark(root, "agent", "Pitched", "", "owner").unwrap().id;
        for action in [Action::Refine, Action::Pitch] {
            transition(root, "owner", &pitched, action, None, None, None, None).unwrap();
        }
        archive_card(root, "owner", &pitched, Some("stale"), None, None).unwrap();
        let conflict = |result: Result<()>| {
            assert!(
                matches!(result, Err(ActionError::Conflict(_))),
                "{result:?}"
            );
        };
        conflict(open_vote(root, "owner", &pitched, None, None).map(|_| ()));
        conflict(veto_vote(root, "owner", &pitched, "no", None, None).map(|_| ()));
        conflict(resolve_vote(root, "owner", &pitched, None, None, None).map(|_| ()));
        conflict(close_vote_unresolved(root, "owner", &pitched, "no", None, None).map(|_| ()));

        // The remaining record writers refuse archived batches.
        let archived_batch = accepted_batch(root);
        archive_card(root, "owner", &archived_batch, Some("stale"), None, None).unwrap();
        conflict(set_no_code_reason(root, "agent", &archived_batch, "no code").map(|_| ()));
        conflict(
            supersede_commit(
                root,
                "agent",
                &archived_batch,
                "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
                "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb",
            )
            .map(|_| ()),
        );

        // Backfill skips archived completed batches entirely.
        let mut loaded = ProcessLoaded::load(root).unwrap();
        let done_id = loaded.next_idea_or_batch_id().unwrap();
        let mut done = mdboard_core::process::ProcessCard::new_idea(
            &done_id,
            "Archived done",
            "owner",
            "2026-01-01T00:00:00Z",
        );
        done.kind = Kind::Batch;
        done.state = State::Completed;
        done.set_estimate(mdboard_core::process::Estimate::from_parts(
            (1.0, 2.0, 3.0),
            (1.0, 2.0, 3.0),
        ));
        done.report = Some(".mdboard/reports/R0001.md".to_owned());
        done.archived_at = Some("2026-01-01T00:00:00Z".to_owned());
        loaded.save_card(&mut done).unwrap();
        let changed = backfill_code_commits(root, "agent").unwrap();
        assert!(!changed.contains(&done_id), "{changed:?}");

        // A follow-up cannot be linked into an archived completed card.
        let done_bytes = std::fs::read(card_path(&done_id)).unwrap();
        let cards_before = std::fs::read_dir(root.join(".mdboard/cards"))
            .unwrap()
            .flatten()
            .count();
        let error = create_follow_up(root, "agent", &done_id, "T", "B", "try").unwrap_err();
        assert!(matches!(error, ActionError::Conflict(_)));
        assert_eq!(std::fs::read(card_path(&done_id)).unwrap(), done_bytes);
        assert_eq!(
            std::fs::read_dir(root.join(".mdboard/cards"))
                .unwrap()
                .flatten()
                .count(),
            cards_before,
            "a follow-up card was created for an archived card"
        );
    }

    #[test]
    fn a_batch_with_committed_roadmap_work_cannot_be_archived() {
        let dir = board();
        let root = dir.path();
        let id = accepted_batch(root);
        estimate(
            root,
            "owner",
            &id,
            (1000.0, 2000.0, 3000.0),
            (1.0, 2.0, 3.0),
            false,
            None,
            None,
            None,
        )
        .unwrap();
        transition(root, "owner", &id, Action::Roadmap, None, None, None, None).unwrap();
        transition(
            root,
            "owner",
            &id,
            Action::Block,
            Some("waiting"),
            None,
            None,
            None,
        )
        .unwrap();
        let error = archive_card(root, "owner", &id, None, None, None).unwrap_err();
        assert!(matches!(error, ActionError::Conflict(_)));
        let loaded = ProcessLoaded::load(root).unwrap();
        assert!(loaded.find(&id).unwrap().archived_at.is_none());
    }

    fn started_audit(root: &std::path::Path) -> String {
        let module = mdboard_core::audit::DiscoveredModule {
            name: "demo".into(),
            path: "demo".into(),
            ecosystem: "rust".into(),
            package: "demo".into(),
        };
        let audit = create_audit(root, "agent", &module, "owner").unwrap();
        record_prompt_read(root, "agent", &audit.id).unwrap();
        for action in [
            Action::AcceptIdea,
            Action::Roadmap,
            Action::Breakdown,
            Action::Start,
        ] {
            transition(root, "owner", &audit.id, action, None, None, None, None).unwrap();
        }
        audit.id
    }

    #[test]
    fn a_fix_body_without_a_finding_marker_is_rejected() {
        let dir = board();
        let root = dir.path();
        let audit = started_audit(root);
        let error = create_fix(
            root,
            "agent",
            &audit,
            "Unkeyed finding",
            "## Finding\n\nno marker here\n",
        )
        .unwrap_err();
        assert!(matches!(error, ActionError::BadRequest(_)));
        let loaded = ProcessLoaded::load(root).unwrap();
        assert!(!loaded.cards.iter().any(|card| card.kind == Kind::Fix));
    }

    #[test]
    fn a_placeholder_finding_key_is_rejected() {
        let dir = board();
        let root = dir.path();
        let audit = started_audit(root);
        let error = create_fix(
            root,
            "agent",
            &audit,
            "Id-less finding",
            "## Finding\n\nFinding: unknown\n",
        )
        .unwrap_err();
        assert!(matches!(error, ActionError::BadRequest(_)));
        let loaded = ProcessLoaded::load(root).unwrap();
        assert!(!loaded.cards.iter().any(|card| card.kind == Kind::Fix));
    }

    #[test]
    fn distinct_findings_create_distinct_cards() {
        let dir = board();
        let root = dir.path();
        let audit = started_audit(root);
        let first = create_fix(
            root,
            "agent",
            &audit,
            "First finding",
            "## Finding\n\nFinding: demo-001\n",
        )
        .unwrap();
        let second = create_fix(
            root,
            "agent",
            &audit,
            "Second finding",
            "## Finding\n\nFinding: demo-002\n",
        )
        .unwrap();
        assert_ne!(first.id, second.id);
        let loaded = ProcessLoaded::load(root).unwrap();
        assert_eq!(
            loaded
                .cards
                .iter()
                .filter(|card| card.kind == Kind::Fix && card.depends_on == vec![audit.clone()])
                .count(),
            2
        );
    }
}

/// Create one prepared `audit` card for a discovered module.
pub fn create_audit(
    root: &Path,
    actor: &str,
    module: &mdboard_core::audit::DiscoveredModule,
    initiator: &str,
) -> Result<ProcessCard> {
    let mut session = Session::load(root, actor)?;
    create_audit_in(&mut session, module, initiator)
}

/// Create an audit card in an already-loaded session.
pub fn create_audit_in(
    session: &mut Session,
    module: &mdboard_core::audit::DiscoveredModule,
    initiator: &str,
) -> Result<ProcessCard> {
    let actor = session.actor.clone();
    if !session.is_agent() {
        return Err(ActionError::Forbidden(
            "only the agent creates audit cards".to_owned(),
        ));
    }
    let title = format!("Audit: {} Engineering audit", module.name);
    if session.loaded.cards.iter().any(|card| {
        card.kind == Kind::Audit
            && card.title == title
            && card.archived_at.is_none()
            && !card.state.is_terminal()
    }) {
        return Err(ActionError::Conflict(format!(
            "audit already active for {}",
            module.name
        )));
    }
    let id = session.loaded.next_idea_or_batch_id()?;
    let body = format!(
        "## Audit\n\nModule: {}\nPath: {}\nEcosystem: {}\nPackage: {}\nTemplate: 1.0.0\n\nBefore executing this audit, run `mdboard audit prompt {}` and follow the returned prompt. Do not audit from memory or from this summary.\n\n## Scope\n\nAudit only `{}` and its descendants. Do not modify source code, tests, manifests or configuration. The audit may create only report/finding attachments, fix cards and this card's summary.\n",
        module.name, module.path, module.ecosystem, module.package, id, module.path
    );
    let mut card = ProcessCard::new_idea(&id, title, initiator, now());
    card.kind = Kind::Audit;
    card.body = body;
    card.creator = actor.to_owned();
    card.set_estimate(mdboard_core::process::Estimate::from_parts(
        (10_000.0, 20_000.0, 40_000.0),
        (4.0, 8.0, 16.0),
    ));
    card.state = State::Pitch;
    card.ensure_automatic_labels();
    card.validate()?;
    session.loaded.create_card(card.clone())?;
    let event = Event {
        id: session.loaded.next_event_id("new-audit", Some(&id)),
        at: now(),
        action: "new-audit".to_owned(),
        card: Some(id.clone()),
        from: None,
        to: Some(State::Pitch),
        actor: actor.to_owned(),
        executor: "mdboard".to_owned(),
        authorised_by: None,
        authorization: None,
        reason: Some("agent-refined audit preparation".to_owned()),
        commit: None,
        metadata: Default::default(),
    };
    session.loaded.write_event(&event)?;
    Ok(card)
}

/// Record that the agent read the built-in audit prompt.
pub fn record_prompt_read(root: &Path, actor: &str, id: &str) -> Result<()> {
    let mut session = Session::load(root, actor)?;
    if !session.is_agent() {
        return Err(ActionError::Forbidden(
            "only the agent executes an audit".to_owned(),
        ));
    }
    let card = session.require(id)?.clone();
    if card.kind != Kind::Audit {
        return Err(ActionError::Conflict(
            "prompt-read applies only to audit cards".to_owned(),
        ));
    }
    let event = Event {
        id: session.loaded.next_event_id("audit-prompt-read", Some(id)),
        at: now(),
        action: "audit-prompt-read".to_owned(),
        card: Some(id.to_owned()),
        from: Some(card.state),
        to: Some(card.state),
        actor: actor.to_owned(),
        executor: actor.to_owned(),
        authorised_by: None,
        authorization: None,
        reason: None,
        commit: None,
        metadata: Default::default(),
    };
    session.loaded.write_event(&event)?;
    Ok(())
}

/// Whether an audit card has a recorded prompt read for its current preparation.
pub fn audit_prompt_was_read(root: &Path, id: &str) -> Result<bool> {
    let loaded = ProcessLoaded::load(root)?;
    Ok(loaded
        .events
        .iter()
        .any(|event| event.card.as_deref() == Some(id) && event.action == "audit-prompt-read"))
}

/// Create one `fix` card for an audit finding, enforcing the configured cap.
pub fn create_fix(
    root: &Path,
    actor: &str,
    audit_id: &str,
    title: &str,
    body: &str,
) -> Result<ProcessCard> {
    let mut session = Session::load(root, actor)?;
    create_fix_in(&mut session, audit_id, title, body)
}

/// Create a fix card from an audit in an already-loaded session.
pub fn create_fix_in(
    session: &mut Session,
    audit_id: &str,
    title: &str,
    body: &str,
) -> Result<ProcessCard> {
    let actor = session.actor.clone();
    if !session.is_agent() {
        return Err(ActionError::Forbidden(
            "only the agent creates fix cards".to_owned(),
        ));
    }
    let audit = session.require(audit_id)?.clone();
    if audit.kind != Kind::Audit {
        return Err(ActionError::Conflict(
            "fix cards require an audit card".to_owned(),
        ));
    }
    let prompt_read = session.loaded.events.iter().any(|event| {
        event.action == "audit-prompt-read"
            && event.card.as_deref() == Some(audit_id)
            && event.executor == actor
    });
    if !prompt_read {
        return Err(ActionError::Conflict(
            "run the audit prompt before creating fix cards".to_owned(),
        ));
    }
    // The idempotency key is the finding id. It must be explicit: an absent or
    // placeholder key would collapse distinct findings onto one card, and an
    // unkeyed body would duplicate on every re-run.
    let finding = body
        .lines()
        .find_map(|line| line.strip_prefix("Finding: "))
        .map(str::trim)
        .filter(|finding| !finding.is_empty() && !finding.eq_ignore_ascii_case("unknown"))
        .ok_or_else(|| {
            ActionError::BadRequest(
                "a fix body needs an explicit non-placeholder `Finding: <id>` line".to_owned(),
            )
        })?;
    // Re-running the audit flow must not duplicate a fix for the same finding.
    if let Some(existing) = session.loaded.cards.iter().find(|card| {
        card.kind == Kind::Fix
            && card.depends_on.iter().any(|id| id == audit_id)
            && card
                .body
                .lines()
                .any(|line| line.trim() == format!("Finding: {finding}"))
    }) {
        return Ok(existing.clone());
    }
    let existing = session
        .loaded
        .cards
        .iter()
        .filter(|card| card.kind == Kind::Fix && card.depends_on.iter().any(|id| id == audit_id))
        .count();
    let cap = session.loaded.auto_audit.fix_card_cap;
    if existing >= cap {
        return Err(ActionError::Conflict(format!(
            "fix-card cap reached for {audit_id}: {existing}/{cap}"
        )));
    }
    let module = audit
        .body
        .lines()
        .find_map(|line| line.strip_prefix("Module: ").map(str::trim))
        .unwrap_or("module");
    let id = session.loaded.next_idea_or_batch_id()?;
    let full_title = format!("Fix: {module} {title}");
    let mut card = ProcessCard::new_idea(&id, full_title, &audit.initiator, now());
    card.kind = Kind::Fix;
    card.state = State::Refine;
    card.depends_on = vec![audit_id.to_owned()];
    card.visibility = audit.visibility;
    card.body = body.trim().to_owned();
    card.creator = actor.to_owned();
    card.ensure_automatic_labels();
    card.validate()?;
    session.loaded.create_card(card.clone())?;
    let event = Event {
        id: session.loaded.next_event_id("new-fix", Some(&card.id)),
        at: now(),
        action: "new-fix".to_owned(),
        card: Some(card.id.clone()),
        from: None,
        to: Some(card.state),
        actor: actor.to_owned(),
        executor: "mdboard".to_owned(),
        authorised_by: None,
        authorization: None,
        reason: Some(format!("finding from {audit_id}")),
        commit: None,
        metadata: Default::default(),
    };
    session.loaded.write_event(&event)?;
    Ok(card)
}

fn record_code_commits(session: &mut Session, batch: &str) -> Result<()> {
    use std::collections::BTreeMap;
    let readable = std::process::Command::new("git")
        .args([
            "-C",
            session.loaded.root.to_string_lossy().as_ref(),
            "rev-parse",
            "--git-dir",
        ])
        .output()
        .is_ok_and(|output| output.status.success());
    if !readable {
        // Keep the recorded attribution instead of wiping it on a transient or
        // unreadable repository.
        return Ok(());
    }
    let previous_supersession: BTreeMap<String, Option<String>> = session
        .loaded
        .find(batch)
        .map(|card| {
            card.code_commits
                .iter()
                .map(|commit| (commit.hash.clone(), commit.superseded_by.clone()))
                .collect()
        })
        .unwrap_or_default();
    let mut commits: BTreeMap<String, mdboard_core::process::CodeCommit> = BTreeMap::new();
    let root = session.loaded.root.clone();
    let tasks = session
        .loaded
        .cards
        .iter()
        .filter(|card| card.parent.as_deref() == Some(batch))
        .map(|card| card.id.clone())
        .collect::<Vec<_>>();
    for task in tasks {
        for event in
            session.loaded.events.iter().filter(|event| {
                event.action == "done" && event.card.as_deref() == Some(task.as_str())
            })
        {
            let Some(hash) = event.commit.as_deref() else {
                continue;
            };
            if !valid_commit_object(hash) {
                continue;
            }
            if let Ok(output) = std::process::Command::new("git")
                .args([
                    "-C",
                    root.to_string_lossy().as_ref(),
                    "show",
                    "-s",
                    "--format=%s%x1f%aI%x1f%ae",
                    hash,
                ])
                .output()
                && output.status.success()
            {
                let text = String::from_utf8_lossy(&output.stdout);
                let mut parts = text.trim().split('\x1f');
                let subject = parts.next().unwrap_or_default().to_owned();
                let authored_at = parts.next().unwrap_or_default().to_owned();
                let email = parts.next().unwrap_or_default();
                if email == "no-reply@mdboard.io" {
                    continue;
                }
                commits.insert(
                    hash.to_owned(),
                    mdboard_core::process::CodeCommit {
                        hash: hash.to_owned(),
                        subject,
                        authored_at,
                        shared: false,
                        superseded_by: previous_supersession.get(hash).cloned().flatten(),
                    },
                );
            }
        }
    }
    if let Ok(output) = std::process::Command::new("git")
        .args([
            "-C",
            root.to_string_lossy().as_ref(),
            "log",
            "--all",
            "--format=%H%x1f%s%x1f%aI%x1f%ae",
        ])
        .arg(format!("--grep={batch}"))
        .output()
        && output.status.success()
    {
        for line in String::from_utf8_lossy(&output.stdout).lines() {
            let mut parts = line.split('\x1f');
            let Some(hash) = parts.next() else { continue };
            let subject = parts.next().unwrap_or_default().to_owned();
            let authored_at = parts.next().unwrap_or_default().to_owned();
            let email = parts.next().unwrap_or_default();
            if email == "no-reply@mdboard.io" || hash.is_empty() {
                continue;
            }
            if generated_only(&root, hash) {
                continue;
            }
            commits
                .entry(hash.to_owned())
                .or_insert(mdboard_core::process::CodeCommit {
                    hash: hash.to_owned(),
                    subject,
                    authored_at,
                    shared: false,
                    superseded_by: previous_supersession.get(hash).cloned().flatten(),
                });
        }
    }
    if let Some(mut card) = session.loaded.find(batch).cloned() {
        let hashes = commits
            .keys()
            .cloned()
            .collect::<std::collections::BTreeSet<_>>();
        for other in &mut session.loaded.cards {
            if other.id != batch
                && other
                    .code_commits
                    .iter()
                    .any(|commit| hashes.contains(&commit.hash))
            {
                for commit in &mut commits.values_mut() {
                    if other
                        .code_commits
                        .iter()
                        .any(|other| other.hash == commit.hash)
                    {
                        commit.shared = true;
                    }
                }
            }
        }
        card.code_commits = commits.into_values().collect();
        session.loaded.save_card(&mut card)?;
    }
    Ok(())
}

fn generated_only(root: &Path, hash: &str) -> bool {
    if !valid_commit_object(hash) {
        return false;
    }
    let Ok(output) = std::process::Command::new("git")
        .args([
            "-C",
            root.to_string_lossy().as_ref(),
            "show",
            "--name-only",
            "--format=",
            hash,
        ])
        .output()
    else {
        return true;
    };
    if !output.status.success() {
        return true;
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let paths = text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>();
    !paths.is_empty()
        && paths
            .iter()
            .all(|path| path.starts_with(".mdboard/") || matches!(*path, "BOARD.md" | "ROADMAP.md"))
}

/// Record an explicit reason why a reviewed card has no code commits.
pub fn set_no_code_reason(root: &Path, actor: &str, id: &str, reason: &str) -> Result<ProcessCard> {
    let mut session = Session::load(root, actor)?;
    require_owner_or_agent(&session)?;
    let mut card = session.require(id)?.clone();
    require_mutable(&card)?;
    if !card.kind.is_batch_like() {
        return Err(ActionError::Conflict(
            "no-code reason applies to batch-like cards".to_owned(),
        ));
    }
    if reason.trim().is_empty() {
        return Err(ActionError::BadRequest(
            "no-code reason must not be empty".to_owned(),
        ));
    }
    card.no_code_reason = Some(reason.trim().to_owned());
    card.updated_at = now();
    let event = Event {
        id: session.loaded.next_event_id("no-code", Some(id)),
        at: now(),
        action: "no-code".to_owned(),
        card: Some(id.to_owned()),
        from: Some(card.state),
        to: Some(card.state),
        actor: actor.to_owned(),
        executor: actor.to_owned(),
        authorised_by: None,
        authorization: None,
        reason: Some(reason.trim().to_owned()),
        commit: None,
        metadata: Default::default(),
    };
    session.loaded.write_event(&event)?;
    session.loaded.save_card(&mut card)?;
    Ok(card)
}

/// Rebuild code-commit projections for completed cards with unambiguous evidence.
const QUESTIONNAIRE_FILE: &str = "refinement-questionnaire.md";

fn questionnaire_attachment(session: &Session, card_id: &str) -> Result<std::path::PathBuf> {
    let directory = session.loaded.attachments_dir(card_id)?;
    std::fs::create_dir_all(&directory)?;
    Ok(directory.join(QUESTIONNAIRE_FILE))
}

fn append_questionnaire(session: &Session, card_id: &str, text: &str) -> Result<()> {
    let path = questionnaire_attachment(session, card_id)?;
    let existing = std::fs::read_to_string(&path).unwrap_or_default();
    mdboard_driver::process::write_contained_text(
        &session.loaded.root,
        &path,
        &format!("{existing}{text}"),
    )?;
    Ok(())
}

fn count_questions(text: &str) -> u32 {
    text.lines()
        .filter(|line| line.trim_start().starts_with("### "))
        .count() as u32
}

/// Enable questionnaire enforcement from now on, recorded in the journal.
pub fn enable_questionnaires(root: &Path, actor: &str) -> Result<()> {
    let mut session = Session::load(root, actor)?;
    if !session.is_agent() && !session.is_owner() {
        return Err(ActionError::Forbidden(
            "only the agent or the owner enables questionnaires".to_owned(),
        ));
    }
    // Enabling again would move the grandfathering boundary and exempt every
    // card refined since the first activation; the policy is set once.
    if session
        .loaded
        .events
        .iter()
        .any(|event| event.action == "refinement-policy-enabled")
    {
        return Err(ActionError::Conflict(
            "questionnaire enforcement is already enabled".to_owned(),
        ));
    }
    let event = Event {
        id: session
            .loaded
            .next_event_id("refinement-policy-enabled", None),
        at: now(),
        action: "refinement-policy-enabled".to_owned(),
        card: None,
        from: None,
        to: None,
        actor: actor.to_owned(),
        executor: actor.to_owned(),
        authorised_by: None,
        authorization: None,
        reason: None,
        commit: None,
        metadata: std::collections::BTreeMap::from([(
            "minimum_questions".to_owned(),
            session
                .loaded
                .policy
                .refinement
                .minimum_questions
                .to_string(),
        )]),
    };
    session.loaded.write_event(&event)?;
    Ok(())
}

/// Start the questionnaire for the card's current refinement cycle.
pub fn questionnaire_start(root: &Path, actor: &str, card_id: &str) -> Result<std::path::PathBuf> {
    let mut session = Session::load(root, actor)?;
    require_contributor_or_agent(&session)?;
    let card = session.require(card_id)?.clone();
    if !card.kind.is_intent() || card.state != State::Refine {
        return Err(ActionError::Conflict(
            "questionnaires apply to intent cards in refine".to_owned(),
        ));
    }
    if session.loaded.questionnaire_started(card_id) {
        return Err(ActionError::Conflict(format!(
            "card `{card_id}` already has a questionnaire for this cycle"
        )));
    }
    let cycle = session.loaded.refine_cycle(card_id);
    let path = questionnaire_attachment(&session, card_id)?;
    if path.exists() {
        append_questionnaire(&session, card_id, &format!("\n\n## Cycle {cycle}\n"))?;
    } else {
        append_questionnaire(
            &session,
            card_id,
            &format!("# Refinement questionnaire for {card_id}\n\n## Cycle {cycle}\n"),
        )?;
    }
    let event = Event {
        id: session
            .loaded
            .next_event_id("refinement-questionnaire-started", Some(card_id)),
        at: now(),
        action: "refinement-questionnaire-started".to_owned(),
        card: Some(card_id.to_owned()),
        from: Some(card.state),
        to: Some(card.state),
        actor: actor.to_owned(),
        executor: actor.to_owned(),
        authorised_by: None,
        authorization: None,
        reason: None,
        commit: None,
        metadata: std::collections::BTreeMap::from([("cycle".to_owned(), cycle.to_string())]),
    };
    session.loaded.write_event(&event)?;
    Ok(path)
}

/// Append one answered round and return the accumulated question count.
pub fn questionnaire_round(root: &Path, actor: &str, card_id: &str, content: &str) -> Result<u32> {
    let mut session = Session::load(root, actor)?;
    require_contributor_or_agent(&session)?;
    let card = session.require(card_id)?.clone();
    if !card.kind.is_intent() || card.state != State::Refine {
        return Err(ActionError::Conflict(
            "questionnaires apply to intent cards in refine".to_owned(),
        ));
    }
    if !session.loaded.questionnaire_started(card_id) {
        return Err(ActionError::Conflict(
            "start the questionnaire before recording a round".to_owned(),
        ));
    }
    if count_questions(content) == 0 {
        return Err(ActionError::BadRequest(
            "a round needs at least one `### Q...` question".to_owned(),
        ));
    }
    // Require alternatives and a recommendation in every question block.
    let blocks = content
        .split("\n### ")
        .map(|block| block.trim())
        .filter(|block| !block.is_empty())
        .collect::<Vec<_>>();
    for (index, block) in blocks.iter().enumerate() {
        let is_question = index > 0 || block.starts_with("### ") || block.starts_with("Q");
        if is_question && (!block.contains("Alternatives:") || !block.contains("Recommendation:")) {
            return Err(ActionError::BadRequest(
                "every question needs `Alternatives:` and `Recommendation:`".to_owned(),
            ));
        }
    }
    let cycle = session.loaded.refine_cycle(card_id);
    let previous = session.loaded.questionnaire_questions(card_id);
    append_questionnaire(&session, card_id, &format!("\n## Round\n\n{content}\n"))?;
    let total = previous + count_questions(content);
    let event = Event {
        id: session
            .loaded
            .next_event_id("refinement-questionnaire-round", Some(card_id)),
        at: now(),
        action: "refinement-questionnaire-round".to_owned(),
        card: Some(card_id.to_owned()),
        from: Some(card.state),
        to: Some(card.state),
        actor: actor.to_owned(),
        executor: actor.to_owned(),
        authorised_by: None,
        authorization: None,
        reason: None,
        commit: None,
        metadata: std::collections::BTreeMap::from([
            ("cycle".to_owned(), cycle.to_string()),
            ("questions".to_owned(), total.to_string()),
        ]),
    };
    session.loaded.write_event(&event)?;
    Ok(total)
}

/// Record the agent's decision to ask fewer than the configured target.
pub fn questionnaire_reduce(
    root: &Path,
    actor: &str,
    card_id: &str,
    questions: u32,
    reason: &str,
) -> Result<()> {
    let mut session = Session::load(root, actor)?;
    if !session.is_agent() {
        return Err(ActionError::Forbidden(
            "only the agent records a reduced questionnaire".to_owned(),
        ));
    }
    let card = session.require(card_id)?.clone();
    if card.kind.is_intent() && card.state != State::Refine {
        return Err(ActionError::Conflict(
            "questionnaires apply to intent cards in refine".to_owned(),
        ));
    }
    if !session.loaded.questionnaire_started(card_id) {
        return Err(ActionError::Conflict(
            "start the questionnaire before reducing it".to_owned(),
        ));
    }
    if questions == 0 || reason.trim().is_empty() {
        return Err(ActionError::BadRequest(
            "a reduction needs a positive count and a reason".to_owned(),
        ));
    }
    let cycle = session.loaded.refine_cycle(card_id);
    let event = Event {
        id: session
            .loaded
            .next_event_id("refinement-questionnaire-reduced", Some(card_id)),
        at: now(),
        action: "refinement-questionnaire-reduced".to_owned(),
        card: Some(card_id.to_owned()),
        from: Some(card.state),
        to: Some(card.state),
        actor: actor.to_owned(),
        executor: actor.to_owned(),
        authorised_by: None,
        authorization: None,
        reason: Some(reason.to_owned()),
        commit: None,
        metadata: std::collections::BTreeMap::from([
            ("cycle".to_owned(), cycle.to_string()),
            ("questions".to_owned(), questions.to_string()),
        ]),
    };
    session.loaded.write_event(&event)?;
    Ok(())
}

/// Record the human and agent agreement that closes the questionnaire.
#[allow(clippy::too_many_arguments)]
pub fn questionnaire_agree(
    root: &Path,
    actor: &str,
    card_id: &str,
    human_statement: &str,
    classification: &str,
    rationale: &str,
    accept_reduction: bool,
    authorised_by: Option<&str>,
    authorization: Option<&str>,
) -> Result<()> {
    let mut session = Session::load(root, actor)?;
    let card = session.require(card_id)?.clone();
    require_mutable(&card)?;
    if !card.kind.is_intent() || card.state != State::Refine {
        return Err(ActionError::Conflict(
            "questionnaires apply to intent cards in refine".to_owned(),
        ));
    }
    if !session.loaded.questionnaire_started(card_id) {
        return Err(ActionError::Conflict(
            "start the questionnaire before agreeing it".to_owned(),
        ));
    }
    if session.loaded.questionnaire_agreed(card_id) {
        return Err(ActionError::Conflict(format!(
            "card `{card_id}` questionnaire is already agreed"
        )));
    }
    if human_statement.trim().is_empty() {
        return Err(ActionError::BadRequest(
            "the human agreement statement is required".to_owned(),
        ));
    }
    if !mdboard_core::process::is_classification_label(classification) {
        return Err(ActionError::BadRequest(format!(
            "`{classification}` is not one of {}",
            mdboard_core::process::CLASSIFICATION_LABELS.join(", ")
        )));
    }
    if rationale.trim().is_empty() {
        return Err(ActionError::BadRequest(
            "a classification rationale is required".to_owned(),
        ));
    }
    let authorised_by = if session.is_agent() {
        let authorised_by = authorised_by.ok_or_else(|| {
            ActionError::Forbidden("the human agreement needs an authoriser".to_owned())
        })?;
        authorized_human(&session, authorised_by, authorization, true)?;
        Some(authorised_by.to_owned())
    } else {
        if !session.is_owner() {
            return Err(ActionError::Forbidden(
                "only the owner or the agent records the agreement".to_owned(),
            ));
        }
        None
    };
    let questions = session.loaded.questionnaire_questions(card_id);
    let reduced = session.loaded.questionnaire_reduced_to(card_id);
    if questions < session.loaded.policy.refinement.minimum_questions {
        let Some(reduced) = reduced else {
            return Err(ActionError::Conflict(format!(
                "the questionnaire has {questions} of at least {} questions and no recorded reduction",
                session.loaded.policy.refinement.minimum_questions
            )));
        };
        if !accept_reduction {
            return Err(ActionError::Conflict(format!(
                "the questionnaire was reduced to {reduced} questions; the human must accept the reduction explicitly"
            )));
        }
    }
    let previous = card.classification().map(str::to_owned);
    let mut updated = card.clone();
    updated
        .labels
        .retain(|label| !mdboard_core::process::is_classification_label(label));
    updated.labels.push(classification.to_owned());
    updated.labels.sort();
    session.loaded.save_card(&mut updated)?;
    append_questionnaire(
        &session,
        card_id,
        &format!(
            "\n## Agreement\n\n- Human: {human_statement}\n- Agent: questionnaire complete with {questions} question(s).\n"
        ),
    )?;
    let cycle = session.loaded.refine_cycle(card_id);
    let event = Event {
        id: session
            .loaded
            .next_event_id("refinement-questionnaire-agreed", Some(card_id)),
        at: now(),
        action: "refinement-questionnaire-agreed".to_owned(),
        card: Some(card_id.to_owned()),
        from: Some(card.state),
        to: Some(card.state),
        actor: actor.to_owned(),
        executor: actor.to_owned(),
        authorised_by,
        authorization: authorization.map(str::to_owned),
        reason: Some(human_statement.to_owned()),
        commit: None,
        metadata: std::collections::BTreeMap::from([
            ("cycle".to_owned(), cycle.to_string()),
            ("questions".to_owned(), questions.to_string()),
            ("agent_agreed".to_owned(), "true".to_owned()),
            ("classification".to_owned(), classification.to_owned()),
            ("rationale".to_owned(), rationale.trim().to_owned()),
            (
                "previous_classification".to_owned(),
                previous.unwrap_or_default(),
            ),
            (
                "reduction_accepted".to_owned(),
                accept_reduction.to_string(),
            ),
        ]),
    };
    session.loaded.write_event(&event)?;
    Ok(())
}

/// Split a card that is too large into a follow-up, keeping both links.
pub fn split_card(
    root: &Path,
    actor: &str,
    card_id: &str,
    title: &str,
    body: &str,
    reason: &str,
) -> Result<ProcessCard> {
    let mut session = Session::load(root, actor)?;
    require_contributor_or_agent(&session)?;
    let original = session.require(card_id)?.clone();
    require_mutable(&original)?;
    if !original.kind.is_intent() || original.state != State::Refine {
        return Err(ActionError::Conflict(
            "splits apply to intent cards in refine".to_owned(),
        ));
    }
    if title.trim().is_empty() || body.trim().is_empty() {
        return Err(ActionError::BadRequest(
            "a split needs a title and a body".to_owned(),
        ));
    }
    let id = session.loaded.next_idea_or_batch_id()?;
    let mut card = ProcessCard::new_intent(
        original.kind,
        id,
        title.trim(),
        original.initiator.clone(),
        now(),
    );
    card.state = State::Refine;
    card.body = body.trim().to_owned();
    card.creator = actor.to_owned();
    card.visibility = original.visibility;
    card.follows = Some(original.id.clone());
    card.ensure_automatic_labels();
    card.validate()?;
    let original_path = session.loaded.card_paths().get(&original.id).cloned();
    let original_bytes = original_path
        .as_ref()
        .and_then(|path| std::fs::read(path).ok());
    session.loaded.create_card(card.clone())?;
    let refine_event = match write_refine_entry(&mut session, &card.id) {
        Ok(event) => event,
        Err(error) => {
            if let Some(path) = session.loaded.card_paths().get(&card.id) {
                let _ = std::fs::remove_file(path);
            }
            if let (Some(path), Some(bytes)) = (&original_path, &original_bytes) {
                let _ = std::fs::write(path, bytes);
            }
            return Err(ActionError::Internal(error.to_string()));
        }
    };
    let mut updated = original;
    updated.followed_by.push(card.id.clone());
    if let Err(error) = session.loaded.save_card(&mut updated) {
        if let Some(path) = session.loaded.card_paths().get(&card.id) {
            let _ = std::fs::remove_file(path);
        }
        let event_path = session
            .loaded
            .process_root()
            .join("events")
            .join(format!("{}.md", refine_event.id));
        let _ = std::fs::remove_file(event_path);
        if let (Some(path), Some(bytes)) = (&original_path, &original_bytes) {
            let _ = std::fs::write(path, bytes);
        }
        return Err(ActionError::Internal(error.to_string()));
    }
    for (event_card, metadata) in [
        (&updated.id, ("follow_up".to_owned(), card.id.clone())),
        (&card.id, ("follows".to_owned(), updated.id.clone())),
    ] {
        let event = Event {
            id: session
                .loaded
                .next_event_id("split-created", Some(event_card)),
            at: now(),
            action: "split-created".to_owned(),
            card: Some(event_card.clone()),
            from: Some(State::Refine),
            to: Some(State::Refine),
            actor: actor.to_owned(),
            executor: actor.to_owned(),
            authorised_by: None,
            authorization: None,
            reason: Some(reason.to_owned()),
            commit: None,
            metadata: std::collections::BTreeMap::from([metadata]),
        };
        session.loaded.write_event(&event)?;
    }
    Ok(card)
}

/// Add a manual label to a card on a human instruction.
pub fn add_label(
    root: &Path,
    actor: &str,
    card_id: &str,
    label: &str,
    instruction: &str,
) -> Result<ProcessCard> {
    let mut session = Session::load(root, actor)?;
    require_contributor_or_agent(&session)?;
    if !mdboard_core::process::valid_label(label) {
        return Err(ActionError::BadRequest(format!(
            "`{label}` is not a valid label slug"
        )));
    }
    if mdboard_core::process::reserved_label(label) {
        return Err(ActionError::Conflict(format!(
            "`{label}` is reserved and applied automatically"
        )));
    }
    if mdboard_core::process::is_classification_label(label) {
        return Err(ActionError::Conflict(format!(
            "`{label}` is a classification assigned at questionnaire agreement"
        )));
    }
    let mut card = session.require(card_id)?.clone();
    require_mutable(&card)?;
    if card.labels.iter().any(|existing| existing == label) {
        return Err(ActionError::Conflict(format!(
            "card `{card_id}` already has label `{label}`"
        )));
    }
    card.labels.push(label.to_owned());
    card.labels.sort();
    session.loaded.save_card(&mut card)?;
    let event = Event {
        id: session.loaded.next_event_id("label-added", Some(card_id)),
        at: now(),
        action: "label-added".to_owned(),
        card: Some(card_id.to_owned()),
        from: Some(card.state),
        to: Some(card.state),
        actor: actor.to_owned(),
        executor: actor.to_owned(),
        authorised_by: None,
        authorization: None,
        reason: Some(instruction.to_owned()),
        commit: None,
        metadata: std::collections::BTreeMap::from([
            ("label".to_owned(), label.to_owned()),
            ("source".to_owned(), "manual".to_owned()),
        ]),
    };
    session.loaded.write_event(&event)?;
    Ok(card)
}

/// Remove a manual label from a card on a human instruction.
pub fn remove_label(
    root: &Path,
    actor: &str,
    card_id: &str,
    label: &str,
    instruction: &str,
) -> Result<ProcessCard> {
    let mut session = Session::load(root, actor)?;
    require_contributor_or_agent(&session)?;
    if mdboard_core::process::reserved_label(label)
        || mdboard_core::process::is_classification_label(label)
    {
        return Err(ActionError::Conflict(format!(
            "automatic label `{label}` cannot be removed"
        )));
    }
    let mut card = session.require(card_id)?.clone();
    require_mutable(&card)?;
    if !card.labels.iter().any(|existing| existing == label) {
        return Err(ActionError::Conflict(format!(
            "card `{card_id}` has no label `{label}`"
        )));
    }
    card.labels.retain(|existing| existing != label);
    session.loaded.save_card(&mut card)?;
    let event = Event {
        id: session.loaded.next_event_id("label-removed", Some(card_id)),
        at: now(),
        action: "label-removed".to_owned(),
        card: Some(card_id.to_owned()),
        from: Some(card.state),
        to: Some(card.state),
        actor: actor.to_owned(),
        executor: actor.to_owned(),
        authorised_by: None,
        authorization: None,
        reason: Some(instruction.to_owned()),
        commit: None,
        metadata: std::collections::BTreeMap::from([
            ("label".to_owned(), label.to_owned()),
            ("source".to_owned(), "manual".to_owned()),
        ]),
    };
    session.loaded.write_event(&event)?;
    Ok(card)
}

/// Record the initial entry into refine for a newly created follow-up/split card.
fn write_refine_entry(session: &mut Session, card_id: &str) -> Result<Event> {
    let event = Event {
        id: session.loaded.next_event_id("refine", Some(card_id)),
        at: now(),
        action: "refine".to_owned(),
        card: Some(card_id.to_owned()),
        from: Some(State::Draft),
        to: Some(State::Refine),
        actor: session.actor.clone(),
        executor: session.actor.clone(),
        authorised_by: None,
        authorization: None,
        reason: Some("follow-up enters refinement".to_owned()),
        commit: None,
        metadata: Default::default(),
    };
    session.loaded.write_event(&event)?;
    Ok(event)
}

/// Create a follow-up card for a change request against a roadmapped card.
pub fn create_follow_up(
    root: &Path,
    actor: &str,
    original_id: &str,
    title: &str,
    body: &str,
    instruction: &str,
) -> Result<ProcessCard> {
    let mut session = Session::load(root, actor)?;
    require_contributor_or_agent(&session)?;
    if title.trim().is_empty() || body.trim().is_empty() {
        return Err(ActionError::BadRequest(
            "a follow-up needs a title and a body".to_owned(),
        ));
    }
    let original = session.require(original_id)?.clone();
    require_mutable(&original)?;
    if original.kind == Kind::Task {
        return Err(ActionError::Conflict(
            "tasks cannot own follow-up cards".to_owned(),
        ));
    }
    if !matches!(
        original.state,
        State::Roadmap | State::Breakdown | State::Doing | State::Handover | State::Completed
    ) {
        return Err(ActionError::Conflict(format!(
            "follow-ups apply to roadmapped cards, not `{}`",
            original.state
        )));
    }
    let id = session.loaded.next_idea_or_batch_id()?;
    let mut card = ProcessCard::new_intent(
        Kind::Proposal,
        id,
        title.trim(),
        original.initiator.clone(),
        now(),
    );
    card.state = State::Refine;
    card.body = body.trim().to_owned();
    card.creator = actor.to_owned();
    card.visibility = original.visibility;
    card.follows = Some(original.id.clone());
    card.ensure_automatic_labels();
    card.validate()?;
    let original_path = session.loaded.card_paths().get(&original.id).cloned();
    let original_bytes = original_path
        .as_ref()
        .and_then(|path| std::fs::read(path).ok());
    session.loaded.create_card(card.clone())?;
    let refine_event = match write_refine_entry(&mut session, &card.id) {
        Ok(event) => event,
        Err(error) => {
            if let Some(path) = session.loaded.card_paths().get(&card.id) {
                let _ = std::fs::remove_file(path);
            }
            if let (Some(path), Some(bytes)) = (&original_path, &original_bytes) {
                let _ = std::fs::write(path, bytes);
            }
            return Err(ActionError::Internal(error.to_string()));
        }
    };
    let mut updated = original;
    updated.followed_by.push(card.id.clone());
    if let Err(error) = session.loaded.save_card(&mut updated) {
        if let Some(path) = session.loaded.card_paths().get(&card.id) {
            let _ = std::fs::remove_file(path);
        }
        let event_path = session
            .loaded
            .process_root()
            .join("events")
            .join(format!("{}.md", refine_event.id));
        let _ = std::fs::remove_file(event_path);
        if let (Some(path), Some(bytes)) = (&original_path, &original_bytes) {
            let _ = std::fs::write(path, bytes);
        }
        return Err(ActionError::Internal(error.to_string()));
    }
    let event = Event {
        id: session
            .loaded
            .next_event_id("follow-up-created", Some(&updated.id)),
        at: now(),
        action: "follow-up-created".to_owned(),
        card: Some(updated.id.clone()),
        from: Some(updated.state),
        to: Some(updated.state),
        actor: actor.to_owned(),
        executor: actor.to_owned(),
        authorised_by: None,
        authorization: None,
        reason: Some(instruction.to_owned()),
        commit: None,
        metadata: std::collections::BTreeMap::from([("follow_up".to_owned(), card.id.clone())]),
    };
    session.loaded.write_event(&event)?;
    let event = Event {
        id: session
            .loaded
            .next_event_id("follow-up-created", Some(&card.id)),
        at: now(),
        action: "follow-up-created".to_owned(),
        card: Some(card.id.clone()),
        from: None,
        to: Some(card.state),
        actor: actor.to_owned(),
        executor: actor.to_owned(),
        authorised_by: None,
        authorization: None,
        reason: Some(instruction.to_owned()),
        commit: None,
        metadata: std::collections::BTreeMap::from([("follows".to_owned(), updated.id.clone())]),
    };
    session.loaded.write_event(&event)?;
    Ok(card)
}

/// Add the automatic labels to every card that is missing them.
pub fn backfill_labels(root: &Path, actor: &str) -> Result<usize> {
    let mut session = Session::load(root, actor)?;
    require_owner_or_agent(&session)?;
    let ids = session
        .loaded
        .cards
        .iter()
        .map(|card| card.id.clone())
        .collect::<Vec<_>>();
    let mut changed = 0;
    for id in ids {
        let Some(mut card) = session.loaded.find(&id).cloned() else {
            continue;
        };
        let before = card.labels.clone();
        card.reconcile_labels();
        if before == card.labels {
            continue;
        }
        session.loaded.save_card(&mut card)?;
        changed += 1;
    }
    if changed > 0 {
        let event = Event {
            id: session.loaded.next_event_id("labels-backfilled", None),
            at: now(),
            action: "labels-backfilled".to_owned(),
            card: None,
            from: None,
            to: None,
            actor: actor.to_owned(),
            executor: actor.to_owned(),
            authorised_by: None,
            authorization: None,
            reason: None,
            commit: None,
            metadata: std::collections::BTreeMap::from([("cards".to_owned(), changed.to_string())]),
        };
        session.loaded.write_event(&event)?;
    }
    Ok(changed)
}

pub fn backfill_code_commits(root: &Path, actor: &str) -> Result<Vec<String>> {
    let mut session = Session::load(root, actor)?;
    require_owner_or_agent(&session)?;
    let ids = session
        .loaded
        .cards
        .iter()
        .filter(|card| {
            card.kind.is_batch_like()
                && card.state == State::Completed
                && card.archived_at.is_none()
        })
        .map(|card| card.id.clone())
        .collect::<Vec<_>>();
    let mut changed = Vec::new();
    for id in ids {
        record_code_commits(&mut session, &id)?;
        changed.push(id);
    }
    Ok(changed)
}

/// Mark an old commit hash as superseded by a new one on a card.
pub fn supersede_commit(
    root: &Path,
    actor: &str,
    id: &str,
    old: &str,
    new: &str,
) -> Result<ProcessCard> {
    let mut session = Session::load(root, actor)?;
    require_owner_or_agent(&session)?;
    let mut card = session.require(id)?.clone();
    require_mutable(&card)?;
    if !card.kind.is_batch_like() {
        return Err(ActionError::Conflict(
            "commit records apply to batch-like cards".to_owned(),
        ));
    }
    let Some(entry) = card
        .code_commits
        .iter_mut()
        .find(|commit| commit.hash == old)
    else {
        return Err(ActionError::NotFound(format!(
            "commit `{old}` is not recorded on {id}"
        )));
    };
    entry.superseded_by = Some(new.to_owned());
    let event = Event {
        id: session.loaded.next_event_id("commit-superseded", Some(id)),
        at: now(),
        action: "commit-superseded".to_owned(),
        card: Some(id.to_owned()),
        from: Some(card.state),
        to: Some(card.state),
        actor: actor.to_owned(),
        executor: actor.to_owned(),
        authorised_by: None,
        authorization: None,
        reason: None,
        commit: Some(new.to_owned()),
        metadata: std::collections::BTreeMap::from([("previous".to_owned(), old.to_owned())]),
    };
    session.loaded.write_event(&event)?;
    session.loaded.save_card(&mut card)?;
    Ok(card)
}

#[cfg(test)]
mod role_ladder_tests {
    use super::*;
    use mdboard_core::process::{MeetingKind, VoteChoice, VoteStatus};
    use std::fs;
    use tempfile::TempDir;

    fn board() -> TempDir {
        let dir = TempDir::new().unwrap();
        for path in [
            "cards", "events", "meetings", "reviews", "reports", "votes", "orders",
        ] {
            fs::create_dir_all(dir.path().join(".mdboard").join(path)).unwrap();
        }
        fs::write(
            dir.path().join("mdboard.toml"),
            r#"mdboard = "1.0.00"
schema = 3

[git]
remote = "origin"
stable = "stable"
nightly = "nightly"
upstream = "main"

[limits]
roadmap = 5

[approval]
mode = "chat"

[meetings]
consortium = "weekly"
release = "biweekly"

[costs]
subscription = "test"
eur_per_million_tokens = 0.21

[quality_gate]
enabled = false
"#,
        )
        .unwrap();
        fs::write(
            dir.path().join(".mdboard/actors.toml"),
            r#"[actors.owner]
kind = "human"
display_name = "Owner"
role = "maintainer"
email = "owner@example.com"

[actors.reviewer]
kind = "human"
display_name = "Reviewer"
role = "reviewer"
email = "reviewer@example.com"

[actors.contributor]
kind = "human"
display_name = "Contributor"
role = "contributor"
email = "contributor@example.com"

[actors.observer]
kind = "human"
display_name = "Observer"
role = "observer"
email = "observer@example.com"

[actors.agent]
kind = "agent"
display_name = "Agent"
"#,
        )
        .unwrap();
        fs::write(
            dir.path().join(".mdboard/upstream.md"),
            "---\niteration: 1\nstatus: open\nbase: HEAD\nwriter: agent\nlease_expires: 2099-01-01T00:00:00Z\nstarted_at: 2026-10-24T10:00:00Z\n---\n",
        )
        .unwrap();
        dir
    }

    fn draft_card(root: &std::path::Path) -> String {
        spark(root, "agent", "Idea", "", "owner").unwrap().id
    }

    fn pitched_card(root: &std::path::Path) -> String {
        let id = draft_card(root);
        for action in [Action::Refine, Action::Pitch] {
            transition(root, "owner", &id, action, None, None, None, None).unwrap();
        }
        id
    }

    fn accepted_batch(root: &std::path::Path) -> String {
        let id = pitched_card(root);
        transition(
            root,
            "owner",
            &id,
            Action::AcceptIdea,
            None,
            None,
            None,
            None,
        )
        .unwrap();
        id
    }

    fn handover_batch(root: &std::path::Path) -> String {
        let batch = accepted_batch(root);
        estimate(
            root,
            "owner",
            &batch,
            (1000.0, 2000.0, 3000.0),
            (1.0, 2.0, 3.0),
            false,
            None,
            None,
            None,
        )
        .unwrap();
        transition(
            root,
            "owner",
            &batch,
            Action::Roadmap,
            None,
            None,
            None,
            None,
        )
        .unwrap();
        transition(
            root,
            "owner",
            &batch,
            Action::Breakdown,
            None,
            None,
            None,
            None,
        )
        .unwrap();
        let task = task_new(root, "owner", &batch, "Task", "", &[]).unwrap().id;
        transition(root, "owner", &batch, Action::Start, None, None, None, None).unwrap();
        transition(root, "agent", &task, Action::Work, None, None, None, None).unwrap();
        transition(
            root,
            "agent",
            &task,
            Action::Done,
            None,
            None,
            None,
            Some("0123456789abcdef0123456789abcdef01234567"),
        )
        .unwrap();
        transition(
            root,
            "agent",
            &batch,
            Action::Handover,
            None,
            None,
            None,
            None,
        )
        .unwrap();
        batch
    }

    #[test]
    fn action_authority_matches_the_transition_table() {
        for rule in TRANSITIONS {
            let expected = Authority::effective(rule.action, rule.authority);
            assert_eq!(
                action_authority(rule.action, rule.from_kind, rule.from),
                Some(expected),
                "{rule:?}"
            );
        }
        assert_eq!(
            action_authority(Action::Unblock, Kind::Batch, State::Blocked),
            Some(Authority::Owner)
        );
        assert_eq!(
            action_authority(Action::Cancel, Kind::Batch, State::Roadmap),
            Some(Authority::Owner)
        );
        assert_eq!(
            action_authority(Action::Recover, Kind::Task, State::Error),
            Some(Authority::Owner)
        );
    }

    #[test]
    fn an_observer_cannot_write_anything() {
        let dir = board();
        let root = dir.path();
        assert!(spark(root, "observer", "Nope", "", "owner").is_err());
        let card = draft_card(root);
        assert!(
            edit_card(
                root,
                "observer",
                &card,
                Some("Changed"),
                None,
                None,
                None,
                None
            )
            .is_err()
        );
        assert!(
            transition(
                root,
                "observer",
                &card,
                Action::Refine,
                None,
                None,
                None,
                None
            )
            .is_err()
        );
        assert!(
            transition(
                root,
                "observer",
                &card,
                Action::Cancel,
                Some("no"),
                None,
                None,
                None
            )
            .is_err()
        );
        let pitched = pitched_card(root);
        assert!(open_vote(root, "observer", &pitched, None, None).is_err());
        let batch = accepted_batch(root);
        assert!(meeting_open(root, "observer", MeetingKind::HandoverReview, &batch, "x").is_err());

        // Governance evidence and commit provenance are writes too.
        assert!(
            record_decision(
                root,
                "observer",
                &card,
                &DecisionRecord::new("a", vec!["a".to_owned(), "b".to_owned()], None, false, None),
                None,
                None
            )
            .is_err()
        );
        assert!(open_question(root, "observer", &card, "Q-1", "Question?").is_err());
        open_question(root, "contributor", &card, "Q-1", "Question?").unwrap();
        assert!(close_question(root, "observer", &card, "Q-1", "answered", None, None).is_err());
        assert!(supersede_commit(root, "observer", &batch, "a", "b").is_err());
        assert!(set_no_code_reason(root, "observer", &batch, "no code").is_err());
        assert!(backfill_code_commits(root, "observer").is_err());

        let batch = handover_batch(root);
        let review_as_observer = review(
            root,
            "observer",
            &batch,
            "reviewer",
            "owner",
            Verdict::Accepted,
            &[],
            1,
            false,
            None,
        );
        assert!(matches!(review_as_observer, Err(ActionError::Forbidden(_))));
        // A human reviewer may still transcribe an accepted review.
        review(
            root,
            "reviewer",
            &batch,
            "reviewer",
            "owner",
            Verdict::Accepted,
            &[],
            1,
            false,
            None,
        )
        .unwrap();
    }

    #[test]
    fn a_contributor_can_create_refine_and_pitch_but_not_govern() {
        let dir = board();
        let root = dir.path();
        let card = spark(root, "contributor", "Idea", "", "owner").unwrap().id;
        transition(
            root,
            "contributor",
            &card,
            Action::Refine,
            None,
            None,
            None,
            None,
        )
        .unwrap();
        transition(
            root,
            "contributor",
            &card,
            Action::Pitch,
            None,
            None,
            None,
            None,
        )
        .unwrap();
        assert!(
            transition(
                root,
                "contributor",
                &card,
                Action::Cancel,
                Some("no"),
                None,
                None,
                None
            )
            .is_err()
        );
        assert!(open_vote(root, "contributor", &card, None, None).is_err());
        let batch = accepted_batch(root);
        assert!(
            transition(
                root,
                "contributor",
                &batch,
                Action::Roadmap,
                None,
                None,
                None,
                None
            )
            .is_err()
        );
        assert!(
            meeting_open(
                root,
                "contributor",
                MeetingKind::HandoverReview,
                &batch,
                "x"
            )
            .is_err()
        );
    }

    #[test]
    fn a_reviewer_can_run_votes_and_meetings_but_not_lifecycle() {
        let dir = board();
        let root = dir.path();
        let card = pitched_card(root);
        let vote = open_vote(root, "reviewer", &card, None, None).unwrap();
        assert_eq!(vote.status, VoteStatus::Open);
        record_vote(
            root,
            "reviewer",
            &card,
            "a@example.com",
            VoteChoice::Approve,
            None,
            None,
        )
        .unwrap_err();
        let batch = accepted_batch(root);
        meeting_open(root, "reviewer", MeetingKind::HandoverReview, &batch, "x").unwrap();
        assert!(
            transition(
                root,
                "reviewer",
                &batch,
                Action::Roadmap,
                None,
                None,
                None,
                None
            )
            .is_err()
        );
        assert!(
            transition(
                root,
                "reviewer",
                &batch,
                Action::Cancel,
                Some("no"),
                None,
                None,
                None
            )
            .is_err()
        );
    }

    #[test]
    fn a_meeting_with_an_open_question_can_be_dismissed() {
        let dir = board();
        let root = dir.path();
        let batch = accepted_batch(root);
        meeting_open(
            root,
            "reviewer",
            MeetingKind::HandoverReview,
            &batch,
            "review",
        )
        .unwrap();
        meeting_question(root, "reviewer", "M0001-01", "Which surface?").unwrap();
        let dismissed =
            meeting_dismiss(root, "owner", "M0001-01", "gate no longer needed").unwrap();
        assert_eq!(dismissed.status, MeetingStatus::Dismissed);
        assert_eq!(dismissed.decision.as_deref(), Some("gate no longer needed"));
        assert_eq!(dismissed.questions.len(), 1);
        assert!(!dismissed.questions[0].resolved);
        let loaded = ProcessLoaded::load(root).unwrap();
        let persisted = loaded
            .meetings
            .iter()
            .find(|meeting| meeting.id == "M0001-01")
            .unwrap();
        assert_eq!(persisted.status, MeetingStatus::Dismissed);
        assert_eq!(persisted.decision.as_deref(), Some("gate no longer needed"));
    }

    #[test]
    fn a_maintainer_keeps_lifecycle_authority() {
        let dir = board();
        let root = dir.path();
        let batch = accepted_batch(root);
        estimate(
            root,
            "owner",
            &batch,
            (1000.0, 2000.0, 3000.0),
            (1.0, 2.0, 3.0),
            false,
            None,
            None,
            None,
        )
        .unwrap();
        transition(
            root,
            "owner",
            &batch,
            Action::Roadmap,
            None,
            None,
            None,
            None,
        )
        .unwrap();
        transition(
            root,
            "owner",
            &batch,
            Action::Breakdown,
            None,
            None,
            None,
            None,
        )
        .unwrap();
        task_new(root, "owner", &batch, "Task", "", &[]).unwrap();
        transition(root, "owner", &batch, Action::Start, None, None, None, None).unwrap();
        transition(
            root,
            "owner",
            &batch,
            Action::Cancel,
            Some("owner cancels"),
            None,
            None,
            None,
        )
        .unwrap();
    }
}

#[cfg(test)]
mod vote_resolution_tests {
    use super::*;
    use mdboard_core::process::VoteChoice;
    use std::fs;
    use tempfile::TempDir;

    fn board(quorum: u32, members: &[(&str, u32, &str)]) -> TempDir {
        let dir = TempDir::new().unwrap();
        for path in ["cards", "events", "meetings", "reviews", "reports"] {
            fs::create_dir_all(dir.path().join(".mdboard").join(path)).unwrap();
        }
        let mut member_tables = String::new();
        for (email, seats, until) in members {
            member_tables.push_str(&format!(
                "\n[[stakeholders.members]]\nname = \"{email}\"\nemail = \"{email}\"\nseats = {seats}\nseat_until = \"{until}\"\n"
            ));
        }
        fs::write(
            dir.path().join("mdboard.toml"),
            format!(
                r#"mdboard = "1.0.00"
schema = 3

[git]
remote = "origin"
stable = "stable"
nightly = "nightly"
upstream = "main"

[limits]
roadmap = 5

[approval]
mode = "chat"

[meetings]
consortium = "weekly"
release = "biweekly"

[costs]
subscription = "test"
eur_per_million_tokens = 0.21

[quality_gate]
enabled = false

[guardian]
name = "Owner"
email = "owner@example.com"

[stakeholders]
max_seats = 5
quorum_seats = {quorum}
{member_tables}"#
            ),
        )
        .unwrap();
        fs::write(
            dir.path().join(".mdboard/actors.toml"),
            r#"[actors.owner]
kind = "human"
display_name = "Owner"
role = "maintainer"
email = "owner@example.com"

[actors.member]
kind = "human"
display_name = "Member"
role = "reviewer"
email = "member@example.com"

[actors.agent]
kind = "agent"
display_name = "Agent"
"#,
        )
        .unwrap();
        fs::write(
            dir.path().join(".mdboard/upstream.md"),
            "---\niteration: 1\nstatus: open\nbase: HEAD\nwriter: agent\nlease_expires: 2099-01-01T00:00:00Z\nstarted_at: 2026-10-24T10:00:00Z\n---\n",
        )
        .unwrap();
        dir
    }

    fn pitched_card(root: &std::path::Path) -> String {
        let card = spark(root, "agent", "Vote", "", "owner").unwrap();
        let id = card.id.clone();
        for action in [Action::Refine, Action::Pitch] {
            transition(
                root,
                "agent",
                &id,
                action,
                None,
                Some("owner"),
                Some("approved"),
                None,
            )
            .unwrap();
        }
        id
    }

    fn resolved(
        quorum: u32,
        members: &[(&str, u32, &str)],
        ballots: &[(&str, VoteChoice)],
        tie_break: Option<VoteChoice>,
    ) -> mdboard_core::process::Vote {
        let dir = board(quorum, members);
        let root = dir.path();
        let id = pitched_card(root);
        open_vote(root, "owner", &id, Some("owner"), Some("approved")).unwrap();
        for (email, choice) in ballots {
            record_vote(root, "owner", &id, email, *choice, None, None).unwrap();
        }
        resolve_vote(root, "owner", &id, tie_break, None, None).unwrap();
        let loaded = mdboard_driver::process::ProcessLoaded::load(root).unwrap();
        loaded
            .votes
            .iter()
            .find(|vote| vote.card == id)
            .cloned()
            .unwrap()
    }

    fn intent_of(root: &std::path::Path, kind: Kind) -> String {
        let card = new_intent(root, "agent", kind, "Intent", "", "owner", false).unwrap();
        for action in [Action::Refine, Action::Pitch] {
            transition(root, "owner", &card.id, action, None, None, None, None).unwrap();
        }
        card.id
    }

    fn pass_vote(root: &std::path::Path, id: &str) {
        open_vote(root, "owner", id, None, None).unwrap();
        record_vote(
            root,
            "owner",
            id,
            "a@example.com",
            VoteChoice::Approve,
            None,
            None,
        )
        .unwrap();
        resolve_vote(root, "owner", id, None, None, None).unwrap();
    }

    #[test]
    fn every_intent_kind_needs_a_stakeholder_vote() {
        for kind in [Kind::Proposal, Kind::Defect, Kind::Research] {
            let dir = board(1, &[("a@example.com", 1, "2099-01-01")]);
            let root = dir.path();
            let id = intent_of(root, kind);
            assert!(
                transition(
                    root,
                    "owner",
                    &id,
                    Action::AcceptIdea,
                    None,
                    None,
                    None,
                    None
                )
                .is_err(),
                "{kind:?} was accepted without a vote"
            );
            pass_vote(root, &id);
            transition(
                root,
                "owner",
                &id,
                Action::AcceptIdea,
                None,
                None,
                None,
                None,
            )
            .unwrap();
        }
    }

    #[test]
    fn audit_and_fix_intents_stay_exempt_from_the_vote() {
        let dir = board(1, &[("a@example.com", 1, "2099-01-01")]);
        let root = dir.path();
        let mut loaded = ProcessLoaded::load(root).unwrap();
        let mut audit = mdboard_core::process::ProcessCard::new_idea(
            "#0099",
            "Audit: demo",
            "owner",
            "2026-01-01T00:00:00Z",
        );
        audit.kind = Kind::Audit;
        audit.state = State::Pitch;
        audit.body = "## Audit\n\nTemplate 1.0.0\n".to_owned();
        loaded.save_card(&mut audit).unwrap();
        transition(
            root,
            "owner",
            "#0099",
            Action::AcceptIdea,
            None,
            None,
            None,
            None,
        )
        .unwrap();
    }

    #[test]
    fn a_capped_quorum_vote_persists_as_passed() {
        let vote = resolved(
            5,
            &[
                ("a@example.com", 1, "2099-01-01"),
                ("b@example.com", 1, "2099-01-01"),
            ],
            &[
                ("a@example.com", VoteChoice::Approve),
                ("b@example.com", VoteChoice::Approve),
            ],
            None,
        );
        assert_eq!(vote.status, mdboard_core::process::VoteStatus::Passed);
        assert!(vote.closed_at.is_some());
    }

    #[test]
    fn an_abstention_counts_toward_quorum_and_persists_as_passed() {
        let vote = resolved(
            4,
            &[
                ("a@example.com", 1, "2099-01-01"),
                ("b@example.com", 1, "2099-01-01"),
                ("c@example.com", 1, "2099-01-01"),
                ("d@example.com", 1, "2099-01-01"),
            ],
            &[
                ("a@example.com", VoteChoice::Approve),
                ("b@example.com", VoteChoice::Approve),
                ("c@example.com", VoteChoice::Approve),
                ("d@example.com", VoteChoice::Abstain),
            ],
            None,
        );
        assert_eq!(vote.status, mdboard_core::process::VoteStatus::Passed);
    }

    #[test]
    fn a_tie_break_vote_persists_as_passed() {
        let vote = resolved(
            4,
            &[
                ("a@example.com", 2, "2099-01-01"),
                ("b@example.com", 2, "2099-01-01"),
            ],
            &[
                ("a@example.com", VoteChoice::Approve),
                ("b@example.com", VoteChoice::Reject),
            ],
            Some(VoteChoice::Approve),
        );
        assert_eq!(vote.status, mdboard_core::process::VoteStatus::Passed);
    }

    #[test]
    fn a_delegated_tie_break_needs_the_guardians_statement() {
        let dir = board(
            4,
            &[
                ("a@example.com", 2, "2099-01-01"),
                ("b@example.com", 2, "2099-01-01"),
            ],
        );
        let root = dir.path();
        let id = pitched_card(root);
        open_vote(root, "owner", &id, Some("owner"), Some("approved")).unwrap();
        record_vote(
            root,
            "owner",
            &id,
            "a@example.com",
            VoteChoice::Approve,
            None,
            None,
        )
        .unwrap();
        record_vote(
            root,
            "owner",
            &id,
            "b@example.com",
            VoteChoice::Reject,
            None,
            None,
        )
        .unwrap();
        let error = resolve_vote(
            root,
            "member",
            &id,
            Some(VoteChoice::Approve),
            Some("owner"),
            None,
        )
        .unwrap_err();
        assert!(matches!(error, ActionError::Forbidden(_)));
        let loaded = mdboard_driver::process::ProcessLoaded::load(root).unwrap();
        let vote = loaded.votes.iter().find(|vote| vote.card == id).unwrap();
        assert_eq!(vote.status, mdboard_core::process::VoteStatus::Open);
        assert!(vote.tie_break.is_none());
    }

    #[test]
    fn a_delegated_tie_break_records_the_guardian_and_statement() {
        let dir = board(
            4,
            &[
                ("a@example.com", 2, "2099-01-01"),
                ("b@example.com", 2, "2099-01-01"),
            ],
        );
        let root = dir.path();
        let id = pitched_card(root);
        open_vote(root, "owner", &id, Some("owner"), Some("approved")).unwrap();
        record_vote(
            root,
            "owner",
            &id,
            "a@example.com",
            VoteChoice::Approve,
            None,
            None,
        )
        .unwrap();
        record_vote(
            root,
            "owner",
            &id,
            "b@example.com",
            VoteChoice::Reject,
            None,
            None,
        )
        .unwrap();
        let vote = resolve_vote(
            root,
            "member",
            &id,
            Some(VoteChoice::Approve),
            Some("owner"),
            Some("I break the tie for approve"),
        )
        .unwrap();
        assert_eq!(vote.status, mdboard_core::process::VoteStatus::Passed);
        assert_eq!(vote.tie_break_by.as_deref(), Some("owner"));
        assert_eq!(
            vote.tie_break_authorization.as_deref(),
            Some("I break the tie for approve")
        );
        let loaded = mdboard_driver::process::ProcessLoaded::load(root).unwrap();
        let marker = format!("{}:", vote.id);
        let event = loaded
            .events
            .iter()
            .find(|event| {
                event.action == "vote"
                    && event
                        .reason
                        .as_deref()
                        .is_some_and(|reason| reason == format!("{marker} Passed"))
            })
            .unwrap();
        assert_eq!(event.actor, "member");
        assert_eq!(event.authorised_by.as_deref(), Some("owner"));
        assert_eq!(
            event.authorization.as_deref(),
            Some("I break the tie for approve")
        );
    }

    #[test]
    fn a_tie_can_be_broken_after_a_first_resolve() {
        let dir = board(
            4,
            &[
                ("a@example.com", 2, "2099-01-01"),
                ("b@example.com", 2, "2099-01-01"),
            ],
        );
        let root = dir.path();
        let id = pitched_card(root);
        open_vote(root, "owner", &id, None, None).unwrap();
        record_vote(
            root,
            "owner",
            &id,
            "a@example.com",
            VoteChoice::Approve,
            None,
            None,
        )
        .unwrap();
        record_vote(
            root,
            "owner",
            &id,
            "b@example.com",
            VoteChoice::Reject,
            None,
            None,
        )
        .unwrap();
        let first = resolve_vote(root, "owner", &id, None, None, None).unwrap();
        assert_eq!(first.status, VoteStatus::Open);
        assert!(first.closed_at.is_none(), "{first:?}");
        assert!(first.reason.as_deref().unwrap_or("").contains("tie"));
        let decided =
            resolve_vote(root, "owner", &id, Some(VoteChoice::Approve), None, None).unwrap();
        assert_eq!(decided.status, VoteStatus::Passed);
        assert_eq!(decided.tie_break_by.as_deref(), Some("owner"));
        assert!(decided.closed_at.is_some());
    }

    #[test]
    fn missing_ballots_can_be_completed_after_an_early_resolve() {
        let dir = board(
            2,
            &[
                ("a@example.com", 1, "2099-01-01"),
                ("b@example.com", 1, "2099-01-01"),
            ],
        );
        let root = dir.path();
        let id = pitched_card(root);
        open_vote(root, "owner", &id, None, None).unwrap();
        record_vote(
            root,
            "owner",
            &id,
            "a@example.com",
            VoteChoice::Approve,
            None,
            None,
        )
        .unwrap();
        let early = resolve_vote(root, "owner", &id, None, None, None).unwrap();
        assert_eq!(early.status, VoteStatus::Open);
        assert!(early.reason.as_deref().unwrap_or("").contains("missing"));
        record_vote(
            root,
            "owner",
            &id,
            "b@example.com",
            VoteChoice::Approve,
            None,
            None,
        )
        .unwrap();
        let decided = resolve_vote(root, "owner", &id, None, None, None).unwrap();
        assert_eq!(decided.status, VoteStatus::Passed);
    }

    #[test]
    fn a_direct_guardian_tie_break_records_the_guardian_without_delegation() {
        let vote = resolved(
            4,
            &[
                ("a@example.com", 2, "2099-01-01"),
                ("b@example.com", 2, "2099-01-01"),
            ],
            &[
                ("a@example.com", VoteChoice::Approve),
                ("b@example.com", VoteChoice::Reject),
            ],
            Some(VoteChoice::Approve),
        );
        assert_eq!(vote.status, mdboard_core::process::VoteStatus::Passed);
        assert_eq!(vote.tie_break_by.as_deref(), Some("owner"));
        assert!(vote.tie_break_authorization.is_none());
    }

    #[test]
    fn an_agent_can_run_the_vote_lifecycle_with_owner_authorisation() {
        let dir = board(
            3,
            &[
                ("a@example.com", 1, "2099-01-01"),
                ("b@example.com", 1, "2099-01-01"),
                ("c@example.com", 1, "2099-01-01"),
            ],
        );
        let root = dir.path();
        let id = pitched_card(root);
        open_vote(root, "owner", &id, Some("owner"), Some("approved")).unwrap();
        assert!(
            record_vote(
                root,
                "agent",
                &id,
                "a@example.com",
                VoteChoice::Approve,
                None,
                None
            )
            .is_err()
        );
        for (email, choice) in [
            ("a@example.com", VoteChoice::Approve),
            ("b@example.com", VoteChoice::Approve),
            ("c@example.com", VoteChoice::Abstain),
        ] {
            record_vote(
                root,
                "agent",
                &id,
                email,
                choice,
                Some("owner"),
                Some("record the results"),
            )
            .unwrap();
        }
        let vote = resolve_vote(
            root,
            "agent",
            &id,
            None,
            Some("owner"),
            Some("resolve the vote"),
        )
        .unwrap();
        assert_eq!(vote.status, mdboard_core::process::VoteStatus::Passed);
    }

    #[test]
    fn a_delegated_veto_records_the_guardian_and_statement() {
        let dir = board(
            3,
            &[
                ("a@example.com", 1, "2099-01-01"),
                ("b@example.com", 1, "2099-01-01"),
                ("c@example.com", 1, "2099-01-01"),
            ],
        );
        let root = dir.path();
        let id = pitched_card(root);
        open_vote(root, "owner", &id, Some("owner"), Some("approved")).unwrap();
        let vote = veto_vote(root, "agent", &id, "stop", Some("owner"), Some("halt it")).unwrap();
        assert_eq!(vote.veto_by.as_deref(), Some("owner"));
        let loaded = mdboard_driver::process::ProcessLoaded::load(root).unwrap();
        let marker = format!("{}:", vote.id);
        let event = loaded
            .events
            .iter()
            .find(|event| {
                event.action == "vote"
                    && event
                        .reason
                        .as_deref()
                        .is_some_and(|reason| reason.starts_with(&marker))
            })
            .unwrap();
        assert_eq!(event.authorised_by.as_deref(), Some("owner"));
        assert_eq!(event.authorization.as_deref(), Some("halt it"));
    }

    #[test]
    fn a_direct_guardian_veto_records_the_guardian_without_delegation() {
        let dir = board(
            3,
            &[
                ("a@example.com", 1, "2099-01-01"),
                ("b@example.com", 1, "2099-01-01"),
                ("c@example.com", 1, "2099-01-01"),
            ],
        );
        let root = dir.path();
        let id = pitched_card(root);
        open_vote(root, "owner", &id, Some("owner"), Some("approved")).unwrap();
        let vote = veto_vote(root, "owner", &id, "stop", None, None).unwrap();
        assert_eq!(vote.veto_by.as_deref(), Some("owner"));
        let loaded = mdboard_driver::process::ProcessLoaded::load(root).unwrap();
        let marker = format!("{}:", vote.id);
        let event = loaded
            .events
            .iter()
            .find(|event| {
                event.action == "vote"
                    && event
                        .reason
                        .as_deref()
                        .is_some_and(|reason| reason.starts_with(&marker))
            })
            .unwrap();
        assert!(event.authorised_by.is_none());
    }

    #[test]
    fn record_vote_refuses_the_system_expired_choice() {
        let dir = board(
            3,
            &[
                ("a@example.com", 1, "2099-01-01"),
                ("b@example.com", 1, "2099-01-01"),
                ("c@example.com", 1, "2099-01-01"),
            ],
        );
        let root = dir.path();
        let id = pitched_card(root);
        open_vote(root, "owner", &id, Some("owner"), Some("approved")).unwrap();
        let error = record_vote(
            root,
            "owner",
            &id,
            "a@example.com",
            VoteChoice::Expired,
            None,
            None,
        )
        .unwrap_err();
        assert!(error.to_string().contains("system"), "{error}");
    }

    #[test]
    fn only_a_guardian_may_break_a_tie() {
        let dir = board(
            4,
            &[
                ("a@example.com", 1, "2099-01-01"),
                ("b@example.com", 1, "2099-01-01"),
                ("c@example.com", 1, "2099-01-01"),
                ("d@example.com", 1, "2099-01-01"),
            ],
        );
        let root = dir.path();
        let id = pitched_card(root);
        open_vote(root, "owner", &id, Some("owner"), Some("approved")).unwrap();
        for (email, choice) in [
            ("a@example.com", VoteChoice::Approve),
            ("b@example.com", VoteChoice::Approve),
            ("c@example.com", VoteChoice::Reject),
            ("d@example.com", VoteChoice::Reject),
        ] {
            record_vote(root, "owner", &id, email, choice, None, None).unwrap();
        }
        assert!(
            resolve_vote(root, "member", &id, Some(VoteChoice::Approve), None, None).is_err(),
            "a non-guardian must not break a tie"
        );
        let vote = resolve_vote(
            root,
            "agent",
            &id,
            Some(VoteChoice::Approve),
            Some("owner"),
            Some("break the tie"),
        )
        .unwrap();
        assert_eq!(vote.status, mdboard_core::process::VoteStatus::Passed);
    }

    #[test]
    fn a_veto_with_a_non_guardian_authoriser_is_refused() {
        let dir = board(
            3,
            &[
                ("a@example.com", 1, "2099-01-01"),
                ("b@example.com", 1, "2099-01-01"),
                ("c@example.com", 1, "2099-01-01"),
            ],
        );
        let root = dir.path();
        let id = pitched_card(root);
        open_vote(root, "owner", &id, Some("owner"), Some("approved")).unwrap();
        assert!(veto_vote(root, "agent", &id, "stop", Some("member"), Some("x")).is_err());
    }

    #[test]
    fn an_all_expired_vote_persists_as_automatically_passed() {
        let vote = resolved(
            5,
            &[
                ("a@example.com", 1, "2000-01-01"),
                ("b@example.com", 1, "2000-01-01"),
            ],
            &[],
            None,
        );
        assert_eq!(vote.status, mdboard_core::process::VoteStatus::Passed);
        assert!(vote.closed_at.is_some());
    }
}

#[cfg(test)]
mod ssh_gate_tests {
    use super::*;
    use mdboard_core::process::Event;

    fn event(
        id: &str,
        at: &str,
        action: &str,
        card: &str,
        reason: Option<&str>,
        nonce: Option<&str>,
    ) -> Event {
        let mut metadata = std::collections::BTreeMap::new();
        if let Some(nonce) = nonce {
            metadata.insert("nonce".to_owned(), nonce.to_owned());
        }
        Event {
            id: id.to_owned(),
            at: at.to_owned(),
            action: action.to_owned(),
            card: Some(card.to_owned()),
            from: None,
            to: None,
            actor: "owner".to_owned(),
            executor: "agent".to_owned(),
            authorised_by: None,
            authorization: None,
            reason: reason.map(str::to_owned),
            commit: None,
            metadata,
        }
    }

    #[test]
    fn only_the_latest_challenge_counts() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/minimal");
        let mut loaded = ProcessLoaded::load(&root).unwrap();
        loaded.events.push(event(
            "E-1",
            "2026-01-01T00:00:00Z",
            "ssh-challenge",
            "#0001",
            Some("old"),
            None,
        ));
        loaded.events.push(event(
            "E-2",
            "2026-01-01T00:01:00Z",
            "ssh-verified",
            "#0001",
            Some("verified old"),
            Some("old"),
        ));
        assert!(ssh_ready(&loaded, "#0001"));
        loaded.events.push(event(
            "E-3",
            "2026-01-01T00:02:00Z",
            "ssh-challenge",
            "#0001",
            Some("new"),
            None,
        ));
        assert!(
            !ssh_ready(&loaded, "#0001"),
            "an older verification must not satisfy a newer challenge"
        );
        assert!(!ssh_ready(&loaded, "#9999"));
    }
}

#[cfg(test)]
mod runbook_tests {
    use super::*;

    #[test]
    fn runbook_sections_are_exact_spans() {
        let sections = runbook_sections();
        let headings = RUNBOOK
            .lines()
            .filter(|line| line.starts_with("## "))
            .count();
        assert_eq!(sections.len(), headings);
        for section in &sections {
            assert!(!section.slug.is_empty());
            assert!(
                section.text.starts_with(&format!("## {}", section.heading)),
                "{} does not start with its heading",
                section.slug
            );
            assert!(
                RUNBOOK.contains(&section.text),
                "{} is not a span",
                section.slug
            );
        }
        let slugs = sections.iter().map(|s| s.slug.as_str()).collect::<Vec<_>>();
        assert!(slugs.contains(&"batch-execution"));
        assert!(slugs.contains(&"commit-identity"));
        assert!(slugs.contains(&"publication-and-privacy"));
        assert_eq!(
            runbook_section("batch-execution"),
            Some(
                sections
                    .iter()
                    .find(|s| s.slug == "batch-execution")
                    .unwrap()
                    .text
                    .clone()
            )
        );
        assert!(runbook_section("does-not-exist").is_none());
        let selected =
            runbook_selected(&["batch-execution".to_owned(), "commit".to_owned()]).unwrap();
        assert!(selected.contains("## Batch execution"));
        assert!(selected.contains("## Commit\n"));
        assert!(
            runbook_selected(&["nope".to_owned()])
                .unwrap_err()
                .contains("unknown section")
        );
    }
}
