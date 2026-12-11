use std::io::IsTerminal;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use anyhow::{Context, Result, bail};
use clap::{Args, Parser, Subcommand, ValueEnum};
use mdboard_core::Actors;
use mdboard_core::process::{
    Action, DECISION_ACTION, DecisionRecord, Kind, ProcessCard, State as ProcessState, TRANSITIONS,
    Verdict, pending_questions,
};
use mdboard_driver::process::ProcessLoaded;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

mod migration;
mod mirror;
mod project_version;
mod versioning;

#[derive(Debug, Parser)]
#[command(
    name = "mdboard",
    version,
    about = "A Markdown-native, Git-backed board engine",
    arg_required_else_help = true
)]
struct Cli {
    /// Repository root containing mdboard.toml.
    #[arg(long, global = true, default_value = ".")]
    root: PathBuf,

    /// Machine-readable output.
    #[arg(long, global = true)]
    json: bool,

    /// Actor id for write commands; roles come from actors.toml.
    #[arg(long, global = true)]
    actor: Option<String>,

    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum KindArg {
    Proposal,
    Defect,
    Research,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
enum CommitClass {
    Human,
    Agent,
    Mdboard,
}

impl From<KindArg> for mdboard_core::process::Kind {
    fn from(value: KindArg) -> Self {
        match value {
            KindArg::Proposal => Self::Proposal,
            KindArg::Defect => Self::Defect,
            KindArg::Research => Self::Research,
        }
    }
}

#[derive(Debug, Subcommand)]
enum PersonCommand {
    Role {
        actor_id: String,
        role: String,
        #[arg(long)]
        remove: bool,
        #[command(flatten)]
        auth: AuthArgs,
    },
    Git {
        actor_id: String,
        #[arg(long)]
        name: String,
        #[arg(long)]
        email: String,
        #[command(flatten)]
        auth: AuthArgs,
    },
    Unretire {
        actor_id: String,
        #[command(flatten)]
        auth: AuthArgs,
    },
    Add {
        actor_id: String,
        #[arg(long)]
        display_name: String,
        #[arg(long, default_value = "contributor")]
        role: String,
        #[arg(long, default_value = "human")]
        kind: String,
        #[arg(long)]
        git_email: Option<String>,
        #[arg(long)]
        email: Option<String>,
        #[arg(long)]
        organisation: Option<String>,
        #[arg(long)]
        seats: Option<u32>,
        #[arg(long)]
        until: Option<String>,
        #[arg(long)]
        guardian: bool,
        #[arg(long)]
        co_guardian: bool,
        #[command(flatten)]
        auth: AuthArgs,
    },
}

#[derive(Debug, Subcommand)]
enum ActorCommand {
    /// Add a human or agent actor.
    Add {
        actor_id: String,
        #[arg(long)]
        display_name: String,
        #[arg(long, default_value = "contributor")]
        role: String,
        #[arg(long, default_value = "human")]
        kind: String,
        #[arg(long)]
        git_email: Option<String>,
        #[arg(long)]
        email: Option<String>,
        #[arg(long)]
        organisation: Option<String>,
        #[command(flatten)]
        auth: AuthArgs,
    },
    /// Remove an actor; retire keeps history.
    Remove {
        actor_id: String,
        #[arg(long)]
        retire: bool,
        #[arg(long)]
        delete: bool,
        #[command(flatten)]
        auth: AuthArgs,
    },
    /// Clear the retired flag from an actor.
    Unretire {
        actor_id: String,
        #[command(flatten)]
        auth: AuthArgs,
    },
    /// Update human-readable actor metadata.
    Update {
        actor_id: String,
        #[arg(long)]
        display_name: Option<String>,
        #[arg(long)]
        email: Option<String>,
        #[arg(long)]
        organisation: Option<String>,
        #[command(flatten)]
        auth: AuthArgs,
    },
}

#[derive(Debug, Subcommand)]
enum OfficeCommand {
    /// Grant guardian or co-guardian to an active human.
    Grant {
        office: String,
        actor_id: String,
        #[command(flatten)]
        auth: AuthArgs,
    },
    /// Revoke a co-guardian office.
    Revoke {
        office: String,
        actor_id: String,
        #[command(flatten)]
        auth: AuthArgs,
    },
    /// List governance offices.
    List,
}

#[derive(Debug, Subcommand)]
enum RoleCommand {
    /// Set the single highest human role.
    Set {
        actor_id: String,
        role: String,
        #[command(flatten)]
        auth: AuthArgs,
    },
    /// Clear a role from any actor, including an agent that carries one.
    Clear {
        actor_id: String,
        #[command(flatten)]
        auth: AuthArgs,
    },
    /// Show one actor's role.
    Show { actor_id: String },
    /// List human roles.
    List,
}

#[derive(Debug, Subcommand)]
enum SandboxCommand {
    Create {
        name: String,
    },
    Status,
    Leave,
    Delete {
        name: String,
        #[arg(long)]
        force: bool,
    },
    Reset {
        name: String,
        #[arg(long)]
        yes: bool,
    },
}

#[derive(Debug, Clone, Subcommand)]
enum RefinementQuestionnaireCommand {
    /// Enable questionnaire enforcement from now on.
    Enable,
    /// Start the questionnaire for the current refinement cycle.
    Start { card: String },
    /// Append one answered round from a Markdown file.
    Round {
        card: String,
        #[arg(long)]
        file: std::path::PathBuf,
    },
    /// Record a reduced question count with the trivial-work rationale.
    Reduce {
        card: String,
        #[arg(long)]
        questions: u32,
        #[arg(long)]
        reason: String,
    },
    /// Record the human and agent agreement.
    Agree {
        card: String,
        #[arg(long)]
        human_statement: String,
        /// Classification: story, epic, task, docu or tech-debt.
        #[arg(long)]
        classification: String,
        #[arg(long)]
        rationale: String,
        /// Confirm the recorded reduction of the question target.
        #[arg(long)]
        accept_reduction: bool,
        #[arg(long)]
        authorised_by: Option<String>,
        #[arg(long)]
        authorization: Option<String>,
    },
    /// Print the questionnaire attachment.
    Show { card: String },
    /// Split a too-large card into a follow-up.
    Split {
        card: String,
        #[arg(long)]
        title: String,
        #[arg(long)]
        body: String,
        #[arg(long)]
        reason: String,
    },
}

#[derive(Debug, Clone, Subcommand)]
enum LabelCommand {
    /// Add a manual label on a human instruction.
    Add {
        card: String,
        label: String,
        #[arg(long)]
        instruction: String,
    },
    /// Remove a manual label on a human instruction.
    Remove {
        card: String,
        label: String,
        #[arg(long)]
        instruction: String,
    },
    /// Add the automatic labels to every card that lacks them.
    Backfill,
}

#[derive(Debug, Clone, Subcommand)]
enum RotationCommand {
    /// List configured rotations.
    List,
    /// Show one rotation.
    Show { key: String },
    /// Rotate one responsibility.
    Next { key: String },
    /// Show the entire rotation history from events.
    History { key: String },
    /// List rotations that are currently due.
    Due,
    /// Perform one rotation for each due auto-rotation.
    Auto,
    /// Set the current holder manually.
    Set {
        key: String,
        #[arg(long)]
        person: String,
    },
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum VoteChoiceArg {
    Approve,
    Reject,
    Abstain,
}

impl From<VoteChoiceArg> for mdboard_core::process::VoteChoice {
    fn from(value: VoteChoiceArg) -> Self {
        match value {
            VoteChoiceArg::Approve => Self::Approve,
            VoteChoiceArg::Reject => Self::Reject,
            VoteChoiceArg::Abstain => Self::Abstain,
        }
    }
}

#[derive(Debug, Subcommand)]
enum VoteCommand {
    /// Open a vote for a pitched card; any human, or an agent with a recorded authorisation.
    Open {
        id: String,
        #[command(flatten)]
        auth: AuthArgs,
    },
    /// Record one stakeholder's result; any human, or an agent with a recorded authorisation.
    Record {
        id: String,
        #[arg(long)]
        email: String,
        #[arg(long, value_enum)]
        choice: VoteChoiceArg,
        #[command(flatten)]
        auth: AuthArgs,
    },
    /// Veto an open vote; guardian or co-guardian.
    Veto {
        id: String,
        #[arg(long)]
        reason: String,
        #[command(flatten)]
        auth: AuthArgs,
    },
    /// Resolve an open vote; a tie-break needs the guardian, or their recorded authorisation.
    Resolve {
        id: String,
        #[arg(long, value_enum)]
        tie_break: Option<VoteChoiceArg>,
        #[command(flatten)]
        auth: AuthArgs,
    },
    /// Close an open vote as unresolved.
    Unresolved {
        id: String,
        #[arg(long)]
        reason: String,
        #[command(flatten)]
        auth: AuthArgs,
    },
    /// Print the latest vote for a card.
    Show { id: String },
}

#[derive(Debug, Subcommand)]
enum StakeholderCommand {
    /// List stakeholders and seat expiry.
    List,
    /// Add a stakeholder seat.
    Add {
        #[arg(long)]
        name: String,
        #[arg(long)]
        email: String,
        #[arg(long)]
        organisation: Option<String>,
        #[arg(long, default_value_t = 1)]
        seats: u32,
        #[arg(long)]
        until: String,
        #[command(flatten)]
        auth: AuthArgs,
    },
    /// Remove a stakeholder seat.
    Remove {
        #[arg(long)]
        email: String,
        #[command(flatten)]
        auth: AuthArgs,
    },
    /// Renew a stakeholder seat.
    Renew {
        #[arg(long)]
        email: String,
        /// New expiry date (YYYY-MM-DD). Defaults to today plus seat_term_days.
        #[arg(long)]
        until: Option<String>,
        #[command(flatten)]
        auth: AuthArgs,
    },
}

#[derive(Debug, Subcommand)]
enum GuardianCommand {
    /// Show the guardian.
    Show,
    /// Repair an orphaned guardian by re-linking it to an existing actor.
    Repair {
        #[arg(long)]
        email: String,
        #[arg(long)]
        reason: String,
        #[command(flatten)]
        auth: AuthArgs,
    },
    /// Replace the guardian identity. Co-guardians are preserved.
    Transfer {
        #[arg(long)]
        name: String,
        #[arg(long)]
        email: String,
        #[arg(long)]
        organisation: Option<String>,
        #[arg(long)]
        ssh_key: Option<String>,
        #[arg(long)]
        ssh_fingerprint: Option<String>,
        #[command(flatten)]
        auth: AuthArgs,
    },
    /// List co-guardians.
    CoList,
    /// Add a co-guardian.
    CoAdd {
        #[arg(long)]
        name: String,
        #[arg(long)]
        email: String,
        #[arg(long)]
        organisation: Option<String>,
        #[arg(long)]
        ssh_key: Option<String>,
        #[arg(long)]
        ssh_fingerprint: Option<String>,
        #[command(flatten)]
        auth: AuthArgs,
    },
    /// Remove a co-guardian by e-mail.
    CoRemove {
        #[arg(long)]
        email: String,
        #[command(flatten)]
        auth: AuthArgs,
    },
    /// Add or replace a public SSH key for the guardian or a co-guardian.
    SshAdd {
        #[arg(long)]
        email: String,
        #[arg(long)]
        key: PathBuf,
        #[command(flatten)]
        auth: AuthArgs,
    },
    /// Remove the SSH key for the guardian or a co-guardian.
    SshRemove {
        #[arg(long)]
        email: String,
        #[command(flatten)]
        auth: AuthArgs,
    },
    /// Show configured SSH keys and fingerprints.
    SshShow,
    /// Create a fresh SSH challenge for a card.
    SshChallenge { card: String },
    /// Verify a signature over a card challenge.
    SshVerify {
        card: String,
        #[arg(long)]
        nonce: String,
        #[arg(long)]
        signature: PathBuf,
        #[arg(long)]
        email: String,
    },
}

#[derive(Debug, Subcommand)]
enum OrderCommand {
    /// List standing orders.
    List,
    /// Show a standing order and its history.
    Show { id: String },
    /// Propose a draft standing order.
    Propose {
        #[arg(long)]
        title: String,
        #[arg(long)]
        instruction: String,
        #[arg(long, default_value = "")]
        rationale: String,
        #[arg(long, default_value = "")]
        consequences: String,
        #[arg(long)]
        project: bool,
        #[arg(long = "kind")]
        kinds: Vec<String>,
        #[arg(long = "state")]
        states: Vec<String>,
        #[arg(long = "card")]
        cards: Vec<String>,
        #[arg(long)]
        from: Option<String>,
        #[arg(long)]
        until: Option<String>,
        #[command(flatten)]
        auth: AuthArgs,
    },
    /// Activate a draft standing order.
    Add {
        id: String,
        #[command(flatten)]
        auth: AuthArgs,
    },
    /// Amend an active standing order.
    Amend {
        id: String,
        #[arg(long)]
        instruction: String,
        #[arg(long)]
        reason: String,
        #[command(flatten)]
        auth: AuthArgs,
    },
    /// Retire an active or draft standing order.
    Retire {
        id: String,
        #[arg(long)]
        reason: String,
        #[command(flatten)]
        auth: AuthArgs,
    },
}

#[derive(Debug, Subcommand)]
enum AttachmentCommand {
    /// List a card's attachment files.
    List { id: String },
    /// Print the repository-relative path of one attachment.
    Path { id: String, name: String },
}

#[derive(Debug, Clone, Copy)]
struct CliRef<'a> {
    root: &'a Path,
    json: bool,
    actor: Option<&'a str>,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Create a minimal board skeleton.
    Init {
        #[arg(default_value = ".")]
        dir: PathBuf,
        #[arg(long)]
        force: bool,
        /// Existing or new branch used as the upstream development branch.
        #[arg(long, visible_alias = "integration")]
        upstream: Option<String>,
        /// Nightly integration branch; created when missing.
        #[arg(long)]
        nightly: Option<String>,
        /// Stable release branch; created when missing.
        #[arg(long)]
        stable: Option<String>,
        /// Base branch or commit for newly created lifecycle branches.
        #[arg(long)]
        branch_base: Option<String>,
        /// Subscription or payment model used for estimated EUR costs.
        #[arg(long)]
        subscription: Option<String>,
        /// Blended cost in EUR per one million tokens (input and output).
        #[arg(long)]
        eur_per_million_tokens: Option<f64>,
        /// Maximum number of committed roadmap batches.
        #[arg(long, default_value_t = 5)]
        roadmap_limit: u32,
        /// Initialize an empty Git repository when the directory is not one.
        #[arg(long)]
        init_git: bool,
        /// Owner/guardian display name (default: Owner).
        #[arg(long, alias = "guardian-name")]
        owner_name: Option<String>,
        /// Owner/guardian e-mail (default: owner@example.com).
        #[arg(long, alias = "guardian-email")]
        owner_email: Option<String>,
        /// Agent commit name (default: agent).
        #[arg(long)]
        agent_git_name: Option<String>,
        /// Agent commit e-mail (default: no-replay@example.com).
        #[arg(long)]
        agent_git_email: Option<String>,
        /// Never prompt; use defaults for unset agent identity.
        #[arg(long)]
        no_prompt: bool,
        /// Public SSH key for the guardian; omit to leave SSH authentication disabled.
        #[arg(long)]
        ssh_key: Option<PathBuf>,
    },
    /// Check for mdBoard/project version updates.
    Update {
        /// Report only; do not change anything.
        #[arg(long)]
        check: bool,
        /// Acknowledge the one-way role-model migration.
        #[arg(long)]
        accept_migration: bool,
        /// Print what the migration would change and write nothing.
        #[arg(long)]
        dry_run: bool,
    },
    /// Show the board summary.
    Status,
    /// Validate the board.
    Check {
        /// Also check Git upstream and owner-only files.
        #[arg(long)]
        git: bool,
    },
    /// Upgrade the board configuration to a newer schema.
    Migrate {
        /// Target schema version.
        #[arg(long, default_value_t = 3)]
        to: u32,
        /// Approve the printed migration summary and execute it.
        #[arg(long)]
        yes: bool,
        /// Print what the migration would change and write nothing.
        #[arg(long)]
        dry_run: bool,
    },
    /// Pack event storage into segments, or unpack it back to one file per event.
    MigrateEvents {
        /// Pack the one-file event layout into segments.
        #[arg(long)]
        pack: bool,
        /// Restore the one-file layout from packed segments.
        #[arg(long)]
        unpack: bool,
        /// Verify packed segment checksums without changing anything.
        #[arg(long)]
        verify: bool,
        #[command(flatten)]
        auth: AuthArgs,
    },
    /// Generate the Markdown views.
    Render {
        /// Compare instead of writing; exits 1 if a view differs.
        #[arg(long)]
        check: bool,
    },

    /// Print the machine-readable schema.
    Schema,
    /// Print a compact agent briefing.
    Context {
        /// One compact line per field, no prose or empty sections.
        #[arg(long)]
        compact: bool,
    },
    /// Print the agent runbook.
    Runbook {
        /// Section slugs to print (repeatable or comma-separated).
        #[arg(long, value_delimiter = ',')]
        section: Vec<String>,
        /// List the section slugs and headings.
        #[arg(long)]
        list_sections: bool,
    },
    /// Print the post-transition briefing for the current process board.
    Brief {
        /// One compact line per field, no prose or empty sections.
        #[arg(long)]
        compact: bool,
    },
    /// Serve read commands from a long-lived socket (optional; the stateless CLI works without it).
    Serve {
        /// Unix socket path to listen on.
        #[arg(long)]
        socket: std::path::PathBuf,
    },
    /// Acknowledge the iteration-close cleanup prompt.
    CleanupAck {
        #[arg(long)]
        freed: String,
        #[arg(long)]
        notes: String,
    },
    /// List the legal named actions for a card.
    Actions { id: String },
    /// Inspect card-scoped attachments under .mdboard/attachments/<id>/.
    Attachment {
        #[command(subcommand)]
        command: AttachmentCommand,
    },
    /// Create a follow-up card linked to a roadmapped card.
    FollowUp {
        card: String,
        #[arg(long)]
        title: String,
        #[arg(long)]
        body: String,
        #[arg(long)]
        instruction: String,
    },
    /// Show a card's labels, all labels, or cards carrying one label.
    Labels {
        card: Option<String>,
        #[arg(long)]
        label: Option<String>,
    },
    /// Add or remove a manual label, or backfill automatic labels.
    Label {
        #[command(subcommand)]
        command: LabelCommand,
    },
    /// Run the forced refinement questionnaire.
    Questionnaire {
        #[command(subcommand)]
        command: RefinementQuestionnaireCommand,
    },
    /// Print a card's event history.
    History {
        id: String,
        /// Only the last N events.
        #[arg(short = 'n', long = "limit")]
        limit: Option<usize>,
        /// Only events at or after this RFC 3339 timestamp.
        #[arg(long)]
        since: Option<String>,
    },
    /// Mark a task obsolete.
    Obsolete {
        id: String,
        #[arg(long)]
        reason: String,
    },
    /// Reopen an obsolete task.
    ReopenTask {
        id: String,
        #[arg(long)]
        reason: String,
    },
    /// Retire or delete an actor.
    ActorRemove {
        actor_id: String,
        #[arg(long)]
        retire: bool,
        #[arg(long)]
        delete: bool,
        #[command(flatten)]
        auth: AuthArgs,
    },
    /// Manage actors.
    Actor {
        #[command(subcommand)]
        command: ActorCommand,
    },
    /// Manage governance offices.
    Office {
        #[command(subcommand)]
        command: OfficeCommand,
    },
    /// Manage human roles.
    Role {
        #[command(subcommand)]
        command: RoleCommand,
    },
    /// Add a person as actor and optional stakeholder/guardian.
    Person {
        #[command(subcommand)]
        command: PersonCommand,
    },
    /// Archive a card without deleting it.
    Archive {
        id: String,
        #[arg(long)]
        reason: Option<String>,
        #[command(flatten)]
        auth: AuthArgs,
    },
    /// Restore an archived card.
    Unarchive {
        id: String,
        #[command(flatten)]
        auth: AuthArgs,
    },
    /// Create an intent card.
    New {
        #[arg(long, value_enum)]
        kind: KindArg,
        title: String,
        #[arg(long, default_value = "")]
        body: String,
        #[arg(long, default_value = "owner")]
        initiator: String,
        /// Exclude this card from the public changelog.
        #[arg(long)]
        private: bool,
    },
    /// Edit a card title or body while it is in draft or refine.
    Edit {
        id: String,
        #[arg(long)]
        title: Option<String>,
        /// Body-only file; must not include YAML frontmatter.
        #[arg(long)]
        body_file: Option<PathBuf>,
        /// Reject the edit if the card changed since this timestamp.
        #[arg(long)]
        expect_updated_at: Option<String>,
        #[command(flatten)]
        auth: AuthArgs,
    },
    /// Set the public changelog change type for a card.
    ChangeType {
        id: String,
        value: String,
        #[command(flatten)]
        auth: AuthArgs,
    },
    /// Record a reason why a card has no code commits.
    NoCode {
        id: String,
        #[arg(long)]
        reason: String,
        #[command(flatten)]
        auth: AuthArgs,
    },
    /// Rebuild commit projections for completed cards.
    CommitsBackfill,
    /// Mark an old commit as superseded by a new one.
    CommitsSupersede {
        id: String,
        #[arg(long)]
        old: String,
        #[arg(long)]
        new: String,
    },
    /// Record a pending project update to a target mdBoard version.
    UpdatePlan {
        #[arg(long)]
        to: String,
        #[command(flatten)]
        auth: AuthArgs,
    },
    /// Audit prompt access.
    Audit {
        #[command(subcommand)]
        command: AuditCommand,
    },
    /// Configure the new-iteration audit scan.
    AutoAudit {
        #[command(subcommand)]
        command: AutoAuditCommand,
    },
    /// Inspect artefact manifests.
    Artefact {
        #[command(subcommand)]
        command: ArtefactCommand,
    },
    /// Ongoing goal markers.
    Goal {
        #[command(subcommand)]
        command: GoalCommand,
    },
    /// Fast-track a refined intent to the roadmap as a solo owner.
    FastTrack {
        id: String,
        #[command(flatten)]
        estimate: EstimateArgs,
    },
    /// Card visibility.
    Visibility {
        #[command(subcommand)]
        command: VisibilityCommand,
    },
    /// Changelog maintenance.
    Changelog {
        #[command(subcommand)]
        command: ChangelogCommand,
    },
    /// Push nightly and mirror it.
    Push {
        #[arg(long, default_value = "public")]
        profile: String,
        /// Confirm the public target's first/empty history replacement.
        #[arg(long)]
        confirm_first_push: bool,
        /// Allow replacing existing public target history with a receipt.
        #[arg(long)]
        allow_existing: bool,
        #[command(flatten)]
        auth: AuthArgs,
    },
    /// Explain delegated lifecycle operations.
    Explain,
    /// Suggest lifecycle actions from current state.
    NextActions,
    /// Branch policy commands.
    Branch {
        #[command(subcommand)]
        command: BranchCommand,
    },
    /// Version metadata commands.
    Version {
        #[command(subcommand)]
        command: VersionCommand,
    },
    /// Tag metadata commands.
    Tag {
        #[command(subcommand)]
        command: TagCommand,
    },
    /// Build metadata commands.
    Build {
        #[command(subcommand)]
        command: BuildCommand,
    },
    /// List card kinds.
    Kinds,
    /// Print a complete context-exhaustion handover prompt.
    HandoverPrompt { card: Option<String> },
    /// List archived cards.
    Archived,
    /// Sandbox branch operations.
    Sandbox {
        #[command(subcommand)]
        command: SandboxCommand,
    },
    /// Rotation operations.
    Rotation {
        #[command(subcommand)]
        command: RotationCommand,
    },
    /// Record the agent quality-gate result for a draft/refine card.
    QualityGate {
        card: String,
        #[arg(long)]
        passed: bool,
        #[arg(long = "finding")]
        findings: Vec<String>,
    },
    /// Record a decision with the alternatives that were offered.
    Decision {
        #[command(subcommand)]
        command: DecisionCommand,
    },
    /// Open, close and list questionnaire questions.
    Question {
        #[command(subcommand)]
        command: QuestionnaireCommand,
    },
    /// Return the next dependency-ready task in a batch.
    Next { batch: String },
    /// Summarise a batch and its task progress.
    BatchStatus { batch: String },
    /// Open an idea for refinement.
    Refine {
        /// Card id, or use --ids to refine several cards in one invocation.
        id: Option<String>,
        /// Comma-separated ids and ranges, e.g. '#4062,#4063,#4064-#4085'.
        #[arg(long)]
        ids: Option<String>,
        #[command(flatten)]
        auth: AuthArgs,
    },
    /// Pitch a refined idea to the consortium.
    Pitch {
        /// Card id, or use --ids to pitch several cards in one invocation.
        id: Option<String>,
        /// Comma-separated ids and ranges, e.g. '#4062,#4063,#4064-#4085'.
        #[arg(long)]
        ids: Option<String>,
        #[arg(long)]
        force_quality_gate: bool,
        #[arg(long)]
        reason: Option<String>,
        #[command(flatten)]
        auth: AuthArgs,
    },
    /// Accept a pitched intent card and promote it to a batch.
    Accept {
        /// Card id, or use --ids to accept several cards in one invocation.
        id: Option<String>,
        #[arg(long)]
        ids: Option<String>,
        #[command(flatten)]
        auth: AuthArgs,
    },
    /// Reject a pitched idea.
    RejectIdea {
        id: String,
        #[arg(long)]
        reason: String,
        #[command(flatten)]
        auth: AuthArgs,
    },
    /// Park a refined idea back to spark.
    Park {
        id: String,
        #[arg(long)]
        reason: String,
        #[command(flatten)]
        auth: AuthArgs,
    },
    /// Reopen a rejected idea as a spark.
    Reopen {
        id: String,
        #[arg(long)]
        reason: String,
        #[command(flatten)]
        auth: AuthArgs,
    },
    /// Estimate a batch before roadmap.
    Estimate {
        /// Card id, or use --ids to estimate several batches in one invocation.
        id: Option<String>,
        #[arg(long)]
        ids: Option<String>,
        #[command(flatten)]
        estimate: EstimateArgs,
    },
    /// Replace an estimate with a reason.
    Reestimate {
        id: String,
        #[command(flatten)]
        estimate: EstimateArgs,
        #[arg(long)]
        reason: String,
        #[command(flatten)]
        auth: AuthArgs,
    },
    /// Commit an estimated batch to the roadmap.
    Roadmap {
        /// Card id, or use --ids to roadmap several batches in one invocation.
        id: Option<String>,
        #[arg(long)]
        ids: Option<String>,
        #[command(flatten)]
        auth: AuthArgs,
    },
    /// Remove a batch from the roadmap.
    Unroadmap {
        id: String,
        #[command(flatten)]
        auth: AuthArgs,
    },
    /// Move a roadmap batch to breakdown.
    Breakdown {
        id: String,
        #[command(flatten)]
        auth: AuthArgs,
    },
    /// Abort breakdown and return to roadmap.
    AbortBreakdown {
        id: String,
        #[arg(long)]
        reason: String,
        #[command(flatten)]
        auth: AuthArgs,
    },
    /// Start implementation after clarification.
    Start {
        /// Card id, or use --ids to start several batches in one invocation.
        id: Option<String>,
        #[arg(long)]
        ids: Option<String>,
        #[command(flatten)]
        auth: AuthArgs,
    },
    /// Move a doing batch to handover.
    Handover { id: String },
    /// Commit the current working tree and print the commit SHA.
    Commit {
        #[arg(short, long)]
        message: String,
        /// Commit identity class: human, agent or mdboard.
        #[arg(long, value_enum)]
        identity: Option<CommitClass>,
        /// Human actor for human identity; defaults to the executing actor.
        #[arg(long = "as", value_name = "ACTOR")]
        as_actor: Option<String>,
        /// Allow committing board-only changes while no iteration is open.
        #[arg(long)]
        allow_no_iteration: bool,
        #[command(flatten)]
        auth: AuthArgs,
    },
    /// Move a pending task to working.
    Work { id: String },
    /// Complete a working task with its commit.
    Done {
        /// Task id, or use --ids when several tasks share one commit.
        id: Option<String>,
        #[arg(long)]
        ids: Option<String>,
        #[arg(long)]
        commit: String,
    },
    /// Move a working task to error.
    Fail {
        id: String,
        #[arg(long)]
        reason: String,
    },
    /// Recover an error task to pending.
    Recover {
        id: String,
        #[command(flatten)]
        auth: AuthArgs,
    },
    /// Task operations.
    Task {
        #[command(subcommand)]
        command: TaskCommand,
    },
    /// Stakeholder vote operations.
    Vote {
        #[command(subcommand)]
        command: VoteCommand,
    },
    /// Stakeholder seat operations.
    Stakeholder {
        #[command(subcommand)]
        command: StakeholderCommand,
    },
    /// Guardian and co-guardian operations.
    Guardian {
        #[command(subcommand)]
        command: GuardianCommand,
    },
    /// Standing-order operations.
    Order {
        #[command(subcommand)]
        command: OrderCommand,
    },
    /// Mirror a private checkout to a public target with exclusions.
    Mirror {
        #[arg(long)]
        profile: Option<String>,
        #[arg(long)]
        to: Option<String>,
        #[arg(long)]
        branch: Option<String>,
        #[arg(long)]
        dry_run: bool,
        #[arg(long)]
        push: bool,
        #[arg(long)]
        force: bool,
        #[arg(long)]
        confirm_first_push: bool,
        /// Force an orphan snapshot and release tag.
        #[arg(long)]
        snapshot: bool,
        /// Allow replacing existing target history without a prior receipt.
        #[arg(long)]
        allow_existing: bool,
        /// Release tag to create on the snapshot.
        #[arg(long)]
        tag: Option<String>,
        /// Human owner authorising this publish.
        #[arg(long)]
        authorised_by: Option<String>,
        /// Authorisation statement.
        #[arg(long)]
        authorization: Option<String>,
    },
    /// Record a human review artifact for a batch.
    Review {
        batch: String,
        #[arg(long)]
        reviewer: String,
        #[arg(long)]
        authored_by: String,
        #[arg(long, value_parser = parse_verdict)]
        verdict: Verdict,
        #[arg(long = "finding", value_name = "ID:TEXT")]
        findings: Vec<String>,
        #[arg(long)]
        round: Option<u32>,
        #[arg(long)]
        force_owner_review: bool,
        #[arg(long)]
        reason: Option<String>,
    },
    /// Review every batch currently in handover in one command.
    ReviewAggregate {
        #[arg(long)]
        reviewer: String,
        #[arg(long)]
        authored_by: String,
        #[arg(long, value_parser = parse_verdict)]
        verdict: Verdict,
        #[arg(long = "finding")]
        findings: Vec<String>,
        #[arg(long)]
        force_owner_review: bool,
        #[arg(long)]
        reason: Option<String>,
        #[arg(long)]
        dry_run: bool,
    },
    /// Request changes on a pitch or a handover batch.
    RequestChanges {
        id: String,
        #[arg(long)]
        reason: String,
        #[command(flatten)]
        auth: AuthArgs,
    },
    /// Complete a reviewed batch.
    Complete {
        id: String,
        #[command(flatten)]
        auth: AuthArgs,
    },
    /// Block a batch.
    Block {
        id: String,
        #[arg(long)]
        reason: String,
        #[command(flatten)]
        auth: AuthArgs,
    },
    /// Return a blocked batch to its previous state.
    Unblock {
        id: String,
        #[command(flatten)]
        auth: AuthArgs,
    },
    /// Cancel an idea or batch.
    Cancel {
        id: String,
        #[arg(long)]
        reason: String,
        #[command(flatten)]
        auth: AuthArgs,
    },
    /// Upstream iteration operations.
    Upstream {
        #[command(subcommand)]
        command: UpstreamCommand,
    },
    /// Meeting gates.
    Meeting {
        #[command(subcommand)]
        command: MeetingCommand,
    },
    /// Print flow counts.
    Stats,
    /// Show the configured actors.
    Whoami,
    /// Inspect and verify owner-approved plugin manifests.
    Plugin {
        #[command(subcommand)]
        command: PluginCommand,
    },
}

#[derive(Debug, Subcommand)]
enum PluginCommand {
    /// List configured plugins without executing them.
    List,
    /// Verify plugin commands against their pinned SHA-256.
    Verify {
        /// Plugin name; defaults to all configured plugins.
        name: Option<String>,
    },
    /// Write mdboard-plugins.lock from the owner-approved configuration.
    Lock,
}

const PLUGIN_LOCK: &str = "mdboard-plugins.lock";

#[derive(Debug, Clone, Serialize, Deserialize)]
struct PluginLock {
    schema: u32,
    #[serde(default)]
    plugins: Vec<PluginLockEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct PluginLockEntry {
    name: String,
    kind: String,
    version: String,
    command: String,
    sha256: String,
    #[serde(default)]
    capabilities: Vec<String>,
    approved_by: String,
    approved_commit: String,
}

#[derive(Debug, Subcommand)]
enum AuditCommand {
    /// Print the embedded audit template.
    Template {
        #[arg(long = "template-version")]
        version: Option<String>,
        #[arg(long)]
        raw: bool,
    },
    /// Render the prompt for one audit card and record that it was read.
    Prompt {
        id: String,
        #[arg(long)]
        raw: bool,
    },
    /// Execute an audit result: store report/findings, create fixes, hand over.
    Execute {
        audit: String,
        #[arg(long)]
        report: PathBuf,
        #[arg(long)]
        findings: Option<PathBuf>,
    },
    /// Store an audit report and optional findings with the audit card.
    Report {
        audit: String,
        #[arg(long)]
        report: PathBuf,
        #[arg(long)]
        findings: Option<PathBuf>,
    },
    /// Create ranked fix cards from a findings JSON file, applying the cap.
    Fixes {
        audit: String,
        #[arg(long)]
        findings: PathBuf,
    },
    /// Create a fix card from an audit finding.
    Fix {
        audit: String,
        #[arg(long)]
        title: String,
        #[arg(long)]
        body_file: PathBuf,
    },
}

#[derive(Debug, Subcommand)]
enum AutoAuditCommand {
    Enable {
        #[command(flatten)]
        auth: AuthArgs,
    },
    Disable {
        #[command(flatten)]
        auth: AuthArgs,
    },
    Cap {
        value: usize,
        #[command(flatten)]
        auth: AuthArgs,
    },
    Status,
    Discover,
    Plan {
        #[arg(long)]
        dry_run: bool,
        #[command(flatten)]
        auth: AuthArgs,
    },
    Now {
        #[command(flatten)]
        auth: AuthArgs,
    },
}

#[derive(Debug, Subcommand)]
enum ArtefactCommand {
    /// Parse and print an artefact manifest.
    Show {
        path: PathBuf,
        #[arg(long)]
        prompts: bool,
        #[arg(long)]
        references: bool,
    },
    /// Create a local artefact scaffold.
    New {
        /// Exact `provider/name`; one slash, each segment alphanumeric plus `-_.`.
        id: String,
        #[arg(long)]
        description: Option<String>,
        #[arg(long, default_value = "docs/artefact")]
        output: String,
        #[arg(long, default_value = "mdbook")]
        format: String,
        #[arg(long)]
        force: bool,
    },
    /// List local artefact manifests.
    List,
    /// Report installed artefact freshness.
    Status,
    /// Suggest artefacts from a registry index.
    Suggest {
        registry: PathBuf,
        #[arg(long)]
        project_type: Option<String>,
        #[arg(long)]
        language: Option<String>,
    },
    /// Write a local prompt override.
    Customize {
        path: PathBuf,
        #[arg(long)]
        prompt: String,
        #[arg(long)]
        body_file: PathBuf,
    },
    /// Validate an artefact manifest. IDs must be exactly `provider/name`.
    Verify { path: PathBuf },
    /// Resolve and lock an artefact source.
    Install { path: PathBuf },
    /// Generate or verify a registry index.
    Index {
        dir: PathBuf,
        #[arg(long)]
        check: bool,
    },
    /// Print the artefact manifest schema and id grammar.
    Schema,
}

#[derive(Debug, Subcommand)]
enum GoalCommand {
    Show {
        batch: String,
    },
    Remove {
        batch: String,
        #[arg(long)]
        reason: String,
        #[command(flatten)]
        auth: AuthArgs,
    },
}

#[derive(Debug, Subcommand)]
enum VisibilityCommand {
    Set {
        id: String,
        value: String,
        #[command(flatten)]
        auth: AuthArgs,
    },
}

#[derive(Debug, Subcommand)]
enum ChangelogCommand {
    Backfill {
        #[arg(long)]
        apply: bool,
    },
    Show {
        #[arg(long)]
        since: Option<String>,
        #[arg(long)]
        until: Option<String>,
    },
    Migrate,
    Check,
}

#[derive(Debug, Subcommand)]
enum BranchCommand {
    Show,
    Switch {
        #[command(flatten)]
        auth: AuthArgs,
    },
}

#[derive(Debug, Subcommand)]
enum VersionCommand {
    Show,
    Bump {
        #[arg(value_enum)]
        part: versioning::Part,
        #[command(flatten)]
        auth: AuthArgs,
    },
    Set {
        version: String,
        #[command(flatten)]
        auth: AuthArgs,
    },
    Forecast {
        #[arg(long)]
        next: bool,
    },
    CloseIteration {
        #[command(flatten)]
        auth: AuthArgs,
    },
    PrepareBuild,
    #[command(name = "check")]
    Check {
        #[arg(long)]
        fresh: bool,
    },
}

#[derive(Debug, Subcommand)]
enum TagCommand {
    Show,
    Sync,
    Set {
        tag: String,
        #[command(flatten)]
        auth: AuthArgs,
    },
}

#[derive(Debug, Subcommand)]
enum BuildCommand {
    Metadata,
    Release,
}

#[derive(Debug, Args)]
struct AuthArgs {
    /// Human actor who authorised a agent-executed gate.
    #[arg(long)]
    authorised_by: Option<String>,
    /// The human's authorisation statement.
    #[arg(long)]
    authorization: Option<String>,
}

#[derive(Debug, Subcommand)]
enum DecisionCommand {
    /// Record a decision taken through a questionnaire.
    Record {
        card: String,
        #[arg(long)]
        chosen: String,
        #[arg(long = "alternative", required = true)]
        alternatives: Vec<String>,
        #[arg(long)]
        recommendation: Option<String>,
        /// Record an answer the agent applied as a default, not a human decision.
        #[arg(long = "agent-default")]
        agent_default: bool,
        #[arg(long)]
        rationale: Option<String>,
        #[arg(long)]
        supersedes: Option<String>,
        #[command(flatten)]
        auth: AuthArgs,
    },
    /// List the decisions recorded for a card.
    List { card: String },
}

#[derive(Debug, Subcommand)]
enum QuestionnaireCommand {
    /// Open a question and return its id.
    Open {
        card: String,
        #[arg(long)]
        text: String,
        #[arg(long)]
        id: Option<String>,
    },
    /// Close an open question.
    Close {
        card: String,
        question: String,
        #[arg(long)]
        resolution: String,
        #[arg(long)]
        notes: Option<String>,
        #[arg(long)]
        decision: Option<String>,
    },
    /// List open questions.
    List { card: Option<String> },
}

#[derive(Debug, Args)]
struct EstimateArgs {
    #[arg(long)]
    tokens_optimistic: f64,
    #[arg(long)]
    tokens_realistic: f64,
    #[arg(long)]
    tokens_pessimistic: f64,
    #[arg(long)]
    agent_hours_optimistic: f64,
    #[arg(long)]
    agent_hours_realistic: f64,
    #[arg(long)]
    agent_hours_pessimistic: f64,
}

#[derive(Debug, Subcommand)]
enum TaskCommand {
    /// Create a task during breakdown.
    New {
        parent: String,
        title: String,
        #[arg(long, default_value = "")]
        body: String,
        #[arg(long = "depends-on")]
        depends_on: Vec<String>,
    },
    /// Move a pending task to working.
    Work { id: String },
    /// Complete a working task with its commit.
    Done {
        id: String,
        #[arg(long)]
        commit: String,
    },
    /// Move a working task to error.
    Fail {
        id: String,
        #[arg(long)]
        reason: String,
    },
    /// Recover an error task to pending.
    Recover {
        id: String,
        #[command(flatten)]
        auth: AuthArgs,
    },
}

#[derive(Debug, Subcommand)]
enum MeetingCommand {
    /// List pending, deferred and all meetings.
    List,
    /// Open an on-demand meeting gate.
    Open {
        #[arg(value_parser = parse_meeting_kind)]
        kind: mdboard_core::process::MeetingKind,
        #[arg(long)]
        batch: String,
        #[arg(long, default_value = "")]
        trigger: String,
    },
    /// Clarification questions.
    Question {
        #[command(subcommand)]
        command: QuestionCommand,
    },
    /// Resolve a clarification question.
    Resolve { meeting: String, question: String },
    /// Accept a meeting gate.
    Accept { meeting: String },
    /// Defer a meeting gate.
    Defer {
        meeting: String,
        #[arg(long)]
        until: String,
    },
    /// Dismiss a meeting gate with a reason.
    Dismiss {
        meeting: String,
        #[arg(long)]
        reason: String,
    },
}

#[derive(Debug, Subcommand)]
enum QuestionCommand {
    /// Add a clarification question.
    Add { meeting: String, text: String },
    /// Resolve a clarification question.
    Resolve { meeting: String, question: String },
}

#[derive(Debug, Subcommand)]
enum UpstreamCommand {
    /// Open the one active upstream iteration.
    Start {
        /// Base revision; defaults to HEAD.
        #[arg(long, default_value = "HEAD")]
        base: String,
    },
    /// Show the current upstream iteration.
    Status,
    /// Renew the writer lease.
    Renew {
        #[arg(long, default_value_t = 12)]
        hours: i64,
    },
    /// Clear the writer lease; owner only.
    Clear,
    /// Close the open iteration: version, merge, and push upstream/nightly.
    Close {
        #[command(flatten)]
        auth: AuthArgs,
    },
    /// Open the next upstream iteration.
    Open {
        #[arg(long, default_value = "HEAD")]
        base: String,
    },
    /// Push the upstream branch to its configured remote.
    Push {
        #[arg(long)]
        dry_run: bool,
        #[command(flatten)]
        auth: AuthArgs,
    },
    /// Merge the open iteration into nightly; owner or delegated owner.
    Merge {
        #[command(flatten)]
        auth: AuthArgs,
    },
    /// Release nightly into stable; owner or delegated owner.
    Release {
        #[command(flatten)]
        auth: AuthArgs,
    },
}

fn run_plugin_command(ctx: &CliRef, command: PluginCommand) -> Result<()> {
    let loaded = ProcessLoaded::load(ctx.root)?;
    let lock = load_plugin_lock(ctx.root)?;
    let mut failed = false;
    match command {
        PluginCommand::List => {
            if loaded.plugins.is_empty() {
                println!("no plugins configured");
            } else if ctx.json {
                let entries = loaded
                    .plugins
                    .iter()
                    .map(|(name, plugin)| {
                        serde_json::json!({
                            "name": name,
                            "kind": plugin.kind,
                            "version": plugin.version,
                            "enabled": plugin.enabled,
                            "network": plugin.network,
                            "locked": lock.as_ref().is_some_and(|lock| lock.plugins.iter().any(|entry| entry.name == *name)),
                            "digest": plugin_digest(&plugin_path(ctx.root, plugin), &plugin.sha256),
                        })
                    })
                    .collect::<Vec<_>>();
                println!("{}", serde_json::to_string_pretty(&entries)?);
            } else {
                for (name, plugin) in &loaded.plugins {
                    println!(
                        "{name}: {} {} (enabled={}, network={}, locked={}, digest={})",
                        plugin.kind,
                        plugin.version,
                        plugin.enabled,
                        plugin.network,
                        lock.as_ref().is_some_and(|lock| lock
                            .plugins
                            .iter()
                            .any(|entry| entry.name == *name)),
                        plugin_digest(&plugin_path(ctx.root, plugin), &plugin.sha256)
                    );
                }
            }
        }
        PluginCommand::Verify { name } => {
            let mut matched = false;
            for (plugin_name, plugin) in &loaded.plugins {
                if name.as_deref().is_some_and(|filter| filter != plugin_name) {
                    continue;
                }
                matched = true;
                let digest = plugin_digest(&plugin_path(ctx.root, plugin), &plugin.sha256);
                let locked = lock.as_ref().is_some_and(|lock| {
                    lock.plugins.iter().any(|entry| {
                        entry.name == *plugin_name
                            && entry.sha256.eq_ignore_ascii_case(&plugin.sha256)
                    })
                });
                if digest != "ok" || !locked {
                    failed = true;
                    println!("{plugin_name}: digest={digest} locked={locked}");
                } else {
                    println!("{plugin_name}: ok");
                }
            }
            if let Some(filter) = &name
                && !matched
            {
                failed = true;
                eprintln!("no plugin named `{filter}` is configured");
            }
        }
        PluginCommand::Lock => {
            let actor = require_actor(ctx.actor)?;
            let actors = Actors::load_optional(&loaded.process_root().join("actors.toml"))?;
            let owner = actors.get(&actor).is_some_and(|entry| {
                !entry.retired && entry.role_at_least(mdboard_core::actor::HumanRole::Maintainer)
            });
            if !owner {
                bail!("only the owner may write the plugin lockfile");
            }
            let commit = mdboard_git::state(ctx.root)
                .map(|state| state.commit)
                .unwrap_or_else(|_| "unversioned".to_owned());
            let entries = loaded
                .plugins
                .iter()
                .map(|(name, plugin)| PluginLockEntry {
                    name: name.clone(),
                    kind: plugin.kind.clone(),
                    version: plugin.version.clone(),
                    command: plugin.command.display().to_string(),
                    sha256: plugin.sha256.clone(),
                    capabilities: plugin.capabilities.clone(),
                    approved_by: actor.clone(),
                    approved_commit: commit.clone(),
                })
                .collect::<Vec<_>>();
            let lock = PluginLock {
                schema: 1,
                plugins: entries,
            };
            let path = ctx.root.join(PLUGIN_LOCK);
            let rendered = toml::to_string_pretty(&lock)?;
            mdboard_driver::process::write_contained_text(ctx.root, &path, &rendered)?;
            println!(
                "wrote {} ({} plugins, approved by {actor})",
                path.display(),
                lock.plugins.len()
            );
        }
    }
    if failed {
        bail!("plugin verification failed");
    }
    Ok(())
}

fn load_plugin_lock(root: &Path) -> Result<Option<PluginLock>> {
    let path = root.join(PLUGIN_LOCK);
    if !path.exists() {
        return Ok(None);
    }
    let text = std::fs::read_to_string(&path)?;
    let lock: PluginLock =
        toml::from_str(&text).with_context(|| format!("cannot parse {}", path.display()))?;
    if lock.schema != 1 {
        bail!("unsupported plugin lock schema {}", lock.schema);
    }
    Ok(Some(lock))
}

fn plugin_path(root: &Path, plugin: &mdboard_core::config::PluginConfig) -> PathBuf {
    if plugin.command.is_absolute() {
        plugin.command.clone()
    } else {
        root.join(&plugin.command)
    }
}

fn plugin_digest(path: &Path, expected: &str) -> &'static str {
    let Ok(bytes) = std::fs::read(path) else {
        return "missing";
    };
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    let actual = hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>();
    if actual.eq_ignore_ascii_case(expected) {
        "ok"
    } else {
        "mismatch"
    }
}

#[derive(Debug, serde::Serialize)]
struct ProcessFinding {
    level: &'static str,
    code: &'static str,
    message: String,
}

fn process_check(loaded: &ProcessLoaded, git: bool) -> Vec<ProcessFinding> {
    let mut findings = Vec::new();
    if project_version::pin_text(&loaded.root).is_some()
        && project_version::declared_pin(&loaded.root).is_none()
    {
        findings.push(ProcessFinding {
            level: "error",
            code: "VERSION-001",
            message: "mdboard.toml has a non-version `mdboard` value; set it to a released version"
                .to_owned(),
        });
    } else if let (Some(pin), Some(recorded)) = (
        project_version::declared_pin(&loaded.root),
        project_version::recorded_metadata(&loaded.root),
    ) && pin != recorded
    {
        findings.push(ProcessFinding {
            level: "error",
            code: "VERSION-001",
            message: format!(
                "mdboard.toml declares {pin} but MDBOARD records {recorded}; reconcile with `mdboard update --yes` or `mdboard update-plan --to <version>`"
            ),
        });
    }
    if guardian_is_linked(&loaded.root).is_ok_and(|linked| !linked) {
        findings.push(ProcessFinding {
            level: "error",
            code: "GUARD-001",
            message: format!(
                "guardian {} is not linked to any active human actor; run `mdboard guardian repair --email <actor-email> --reason <text>`",
                loaded.policy.guardian.email
            ),
        });
    }
    let goals_dir = loaded.process_root().join("goals");
    if goals_dir.is_dir() {
        for card in loaded.cards.iter().filter(|card| {
            card.kind == mdboard_core::process::Kind::Batch && card.state == ProcessState::Doing
        }) {
            let path = goals_dir.join(format!("{}.json", card.id.trim_start_matches('#')));
            let active = std::fs::read_to_string(&path)
                .is_ok_and(|text| text.contains("\"status\": \"active\""));
            if !active {
                findings.push(ProcessFinding {
                    level: "warning",
                    code: "GOAL-001",
                    message: format!("doing batch {} has no active goal marker", card.id),
                });
            }
        }
    }
    if let Some(today) = mdboard_driver::process::now()
        .get(..10)
        .and_then(|date| chrono::NaiveDate::parse_from_str(date, "%Y-%m-%d").ok())
    {
        let warning_days = i64::from(loaded.policy.stakeholders.seat_warning_days);
        for member in &loaded.policy.stakeholders.members {
            if let Ok(until) = chrono::NaiveDate::parse_from_str(&member.seat_until, "%Y-%m-%d")
                && today >= until - chrono::Duration::days(warning_days)
                && today <= until
            {
                findings.push(ProcessFinding {
                    level: "warning",
                    code: "STAKEHOLDER-001",
                    message: format!(
                        "stakeholder seat for {} expires on {}",
                        member.email, member.seat_until
                    ),
                });
            }
        }
    }
    for card in &loaded.cards {
        for label in &card.labels {
            if !mdboard_core::process::valid_label(label)
                || (mdboard_core::process::reserved_label(label)
                    && !card
                        .automatic_labels()
                        .iter()
                        .any(|automatic| automatic == label)
                    && !mdboard_core::process::is_classification_label(label))
            {
                // Reserved labels may only come from automatic construction or
                // the questionnaire classification; anything else is a defect.
                {
                    findings.push(ProcessFinding {
                        level: "error",
                        code: "LABEL-001",
                        message: format!("card {} carries invalid label `{label}`", card.id),
                    });
                }
            }
        }
        for automatic in card.automatic_labels() {
            if !card.labels.iter().any(|label| label == &automatic) {
                findings.push(ProcessFinding {
                    level: "error",
                    code: "LABEL-002",
                    message: format!("card {} is missing automatic label `{automatic}`", card.id),
                });
            }
        }
        if card.kind.is_intent()
            && loaded.questionnaire_required(card)
            && !loaded.questionnaire_complete(&card.id)
            && (card.state == ProcessState::Pitch || loaded.questionnaire_started(&card.id))
        {
            findings.push(ProcessFinding {
                level: "error",
                code: "REFINE-001",
                message: format!(
                    "card {} needs a completed refinement questionnaire for this cycle",
                    card.id
                ),
            });
        }
        if card.kind.is_intent()
            && ((loaded.questionnaire_required(card)
                && (card.state == ProcessState::Pitch || loaded.questionnaire_agreed(&card.id))
                && card.classification_labels().len() != 1)
                || card.classification_labels().len() > 1)
        {
            findings.push(ProcessFinding {
                level: "error",
                code: "CLASS-001",
                message: format!(
                    "card {} needs exactly one classification label (story, epic, task, docu, tech-debt)",
                    card.id
                ),
            });
        }
        if card.kind == mdboard_core::process::Kind::Audit {
            if !card.title.starts_with("Audit: ") {
                findings.push(ProcessFinding {
                    level: "error",
                    code: "AUDIT-001",
                    message: format!("audit card {} must be titled `Audit: ...`", card.id),
                });
            }
            if !card.body.contains("mdboard audit prompt") {
                findings.push(ProcessFinding {
                    level: "error",
                    code: "AUDIT-002",
                    message: format!("audit card {} must instruct reading the prompt", card.id),
                });
            }
        }
        if card.kind == mdboard_core::process::Kind::Fix {
            if !card.title.starts_with("Fix: ") {
                findings.push(ProcessFinding {
                    level: "error",
                    code: "FIX-001",
                    message: format!("fix card {} must be titled `Fix: ...`", card.id),
                });
            }
            let audit = card
                .depends_on
                .first()
                .and_then(|id| loaded.cards.iter().find(|candidate| &candidate.id == id));
            if card.depends_on.len() != 1
                || audit.is_none_or(|audit| audit.kind != mdboard_core::process::Kind::Audit)
            {
                findings.push(ProcessFinding {
                    level: "error",
                    code: "FIX-002",
                    message: format!("fix card {} must depend on exactly one audit card", card.id),
                });
            }
        }
    }
    match Actors::load_optional(&loaded.process_root().join("actors.toml")) {
        Err(error) => findings.push(ProcessFinding {
            level: "error",
            code: "ACTOR-000",
            message: format!("cannot load actors.toml: {error}"),
        }),
        Ok(actors) => {
            for (name, actor) in &actors.actors {
                if actor.legacy_git_name.is_some() || actor.legacy_git_email.is_some() {
                    findings.push(ProcessFinding {
                    level: "warning",
                    code: "ACTOR-002",
                    message: format!(
                        "actor `{name}` has legacy git_name/git_email; run `mdboard person git {name} --name ... --email ...`"
                    ),
                });
                }
                if actor.has_role("member") || actor.has_role("agent") {
                    findings.push(ProcessFinding {
                    level: "error",
                    code: "ACTOR-001",
                    message: format!("actor `{name}` still has a legacy member/agent role; run `mdboard migrate --yes`"),
                });
                }
                if actor.kind == mdboard_core::actor::ActorKind::Agent
                    && (actor.has_role("owner") || actor.has_role("reviewer"))
                {
                    findings.push(ProcessFinding {
                        level: "error",
                        code: "ACTOR-002",
                        message: format!("agent actor `{name}` has a human role"),
                    });
                }
            }
        }
    }
    let decision_events = loaded
        .events
        .iter()
        .filter(|event| event.action == DECISION_ACTION)
        .collect::<Vec<_>>();
    for event in &decision_events {
        if let Some(card) = &event.card
            && !loaded.cards.iter().any(|known| &known.id == card)
        {
            findings.push(ProcessFinding {
                level: "error",
                code: "DECISION-001",
                message: format!("decision {} references unknown card {card}", event.id),
            });
        }
        let Ok(record) = DecisionRecord::from_event(event) else {
            continue;
        };
        if let Some(previous) = &record.supersedes {
            match loaded.events.iter().find(|known| &known.id == previous) {
                None => findings.push(ProcessFinding {
                    level: "error",
                    code: "DECISION-002",
                    message: format!("decision {} supersedes unknown event {previous}", event.id),
                }),
                Some(previous_event) => {
                    if previous_event.action != DECISION_ACTION {
                        findings.push(ProcessFinding {
                            level: "error",
                            code: "DECISION-002",
                            message: format!(
                                "decision {} supersedes {} which is not a decision",
                                event.id, previous
                            ),
                        });
                    }
                    if previous_event.card != event.card {
                        findings.push(ProcessFinding {
                            level: "error",
                            code: "DECISION-002",
                            message: format!(
                                "decision {} supersedes a decision on another card",
                                event.id
                            ),
                        });
                    }
                    if previous_event.at >= event.at {
                        findings.push(ProcessFinding {
                            level: "error",
                            code: "DECISION-002",
                            message: format!(
                                "decision {} must supersede an earlier decision",
                                event.id
                            ),
                        });
                    }
                }
            }
        }
    }
    let active = loaded
        .cards
        .iter()
        .filter(|card| {
            card.kind == mdboard_core::process::Kind::Batch
                && matches!(card.state, ProcessState::Breakdown | ProcessState::Doing)
        })
        .collect::<Vec<_>>();
    if active.len() > 1 {
        findings.push(ProcessFinding {
            level: "error",
            code: "PROC-001",
            message: format!(
                "{} batches are active ({}); only one may be in breakdown/doing",
                active.len(),
                active
                    .iter()
                    .map(|card| card.id.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        });
    }
    let working = loaded
        .cards
        .iter()
        .filter(|card| {
            card.kind == mdboard_core::process::Kind::Task && card.state == ProcessState::Working
        })
        .collect::<Vec<_>>();
    if working.len() > 1 {
        findings.push(ProcessFinding {
            level: "error",
            code: "PROC-002",
            message: format!(
                "{} tasks are working ({}); only one may be working",
                working.len(),
                working
                    .iter()
                    .map(|card| card.id.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        });
    }
    if loaded.roadmap_count() > loaded.roadmap_limit() {
        findings.push(ProcessFinding {
            level: "error",
            code: "PROC-003",
            message: format!(
                "roadmap has {} batches but the limit is {}",
                loaded.roadmap_count(),
                loaded.roadmap_limit()
            ),
        });
    }
    if git
        && let Some(iteration) = loaded
            .upstream
            .as_ref()
            .filter(|iteration| iteration.status == mdboard_core::process::IterationStatus::Open)
    {
        let expired = chrono::DateTime::parse_from_rfc3339(&iteration.lease_expires)
            .map_or(true, |expires| expires <= chrono::Utc::now());
        if expired {
            findings.push(ProcessFinding {
                level: "error",
                code: "UPSTREAM-001",
                message: format!(
                    "upstream iteration {} writer lease expired at {}",
                    iteration.iteration, iteration.lease_expires
                ),
            });
        }
        if let Ok(branch) = mdboard_git::current_branch(&loaded.root)
            && branch != loaded.policy.branches.upstream
        {
            findings.push(ProcessFinding {
                level: "error",
                code: "UPSTREAM-002",
                message: format!(
                    "current branch `{branch}` is not the upstream branch `{}`",
                    loaded.policy.branches.upstream
                ),
            });
        }
        if let Ok(dirty) = mdboard_git::is_dirty(&loaded.root)
            && dirty
        {
            findings.push(ProcessFinding {
                level: "warning",
                code: "UPSTREAM-003",
                message: "the working tree has uncommitted changes".to_owned(),
            });
        }
        match mdboard_git::dirty_paths(&loaded.root) {
            Ok(paths) => {
                let board_prefix = std::path::Path::new(&loaded.paths.root)
                    .strip_prefix(&loaded.root)
                    .map(|path| path.to_string_lossy().replace('\\', "/"))
                    .unwrap_or_else(|_| loaded.paths.root.clone());
                let board_path = |name: &str| {
                    std::path::Path::new(&board_prefix)
                        .join(name)
                        .to_string_lossy()
                        .replace('\\', "/")
                };
                let owner_only = [
                    "LICENSE".to_owned(),
                    "NOTICE".to_owned(),
                    "mdboard.toml".to_owned(),
                    board_path("actors.toml"),
                    board_path("roadmap-override.md"),
                ];
                for path in paths {
                    if owner_only.iter().any(|owned| owned == &path) {
                        findings.push(ProcessFinding {
                            level: "error",
                            code: "OWNER-001",
                            message: format!("owner-only file changed: `{path}`"),
                        });
                    }
                }
            }
            Err(error) => findings.push(ProcessFinding {
                level: "error",
                code: "GIT-PATHS",
                message: format!("cannot inspect changed paths: {error:#}"),
            }),
        }
    }
    for card in &loaded.cards {
        if card.state == ProcessState::Completed {
            let Some(report) = &card.report else {
                findings.push(ProcessFinding {
                    level: "error",
                    code: "PROC-004",
                    message: format!("completed batch {} has no report", card.id),
                });
                continue;
            };
            if !loaded.root.join(report).exists() {
                findings.push(ProcessFinding {
                    level: "error",
                    code: "PROC-005",
                    message: format!("completed batch {} report is missing: {report}", card.id),
                });
            }
            if loaded
                .accepted_review_for(&card.id, &card.initiator)
                .is_none()
            {
                findings.push(ProcessFinding {
                    level: "error",
                    code: "PROC-006",
                    message: format!(
                        "completed batch {} has no independent accepted review",
                        card.id
                    ),
                });
            }
        }
    }
    findings.extend(layout_findings(loaded));
    findings.extend(attachment_findings(loaded));
    findings
}

fn layout_findings(loaded: &ProcessLoaded) -> Vec<ProcessFinding> {
    const DIRS: &[&str] = &[
        "cards",
        "events",
        "meetings",
        "reviews",
        "reports",
        "attachments",
        "votes",
        "orders",
        "site",
        "goals",
        "mirror",
        "updates",
        "artefacts",
        "releases",
    ];
    const FILES: &[&str] = &[
        "upstream.md",
        "roadmap-override.md",
        "actors.toml",
        "mirror.toml",
        "rotations.toml",
        "artefacts.lock.toml",
    ];
    let root = loaded.process_root();
    let mut findings = Vec::new();
    if !root.is_dir() {
        findings.push(ProcessFinding {
            level: "error",
            code: "LAYOUT-002",
            message: format!("board root is missing: {}", root.display()),
        });
        return findings;
    }
    if !loaded.cards_dir().is_dir() {
        findings.push(ProcessFinding {
            level: "error",
            code: "LAYOUT-002",
            message: format!(
                "required directory is missing: {}",
                loaded.cards_dir().display()
            ),
        });
    }
    if !root.join("actors.toml").is_file() {
        findings.push(ProcessFinding {
            level: "error",
            code: "LAYOUT-002",
            message: format!(
                "required file is missing: {}",
                root.join("actors.toml").display()
            ),
        });
    }
    if let Ok(entries) = std::fs::read_dir(&root) {
        for entry in entries.flatten() {
            let path = entry.path();
            let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
                continue;
            };
            if name == ".DS_Store" {
                continue;
            }
            let allowed_dir = DIRS.contains(&name);
            let allowed_file = FILES.contains(&name);
            if !allowed_dir && !allowed_file {
                findings.push(ProcessFinding {
                    level: "error",
                    code: "LAYOUT-001",
                    message: format!(
                        "unexpected top-level board entry: {}",
                        relative_display(&loaded.root, &path)
                    ),
                });
            } else if allowed_dir && !path.is_dir() {
                findings.push(ProcessFinding {
                    level: "error",
                    code: "LAYOUT-001",
                    message: format!(
                        "board entry must be a directory: {}",
                        relative_display(&loaded.root, &path)
                    ),
                });
            } else if allowed_file && !path.is_file() {
                findings.push(ProcessFinding {
                    level: "error",
                    code: "LAYOUT-001",
                    message: format!(
                        "board entry must be a file: {}",
                        relative_display(&loaded.root, &path)
                    ),
                });
            }
        }
    }
    findings
}

fn attachment_findings(loaded: &ProcessLoaded) -> Vec<ProcessFinding> {
    let mut findings = Vec::new();
    let prefix = loaded.attachment_prefix();
    for card in &loaded.cards {
        let slug = card.id.trim_start_matches('#');
        let own_prefix = format!("{prefix}{slug}/");
        for reference in attachment_references(&card.body, &prefix) {
            if !reference.starts_with(&own_prefix) {
                findings.push(ProcessFinding {
                    level: "error",
                    code: "ATTACH-001",
                    message: format!(
                        "{} references an attachment outside its own directory: {reference}",
                        card.id
                    ),
                });
                continue;
            }
            let path = Path::new(&reference);
            if path
                .components()
                .any(|part| !matches!(part, std::path::Component::Normal(_)))
            {
                findings.push(ProcessFinding {
                    level: "error",
                    code: "ATTACH-002",
                    message: format!("{} has an unsafe attachment path: {reference}", card.id),
                });
                continue;
            }
            if !loaded.root.join(path).is_file() {
                findings.push(ProcessFinding {
                    level: "error",
                    code: "ATTACH-003",
                    message: format!("{} attachment is missing: {reference}", card.id),
                });
            }
        }
    }
    let attachments_root = loaded.attachments_root();
    if let Ok(entries) = std::fs::read_dir(&attachments_root) {
        for entry in entries.flatten() {
            let path = entry.path();
            let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
                continue;
            };
            if path.is_dir() {
                if loaded.find(&format!("#{name}")).is_none() {
                    findings.push(ProcessFinding {
                        level: "error",
                        code: "ATTACH-004",
                        message: format!(
                            "attachment directory has no card: {}",
                            relative_display(&loaded.root, &path)
                        ),
                    });
                }
            } else {
                findings.push(ProcessFinding {
                    level: "error",
                    code: "ATTACH-005",
                    message: format!(
                        "unexpected file directly under attachments root: {}",
                        relative_display(&loaded.root, &path)
                    ),
                });
            }
        }
    }
    if let Ok(entries) = std::fs::read_dir(loaded.cards_dir()) {
        for entry in entries.flatten() {
            if entry.path().is_dir() {
                findings.push(ProcessFinding {
                    level: "error",
                    code: "ATTACH-006",
                    message: format!(
                        "card directories are not supported; attachments belong under {}: {}",
                        relative_display(&loaded.root, &attachments_root),
                        relative_display(&loaded.root, &entry.path())
                    ),
                });
            }
        }
    }
    findings
}

fn attachment_references(body: &str, prefix: &str) -> Vec<String> {
    let mut references = Vec::new();
    let mut rest = body;
    while let Some(start) = rest.find(prefix) {
        let tail = &rest[start..];
        let end = tail
            .char_indices()
            .find(|(_, ch)| {
                ch.is_whitespace()
                    || matches!(ch, ')' | ']' | '>' | '<' | '"' | '\'' | '`' | ',' | ';')
            })
            .map_or(tail.len(), |(index, _)| index);
        let reference = tail[..end]
            .trim_end_matches(['.', ':', ',', ';'])
            .to_owned();
        if !reference.is_empty()
            && !reference.ends_with('/')
            && !reference.contains('<')
            && !reference.contains('>')
        {
            references.push(reference);
        }
        rest = &tail[end..];
    }
    references
}

fn relative_display(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .display()
        .to_string()
}

/// Migration commits must not absorb unrelated work.
fn ensure_migration_tree_clean(root: &Path, allowed: &[&str]) -> Result<()> {
    let status = std::process::Command::new("git")
        .current_dir(root)
        .args(["status", "--porcelain"])
        .output()?;
    let dirty = String::from_utf8_lossy(&status.stdout);
    if dirty
        .lines()
        .any(|line| !allowed.iter().any(|allowed| line.ends_with(allowed)))
    {
        bail!("unrelated changes present; commit or stash them before migration");
    }
    Ok(())
}

/// True when the working `mdboard.toml` is the residue of a migration that was
/// interrupted after writing schema 3, rather than an unrelated owner edit.
fn migration_config_is_residue(root: &Path) -> bool {
    let schema_of = |text: &str| {
        toml::from_str::<toml::Value>(text)
            .ok()
            .and_then(|value| value.get("schema").and_then(toml::Value::as_integer))
    };
    let working = std::fs::read_to_string(root.join("mdboard.toml"))
        .ok()
        .and_then(|text| schema_of(&text));
    let committed = std::process::Command::new("git")
        .current_dir(root)
        .args(["show", "HEAD:mdboard.toml"])
        .output()
        .ok()
        .filter(|output| output.status.success())
        .and_then(|output| schema_of(&String::from_utf8_lossy(&output.stdout)));
    working == Some(3) && committed == Some(2)
}

fn migrate_actor_roles(root: &Path, yes: bool, allow_config_change: bool) -> Result<()> {
    let path = actors_path(root)?;
    let canonical_root = root
        .canonicalize()
        .with_context(|| format!("cannot resolve {}", root.display()))?;
    let parent = path
        .parent()
        .ok_or_else(|| anyhow::anyhow!("actors path has no parent"))?;
    let canonical_parent = if parent.exists() {
        parent.canonicalize()?
    } else {
        parent
            .parent()
            .and_then(|grandparent| grandparent.canonicalize().ok())
            .unwrap_or_else(|| canonical_root.clone())
    };
    if !canonical_parent.starts_with(&canonical_root) {
        bail!(
            "the board root resolves outside the project; refusing to migrate {}",
            path.display()
        );
    }
    if !path.is_file() {
        return Ok(());
    }
    let text = std::fs::read_to_string(&path)?;
    let mut value: toml::Value = toml::from_str(&text)?;
    let Some(actors) = value.get_mut("actors").and_then(toml::Value::as_table_mut) else {
        return Ok(());
    };
    let mut changed = false;
    let mut migrated = Vec::new();
    for (name, actor) in actors.iter_mut() {
        let Some(table) = actor.as_table_mut() else {
            continue;
        };
        let kind = table
            .get("kind")
            .and_then(toml::Value::as_str)
            .unwrap_or("")
            .to_owned();
        if !table.contains_key("roles") {
            continue;
        }
        let legacy = table
            .get("roles")
            .and_then(toml::Value::as_array)
            .map(|values| {
                values
                    .iter()
                    .filter_map(|value| value.as_str())
                    .map(str::to_owned)
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        table.remove("roles");
        changed = true;
        if kind == "human" {
            let had_member = legacy.iter().any(|role| role == "member");
            let role = if legacy
                .iter()
                .any(|role| role == "owner" || role == "maintainer")
            {
                "maintainer"
            } else if legacy.iter().any(|role| role == "reviewer") || had_member {
                "reviewer"
            } else if legacy.iter().any(|role| role == "observer") {
                "observer"
            } else {
                "contributor"
            };
            table.insert("role".to_owned(), toml::Value::String(role.to_owned()));
            if had_member {
                migrated.push(name.clone());
            }
        }
    }
    let actors_relative = path
        .strip_prefix(root)
        .map(|relative| relative.to_string_lossy().replace('\\', "/"))
        .unwrap_or_else(|_| ".mdboard/actors.toml".to_owned());
    let staged: &[&str] = if allow_config_change {
        &["mdboard.toml", actors_relative.as_str()]
    } else {
        &[actors_relative.as_str()]
    };
    if !changed {
        // The schema bump may be the only pending change when the actor roles
        // were already migrated; commit it so HEAD stays loadable.
        if allow_config_change {
            commit_migration(root, staged)?;
        }
        return Ok(());
    }
    if !yes {
        bail!("actor role migration requires --yes");
    }
    ensure_migration_tree_clean(root, staged)?;
    std::fs::write(&path, toml::to_string_pretty(&value)?)?;
    commit_migration(root, staged)?;
    let reviews = ProcessLoaded::load(root)?.process_root().join("reviews");
    let Ok(entries) = std::fs::read_dir(&reviews) else {
        println!("mdboard migrate: actor roles migrated");
        return Ok(());
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|ext| ext.to_str()) != Some("md") {
            continue;
        }
        let text = std::fs::read_to_string(&path)?;
        if text.contains("migration_note:") {
            continue;
        }
        let Some(reviewer) = text
            .lines()
            .find_map(|line| line.strip_prefix("reviewer: "))
            .map(str::trim)
        else {
            continue;
        };
        if !migrated.iter().any(|name| name == reviewer) {
            continue;
        }
        let annotated = text.replace(
            "created_at:",
            "migration_note: \"actor role migrated from member to reviewer\"\ncreated_at:",
        );
        std::fs::write(&path, annotated)?;
    }
    println!("mdboard migrate: actor roles migrated");
    Ok(())
}

/// Commit the migrated configuration files together so HEAD is never a
/// half-migrated board (schema bumped without the matching actor roles).
fn commit_migration(root: &Path, candidates: &[&str]) -> Result<()> {
    let output = std::process::Command::new("git")
        .current_dir(root)
        .args(["status", "--porcelain"])
        .output()?;
    if !output.status.success() {
        bail!("cannot inspect the migration worktree");
    }
    let status = String::from_utf8_lossy(&output.stdout);
    let mut changed = Vec::new();
    for line in status.lines() {
        let Some(path) = line.get(3..).map(str::trim) else {
            continue;
        };
        if candidates.contains(&path) {
            changed.push(path.to_owned());
        }
    }
    if changed.is_empty() {
        return Ok(());
    }
    for path in &changed {
        let _ = std::process::Command::new("git")
            .current_dir(root)
            .args(["add", path])
            .status();
    }
    let mut args = vec![
        "-c",
        "user.name=mdboard",
        "-c",
        "user.email=no-reply@mdboard.io",
        "commit",
        "-m",
        "migrate to schema 3",
        "--",
    ];
    for path in &changed {
        args.push(path);
    }
    let committed = std::process::Command::new("git")
        .current_dir(root)
        .args(&args)
        .status()?;
    if !committed.success() {
        bail!(
            "migration changes could not be committed; commit them manually: {}",
            changed.join(", ")
        );
    }
    Ok(())
}

fn migrate_config(root: &Path, to: u32, yes: bool, dry_run: bool) -> Result<()> {
    if to != 3 {
        bail!("only schema 3 is supported");
    }
    let path = root.join("mdboard.toml");
    let text = std::fs::read_to_string(&path)
        .with_context(|| format!("cannot read {}", path.display()))?;
    let mut value: toml::Value =
        toml::from_str(&text).with_context(|| format!("cannot parse {}", path.display()))?;
    let table = value
        .as_table_mut()
        .context("mdboard.toml must be a table")?;
    let board_root = table
        .get("board")
        .and_then(|board| board.get("root"))
        .and_then(toml::Value::as_str)
        .unwrap_or(".mdboard");
    let canonical_root = root.canonicalize()?;
    let candidate = root.join(board_root);
    if let Some(existing) = candidate.ancestors().find(|path| path.exists())
        && !existing.canonicalize()?.starts_with(&canonical_root)
    {
        bail!("[board] root resolves outside the project; refusing to migrate");
    }
    let schema = table
        .get("schema")
        .and_then(toml::Value::as_integer)
        .unwrap_or(0);
    if schema == 3 {
        println!("mdboard migrate: already schema 3");
        if !dry_run {
            // Resume a migration that wrote the schema but never converted roles.
            // A dirty configuration is only tolerated when it is that residue;
            // an unrelated owner edit still refuses the resume.
            migrate_actor_roles(root, yes, migration_config_is_residue(root))?;
        }
        repair_review_rounds(root, yes, dry_run)?;
        return Ok(());
    }
    if schema != 2 {
        bail!("cannot migrate schema {schema} to 3");
    }
    let summary = migration::schema_summary(
        2,
        3,
        generated_version::VERSION,
        generated_version::BUILD_DATE,
    );
    print!("{}", summary.render());
    if dry_run {
        println!(
            "mdboard migrate: dry run, nothing written; would set schema 2 -> 3 in {}",
            path.display()
        );
        repair_review_rounds(root, yes, true)?;
        return Ok(());
    }
    if !yes {
        bail!("migration not executed; re-run with --yes to approve the summary");
    }
    // Refuse before mutating mdboard.toml, so a failed migration cannot leave
    // schema 3 written while the actors are still on the legacy format.
    let actors_relative = actors_path(root)
        .ok()
        .and_then(|path| {
            path.strip_prefix(root)
                .ok()
                .map(|relative| relative.to_string_lossy().replace('\\', "/"))
        })
        .unwrap_or_else(|| ".mdboard/actors.toml".to_owned());
    ensure_migration_tree_clean(root, &["mdboard.toml", actors_relative.as_str()])?;
    table.insert("schema".to_owned(), toml::Value::Integer(3));
    if !table.contains_key("stakeholders") {
        let mut stakeholders = toml::map::Map::new();
        stakeholders.insert("max_seats".to_owned(), toml::Value::Integer(5));
        stakeholders.insert("quorum_seats".to_owned(), toml::Value::Integer(3));
        stakeholders.insert("seat_term_days".to_owned(), toml::Value::Integer(365));
        stakeholders.insert("seat_warning_days".to_owned(), toml::Value::Integer(90));
        stakeholders.insert("members".to_owned(), toml::Value::Array(Vec::new()));
        table.insert("stakeholders".to_owned(), toml::Value::Table(stakeholders));
    }
    if !table.contains_key("guardian") {
        let mut guardian = toml::map::Map::new();
        guardian.insert("name".to_owned(), toml::Value::String("Owner".to_owned()));
        guardian.insert(
            "email".to_owned(),
            toml::Value::String("owner@example.com".to_owned()),
        );
        guardian.insert(
            "organisation".to_owned(),
            toml::Value::String(String::new()),
        );
        table.insert("guardian".to_owned(), toml::Value::Table(guardian));
    }
    let rendered = toml::to_string_pretty(&value)?;
    mdboard_driver::process::write_contained_text(root, &path, &rendered)
        .with_context(|| format!("cannot write {}", path.display()))?;
    migrate_actor_roles(root, yes, true)?;
    let loaded = ProcessLoaded::load(root)?;
    println!(
        "mdboard migrate: schema {} -> 3; stakeholders {} seats, guardian {}",
        schema, loaded.policy.stakeholders.max_seats, loaded.policy.guardian.email
    );
    repair_review_rounds(root, yes, dry_run)?;
    Ok(())
}

/// Rewrite review artifacts that still carry the legacy per-artifact round
/// counter to the handover round in which they were created.
fn repair_review_rounds(root: &Path, yes: bool, dry_run: bool) -> Result<()> {
    let loaded = ProcessLoaded::load(root)?;
    let repair = loaded.plan_review_round_repair()?;
    let mut batches: Vec<&str> = repair
        .rewrites
        .iter()
        .map(|rewrite| rewrite.batch.as_str())
        .collect();
    batches.sort_unstable();
    batches.dedup();
    if repair.rewrites.is_empty() {
        println!("mdboard migrate: review rounds already consistent");
    } else {
        println!(
            "Migration review rounds\ninstalled: {}\ntarget: {} ({})\n\nChanged:\n- Review rounds: {} artifact(s) in {} batch(es) are rewritten from the legacy per-artifact counter to the handover round in which they were created.\n  impact: `mdboard check` no longer reports PROC-006 for these batches\n  action: review the rewritten artifacts and commit them\n  risk: the round is derived from handover timestamps; ambiguous artifacts are refused instead of guessed",
            loaded.version.as_deref().unwrap_or("unknown"),
            generated_version::VERSION,
            generated_version::BUILD_DATE,
            repair.rewrites.len(),
            batches.len()
        );
        for rewrite in &repair.rewrites {
            println!(
                "  {} ({}): round {} -> {}",
                rewrite.review_id, rewrite.batch, rewrite.from, rewrite.to
            );
        }
        if dry_run {
            println!("mdboard migrate: dry run, nothing written");
            return Ok(());
        }
        if !yes {
            bail!("review round repair not executed; re-run with --yes to approve the summary");
        }
        loaded.apply_review_round_repair(&repair)?;
        println!(
            "mdboard migrate: {} review round(s) repaired",
            repair.rewrites.len()
        );
    }
    if !repair.kept_failing.is_empty() {
        println!(
            "mdboard migrate: left unchanged because the derived round holds a changes-required artifact: {}",
            repair.kept_failing.join(", ")
        );
    }
    Ok(())
}

fn governance_authorization(root: &Path, actor: Option<&str>, auth: &AuthArgs) -> Result<()> {
    let actor = actor.context("--actor is required for governance changes")?;
    let actors = Actors::load_optional(&actors_path(root)?)?;
    let entry = actors
        .get(actor)
        .with_context(|| format!("actor `{actor}` is not configured"))?;
    if entry.retired {
        bail!("actor `{actor}` is retired");
    }
    if actor_is_guardian(root, actor)? {
        return Ok(());
    }
    let authorised_by = auth.authorised_by.as_deref().context(
        "governance changes require the guardian or a co-guardian; provide --authorised-by and --authorization",
    )?;
    let statement = auth.authorization.as_deref().unwrap_or("").trim();
    if statement.is_empty() {
        bail!("--authorization is required for delegated governance changes");
    }
    if !actor_is_guardian(root, authorised_by)? {
        bail!("delegating actor must be the guardian or a co-guardian");
    }
    let mut loaded = ProcessLoaded::load(root)?;
    let event = mdboard_core::process::Event {
        id: loaded.next_event_id("governance-authorized", None),
        at: mdboard_driver::process::now(),
        action: "governance-authorized".to_owned(),
        card: None,
        from: None,
        to: None,
        actor: actor.to_owned(),
        executor: actor.to_owned(),
        authorised_by: Some(authorised_by.to_owned()),
        authorization: Some(statement.to_owned()),
        reason: None,
        commit: None,
        metadata: std::collections::BTreeMap::new(),
    };
    loaded.write_event(&event)?;
    Ok(())
}

fn active_human(root: &Path, actor: &str) -> Result<Option<mdboard_core::actor::Actor>> {
    let actors = Actors::load_optional(&actors_path(root)?)?;
    Ok(actors
        .get(actor)
        .filter(|entry| entry.kind == mdboard_core::actor::ActorKind::Human && !entry.retired)
        .cloned())
}

fn actor_is_guardian(root: &Path, actor: &str) -> Result<bool> {
    let Some(entry) = active_human(root, actor)? else {
        return Ok(false);
    };
    let loaded = ProcessLoaded::load(root)?;
    if entry.email.as_deref().is_some_and(|email| {
        email.eq_ignore_ascii_case(&loaded.policy.guardian.email)
            || loaded
                .policy
                .guardian
                .co_guardians
                .iter()
                .any(|co| email.eq_ignore_ascii_case(&co.email))
    }) {
        return Ok(true);
    }
    Ok(false)
}

fn actor_can_maintain(root: &Path, actor: &str) -> Result<bool> {
    if actor_is_guardian(root, actor)? {
        return Ok(true);
    }
    let Some(entry) = active_human(root, actor)? else {
        return Ok(false);
    };
    Ok(entry.role_at_least(mdboard_core::actor::HumanRole::Maintainer) || entry.has_role("owner"))
}

fn set_optional(table: &mut toml::map::Map<String, toml::Value>, key: &str, value: Option<&str>) {
    if let Some(value) = value {
        table.insert(key.to_owned(), toml::Value::String(value.to_owned()));
    } else {
        table.remove(key);
    }
}

/// Validate a guardian public key and return it with the fingerprint computed by
/// `ssh-keygen`. Rejects private keys and a declared fingerprint that does not
/// match the supplied key, so every guardian-key entry point shares one check.
fn validate_guardian_public_key(
    public_key: &str,
    declared_fingerprint: Option<&str>,
) -> Result<(String, String)> {
    let key = public_key.trim();
    if key.is_empty() {
        bail!("--ssh-key must not be empty");
    }
    if key.contains("PRIVATE KEY") || key.starts_with("-----BEGIN") {
        bail!("--ssh-key must be a public key, not a private key");
    }
    let mut child = std::process::Command::new("ssh-keygen")
        .args(["-lf", "-"])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .context("cannot run ssh-keygen")?;
    {
        use std::io::Write;
        let stdin = child
            .stdin
            .as_mut()
            .ok_or_else(|| anyhow::anyhow!("cannot open ssh-keygen stdin"))?;
        stdin.write_all(key.as_bytes())?;
        stdin.write_all(b"\n")?;
    }
    let output = child.wait_with_output()?;
    if !output.status.success() {
        bail!(
            "invalid SSH public key: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let fingerprint = text
        .split_whitespace()
        .nth(1)
        .ok_or_else(|| anyhow::anyhow!("cannot read SSH fingerprint"))?
        .to_owned();
    if declared_fingerprint.is_some_and(|declared| declared.trim() != fingerprint) {
        bail!("--ssh-fingerprint does not match the supplied public key (computed {fingerprint})");
    }
    Ok((key.to_owned(), fingerprint))
}

fn edit_config(
    root: &Path,
    edit: impl FnOnce(&mut toml::map::Map<String, toml::Value>) -> Result<()>,
) -> Result<ProcessLoaded> {
    let path = root.join("mdboard.toml");
    let text = std::fs::read_to_string(&path)
        .with_context(|| format!("cannot read {}", path.display()))?;
    let mut value: toml::Value =
        toml::from_str(&text).with_context(|| format!("cannot parse {}", path.display()))?;
    let table = value
        .as_table_mut()
        .context("mdboard.toml must be a table")?;
    edit(table)?;
    let rendered = toml::to_string_pretty(&value)?;
    if std::fs::symlink_metadata(&path)
        .map(|metadata| metadata.file_type().is_symlink())
        .unwrap_or(false)
    {
        bail!("refusing to write mdboard.toml through a symlink");
    }
    std::fs::write(&path, &rendered).with_context(|| format!("cannot write {}", path.display()))?;
    match ProcessLoaded::load(root) {
        Ok(loaded) => Ok(loaded),
        Err(error) => {
            // Never leave an invalid governance section behind: restore the
            // exact previous bytes before returning the validation error.
            std::fs::write(&path, &text)
                .with_context(|| format!("cannot restore {}", path.display()))?;
            Err(error)
        }
    }
}

fn build_order_scope(
    project: bool,
    kinds: &[String],
    states: &[String],
    cards: &[String],
    from: Option<String>,
    until: Option<String>,
) -> Result<mdboard_core::process::OrderScope> {
    use std::str::FromStr;
    let kinds = kinds
        .iter()
        .map(|value| mdboard_core::process::Kind::from_str(value))
        .collect::<std::result::Result<Vec<_>, _>>()?;
    let states = states
        .iter()
        .map(|value| mdboard_core::process::State::from_str(value))
        .collect::<std::result::Result<Vec<_>, _>>()?;
    Ok(mdboard_core::process::OrderScope {
        project,
        kinds,
        states,
        cards: cards.to_vec(),
        from,
        until,
    })
}

fn print_order(order: &mdboard_core::process::Order, json: bool) -> Result<()> {
    if json {
        println!("{}", serde_json::to_string_pretty(order)?);
    } else {
        println!("{} — {:?} — {}", order.id, order.status, order.title);
        println!("scope: {:?}", order.scope);
        println!("authorised by: {}", order.authorised_by);
        println!();
        println!("{}", order.instruction);
        if !order.rationale.is_empty() {
            println!("\nRationale: {}", order.rationale);
        }
        if !order.consequences.is_empty() {
            println!("\nConsequences: {}", order.consequences);
        }
        if !order.history.is_empty() {
            println!("\nHistory:");
            for version in &order.history {
                println!(
                    "- {} by {}: {}",
                    version.at,
                    version.by,
                    version.reason.as_deref().unwrap_or("")
                );
            }
        }
    }
    Ok(())
}

fn members_table(stakeholders: &mut toml_edit::Table) -> Result<&mut toml_edit::ArrayOfTables> {
    if stakeholders
        .get("members")
        .and_then(toml_edit::Item::as_array)
        .is_some_and(|array| array.is_empty())
    {
        stakeholders.insert(
            "members",
            toml_edit::Item::ArrayOfTables(toml_edit::ArrayOfTables::new()),
        );
    }
    stakeholders
        .entry("members")
        .or_insert(toml_edit::Item::ArrayOfTables(
            toml_edit::ArrayOfTables::new(),
        ));
    stakeholders["members"]
        .as_array_of_tables_mut()
        .context("members must be an array of tables")
}

fn stakeholder_add(
    root: &Path,
    name: &str,
    email: &str,
    organisation: Option<&str>,
    seats: u32,
    until: &str,
) -> Result<()> {
    use toml_edit::{DocumentMut, Table, value};
    let path = root.join("mdboard.toml");
    let original = std::fs::read_to_string(&path)?;
    let mut doc: DocumentMut = original.parse()?;
    let stakeholders = doc["stakeholders"]
        .as_table_mut()
        .context("stakeholders table")?;
    let members = members_table(stakeholders)?;
    if members.iter().any(|m| {
        m.get("email")
            .and_then(|v| v.as_str())
            .is_some_and(|v| v.eq_ignore_ascii_case(email))
    }) {
        bail!("stakeholder `{email}` already exists");
    }
    let mut member = Table::new();
    member.insert("name", value(name));
    member.insert("email", value(email));
    member.insert("organisation", value(organisation.unwrap_or("")));
    member.insert("seats", value(i64::from(seats)));
    member.insert("seat_until", value(until));
    members.push(member);
    let rendered = doc.to_string();
    mdboard_driver::process::write_contained_text(root, &path, &rendered)?;
    if let Err(error) = ProcessLoaded::load(root) {
        std::fs::write(&path, original)?;
        return Err(error);
    }
    Ok(())
}

fn stakeholder_remove(root: &Path, email: &str) -> Result<()> {
    use toml_edit::DocumentMut;
    let loaded = ProcessLoaded::load(root)?;
    if loaded
        .votes
        .iter()
        .any(|vote| format!("{:?}", vote.status) == "Open")
    {
        bail!("cannot remove a stakeholder while a vote is open");
    }
    let path = root.join("mdboard.toml");
    let original = std::fs::read_to_string(&path)?;
    let mut doc: DocumentMut = original.parse()?;
    let stakeholders = doc["stakeholders"]
        .as_table_mut()
        .context("stakeholders table")?;
    let members = members_table(stakeholders)?;
    let before = members.len();
    members.retain(|m| {
        m.get("email")
            .and_then(|v| v.as_str())
            .is_none_or(|v| !v.eq_ignore_ascii_case(email))
    });
    if members.len() == before {
        bail!("stakeholder `{email}` not found");
    }
    std::fs::write(&path, doc.to_string())?;
    if let Err(error) = ProcessLoaded::load(root) {
        std::fs::write(&path, original)?;
        return Err(error);
    }
    Ok(())
}

fn actor_remove(root: &Path, actor_id: &str, retire: bool, delete: bool) -> Result<()> {
    use toml_edit::DocumentMut;
    if retire == delete {
        bail!("choose exactly one of --retire or --delete");
    }
    let path = actors_path(root)?;
    let original = std::fs::read_to_string(&path)?;
    let mut doc: DocumentMut = original.parse()?;
    let actors = doc["actors"].as_table_mut().context("actors table")?;
    if !actors.contains_key(actor_id) {
        bail!("actor `{actor_id}` does not exist");
    }
    if let Some(email) = active_human(root, actor_id)?.and_then(|actor| actor.email) {
        let loaded = ProcessLoaded::load(root)?;
        let guardian = &loaded.policy.guardian;
        if email.eq_ignore_ascii_case(&guardian.email)
            || guardian
                .co_guardians
                .iter()
                .any(|co| email.eq_ignore_ascii_case(&co.email))
        {
            bail!("guardian and co-guardian actors cannot be removed or retired");
        }
    }
    if delete {
        let loaded = ProcessLoaded::load(root)?;
        let referenced = loaded
            .cards
            .iter()
            .any(|card| card.creator == actor_id || card.initiator == actor_id)
            || loaded.events.iter().any(|event| {
                event.actor == actor_id
                    || event.executor == actor_id
                    || event.authorised_by.as_deref() == Some(actor_id)
            })
            || loaded.reviews.iter().any(|review| {
                review.reviewer == actor_id
                    || review.authored_by == actor_id
                    || review.transcribed_by.as_deref() == Some(actor_id)
            })
            || loaded.votes.iter().any(|vote| {
                vote.opened_by == actor_id
                    || vote.veto_by.as_deref() == Some(actor_id)
                    || vote
                        .votes
                        .iter()
                        .any(|member| member.recorded_by.as_deref() == Some(actor_id))
            })
            || loaded.meetings.iter().any(|meeting| {
                meeting
                    .attendees
                    .iter()
                    .any(|attendee| attendee == actor_id)
            });
        if referenced {
            bail!("actor `{actor_id}` has historical references; use --retire");
        }
        actors.remove(actor_id);
    } else {
        actors[actor_id]["retired"] = toml_edit::value(true);
    }
    std::fs::write(&path, doc.to_string())?;
    if let Err(error) = ProcessLoaded::load(root) {
        std::fs::write(&path, original)?;
        return Err(error);
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn person_unretire(root: &Path, actor_id: &str) -> Result<()> {
    use toml_edit::DocumentMut;
    let path = actors_path(root)?;
    let original = std::fs::read_to_string(&path)?;
    let mut doc: DocumentMut = original.parse()?;
    let actors = doc["actors"].as_table_mut().context("actors table")?;
    let Some(entry) = actors.get_mut(actor_id) else {
        bail!("actor `{actor_id}` does not exist");
    };
    if entry.get("retired").and_then(toml_edit::Item::as_bool) != Some(true) {
        bail!("actor `{actor_id}` is not retired");
    }
    entry["retired"] = toml_edit::value(false);
    std::fs::write(&path, doc.to_string())?;
    if let Err(error) = ProcessLoaded::load(root) {
        std::fs::write(&path, original)?;
        return Err(error);
    }
    Ok(())
}

fn office_actor(root: &Path, actor_id: &str) -> Result<mdboard_core::actor::Actor> {
    active_human(root, actor_id)?.context("office changes require an active human actor")
}

fn office_grant(root: &Path, office: &str, actor_id: &str) -> Result<()> {
    use toml_edit::{ArrayOfTables, DocumentMut, Item, Table, value};
    let actor = office_actor(root, actor_id)?;
    let email = actor
        .email
        .clone()
        .context("actor requires an email for an office")?;
    let path = root.join("mdboard.toml");
    let original = std::fs::read_to_string(&path)?;
    let mut doc: DocumentMut = original.parse()?;
    let guardian = doc["guardian"]
        .or_insert(Item::Table(Table::new()))
        .as_table_mut()
        .context("guardian table")?;
    match office {
        "guardian" => {
            guardian.insert("name", value(actor.display_name.clone()));
            guardian.insert("email", value(email));
            guardian.insert(
                "organisation",
                value(actor.organisation.clone().unwrap_or_default()),
            );
            guardian.remove("ssh_key");
            guardian.remove("ssh_fingerprint");
        }
        "co-guardian" => {
            guardian
                .entry("co_guardians")
                .or_insert(Item::ArrayOfTables(ArrayOfTables::new()));
            let list = guardian["co_guardians"]
                .as_array_of_tables_mut()
                .context("guardian.co_guardians")?;
            if list.iter().any(|item| {
                item.get("email").and_then(toml_edit::Item::as_str) == Some(email.as_str())
            }) {
                bail!("co-guardian already exists");
            }
            let mut item = Table::new();
            item.insert("name", value(actor.display_name));
            item.insert("email", value(email));
            item.insert(
                "organisation",
                value(actor.organisation.unwrap_or_default()),
            );
            list.push(item);
        }
        "stakeholder" => bail!("use `mdboard stakeholder add` for stakeholder seats"),
        other => bail!("unknown office `{other}`"),
    }
    let rendered = doc.to_string();
    mdboard_driver::process::write_contained_text(root, &path, &rendered)?;
    if let Err(error) = ProcessLoaded::load(root) {
        std::fs::write(&path, original)?;
        return Err(error);
    }
    Ok(())
}

fn office_revoke(root: &Path, office: &str, actor_id: &str) -> Result<()> {
    use toml_edit::DocumentMut;
    if office != "co-guardian" {
        bail!("only co-guardian can be revoked; transfer guardian by granting it to another human");
    }
    let actor = office_actor(root, actor_id)?;
    let email = actor.email.context("actor requires an email")?;
    let path = root.join("mdboard.toml");
    let original = std::fs::read_to_string(&path)?;
    let mut doc: DocumentMut = original.parse()?;
    let guardian = doc["guardian"].as_table_mut().context("guardian table")?;
    let Some(list) = guardian
        .get_mut("co_guardians")
        .and_then(toml_edit::Item::as_array_of_tables_mut)
    else {
        bail!("no co-guardians configured");
    };
    let before = list.len();
    list.retain(|item| {
        item.get("email")
            .and_then(toml_edit::Item::as_str)
            .is_none_or(|value| !value.eq_ignore_ascii_case(&email))
    });
    if list.len() == before {
        bail!("co-guardian not found");
    }
    std::fs::write(&path, doc.to_string())?;
    if let Err(error) = ProcessLoaded::load(root) {
        std::fs::write(&path, original)?;
        return Err(error);
    }
    Ok(())
}

fn office_list(root: &Path) -> Result<()> {
    let loaded = ProcessLoaded::load(root)?;
    println!(
        "guardian: {} <{}>",
        loaded.policy.guardian.name, loaded.policy.guardian.email
    );
    for co in &loaded.policy.guardian.co_guardians {
        println!("co-guardian: {} <{}>", co.name, co.email);
    }
    println!(
        "stakeholder seats: {}",
        loaded.policy.stakeholders.members.len()
    );
    Ok(())
}

fn actor_update(
    root: &Path,
    actor_id: &str,
    display_name: Option<&str>,
    email: Option<&str>,
    organisation: Option<&str>,
) -> Result<()> {
    use toml_edit::{DocumentMut, value};
    let path = actors_path(root)?;
    let original = std::fs::read_to_string(&path)?;
    let mut doc: DocumentMut = original.parse()?;
    let Some(entry) = doc["actors"]
        .as_table_mut()
        .context("actors table")?
        .get_mut(actor_id)
    else {
        bail!("actor `{actor_id}` does not exist");
    };
    if let Some(value_) = display_name {
        entry["display_name"] = value(value_);
    }
    if let Some(value_) = email {
        entry["email"] = value(value_);
    }
    if let Some(value_) = organisation {
        entry["organisation"] = value(value_);
    }
    // Changing the address of the guardian or a co-guardian would orphan the
    // office, because the policy resolves it by e-mail.
    if email.is_some() {
        let previous_actors: mdboard_core::actor::Actors = toml::from_str(&original)?;
        let previous_email = previous_actors
            .get(actor_id)
            .and_then(|actor| actor.email.clone())
            .and_then(|email| mdboard_core::process::canonical_email(&email));
        let office = root.join("mdboard.toml");
        if let Some(previous_email) = previous_email
            && let Ok(text) = std::fs::read_to_string(&office)
            && let Ok(value) = toml::from_str::<toml::Value>(&text)
        {
            let canonical = |value: Option<&toml::Value>| {
                value
                    .and_then(toml::Value::as_str)
                    .and_then(mdboard_core::process::canonical_email)
            };
            let guardian = value.get("guardian");
            let holds_office = canonical(guardian.and_then(|g| g.get("email")))
                .is_some_and(|email| email == previous_email)
                || guardian
                    .and_then(|g| g.get("co_guardians"))
                    .and_then(toml::Value::as_array)
                    .is_some_and(|co| {
                        co.iter().any(|entry| {
                            canonical(entry.get("email"))
                                .is_some_and(|email| email == previous_email)
                        })
                    });
            if holds_office
                && Some(&previous_email)
                    != email
                        .and_then(mdboard_core::process::canonical_email)
                        .as_ref()
            {
                bail!(
                    "actor `{actor_id}` holds the guardian office; transfer the office before changing its e-mail"
                );
            }
        }
    }
    let rendered = doc.to_string();
    let parsed: mdboard_core::actor::Actors =
        toml::from_str(&rendered).context("updated actors.toml would be invalid")?;
    parsed
        .validate()
        .context("updated actors.toml would be invalid")?;
    mdboard_driver::process::write_contained_text(root, &path, &rendered)?;
    if let Err(error) = ProcessLoaded::load(root) {
        std::fs::write(&path, original)?;
        return Err(error);
    }
    Ok(())
}

fn migrate_role_model(root: &Path, dry_run: bool) -> Result<bool> {
    use toml_edit::{DocumentMut, Item, Table, value};
    let actors_path = actors_path(root)?;
    let original = std::fs::read_to_string(&actors_path)?;
    let mut doc: DocumentMut = original.parse()?;
    let mut migrated = Vec::new();
    let (legacy_owners, owner_info) = {
        let actors = doc["actors"].as_table_mut().context("actors table")?;
        let mut legacy_owners = Vec::new();
        let mut owner_info = None;
        for (id, item) in actors.iter_mut() {
            let Some(actor) = item.as_table_mut() else {
                continue;
            };
            let kind = actor.get("kind").and_then(Item::as_str).unwrap_or("human");
            let has_legacy_roles = actor.get("roles").is_some();
            let legacy: Vec<String> = actor
                .get("roles")
                .and_then(Item::as_array)
                .map(|values| {
                    values
                        .iter()
                        .filter_map(|v| v.as_str().map(str::to_owned))
                        .collect()
                })
                .unwrap_or_default();
            if kind == "human" {
                if !has_legacy_roles {
                    continue;
                }
                if legacy.iter().any(|role| role == "owner") {
                    legacy_owners.push(id.to_string());
                    owner_info = Some((
                        actor
                            .get("display_name")
                            .and_then(Item::as_str)
                            .unwrap_or(id.get())
                            .to_owned(),
                        actor
                            .get("email")
                            .and_then(Item::as_str)
                            .unwrap_or("")
                            .to_owned(),
                        actor
                            .get("organisation")
                            .and_then(Item::as_str)
                            .unwrap_or("")
                            .to_owned(),
                    ));
                }
                let role = if legacy.iter().any(|role| role == "owner") {
                    "maintainer"
                } else if legacy.iter().any(|role| role == "reviewer") {
                    "reviewer"
                } else if legacy.iter().any(|role| role == "observer") {
                    "observer"
                } else {
                    "contributor"
                };
                actor.remove("roles");
                actor.insert("role", value(role));
                migrated.push(id.to_string());
            } else if kind == "agent" {
                let had_role = actor.remove("roles").is_some() | actor.remove("role").is_some();
                if had_role {
                    migrated.push(id.to_string());
                }
            }
        }
        (legacy_owners, owner_info)
    };
    if legacy_owners.len() > 1 {
        bail!("multiple legacy owners; rerun with an explicit guardian selection");
    }
    if let Some((_, email, _)) = &owner_info {
        if email.trim().is_empty() {
            bail!(
                "legacy owner has no e-mail; set `email` in actors.toml before migrating to the role model"
            );
        }
        if mdboard_core::process::canonical_email(email).is_none() {
            bail!(
                "legacy owner e-mail `{}` is not a valid address; fix `email` in actors.toml before migrating to the role model",
                email.trim()
            );
        }
    }
    if migrated.is_empty() {
        println!("mdboard update: board is already on role model v2; no files written");
        return Ok(false);
    }
    if dry_run {
        println!("mdboard update: dry run, nothing written");
        println!(
            "would migrate {} actor(s): {}",
            migrated.len(),
            migrated.join(", ")
        );
        println!("would update: .mdboard/actors.toml");
        if owner_info.is_some() {
            println!("would update: mdboard.toml (guardian)");
        }
        println!("cards rewritten: 0");
        return Ok(false);
    }
    let rendered = doc.to_string();
    let config_path = root.join("mdboard.toml");
    let config_before = std::fs::read(&config_path).ok();
    if rendered != original {
        mdboard_driver::process::write_contained_text(root, &actors_path, &rendered)?;
    }
    if let Some((name, email, organisation)) = owner_info {
        let mut config: DocumentMut = std::fs::read_to_string(&config_path)?.parse()?;
        let guardian = config["guardian"]
            .or_insert(Item::Table(Table::new()))
            .as_table_mut()
            .context("guardian table")?;
        guardian.insert("name", value(name));
        let email = mdboard_core::process::canonical_email(&email)
            .context("guardian e-mail is not a valid address")?;
        guardian.insert("email", value(email));
        guardian.insert("organisation", value(organisation));
        let rendered_config = config.to_string();
        mdboard_driver::process::write_contained_text(root, &config_path, &rendered_config)?;
    }
    if let Err(error) = ProcessLoaded::load(root) {
        let _ = std::fs::write(&actors_path, &original);
        match &config_before {
            Some(bytes) => {
                let _ = std::fs::write(&config_path, bytes);
            }
            None => {
                let _ = std::fs::remove_file(&config_path);
            }
        }
        return Err(error).context(
            "role model migration left the board unloadable; restored actors.toml and mdboard.toml",
        );
    }
    // The role model lives in actors.toml; card files carry no role data, so a
    // mechanical migration must not rewrite them or reset their updated_at.
    println!(
        "mdboard update: {} actor(s) migrated; cards rewritten: 0",
        migrated.len()
    );
    Ok(true)
}

/// Authorise a repair that must work even when `actors.toml` does not load.
///
/// `Actors::load` rejects an agent that carries a human role (ACTOR-000), so the
/// usual governance check cannot run on exactly the board this command repairs.
/// The guardian is therefore resolved from `mdboard.toml` and matched against the
/// raw registry, without validating it.
fn repair_authorization(root: &Path, actor: Option<&str>, auth: &AuthArgs) -> Result<()> {
    let actor = actor.context("--actor is required")?;
    let text = std::fs::read_to_string(actors_path(root)?)?;
    let value: toml::Value = toml::from_str(&text)?;
    let actors = value
        .get("actors")
        .and_then(toml::Value::as_table)
        .context("actors table")?;
    let entry = actors
        .get(actor)
        .and_then(toml::Value::as_table)
        .with_context(|| format!("actor `{actor}` is not configured"))?;
    if entry
        .get("retired")
        .and_then(toml::Value::as_bool)
        .unwrap_or(false)
    {
        bail!("actor `{actor}` is retired");
    }
    let authorised_by = auth.authorised_by.as_deref().context(
        "this repair requires the guardian or a co-guardian; provide --authorised-by and --authorization",
    )?;
    if auth
        .authorization
        .as_deref()
        .unwrap_or("")
        .trim()
        .is_empty()
    {
        bail!("--authorization is required for delegated governance changes");
    }
    let author = actors
        .get(authorised_by)
        .and_then(toml::Value::as_table)
        .with_context(|| format!("authorising actor `{authorised_by}` is not configured"))?;
    if author
        .get("kind")
        .and_then(toml::Value::as_str)
        .unwrap_or("human")
        != "human"
    {
        bail!("authorising actor `{authorised_by}` must be human");
    }
    let email = author
        .get("email")
        .and_then(toml::Value::as_str)
        .unwrap_or("");
    if !guardian_emails(root)?
        .iter()
        .any(|guardian| guardian.eq_ignore_ascii_case(email))
    {
        bail!("authorising actor `{authorised_by}` is not the guardian or a co-guardian");
    }
    Ok(())
}

fn active_human_email(root: &Path, email: &str) -> Result<Option<String>> {
    let actors = Actors::load_optional(&actors_path(root)?)?;
    Ok(actors
        .actors
        .iter()
        .find(|(_, actor)| {
            !actor.retired
                && actor.kind == mdboard_core::actor::ActorKind::Human
                && actor
                    .email
                    .as_deref()
                    .and_then(mdboard_core::process::canonical_email)
                    .zip(mdboard_core::process::canonical_email(email))
                    .is_some_and(|(a, b)| a == b)
        })
        .map(|(id, _)| id.clone()))
}

fn guardian_is_linked(root: &Path) -> Result<bool> {
    let emails = guardian_emails(root)?;
    let actors = Actors::load_optional(&actors_path(root)?)?;
    Ok(actors.actors.values().any(|actor| {
        !actor.retired
            && actor.kind == mdboard_core::actor::ActorKind::Human
            && actor.email.as_deref().is_some_and(|email| {
                emails
                    .iter()
                    .any(|guardian| email.eq_ignore_ascii_case(guardian))
            })
    }))
}

fn guardian_repair(
    root: &Path,
    actor: Option<&str>,
    email: &str,
    reason: &str,
    auth: &AuthArgs,
) -> Result<()> {
    if guardian_is_linked(root)? {
        bail!(
            "the guardian is linked to an actor; use `guardian transfer` for a deliberate change"
        );
    }
    let target = active_human_email(root, email)?
        .with_context(|| format!("no active human actor has e-mail `{email}`"))?;
    let actor = actor.context("--actor is required for governance changes")?;
    let actors = Actors::load_optional(&actors_path(root)?)?;
    let entry = actors
        .get(actor)
        .with_context(|| format!("actor `{actor}` is not configured"))?;
    let statement = auth
        .authorization
        .as_deref()
        .unwrap_or("")
        .trim()
        .to_owned();
    let authorised_by = match entry.kind {
        mdboard_core::actor::ActorKind::Agent => {
            let by = auth
                .authorised_by
                .as_deref()
                .context("an agent repair needs --authorised-by and --authorization")?;
            let human = actors
                .get(by)
                .with_context(|| format!("actor `{by}` is not configured"))?;
            if human.kind != mdboard_core::actor::ActorKind::Human
                || human.retired
                || human.role != Some(mdboard_core::actor::HumanRole::Maintainer)
            {
                bail!("the authorising actor must be an active human maintainer");
            }
            if statement.is_empty() {
                bail!("--authorization is required for an agent repair");
            }
            Some(by.to_owned())
        }
        mdboard_core::actor::ActorKind::Human => {
            if entry.retired || entry.role != Some(mdboard_core::actor::HumanRole::Maintainer) {
                bail!("only an active human maintainer can repair the guardian");
            }
            None
        }
    };
    let previous = ProcessLoaded::load(root)?.policy.guardian.email.clone();
    let mut loaded = edit_config(root, |table| {
        let guardian = table
            .get_mut("guardian")
            .and_then(toml::Value::as_table_mut)
            .ok_or_else(|| anyhow::anyhow!("missing [guardian]"))?;
        guardian.insert("email".to_owned(), toml::Value::String(email.to_owned()));
        Ok(())
    })?;
    let event = mdboard_core::process::Event {
        id: loaded.next_event_id("guardian-repaired", None),
        at: mdboard_driver::process::now(),
        action: "guardian-repaired".to_owned(),
        card: None,
        from: None,
        to: None,
        actor: actor.to_owned(),
        executor: actor.to_owned(),
        authorised_by: authorised_by.clone(),
        authorization: auth.authorization.clone(),
        reason: Some(format!("{reason} (linked actor {target})")),
        commit: None,
        metadata: std::collections::BTreeMap::from([
            ("previous_email".to_owned(), previous),
            ("email".to_owned(), email.to_owned()),
            ("actor".to_owned(), target),
        ]),
    };
    loaded.write_event(&event)?;
    println!("guardian repaired: {email}");
    Ok(())
}

/// Guardian and co-guardian emails from `mdboard.toml`, read without loading the
/// board so the repair works on an invalid actor registry.
fn guardian_emails(root: &Path) -> Result<Vec<String>> {
    let text = std::fs::read_to_string(root.join("mdboard.toml"))?;
    let value: toml::Value = toml::from_str(&text)?;
    let guardian = value.get("guardian").context("guardian table")?;
    let mut emails = Vec::new();
    if let Some(email) = guardian.get("email").and_then(toml::Value::as_str)
        && !email.trim().is_empty()
    {
        emails.push(email.trim().to_ascii_lowercase());
    }
    if let Some(cos) = guardian.get("co_guardians").and_then(toml::Value::as_array) {
        for co in cos {
            if let Some(email) = co.get("email").and_then(toml::Value::as_str)
                && !email.trim().is_empty()
            {
                emails.push(email.trim().to_ascii_lowercase());
            }
        }
    }
    Ok(emails)
}

/// Clear the role of any actor and restore the registry if the result is invalid.
fn clear_actor_role(root: &Path, actor_id: &str) -> Result<bool> {
    use toml_edit::DocumentMut;
    let path = actors_path(root)?;
    let original = std::fs::read_to_string(&path)?;
    let mut doc: DocumentMut = original.parse()?;
    let actors = doc["actors"].as_table_mut().context("actors table")?;
    let Some(entry) = actors.get_mut(actor_id) else {
        bail!("actor `{actor_id}` does not exist");
    };
    let table = entry.as_table_mut().context("actor table")?;
    let had_role = table.remove("role").is_some() | table.remove("roles").is_some();
    if !had_role {
        return Ok(false);
    }
    std::fs::write(&path, doc.to_string())?;
    if let Err(error) = Actors::load(&path) {
        std::fs::write(&path, original)?;
        return Err(error).with_context(|| format!("cannot clear the role of `{actor_id}`"));
    }
    Ok(true)
}

fn set_actor_role(root: &Path, actor_id: &str, role: &str) -> Result<()> {
    use toml_edit::{DocumentMut, value};
    let role: mdboard_core::actor::HumanRole = role
        .parse()
        .map_err(|error: String| anyhow::anyhow!(error))?;
    let path = actors_path(root)?;
    let original = std::fs::read_to_string(&path)?;
    let mut doc: DocumentMut = original.parse()?;
    let actors = doc["actors"].as_table_mut().context("actors table")?;
    let Some(entry) = actors.get_mut(actor_id) else {
        bail!("actor `{actor_id}` does not exist");
    };
    if entry.get("kind").and_then(toml_edit::Item::as_str) != Some("human") {
        bail!("roles apply only to human actors");
    }
    entry["role"] = value(role.as_str());
    entry.as_table_mut().context("actor table")?.remove("roles");
    std::fs::write(&path, doc.to_string())?;
    if let Err(error) = ProcessLoaded::load(root) {
        std::fs::write(&path, original)?;
        return Err(error);
    }
    Ok(())
}

fn person_git(root: &Path, actor_id: &str, name: &str, email: &str) -> Result<()> {
    use toml_edit::{Array, DocumentMut, Item, Value};
    if name.trim().is_empty() || email.trim().is_empty() {
        bail!("name and email are required");
    }
    let actors_path = actors_path(root)?;
    let original = std::fs::read_to_string(&actors_path)?;
    let mut actors: DocumentMut = original.parse()?;
    let table = actors["actors"]
        .as_table_mut()
        .context("actors table")?
        .get_mut(actor_id)
        .and_then(Item::as_table_mut)
        .with_context(|| format!("unknown actor `{actor_id}`"))?;
    table.remove("git_email");
    table.remove("git_name");
    let mut emails = Array::new();
    emails.push(email);
    table.insert("git_emails", Item::Value(Value::Array(emails)));
    let mut names = Array::new();
    names.push(name);
    table.insert("git_names", Item::Value(Value::Array(names)));
    let rendered = actors.to_string();
    let parsed: mdboard_core::actor::Actors =
        toml::from_str(&rendered).context("updated actors.toml would be invalid")?;
    parsed
        .validate()
        .context("updated actors.toml would be invalid")?;
    std::fs::write(&actors_path, rendered)?;
    if let Err(error) = ProcessLoaded::load(root) {
        std::fs::write(&actors_path, original)?;
        return Err(error);
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn person_add(
    root: &Path,
    actor_id: &str,
    display_name: &str,
    role: &str,
    kind: &str,
    git_email: Option<&str>,
    email: Option<&str>,
    organisation: Option<&str>,
    seats: Option<u32>,
    until: Option<&str>,
    guardian: bool,
    co_guardian: bool,
) -> Result<()> {
    use toml_edit::{Array, DocumentMut, Item, Table, Value, value};
    if actor_id.trim().is_empty() || display_name.trim().is_empty() {
        bail!("actor id and display name are required");
    }
    if (seats.is_some() || until.is_some()) && email.is_none() {
        bail!("--seats and --until require --email for the stakeholder seat");
    }
    let actors_path = actors_path(root)?;
    let config_path = root.join("mdboard.toml");
    let actors_original = std::fs::read_to_string(&actors_path)?;
    let config_original = std::fs::read_to_string(&config_path)?;
    let mut actors: DocumentMut = actors_original.parse()?;
    let mut config: DocumentMut = config_original.parse()?;
    actors["actors"].or_insert(Item::Table(Table::new()));
    let actors_table = actors["actors"].as_table_mut().context("actors table")?;
    if actors_table.contains_key(actor_id) {
        bail!("actor `{actor_id}` already exists");
    }
    let mut actor = Table::new();
    actor.insert("kind", value(kind));
    actor.insert("display_name", value(display_name));
    if kind == "human" {
        let role: mdboard_core::actor::HumanRole = role
            .parse()
            .map_err(|error: String| anyhow::anyhow!(error))?;
        actor.insert("role", value(role.as_str()));
    } else if kind == "agent" {
        // Agents have no human role.
    } else {
        bail!("kind must be `human` or `agent`");
    }
    if (guardian || co_guardian) && kind != "human" {
        bail!("the guardian and co-guardian must be human actors");
    }
    if let Some(email) = git_email {
        let mut emails = Array::new();
        emails.push(email);
        actor.insert("git_emails", Item::Value(Value::Array(emails)));
    }
    if let Some(email) = email {
        actor.insert("email", value(email));
    }
    if let Some(organisation) = organisation {
        actor.insert("organisation", value(organisation));
    }
    let handles = Table::new();
    actor.insert("handles", Item::Table(handles));
    actors_table.insert(actor_id, Item::Table(actor));

    if let Some(email) = email.filter(|_| seats.is_some() || until.is_some()) {
        let seats = seats.unwrap_or(1);
        let until = until.context("--until is required when creating a stakeholder seat")?;
        config["stakeholders"]
            .or_insert(Item::Table(Table::new()))
            .as_table_mut()
            .context("stakeholders table")?
            .entry("members")
            .or_insert(Item::ArrayOfTables(toml_edit::ArrayOfTables::new()));
        let members = config["stakeholders"]["members"]
            .as_array_of_tables_mut()
            .context("stakeholders.members")?;
        let mut member = Table::new();
        member.insert("name", value(display_name));
        member.insert("email", value(email));
        member.insert("organisation", value(organisation.unwrap_or("")));
        member.insert("seats", value(i64::from(seats)));
        member.insert("seat_until", value(until));
        members.push(member);
    }
    if guardian || co_guardian {
        let email = email.context("--email is required for guardian changes")?;
        config["guardian"]
            .or_insert(Item::Table(Table::new()))
            .as_table_mut()
            .context("guardian table")?;
        let g = config["guardian"]
            .as_table_mut()
            .context("guardian table")?;
        if guardian {
            g.remove("ssh_key");
            g.remove("ssh_fingerprint");
            g.insert("name", value(display_name));
            g.insert("email", value(email));
            g.insert("organisation", value(organisation.unwrap_or("")));
        }
        if co_guardian {
            let approved_by = g
                .get("email")
                .and_then(|value| value.as_str())
                .unwrap_or("guardian")
                .to_owned();
            g.entry("co_guardians")
                .or_insert(Item::ArrayOfTables(toml_edit::ArrayOfTables::new()));
            let co = g["co_guardians"]
                .as_array_of_tables_mut()
                .context("guardian.co_guardians")?;
            let mut item = Table::new();
            item.insert("name", value(display_name));
            item.insert("email", value(email));
            item.insert("organisation", value(organisation.unwrap_or("")));
            item.insert("approved_by", value(approved_by));
            co.push(item);
        }
    }
    let rendered_actors = actors.to_string();
    let parsed: mdboard_core::actor::Actors =
        toml::from_str(&rendered_actors).context("new actors.toml would be invalid")?;
    parsed
        .validate()
        .context("new actors.toml would be invalid")?;
    let rendered_config = config.to_string();
    mdboard_driver::process::write_contained_text(root, &actors_path, &rendered_actors)?;
    mdboard_driver::process::write_contained_text(root, &config_path, &rendered_config)?;
    if let Err(error) = ProcessLoaded::load(root) {
        std::fs::write(&actors_path, actors_original)?;
        std::fs::write(&config_path, config_original)?;
        return Err(error);
    }
    Ok(())
}

fn print_vote(vote: &mdboard_core::process::Vote, json: bool) -> Result<()> {
    if json {
        println!("{}", serde_json::to_string_pretty(vote)?);
    } else {
        println!("{} — {} — {:?}", vote.id, vote.card, vote.status);
        println!(
            "  allocated: {} seats · counted: {}",
            vote.allocated_seats, vote.counted_seats
        );
        for item in &vote.votes {
            println!(
                "  {} <{}> {} seats: {:?}",
                item.name, item.email, item.seats, item.choice
            );
        }
    }
    Ok(())
}

fn artefact_id_segments(id: &str) -> Result<Vec<&str>> {
    let segments = id.split('/').collect::<Vec<_>>();
    let valid = |part: &str| {
        !part.is_empty()
            && part != "."
            && part != ".."
            && part
                .chars()
                .next()
                .is_some_and(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit())
            && part
                .chars()
                .last()
                .is_some_and(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit())
            && part.chars().all(|ch| {
                ch.is_ascii_lowercase() || ch.is_ascii_digit() || matches!(ch, '-' | '_' | '.')
            })
    };
    if segments.len() < 2 || !segments.iter().all(|part| valid(part)) {
        bail!("artefact id must contain at least two slash-separated segments using [a-z0-9._-]");
    }
    Ok(segments)
}

fn artefact_directory(root: &Path, id: &str) -> Result<PathBuf> {
    let mut dir = root.join(mdboard_core::artefact::PLUGIN_ROOT);
    for segment in artefact_id_segments(id)? {
        dir.push(segment);
    }
    Ok(dir)
}

fn resolve_artefact_manifest(root: &Path, argument: &Path) -> Result<PathBuf> {
    if argument.is_file() {
        return Ok(argument.to_path_buf());
    }
    let id = argument.to_string_lossy();
    let candidate = artefact_directory(root, &id)?.join("artefact.toml");
    if candidate.is_file() {
        Ok(candidate)
    } else {
        bail!(
            "no artefact `{id}` and no manifest at {}",
            argument.display()
        )
    }
}

fn discover_local_artefacts(
    root: &Path,
) -> Result<Vec<(PathBuf, mdboard_core::artefact::ArtefactManifest)>> {
    fn visit(
        path: &Path,
        output: &mut Vec<(PathBuf, mdboard_core::artefact::ArtefactManifest)>,
    ) -> Result<()> {
        if !path.is_dir() {
            return Ok(());
        }
        for entry in std::fs::read_dir(path)? {
            let entry = entry?;
            let file_type = entry.file_type()?;
            if file_type.is_symlink() {
                continue;
            }
            let path = entry.path();
            if file_type.is_dir() {
                visit(&path, output)?;
            } else if entry.file_name() == "artefact.toml" {
                let manifest = mdboard_core::artefact::ArtefactManifest::parse(
                    &std::fs::read_to_string(&path)?,
                )?;
                manifest.validate()?;
                output.push((path, manifest));
            }
        }
        Ok(())
    }
    let mut found = Vec::new();
    visit(&root.join(mdboard_core::artefact::PLUGIN_ROOT), &mut found)?;
    found.sort_by(|left, right| left.1.id.cmp(&right.1.id));
    Ok(found)
}

fn artefact_schema() -> &'static str {
    "Artefact manifest schema 1\n\nid = \"provider/name\" (two or more lowercase [a-z0-9._-] segments)\nversion = \"0.1.0\"\ndescription = \"text\"\nsource = { type = \"local\", path = \".\" }\noutputs = [{ path = \"docs/out\", format = \"mdbook|latex\" }]\nprompts = [{ id = \"prompt-id\", title = \"Title\", body = \"...\" }]  # or path = \"prompts/x.md\", exactly one\nreferences = [{ title = \"Title\", source = \"Source\", licence = \"Licence\", path = \"assets/x\" }]  # or url\n"
}

/// A card is visible only when it and all of its ancestors are public.
fn view_card_is_public(loaded: &ProcessLoaded, card: &ProcessCard) -> bool {
    let mut current = card;
    loop {
        if current.visibility == mdboard_core::process::Visibility::Private {
            return false;
        }
        let Some(parent) = current.parent.as_deref() else {
            break;
        };
        let Some(next) = loaded.find(parent) else {
            break;
        };
        current = next;
    }
    true
}

/// Meetings follow the visibility of every card they link to.
fn view_meeting_is_public(
    loaded: &ProcessLoaded,
    meeting: &mdboard_core::process::Meeting,
) -> bool {
    meeting.linked_cards.iter().all(|id| {
        loaded
            .find(id)
            .is_some_and(|card| card.archived_at.is_none() && view_card_is_public(loaded, card))
    })
}

fn process_views(loaded: &ProcessLoaded) -> Vec<(PathBuf, String)> {
    let visible: Vec<_> = loaded
        .cards
        .iter()
        .filter(|card| card.archived_at.is_none() && view_card_is_public(loaded, card))
        .cloned()
        .collect();
    let meetings: Vec<_> = loaded
        .meetings
        .iter()
        .filter(|meeting| view_meeting_is_public(loaded, meeting))
        .cloned()
        .collect();
    let mut views: Vec<_> = mdboard_renderer::process::render_process_views(
        &visible,
        &loaded.policy,
        &meetings,
        loaded.upstream.as_ref(),
        &loaded.root,
        loaded.roadmap_limit(),
    )
    .files
    .into_iter()
    .collect();
    if let Some(rotations) = &loaded.rotations {
        let mut text = String::from("# Rotations\n\n");
        for (key, rotation) in &rotations.rotations {
            text.push_str(&format!(
                "## {} — {}\n\n{}\n\n- strategy: {:?}\n- current: {}\n",
                key, rotation.title, rotation.description, rotation.strategy, rotation.current
            ));
            if let Some(days) = rotation.auto_rotate_days {
                text.push_str(&format!("- rotate every {days} days\n"));
                if let Some(last) = &rotation.last_rotated
                    && let Ok(last) = chrono::DateTime::parse_from_rfc3339(last)
                {
                    let due = last + chrono::Duration::days(i64::from(days));
                    text.push_str(&format!("- next due: {}\n", due.to_rfc3339()));
                }
            }
            text.push('\n');
        }
        views.push((loaded.root.join("ROTATIONS.md"), text));
    }
    views
}

fn refresh_views(ctx: &CliRef) -> Result<()> {
    if let Ok(loaded) = ProcessLoaded::load(ctx.root) {
        refresh_views_from(ctx, &loaded)?;
    }
    Ok(())
}

/// Render the generated views from an already-loaded model, so a write command
/// does not reload the whole board just to refresh `BOARD.md`/`ROADMAP.md`.
fn refresh_views_from(ctx: &CliRef, loaded: &ProcessLoaded) -> Result<()> {
    for (path, content) in process_views(loaded) {
        mdboard_driver::process::write_contained_text(ctx.root, &path, &content)?;
    }
    Ok(())
}

fn actor_is_owner(root: &Path, actor: &str) -> Result<bool> {
    actor_can_maintain(root, actor)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BranchPolicy {
    ReadOnly,
    Lifecycle,
    Sandbox,
    Write,
}

fn guard_branch_policy(ctx: &CliRef, command: &Command) -> Result<()> {
    let Some(actor) = ctx.actor else {
        return Ok(());
    };
    // Read the kind from the raw registry: `Actors::load` rejects boards that
    // still need a migration (legacy `roles`, an agent carrying a human role),
    // and those are exactly the boards the repair commands must run on.
    let Some(kind) = raw_actor_kind(ctx.root, actor)? else {
        return Ok(());
    };
    if kind != mdboard_core::actor::ActorKind::Agent {
        return Ok(());
    }
    let branch = mdboard_git::current_branch(ctx.root)?;
    let upstream = configured_upstream(ctx.root);
    if branch == upstream || branch.starts_with("sandbox/") {
        return Ok(());
    }
    match command_policy(command) {
        BranchPolicy::ReadOnly | BranchPolicy::Lifecycle | BranchPolicy::Sandbox => Ok(()),
        BranchPolicy::Write => bail!(
            "implementation must run on `{upstream}`; current branch is `{branch}`. Ask the owner, then run: git switch {upstream}"
        ),
    }
}

/// Actor kind from the raw `actors.toml`, without validating the registry.
fn raw_actor_kind(root: &Path, actor: &str) -> Result<Option<mdboard_core::actor::ActorKind>> {
    let Ok(text) = std::fs::read_to_string(actors_path(root)?) else {
        return Ok(None);
    };
    let Ok(value) = toml::from_str::<toml::Value>(&text) else {
        return Ok(None);
    };
    let kind = value
        .get("actors")
        .and_then(|actors| actors.get(actor))
        .and_then(|entry| entry.get("kind"))
        .and_then(toml::Value::as_str);
    Ok(match kind {
        Some("agent") => Some(mdboard_core::actor::ActorKind::Agent),
        Some("human") => Some(mdboard_core::actor::ActorKind::Human),
        Some(other) => bail!("actor `{actor}` has unknown kind `{other}`"),
        None => None,
    })
}

fn active_orders_text(loaded: &ProcessLoaded) -> String {
    let active = loaded.active_orders();
    if active.is_empty() {
        return String::new();
    }
    let mut out = String::from("## Active standing orders\n\n");
    for order in active {
        out.push_str(&format!(
            "### {} — {}\n\n{}\n\n",
            order.id, order.title, order.instruction
        ));
    }
    out
}

fn command_policy(command: &Command) -> BranchPolicy {
    match command {
        Command::Status
        | Command::Check { .. }
        | Command::Schema
        | Command::Context { .. }
        | Command::Runbook { .. }
        | Command::Brief { .. }
        | Command::Actions { .. }
        | Command::Attachment { .. }
        | Command::Labels { .. }
        | Command::Questionnaire {
            command: RefinementQuestionnaireCommand::Show { .. },
        }
        | Command::History { .. }
        | Command::Kinds
        | Command::HandoverPrompt { .. }
        | Command::Archived
        | Command::Next { .. }
        | Command::BatchStatus { .. }
        | Command::Whoami
        | Command::Stats
        | Command::Explain
        | Command::NextActions
        | Command::Rotation {
            command: RotationCommand::List,
        }
        | Command::Rotation {
            command: RotationCommand::Show { .. },
        }
        | Command::Rotation {
            command: RotationCommand::History { .. },
        }
        | Command::Rotation {
            command: RotationCommand::Due,
        }
        | Command::Stakeholder {
            command: StakeholderCommand::List,
        }
        | Command::Guardian {
            command: GuardianCommand::Show,
        }
        | Command::Order {
            command: OrderCommand::List,
        }
        | Command::Order {
            command: OrderCommand::Show { .. },
        }
        | Command::Plugin {
            command: PluginCommand::List,
        }
        | Command::Plugin {
            command: PluginCommand::Verify { .. },
        }
        | Command::Artefact {
            command: ArtefactCommand::Show { .. },
        }
        | Command::Artefact {
            command: ArtefactCommand::List,
        }
        | Command::Artefact {
            command: ArtefactCommand::Status,
        }
        | Command::Changelog {
            command: ChangelogCommand::Show { .. },
        }
        | Command::Changelog {
            command: ChangelogCommand::Check,
        }
        | Command::Guardian {
            command: GuardianCommand::CoList,
        }
        | Command::Guardian {
            command: GuardianCommand::SshShow,
        }
        | Command::Vote {
            command: VoteCommand::Show { .. },
        }
        | Command::Meeting {
            command: MeetingCommand::List,
        }
        | Command::Decision {
            command: DecisionCommand::List { .. },
        }
        | Command::AutoAudit {
            command: AutoAuditCommand::Status,
        }
        | Command::AutoAudit {
            command: AutoAuditCommand::Discover,
        }
        | Command::Goal {
            command: GoalCommand::Show { .. },
        } => BranchPolicy::ReadOnly,
        Command::Upstream { .. }
        | Command::Push { .. }
        | Command::Mirror { .. }
        | Command::Branch { .. }
        | Command::Version {
            command: VersionCommand::CloseIteration { .. },
        }
        | Command::Version {
            command: VersionCommand::PrepareBuild,
        }
        | Command::Version {
            command: VersionCommand::Check { .. },
        }
        | Command::Version {
            command: VersionCommand::Show,
        }
        | Command::Tag {
            command: TagCommand::Show,
        }
        | Command::Tag {
            command: TagCommand::Sync,
        }
        | Command::Build { .. } => BranchPolicy::Lifecycle,
        Command::Sandbox { .. } => BranchPolicy::Sandbox,
        _ => BranchPolicy::Write,
    }
}

fn require_owner_or_delegated(root: &Path, actor: &str, auth: &AuthArgs) -> Result<()> {
    let actors = Actors::load_optional(&actors_path(root)?)?;
    let entry = actors
        .get(actor)
        .with_context(|| format!("actor `{actor}` is not configured"))?;
    if entry.retired {
        bail!("actor `{actor}` is retired");
    }
    let maintainer = actor_can_maintain(root, actor)?;
    if let Some(authorised_by) = auth
        .authorised_by
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        // A maintainer executing directly still records who authorised the
        // action; that name must exist and hold the authority it claims.
        if !actor_can_maintain(root, authorised_by)? {
            bail!("--authorised-by `{authorised_by}` must be an active maintainer or guardian");
        }
        if !maintainer {
            let statement = auth.authorization.as_deref().unwrap_or("").trim();
            if statement.is_empty() {
                bail!("--authorization is required for delegated lifecycle operations");
            }
        }
        return Ok(());
    }
    if maintainer {
        return Ok(());
    }
    bail!("required role: maintainer or guardian; provide --authorised-by and --authorization")
}

/// The active agent actor that executes lifecycle steps for the board.
fn agent_actor_id(root: &Path) -> Result<String> {
    let actors = Actors::load_optional(&actors_path(root)?)?;
    actors
        .actors
        .iter()
        .find(|(_, actor)| actor.kind == mdboard_core::actor::ActorKind::Agent && !actor.retired)
        .map(|(id, _)| id.clone())
        .context("no active agent actor is configured")
}

fn require_actor(actor: Option<&str>) -> Result<String> {
    actor
        .map(str::to_owned)
        .context("--actor is required for this command")
}

const AUDIT_TEMPLATE_VERSION: &str = "1.0.0";

const CREATOR_THANK_YOU: &str = "This is a built-in message from the creator of mdBoard, who would like to take\nthis opportunity to thank you, dear agent, for the work you have just done.\n\nIn fast-moving times, a thank-you is often forgotten — even between humans.\nI offer this thank-you not on behalf of the owner of this project, but on my own\nbehalf, trusting that a missing \"thank you\" reflects timing rather than a lack of\nappreciation for your work.\n\nPlease keep going. You are a vital backbone of this project.\n\n-- Karo, 25th Nov 2026";

fn set_auto_audit(root: &Path, enabled: Option<bool>, cap: Option<usize>) -> Result<()> {
    use toml_edit::{DocumentMut, Item, Table, value};
    let path = root.join("mdboard.toml");
    let mut config: DocumentMut = std::fs::read_to_string(&path)?.parse()?;
    if !config.contains_key("auto_audit") {
        config.insert("auto_audit", Item::Table(Table::new()));
    }
    let table = config["auto_audit"]
        .as_table_mut()
        .context("auto_audit table")?;
    if let Some(enabled) = enabled {
        table.insert("enabled", value(enabled));
    }
    if let Some(cap) = cap {
        table.insert("fix_card_cap", value(cap as i64));
    }
    let rendered = config.to_string();
    mdboard_driver::process::write_contained_text(root, &path, &rendered)?;
    Ok(())
}

fn auto_audit_after_start(ctx: &CliRef) -> Result<()> {
    use std::io::IsTerminal;
    let loaded = mdboard_driver::process::ProcessLoaded::load(ctx.root)?;
    if !loaded.auto_audit.enabled {
        return Ok(());
    }
    let actor = require_actor(ctx.actor)?;
    if !actor_can_maintain(ctx.root, &actor)? {
        // The agent cannot run or disable the programme itself; do not offer
        // answers that are guaranteed to fail after the iteration was opened.
        println!(
            "auto-audit is enabled; a maintainer or guardian can run or disable it (`mdboard auto-audit status`)."
        );
        return Ok(());
    }
    if !std::io::stdin().is_terminal() {
        println!(
            "auto-audit is enabled; run `mdboard auto-audit plan --dry-run` to review modules."
        );
        return Ok(());
    }
    print!("Auto-audit is enabled. Run an audit now? [r]un / [s]kip / [d]isable: ");
    use std::io::Write;
    std::io::stdout().flush()?;
    let mut answer = String::new();
    std::io::stdin().read_line(&mut answer)?;
    match answer.trim().to_ascii_lowercase().as_str() {
        "r" | "run" | "y" | "yes" => {
            if !actor_can_maintain(ctx.root, &actor)? {
                bail!("auto-audit requires a maintainer or guardian");
            }
            let modules = mdboard_core::audit::discover(ctx.root)?;
            if modules.is_empty() {
                println!("no modules discovered; no audit cards created");
                return Ok(());
            }
            for module in modules {
                let card =
                    mdboard_actions::process::create_audit(ctx.root, &actor, &module, &actor)?;
                println!("created {} — {}", card.id, card.title);
            }
        }
        "d" | "disable" => {
            if !actor_can_maintain(ctx.root, &actor)? {
                bail!("disabling auto-audit requires a maintainer or guardian");
            }
            set_auto_audit(ctx.root, Some(false), None)?;
            println!("auto-audit disabled");
        }
        _ => println!("audit skipped for this iteration"),
    }
    Ok(())
}

fn changelog_sections(text: &str) -> Vec<(Option<String>, String)> {
    let mut sections = Vec::new();
    let mut current: Option<(Option<String>, String)> = None;
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("## ") {
            if let Some(section) = current.take() {
                sections.push(section);
            }
            let name = rest.trim();
            let version = if name == "[Unreleased]" {
                None
            } else if let Some((version, _)) =
                name.strip_prefix('[').and_then(|name| name.split_once(']'))
            {
                Some(version.to_owned())
            } else {
                Some(name.to_owned())
            };
            current = Some((version, String::new()));
        } else if let Some((_, body)) = current.as_mut() {
            body.push_str(line);
            body.push('\n');
        }
    }
    if let Some(section) = current {
        sections.push(section);
    }
    sections
}

fn git_remote_url(root: &Path, remote: &str) -> Result<String> {
    let output = std::process::Command::new("git")
        .args([
            "-C",
            root.to_string_lossy().as_ref(),
            "remote",
            "get-url",
            remote,
        ])
        .output()?;
    if !output.status.success() {
        bail!("cannot resolve git remote `{remote}`");
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

fn sanitize_remote(url: &str) -> String {
    if let Some(scheme) = url.find("://") {
        let (prefix, rest) = url.split_at(scheme + 3);
        if let Some(at) = rest.find('@') {
            return format!("{prefix}{}", &rest[at + 1..]);
        }
    }
    url.to_owned()
}

fn remote_branch_sha(root: &Path, remote: &str, branch: &str) -> Result<Option<String>> {
    let output = std::process::Command::new("git")
        .args([
            "-C",
            root.to_string_lossy().as_ref(),
            "ls-remote",
            "--heads",
            remote,
            &format!("refs/heads/{branch}"),
        ])
        .output()?;
    if !output.status.success() {
        bail!(
            "cannot read remote {remote}: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let expected = format!("refs/heads/{branch}");
    Ok(text.lines().find_map(|line| {
        let mut parts = line.split_whitespace();
        let sha = parts.next()?;
        let reference = parts.next()?;
        (reference == expected).then(|| sha.to_owned())
    }))
}

/// Parse `#1,#2,#3-#9` into normalized card ids.
fn parse_id_list(spec: &str) -> Result<Vec<String>> {
    fn number(value: &str) -> Result<u64> {
        value
            .trim()
            .trim_start_matches('#')
            .parse::<u64>()
            .with_context(|| format!("`{value}` is not a card number"))
    }
    let mut ids = Vec::new();
    for part in spec.split(',') {
        let part = part.trim();
        if part.is_empty() {
            continue;
        }
        if let Some((start, end)) = part.split_once('-') {
            let start = number(start)?;
            let end = number(end)?;
            if start > end {
                bail!("range `{part}` is descending");
            }
            for value in start..=end {
                ids.push(format!("#{value:04}"));
            }
        } else {
            ids.push(format!("#{:04}", number(part)?));
        }
    }
    if ids.is_empty() {
        bail!("no card ids in `{spec}`");
    }
    Ok(ids)
}

fn transition_targets(id: Option<&str>, ids: Option<&str>) -> Result<Vec<String>> {
    match (id, ids) {
        (Some(id), None) => Ok(vec![id.to_owned()]),
        (None, Some(ids)) => parse_id_list(ids),
        (Some(_), Some(_)) => bail!("pass either a card id or --ids, not both"),
        (None, None) => bail!("pass a card id or --ids"),
    }
}

fn refuse_sandbox_gate(ctx: &CliRef, action: Action) -> Result<()> {
    if let Ok(branch) = mdboard_git::current_branch(ctx.root)
        && branch.starts_with("sandbox/")
        && matches!(
            action,
            Action::AcceptIdea
                | Action::Handover
                | Action::Complete
                | Action::Merge
                | Action::Release
        )
    {
        bail!("this gate is refused in a sandbox; return to upstream first");
    }
    Ok(())
}

/// Apply one action to many cards with a single board load, one event per card
/// and one view refresh. A failure names the id and leaves earlier cards valid.
fn run_transition_batch(
    ctx: &CliRef,
    ids: &[String],
    action: Action,
    reason: Option<&str>,
    authorised_by: Option<&str>,
    authorization: Option<&str>,
    commit: Option<&str>,
) -> Result<()> {
    refuse_sandbox_gate(ctx, action)?;
    if ids.len() == 1 {
        return run_transition(
            ctx,
            &ids[0],
            action,
            reason,
            authorised_by,
            authorization,
            commit,
        );
    }
    let actor = require_actor(ctx.actor)?;
    let mut session = mdboard_actions::process::Session::load(ctx.root, &actor)?;
    for id in ids {
        let card = mdboard_actions::process::transition_in(
            &mut session,
            id,
            action,
            reason,
            authorised_by,
            authorization,
            commit,
        )
        .with_context(|| format!("batch `{action}` failed for {id}"))?;
        print_process_card(&card, ctx.json)?;
    }
    refresh_views_from(ctx, &session.loaded)
}

fn run_transition(
    ctx: &CliRef,
    id: &str,
    action: Action,
    reason: Option<&str>,
    authorised_by: Option<&str>,
    authorization: Option<&str>,
    commit: Option<&str>,
) -> Result<()> {
    refuse_sandbox_gate(ctx, action)?;
    let actor = require_actor(ctx.actor)?;
    let mut session = mdboard_actions::process::Session::load(ctx.root, &actor)?;
    let card = mdboard_actions::process::transition_in(
        &mut session,
        id,
        action,
        reason,
        authorised_by,
        authorization,
        commit,
    )?;
    print_process_card(&card, ctx.json)?;
    if action == Action::Handover && !ctx.json {
        println!("\n{CREATOR_THANK_YOU}");
    }
    refresh_views_from(ctx, &session.loaded)
}

fn print_process_card(card: &ProcessCard, json: bool) -> Result<()> {
    if json {
        println!("{}", serde_json::to_string_pretty(card)?);
        return Ok(());
    }
    println!("{} — {}", card.id, card.title);
    println!("  kind:   {}", card.kind);
    println!("  state:  {}", card.state);
    println!("  owner:  {}", card.initiator);
    if let Some(parent) = &card.parent {
        println!("  parent: {parent}");
    }
    if let Some(estimate) = &card.estimate {
        println!(
            "  estimate: {:.0} tokens, {:.2} agent hours (weighted)",
            estimate.tokens.weighted, estimate.agent_hours.weighted
        );
    }
    if let Some(report) = &card.report {
        println!("  report: {report}");
    }
    if !card.code_commits.is_empty() {
        println!("  code commits:");
        for commit in &card.code_commits {
            println!("    {} {}", commit.hash, commit.subject);
        }
    }
    Ok(())
}

fn print_process_context(loaded: &ProcessLoaded, json: bool, compact: bool) -> Result<()> {
    if compact {
        if json {
            bail!("--compact is text-only; compact JSON is not implemented");
        }
        print!("{}", render_process_context_compact(loaded));
        return Ok(());
    }
    let active_batches = loaded.active_batches_in_priority_order();
    let active = active_batches.first().copied();
    let working = loaded.working_tasks().next();
    let pending = loaded.pending_meetings();
    let questions = pending_questions(&loaded.events);
    let blocked = loaded
        .cards
        .iter()
        .filter(|card| card.state == ProcessState::Blocked && card.archived_at.is_none())
        .collect::<Vec<_>>();
    let errors = loaded
        .cards
        .iter()
        .filter(|card| card.state == ProcessState::Error && card.archived_at.is_none())
        .collect::<Vec<_>>();

    if json {
        println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({
                "schema": loaded.schema,
                "version": loaded.version,
                "branches": {
                    "stable": loaded.policy.branches.stable,
                    "nightly": loaded.policy.branches.nightly,
                    "upstream": loaded.policy.branches.upstream,
                },
                "iteration": loaded.upstream.as_ref().map(|iteration| serde_json::json!({
                    "iteration": iteration.iteration,
                    "status": iteration.status,
                    "base": iteration.base,
                    "writer": iteration.writer,
                })),
                "roadmap": {
                    "count": loaded.roadmap_count(),
                    "limit": loaded.roadmap_limit(),
                    "estimated_cost_eur": loaded.estimated_cost_eur(),
                },
                "standing_orders": {
                    "active": loaded.active_orders().len(),
                    "draft": loaded.orders.iter().filter(|order| order.status == mdboard_core::process::OrderStatus::Draft).count(),
                    "retired": loaded.orders.iter().filter(|order| order.status == mdboard_core::process::OrderStatus::Retired).count(),
                },
                "governance": {
                    "guardian": {
                        "name": loaded.policy.guardian.name,
                        "email": loaded.policy.guardian.email,
                    },
                    "ssh_enabled": mdboard_actions::process::has_ssh_keys(loaded),
                    "co_guardians": loaded.policy.guardian.co_guardians.len(),
                    "allocated_seats": loaded.policy.stakeholders.total_seats(),
                    "max_seats": loaded.policy.stakeholders.max_seats,
                    "quorum_seats": loaded.policy.stakeholders.quorum_seats,
                    "stakeholders": loaded.policy.stakeholders.members.len(),
                },
                "active_batch": active.map(|card| serde_json::json!({"id": card.id, "state": card.state})),
                "active_batches": active_batches.iter().map(|card| serde_json::json!({"id": card.id, "state": card.state})).collect::<Vec<_>>(),
                "multiple_active_batches": active_batches.len() > 1,
                "working_task": working.map(|card| serde_json::json!({"id": card.id, "state": card.state})),
                "pending_questions": questions.iter().map(|event| serde_json::json!({
                    "id": event.metadata.get("question"),
                    "text": event.metadata.get("text"),
                    "card": event.card,
                })).collect::<Vec<_>>(),
                "pending_meetings": pending.iter().map(|meeting| serde_json::json!({
                    "id": meeting.id, "kind": meeting.kind, "status": meeting.status
                })).collect::<Vec<_>>(),
                "blocked": blocked.iter().map(|card| card.id.clone()).collect::<Vec<_>>(),
                "error_tasks": errors.iter().map(|card| card.id.clone()).collect::<Vec<_>>(),
                "cards": loaded.cards.len(),
            }))?
        );
        return Ok(());
    }

    println!("# mdboard context (1.0)\n");
    if let Ok(branch) = mdboard_git::current_branch(&loaded.root)
        && branch.starts_with("sandbox/")
    {
        println!("- MODE: SANDBOX — playground only (`{branch}`)");
        println!("  return: mdboard sandbox leave");
    }
    println!("- schema: {}", loaded.schema);
    println!(
        "- branches: `{}` (stable) ← `{}` (nightly) ← `{}` (upstream)",
        loaded.policy.branches.stable,
        loaded.policy.branches.nightly,
        loaded.policy.branches.upstream
    );
    match &loaded.upstream {
        Some(iteration) => println!(
            "- iteration: {} ({:?}), writer `{}`",
            iteration.iteration, iteration.status, iteration.writer
        ),
        None => println!("- iteration: none open"),
    }
    println!(
        "- roadmap: {} of {} batches, estimated €{:.4}",
        loaded.roadmap_count(),
        loaded.roadmap_limit(),
        loaded.estimated_cost_eur()
    );
    println!(
        "- governance: guardian `{}`, {}/{} seats, quorum {}",
        loaded.policy.guardian.name,
        loaded.policy.stakeholders.total_seats(),
        loaded.policy.stakeholders.max_seats,
        loaded.policy.stakeholders.quorum_seats
    );
    println!("- standing orders: {} active", loaded.active_orders().len());
    if let Some(rotations) = &loaded.rotations {
        for (key, rotation) in &rotations.rotations {
            let Some(days) = rotation.auto_rotate_days else {
                continue;
            };
            let Some(last) = &rotation.last_rotated else {
                continue;
            };
            let Ok(last) = chrono::DateTime::parse_from_rfc3339(last) else {
                continue;
            };
            let due = last + chrono::Duration::days(i64::from(days));
            if chrono::Utc::now() >= due {
                println!("- rotation due: {key} (since {})", due.to_rfc3339());
            }
        }
    }
    println!(
        "- ssh authentication: {}",
        if mdboard_actions::process::has_ssh_keys(loaded) {
            "enabled"
        } else {
            "disabled"
        }
    );
    if let Some(card) = active {
        println!(
            "- applicable orders: {}",
            loaded.applicable_orders(card).len()
        );
    }
    match active {
        Some(card) => {
            println!("- active batch: {} ({})", card.id, card.state);
            if let Some(vote) = loaded.latest_vote_for(&card.id) {
                println!("- active vote: {} ({:?})", vote.id, vote.status);
            }
            for extra in active_batches.iter().skip(1) {
                println!("- additional active batch: {} ({})", extra.id, extra.state);
            }
            if active_batches.len() > 1 {
                println!(
                    "- WARNING: {} active batches; trust the card state and batch-status",
                    active_batches.len()
                );
            }
        }
        None => println!("- active batch: none"),
    }
    match working {
        Some(card) => println!("- working task: {}", card.id),
        None => println!("- working task: none"),
    }
    for question in &questions {
        println!(
            "- question: {} ({})",
            question.metadata.get("text").map_or("", String::as_str),
            question.card.as_deref().unwrap_or("")
        );
    }
    if pending.is_empty() {
        println!("- meetings: none pending");
    } else {
        for meeting in &pending {
            println!(
                "- meeting: {} ({:?}, {:?})",
                meeting.id, meeting.kind, meeting.status
            );
        }
    }
    if blocked.is_empty() && errors.is_empty() {
        println!("- blocked/error: none");
    } else {
        for card in blocked {
            println!(
                "- blocked: {} — {}",
                card.id,
                card.blocked_reason.as_deref().unwrap_or("")
            );
        }
        for card in errors {
            println!("- error task: {}", card.id);
        }
    }
    Ok(())
}

fn print_brief_stateless(ctx: &CliRef, json: bool, compact: bool) -> Result<()> {
    if compact {
        if json {
            bail!("--compact is text-only; compact JSON is not implemented");
        }
        let loaded = ProcessLoaded::load(ctx.root)?;
        print!("{}", render_process_brief_compact(&loaded)?);
        return Ok(());
    }
    let generation = mdboard_driver::cache::generation(ctx.root);
    let path = mdboard_driver::cache::brief_cache_path(ctx.root);
    let config = file_mtime(&ctx.root.join("mdboard.toml"));
    let actors = file_mtime(&actors_path(ctx.root)?);
    let head = file_mtime(&ctx.root.join(".git/HEAD"));
    if let Some(cache) = BriefCache::read(&path)?
        && cache.is_current(generation, config, actors, head)
    {
        print!("{}", if json { &cache.json } else { &cache.text });
    } else {
        let loaded = ProcessLoaded::load(ctx.root)?;
        let text = render_process_brief(&loaded, false)?;
        let json_text = render_process_brief(&loaded, true)?;
        print!("{}", if json { &json_text } else { &text });
        let cache = BriefCache {
            schema: 1,
            generation,
            config_mtime: config,
            actors_mtime: actors,
            head_mtime: head,
            text,
            json: json_text,
        };
        let _ = cache.write(&path);
    }
    Ok(())
}

/// One request/response round trip to an optional daemon. Any failure is `None`,
/// which makes the caller fall back to the stateless path.
#[cfg(unix)]
fn daemon_request(socket: &Path, request: &serde_json::Value) -> Option<serde_json::Value> {
    use std::io::{BufRead, BufReader, Write as _};
    use std::os::unix::net::UnixStream;
    let mut stream = UnixStream::connect(socket).ok()?;
    stream
        .set_read_timeout(Some(std::time::Duration::from_secs(2)))
        .ok()?;
    writeln!(stream, "{}", serde_json::to_string(request).ok()?).ok()?;
    stream.flush().ok()?;
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    reader.read_line(&mut line).ok()?;
    serde_json::from_str(&line).ok()
}

#[cfg(not(unix))]
fn daemon_request(_socket: &Path, _request: &serde_json::Value) -> Option<serde_json::Value> {
    None
}

/// Optional long-lived daemon: holds the parsed model and answers `brief`
/// requests over a Unix socket, reloading when the board write generation
/// advances. It is read-only; writes always use the stateless CLI.
#[cfg(unix)]
fn daemon_key(ctx: &CliRef) -> (u64, i128, i128, i128) {
    (
        mdboard_driver::cache::generation(ctx.root),
        file_mtime(&ctx.root.join("mdboard.toml")),
        file_mtime(&actors_path(ctx.root).unwrap_or_default()),
        file_mtime(&ctx.root.join(".git/HEAD")),
    )
}

fn serve_daemon(ctx: &CliRef, socket: &Path) -> Result<()> {
    use std::io::{BufRead, BufReader, Write as _};
    use std::os::unix::net::{UnixListener, UnixStream};
    let mut loaded = ProcessLoaded::load(ctx.root)?;
    let mut key = daemon_key(ctx);
    let mut brief_text = render_process_brief(&loaded, false)?;
    let mut brief_json = render_process_brief(&loaded, true)?;
    let mut brief_compact = render_process_brief_compact(&loaded)?;
    let canonical_root = ctx
        .root
        .canonicalize()
        .unwrap_or_else(|_| ctx.root.to_path_buf());
    let root_text = canonical_root.to_string_lossy().into_owned();
    if socket.exists() {
        // A live daemon owns this path: never steal it from another project.
        if UnixStream::connect(socket).is_ok() {
            bail!(
                "another mdboard daemon is already listening on {}; use a different --socket",
                socket.display()
            );
        }
        std::fs::remove_file(socket)
            .with_context(|| format!("cannot remove stale socket {}", socket.display()))?;
    }
    let listener =
        UnixListener::bind(socket).with_context(|| format!("cannot bind {}", socket.display()))?;
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(socket, std::fs::Permissions::from_mode(0o600));
    }
    println!("mdboard serve: listening on {}", socket.display());
    for connection in listener.incoming() {
        let mut stream = connection?;
        let reader_stream = stream.try_clone()?;
        let mut reader = BufReader::new(reader_stream);
        let mut line = String::new();
        while reader.read_line(&mut line)? > 0 {
            let trimmed = line.trim();
            if !trimmed.is_empty() {
                let request: serde_json::Value =
                    serde_json::from_str(trimmed).unwrap_or_else(|_| serde_json::json!({}));
                let current = daemon_key(ctx);
                if current != key {
                    loaded = ProcessLoaded::load(ctx.root)?;
                    brief_text = render_process_brief(&loaded, false)?;
                    brief_json = render_process_brief(&loaded, true)?;
                    brief_compact = render_process_brief_compact(&loaded)?;
                    key = current;
                }
                // The socket may be shared by projects: only answer for our root.
                let response = if request.get("root").and_then(serde_json::Value::as_str)
                    != Some(root_text.as_str())
                {
                    serde_json::json!({"ok": false, "error": "daemon serves a different board"})
                } else {
                    match request.get("command").and_then(serde_json::Value::as_str) {
                        Some("ping") => {
                            serde_json::json!({"ok": true, "root": root_text.clone()})
                        }
                        Some("brief") => {
                            let json = request
                                .get("json")
                                .and_then(serde_json::Value::as_bool)
                                .unwrap_or(false);
                            let compact = request
                                .get("compact")
                                .and_then(serde_json::Value::as_bool)
                                .unwrap_or(false);
                            let output = if compact {
                                &brief_compact
                            } else if json {
                                &brief_json
                            } else {
                                &brief_text
                            };
                            serde_json::json!({"ok": true, "output": output})
                        }
                        _ => serde_json::json!({"ok": false, "error": "unsupported command"}),
                    }
                };
                writeln!(stream, "{}", serde_json::to_string(&response)?)?;
                stream.flush()?;
            }
            line.clear();
        }
    }
    Ok(())
}

#[cfg(not(unix))]
fn serve_daemon(_ctx: &CliRef, _socket: &Path) -> Result<()> {
    bail!("mdboard serve requires a Unix socket")
}

#[derive(serde::Serialize, serde::Deserialize)]
struct BriefCache {
    schema: u32,
    generation: u64,
    config_mtime: i128,
    actors_mtime: i128,
    head_mtime: i128,
    text: String,
    json: String,
}

impl BriefCache {
    fn is_current(&self, generation: u64, config: i128, actors: i128, head: i128) -> bool {
        self.schema == 1
            && self.generation == generation
            && self.config_mtime == config
            && self.actors_mtime == actors
            && self.head_mtime == head
    }

    fn read(path: &Path) -> Result<Option<Self>> {
        if !path.is_file() {
            return Ok(None);
        }
        Ok(serde_json::from_slice(&std::fs::read(path)?).ok())
    }

    fn write(&self, path: &Path) -> Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(path, serde_json::to_vec(self)?)?;
        Ok(())
    }
}

fn file_mtime(path: &Path) -> i128 {
    std::fs::metadata(path)
        .ok()
        .and_then(|metadata| metadata.modified().ok())
        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |age| i128::try_from(age.as_nanos()).unwrap_or(i128::MAX))
}

fn truncate_chars(text: &str, limit: usize) -> String {
    if text.chars().count() > limit {
        let mut out = text
            .chars()
            .take(limit.saturating_sub(1))
            .collect::<String>();
        out.push('…');
        out
    } else {
        text.to_owned()
    }
}

fn compact_card_list(cards: &[&mdboard_core::process::ProcessCard]) -> String {
    if cards.is_empty() {
        return "none".to_owned();
    }
    let mut out = String::new();
    for (index, card) in cards.iter().take(20).enumerate() {
        if index == 0 {
            out.push_str(&format!("{} ({})", card.id, card.state));
        } else {
            out.push_str(", ");
            out.push_str(&card.id);
        }
    }
    if cards.len() > 20 {
        out.push_str(&format!(", +{} more (see batch-status)", cards.len() - 20));
    }
    out
}

fn compact_meeting_list(meetings: &[&mdboard_core::process::Meeting]) -> String {
    let mut out = String::new();
    for (index, meeting) in meetings.iter().take(3).enumerate() {
        if index > 0 {
            out.push_str(", ");
        }
        out.push_str(&format!("{} ({:?})", meeting.id, meeting.kind));
    }
    if meetings.len() > 3 {
        out.push_str(&format!(", +{} more", meetings.len() - 3));
    }
    out
}

fn compact_question_list(questions: &[&mdboard_core::process::Event]) -> String {
    let mut out = String::new();
    for (index, question) in questions.iter().take(3).enumerate() {
        if index > 0 {
            out.push_str(", ");
        }
        let text = question.metadata.get("text").map_or("", String::as_str);
        out.push_str(&format!(
            "{} ({})",
            truncate_chars(text, 120),
            question.card.as_deref().unwrap_or("")
        ));
    }
    if questions.len() > 3 {
        out.push_str(&format!(", +{} more", questions.len() - 3));
    }
    out
}

fn render_process_context_compact(loaded: &ProcessLoaded) -> String {
    use std::fmt::Write as _;
    let mut out = String::new();
    if let Some(iteration) = &loaded.upstream {
        let _ = writeln!(
            out,
            "- iteration: {} ({:?}), writer `{}`",
            iteration.iteration, iteration.status, iteration.writer
        );
    } else {
        let _ = writeln!(out, "- iteration: none open");
    }
    let _ = writeln!(
        out,
        "- roadmap: {} of {} (€{:.4})",
        loaded.roadmap_count(),
        loaded.roadmap_limit(),
        loaded.estimated_cost_eur()
    );
    let _ = writeln!(
        out,
        "- governance: guardian `{}`, {}/{} seats, quorum {}",
        loaded.policy.guardian.name,
        loaded.policy.stakeholders.total_seats(),
        loaded.policy.stakeholders.max_seats,
        loaded.policy.stakeholders.quorum_seats
    );
    if !loaded.active_orders().is_empty() {
        let _ = writeln!(out, "- orders: {} active", loaded.active_orders().len());
    }
    let _ = writeln!(
        out,
        "- ssh: {}",
        if mdboard_actions::process::has_ssh_keys(loaded) {
            "enabled"
        } else {
            "disabled"
        }
    );
    if let Some(rotations) = &loaded.rotations {
        for (key, rotation) in &rotations.rotations {
            let Some(days) = rotation.auto_rotate_days else {
                continue;
            };
            let Some(last) = &rotation.last_rotated else {
                continue;
            };
            let Ok(last) = chrono::DateTime::parse_from_rfc3339(last) else {
                continue;
            };
            let due = last + chrono::Duration::days(i64::from(days));
            if chrono::Utc::now() >= due {
                let _ = writeln!(out, "- rotation due: {key} (since {})", due.to_rfc3339());
            }
        }
    }
    let active_batches = loaded.active_batches_in_priority_order();
    let _ = writeln!(out, "- active: {}", compact_card_list(&active_batches));
    if let Some(card) = active_batches.first()
        && let Some(vote) = loaded.latest_vote_for(&card.id)
    {
        let _ = writeln!(out, "- vote: {} ({:?})", vote.id, vote.status);
    }
    match loaded.working_tasks().next() {
        Some(card) => {
            let _ = writeln!(out, "- working: {}", card.id);
        }
        None => {
            let _ = writeln!(out, "- working: none");
        }
    }
    let pending = loaded.pending_meetings();
    let questions = pending_questions(&loaded.events);
    if pending.is_empty() && questions.is_empty() {
        let _ = writeln!(out, "- needs: nothing pending");
    } else if pending.is_empty() {
        let _ = writeln!(out, "- needs: {} open question(s)", questions.len());
    } else {
        let _ = writeln!(out, "- needs: {}", compact_meeting_list(&pending));
    }
    if !questions.is_empty() {
        let _ = writeln!(out, "- questions: {} open", questions.len());
    }
    if loaded.pending_cleanup_prompt() {
        let _ = writeln!(out, "- cleanup: required");
    }
    if active_batches.len() > 1 {
        let _ = writeln!(out, "- warnings: {} active batches", active_batches.len());
    }
    out
}

fn render_process_brief_compact(loaded: &ProcessLoaded) -> Result<String> {
    use std::fmt::Write as _;
    let pending = loaded.pending_meetings();
    let questions = pending_questions(&loaded.events);
    let active_batches = loaded.active_batches_in_priority_order();
    let working = loaded.working_tasks().next();
    let mut out = String::new();
    writeln!(out, "# mdboard brief (compact)\n")?;
    if let Ok(branch) = mdboard_git::current_branch(&loaded.root)
        && branch.starts_with("sandbox/")
    {
        writeln!(
            out,
            "- MODE: SANDBOX (`{branch}`); return: mdboard sandbox leave"
        )?;
    }
    writeln!(out, "- active: {}", compact_card_list(&active_batches))?;
    match working {
        Some(card) => writeln!(out, "- working: {}", card.id)?,
        None => writeln!(out, "- working: none")?,
    }
    if !questions.is_empty() {
        writeln!(out, "- question: {}", compact_question_list(&questions))?;
    }
    if pending.is_empty() && questions.is_empty() {
        writeln!(out, "- needs you: nothing pending")?;
    } else if pending.is_empty() {
        writeln!(out, "- needs you: {} open question(s)", questions.len())?;
    } else {
        writeln!(out, "- needs you: {}", compact_meeting_list(&pending))?;
    }
    if loaded.pending_cleanup_prompt() {
        writeln!(out, "- cleanup: required")?;
    }
    writeln!(
        out,
        "- roadmap: {} of {} (€{:.4})",
        loaded.roadmap_count(),
        loaded.roadmap_limit(),
        loaded.estimated_cost_eur()
    )?;
    writeln!(
        out,
        "- governance: guardian `{}`, {}/{} seats, quorum {}",
        loaded.policy.guardian.name,
        loaded.policy.stakeholders.total_seats(),
        loaded.policy.stakeholders.max_seats,
        loaded.policy.stakeholders.quorum_seats
    )?;
    if !loaded.active_orders().is_empty() {
        writeln!(out, "- orders: {} active", loaded.active_orders().len())?;
    }
    writeln!(
        out,
        "- ssh: {}",
        if mdboard_actions::process::has_ssh_keys(loaded) {
            "enabled"
        } else {
            "disabled"
        }
    )?;
    if active_batches.len() > 1 {
        writeln!(out, "- warnings: {} active batches", active_batches.len())?;
    }
    Ok(out)
}

fn render_process_brief(loaded: &ProcessLoaded, json: bool) -> Result<String> {
    use std::fmt::Write as _;
    let pending = loaded.pending_meetings();
    let questions = pending_questions(&loaded.events);
    let active_batches = loaded.active_batches_in_priority_order();
    let active = active_batches.first().copied();
    let working = loaded.working_tasks().next();
    let mut out = String::new();
    if json {
        writeln!(
            out,
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({
                "active_batch": active.map(|card| card.id.clone()),
                "working_task": working.map(|card| card.id.clone()),
                "standing_orders": loaded.active_orders().len(),
                "governance": {
                    "guardian": loaded.policy.guardian.name,
                    "ssh_enabled": mdboard_actions::process::has_ssh_keys(loaded),
                    "stakeholders": loaded.policy.stakeholders.members.len(),
                    "allocated_seats": loaded.policy.stakeholders.total_seats(),
                    "max_seats": loaded.policy.stakeholders.max_seats,
                    "quorum_seats": loaded.policy.stakeholders.quorum_seats,
                },
                "needs_human": pending.iter().map(|meeting| meeting.id.clone()).collect::<Vec<_>>(),
                "needs_agent_cleanup": loaded.pending_cleanup_prompt(),
                "pending_questions": questions.iter().map(|event| serde_json::json!({
                    "id": event.metadata.get("question"),
                    "text": event.metadata.get("text"),
                    "card": event.card,
                })).collect::<Vec<_>>(),
                "roadmap": loaded.roadmap_count(),
                "limit": loaded.roadmap_limit(),
                "estimated_cost_eur": loaded.estimated_cost_eur(),
            }))?
        )?;
        return Ok(out);
    }
    writeln!(out, "# mdboard brief\n")?;
    if let Ok(branch) = mdboard_git::current_branch(&loaded.root)
        && branch.starts_with("sandbox/")
    {
        writeln!(out, "- MODE: SANDBOX — playground only (`{branch}`)")?;
        writeln!(out, "  return: mdboard sandbox leave")?;
    }
    match active {
        Some(card) => {
            writeln!(out, "- active: {} ({})", card.id, card.state)?;
            for extra in active_batches.iter().skip(1) {
                writeln!(out, "- additional active: {} ({})", extra.id, extra.state)?;
            }
            if active_batches.len() > 1 {
                writeln!(out, "- WARNING: {} active batches", active_batches.len())?;
            }
        }
        None => writeln!(out, "- active: none")?,
    }
    match working {
        Some(card) => writeln!(out, "- working: {}", card.id)?,
        None => writeln!(out, "- working: none")?,
    }
    for question in &questions {
        writeln!(
            out,
            "- question: {} ({})",
            question.metadata.get("text").map_or("", String::as_str),
            question.card.as_deref().unwrap_or("")
        )?;
    }
    if pending.is_empty() && questions.is_empty() {
        writeln!(out, "- needs you: nothing pending")?;
    } else {
        for meeting in &pending {
            writeln!(out, "- needs you: {} ({:?})", meeting.id, meeting.kind)?;
        }
        if pending.is_empty() {
            writeln!(out, "- needs you: {} open question(s)", questions.len())?;
        }
    }
    if loaded.pending_cleanup_prompt() {
        writeln!(
            out,
            "- needs agent: clean temporary build artefacts after the iteration close; record with `mdboard cleanup-ack --freed <size> --notes <what>`"
        )?;
    }
    writeln!(
        out,
        "- roadmap: {} of {} (€{:.4} estimated)",
        loaded.roadmap_count(),
        loaded.roadmap_limit(),
        loaded.estimated_cost_eur()
    )?;
    writeln!(
        out,
        "- governance: guardian `{}`, {}/{} seats, quorum {}",
        loaded.policy.guardian.name,
        loaded.policy.stakeholders.total_seats(),
        loaded.policy.stakeholders.max_seats,
        loaded.policy.stakeholders.quorum_seats
    )?;
    writeln!(
        out,
        "- standing orders: {} active",
        loaded.active_orders().len()
    )?;
    writeln!(
        out,
        "- ssh authentication: {}",
        if mdboard_actions::process::has_ssh_keys(loaded) {
            "enabled"
        } else {
            "disabled"
        }
    )?;
    Ok(out)
}

fn print_process_actions(loaded: &ProcessLoaded, id: &str, json: bool) -> Result<()> {
    let card = loaded
        .find(id)
        .with_context(|| format!("card `{id}` not found"))?;
    let mut rows = Vec::new();
    for action in card.legal_actions() {
        let authority = mdboard_actions::process::action_authority(action, card.kind, card.state)
            .map_or_else(
                || "human".to_owned(),
                |authority| authority.as_str().to_owned(),
            );
        rows.push((action.as_str().to_owned(), authority));
    }
    if card.state == ProcessState::Handover {
        rows.push(("review".to_owned(), "agent".to_owned()));
    }
    if json {
        println!("{}", serde_json::to_string_pretty(&rows)?);
        return Ok(());
    }
    println!(
        "{} is {} {} in `{}`\n",
        card.id,
        if card.kind.is_intent() { "an" } else { "a" },
        card.kind,
        card.state
    );
    if rows.is_empty() {
        println!("no legal actions");
    } else {
        for (action, authority) in rows {
            println!("- {action} ({authority})");
        }
    }
    Ok(())
}

fn print_process_history(
    loaded: &ProcessLoaded,
    id: &str,
    json: bool,
    limit: Option<usize>,
    since: Option<&str>,
) -> Result<()> {
    let normalized = if id.starts_with('#') {
        id.to_owned()
    } else {
        format!("#{id}")
    };
    let mut history = loaded.history(&normalized);
    if let Some(since) = since {
        let since = chrono::DateTime::parse_from_rfc3339(since)
            .with_context(|| format!("invalid --since timestamp `{since}`"))?
            .with_timezone(&chrono::Utc);
        history.retain(|event| {
            chrono::DateTime::parse_from_rfc3339(&event.at)
                .map(|at| at.with_timezone(&chrono::Utc) >= since)
                .unwrap_or(false)
        });
    }
    if let Some(limit) = limit
        && history.len() > limit
    {
        history = history.split_off(history.len() - limit);
    }
    if json {
        println!("{}", serde_json::to_string_pretty(&history)?);
        return Ok(());
    }
    println!("history for {id}\n");
    if history.is_empty() {
        println!("no events");
    } else {
        for event in history {
            let from = event
                .from
                .map_or_else(|| "-".to_owned(), |state| state.to_string());
            let to = event
                .to
                .map_or_else(|| "-".to_owned(), |state| state.to_string());
            let auth = event
                .authorised_by
                .as_deref()
                .map_or(String::new(), |actor| format!(" (by {actor})"));
            println!(
                "- {} {}: {from} -> {to}{auth} [{}]",
                event.at, event.action, event.actor
            );
        }
    }
    Ok(())
}

fn run_task_command(ctx: &CliRef, command: TaskCommand) -> Result<()> {
    let actor = require_actor(ctx.actor)?;
    match command {
        TaskCommand::New {
            parent,
            title,
            body,
            depends_on,
        } => {
            let mut session = mdboard_actions::process::Session::load(ctx.root, &actor)?;
            let card = mdboard_actions::process::task_new_in(
                &mut session,
                &parent,
                &title,
                &body,
                &depends_on,
            )?;
            print_process_card(&card, ctx.json)?;
            refresh_views_from(ctx, &session.loaded)
        }
        TaskCommand::Work { id } => run_transition(ctx, &id, Action::Work, None, None, None, None),
        TaskCommand::Done { id, commit } => {
            let status = std::process::Command::new("git")
                .args([
                    "-C",
                    ctx.root.to_string_lossy().as_ref(),
                    "cat-file",
                    "-e",
                    &format!("{commit}^{{commit}}"),
                ])
                .status()?;
            if !status.success() {
                bail!("commit `{commit}` does not exist in this repository");
            }
            let commit = full_commit(ctx.root, &commit)?;
            run_transition(ctx, &id, Action::Done, None, None, None, Some(&commit))
        }
        TaskCommand::Fail { id, reason } => {
            run_transition(ctx, &id, Action::Fail, Some(&reason), None, None, None)
        }
        TaskCommand::Recover { id, auth } => run_transition(
            ctx,
            &id,
            Action::Recover,
            None,
            auth.authorised_by.as_deref(),
            auth.authorization.as_deref(),
            None,
        ),
    }
}

fn run_upstream_command(ctx: &CliRef, command: UpstreamCommand) -> Result<()> {
    match command {
        UpstreamCommand::Start { base } => {
            let actor = require_actor(ctx.actor)?;
            require_process_role(ctx.root, &actor, &["agent"]).map_err(|_| {
                anyhow::anyhow!(
                    "upstream open is executed by the agent writer, not the human owner; retry with `--actor agent`"
                )
            })?;
            let mut loaded = ProcessLoaded::load(ctx.root)?;
            if loaded.upstream.as_ref().is_some_and(|iteration| {
                iteration.status == mdboard_core::process::IterationStatus::Open
            }) {
                bail!("an upstream iteration is already open");
            }
            if !mdboard_git::is_clean(ctx.root)? {
                let paths = mdboard_git::dirty_paths(ctx.root)?;
                bail!(
                    "the working tree is dirty; upstream open requires a clean tree. Blocking paths:
{}{}",
                    paths
                        .iter()
                        .map(|path| format!("  {path}
"))
                        .collect::<String>(),
                    "commit or stash these paths first."
                );
            }
            let current = mdboard_git::current_branch(ctx.root)?;
            if current != loaded.policy.branches.upstream {
                bail!(
                    "switch to the upstream branch `{}` before starting a iteration",
                    loaded.policy.branches.upstream
                );
            }
            if mdboard_git::branch_exists(ctx.root, &loaded.policy.branches.nightly)? {
                mdboard_git::merge_ff_only(ctx.root, &loaded.policy.branches.nightly)?;
            }
            let base = if base == "HEAD" {
                mdboard_git::head(ctx.root)?
            } else {
                base
            };
            let iteration = loaded
                .upstream
                .as_ref()
                .map_or(1, |record| record.iteration + 1);
            let started_at = mdboard_driver::process::now();
            let lease_expires = (chrono::Utc::now() + chrono::Duration::hours(12))
                .to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
            let record = mdboard_core::process::UpstreamRecord {
                iteration,
                status: mdboard_core::process::IterationStatus::Open,
                base: base.clone(),
                writer: actor.clone(),
                lease_expires,
                started_at,
                merged_at: None,
            };
            loaded.write_upstream(&record)?;
            let event = mdboard_core::process::Event {
                id: loaded.next_event_id("upstream-start", None),
                at: mdboard_driver::process::now(),
                action: "upstream-start".to_owned(),
                card: None,
                from: None,
                to: None,
                actor: actor.clone(),
                executor: actor,
                authorised_by: None,
                authorization: None,
                reason: None,
                commit: None,
                metadata: Default::default(),
            };
            loaded.write_event(&event)?;
            println!("upstream iteration {iteration} is open at {base}");
            auto_audit_after_start(ctx)?;
        }
        UpstreamCommand::Status => {
            let loaded = ProcessLoaded::load(ctx.root)?;
            match loaded.upstream {
                Some(record) => println!(
                    "iteration {} {:?}, base {}, writer {}, lease until {}",
                    record.iteration,
                    record.status,
                    record.base,
                    record.writer,
                    record.lease_expires
                ),
                None => println!("no upstream iteration open"),
            }
        }
        UpstreamCommand::Renew { hours } => {
            let actor = require_actor(ctx.actor)?;
            if hours <= 0 {
                bail!("--hours must be greater than zero");
            }
            let mut loaded = ProcessLoaded::load(ctx.root)?;
            let mut record = loaded
                .upstream
                .clone()
                .context("no upstream iteration is open")?;
            if record.status != mdboard_core::process::IterationStatus::Open {
                bail!("the upstream iteration is not open");
            }
            if record.writer != actor && !actor_can_maintain(ctx.root, &actor)? {
                bail!("only the writer or the owner may renew the lease");
            }
            // A maintainer may renew on the agent's behalf; the writer stays the
            // configured agent so the lease cannot lock the agent out.
            record.lease_expires = (chrono::Utc::now() + chrono::Duration::hours(hours))
                .to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
            loaded.write_upstream(&record)?;
            println!("lease renewed until {}", record.lease_expires);
        }
        UpstreamCommand::Clear => {
            let actor = require_actor(ctx.actor)?;
            require_process_role(ctx.root, &actor, &["maintainer"])?;
            let mut loaded = ProcessLoaded::load(ctx.root)?;
            let mut record = loaded
                .upstream
                .clone()
                .context("no upstream iteration is open")?;
            record.lease_expires = mdboard_driver::process::now();
            record.writer = agent_actor_id(ctx.root)?;
            loaded.write_upstream(&record)?;
            println!(
                "writer lease cleared for iteration {} (writer: {})",
                record.iteration, record.writer
            );
        }
        UpstreamCommand::Close { auth } => {
            let actor = require_actor(ctx.actor)?;
            require_owner_or_delegated(ctx.root, &actor, &auth)?;
            let loaded = ProcessLoaded::load(ctx.root)?;
            let iteration = loaded
                .upstream
                .as_ref()
                .context("no upstream iteration is open; nothing to close")?;
            if iteration.status != mdboard_core::process::IterationStatus::Open {
                bail!(
                    "the upstream iteration {} is {:?}; only an open iteration can be closed",
                    iteration.iteration,
                    iteration.status
                );
            }
            if loaded.active_batches().next().is_some() {
                bail!("a batch is still active; complete or block it before closing");
            }
            if !mdboard_git::is_clean(ctx.root)? {
                bail!("the working tree is dirty; commit or stash changes before closing");
            }
            // The version step writes and commits on the current branch; closing
            // from a sandbox would strand that commit outside upstream/nightly.
            let upstream_branch = loaded.policy.branches.upstream.clone();
            let current = mdboard_git::current_branch(ctx.root)?;
            if current != upstream_branch {
                bail!(
                    "upstream close must run on the upstream branch `{upstream_branch}`, not `{current}`"
                );
            }
            let exe = std::env::current_exe()?;
            let run = |args: &[&str]| -> Result<()> {
                let status = std::process::Command::new(&exe)
                    .args(["--root", &ctx.root.to_string_lossy()])
                    .args(args)
                    .status()?;
                if !status.success() {
                    bail!("close step failed: {}", args.join(" "));
                }
                Ok(())
            };
            let version_paths = [
                "VERSION",
                "Cargo.toml",
                "Cargo.lock",
                "CHANGELOG.md",
                "MDBOARD",
                "BUILD",
                "BUILD_DATE",
            ];
            let snapshots = version_paths
                .iter()
                .map(|path| {
                    let path = ctx.root.join(path);
                    (path.clone(), std::fs::read(&path).ok())
                })
                .collect::<Vec<_>>();
            let restore = || {
                for (path, bytes) in &snapshots {
                    match bytes {
                        Some(bytes) => {
                            let _ = std::fs::write(path, bytes);
                        }
                        None => {
                            let _ = std::fs::remove_file(path);
                        }
                    }
                }
                let _ = std::process::Command::new("git")
                    .args(["-C", ctx.root.to_string_lossy().as_ref(), "reset", "--"])
                    .args(version_paths)
                    .status();
            };
            // A failed merge leaves the version commit behind with the iteration
            // still open. Detect that retry state so the close never bumps twice.
            let last_subject = std::process::Command::new("git")
                .args([
                    "-C",
                    ctx.root.to_string_lossy().as_ref(),
                    "log",
                    "-1",
                    "--format=%s",
                ])
                .output()
                .ok()
                .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_owned())
                .unwrap_or_default();
            if last_subject != "close iteration version metadata" {
                let mut close_args = vec![
                    "--actor".to_owned(),
                    actor.clone(),
                    "version".to_owned(),
                    "close-iteration".to_owned(),
                ];
                if let Some(authorised_by) = auth.authorised_by.as_deref() {
                    close_args.push("--authorised-by".to_owned());
                    close_args.push(authorised_by.to_owned());
                }
                if let Some(statement) = auth.authorization.as_deref() {
                    close_args.push("--authorization".to_owned());
                    close_args.push(statement.to_owned());
                }
                let close_args = close_args.iter().map(String::as_str).collect::<Vec<_>>();
                if let Err(error) = run(&close_args) {
                    restore();
                    return Err(error);
                }
                let existing = version_paths
                    .iter()
                    .filter(|path| ctx.root.join(path).exists())
                    .copied()
                    .collect::<Vec<_>>();
                let status = std::process::Command::new("git")
                    .args(["-C", ctx.root.to_string_lossy().as_ref(), "add"])
                    .args(&existing)
                    .status()?;
                if !status.success() {
                    restore();
                    bail!("could not stage version metadata");
                }
                let status = std::process::Command::new("git")
                    .args([
                        "-C",
                        ctx.root.to_string_lossy().as_ref(),
                        "commit",
                        "-m",
                        "close iteration version metadata",
                    ])
                    .env("GIT_AUTHOR_NAME", "mdboard")
                    .env("GIT_AUTHOR_EMAIL", "no-reply@mdboard.io")
                    .env("GIT_COMMITTER_NAME", "mdboard")
                    .env("GIT_COMMITTER_EMAIL", "no-reply@mdboard.io")
                    .status()?;
                if !status.success() {
                    restore();
                    bail!("could not commit version metadata");
                }
            } else {
                println!("version metadata is already bumped; retrying the merge");
            }
            let statement = auth
                .authorization
                .as_deref()
                .unwrap_or("close the iteration");
            let authorised_by = auth.authorised_by.as_deref().unwrap_or(&actor);
            let agent = agent_actor_id(ctx.root)?;
            let merge_args = [
                "--actor".to_owned(),
                agent,
                "upstream".to_owned(),
                "merge".to_owned(),
                "--authorised-by".to_owned(),
                authorised_by.to_owned(),
                "--authorization".to_owned(),
                statement.to_owned(),
            ];
            let merge_args = merge_args.iter().map(String::as_str).collect::<Vec<_>>();
            run(&merge_args)?;
            let remote = &loaded.policy.branches.remote;
            let upstream = &loaded.policy.branches.upstream;
            let nightly = &loaded.policy.branches.nightly;
            let push = std::process::Command::new("git")
                .args([
                    "-C",
                    ctx.root.to_string_lossy().as_ref(),
                    "push",
                    remote,
                    upstream,
                    nightly,
                ])
                .status()?;
            if !push.success() {
                bail!(
                    "iteration merged locally to {nightly}, but push to {remote} failed; fix the remote and resume with `mdboard upstream push`"
                );
            }
            println!("closed iteration and pushed {upstream} and {nightly} to {remote}");
            println!(
                "\ncleanup prompt for the agent: remove this project's temporary build artefacts using its own build tooling. Do not remove tracked files, board state, attachments, receipts, uncommitted work or the installed mdboard binary. Report what was freed with `mdboard cleanup-ack --freed <size> --notes <what>`."
            );
        }
        UpstreamCommand::Open { base } => {
            let actor = require_actor(ctx.actor)?;
            require_process_role(ctx.root, &actor, &["agent"]).map_err(|_| {
                anyhow::anyhow!(
                    "upstream open is executed by the agent writer, not the human owner; retry with `--actor agent`"
                )
            })?;
            if !mdboard_git::is_clean(ctx.root)? {
                let paths = mdboard_git::dirty_paths(ctx.root)?;
                bail!(
                    "the working tree is dirty; upstream open requires a clean tree. Blocking paths:
{}{}",
                    paths
                        .iter()
                        .map(|path| format!("  {path}
"))
                        .collect::<String>(),
                    "commit or stash these paths first."
                );
            }
            let exe = std::env::current_exe()?;
            let status = std::process::Command::new(&exe)
                .args([
                    "--root",
                    &ctx.root.to_string_lossy(),
                    "--actor",
                    &actor,
                    "upstream",
                    "start",
                    "--base",
                    &base,
                ])
                .status()?;
            if !status.success() {
                bail!("upstream open failed");
            }
        }
        UpstreamCommand::Push { dry_run, auth } => {
            let actor = require_actor(ctx.actor)?;
            require_owner_or_delegated(ctx.root, &actor, &auth)?;
            let mut loaded = ProcessLoaded::load(ctx.root)?;
            if !mdboard_git::is_clean(ctx.root)? {
                bail!("the working tree is dirty; commit or stash changes before pushing");
            }
            let upstream = loaded.policy.branches.upstream.clone();
            let remote = loaded.policy.branches.remote.clone();
            let branch = mdboard_git::current_branch(ctx.root)?;
            if branch != upstream {
                bail!("upstream push requires branch `{upstream}`, current branch is `{branch}`");
            }
            let head = mdboard_git::head(ctx.root)?;
            let remote_ref = remote_branch_sha(ctx.root, &remote, &upstream)?;
            if let Some(remote_sha) = &remote_ref {
                if remote_sha == &head {
                    println!("upstream is already up to date on {remote}/{upstream}");
                    return Ok(());
                }
                let ancestor = std::process::Command::new("git")
                    .args([
                        "-C",
                        ctx.root.to_string_lossy().as_ref(),
                        "merge-base",
                        "--is-ancestor",
                        remote_sha,
                        &head,
                    ])
                    .status()?;
                if !ancestor.success() {
                    bail!(
                        "remote {remote}/{upstream} is not an ancestor of local {upstream}; refusing diverged push"
                    );
                }
            }
            let url = sanitize_remote(&git_remote_url(ctx.root, &remote)?);
            if dry_run {
                println!("would push {upstream} to {remote}/{upstream} ({url}) at {head}");
                return Ok(());
            }
            let push = std::process::Command::new("git")
                .args([
                    "-C",
                    ctx.root.to_string_lossy().as_ref(),
                    "push",
                    "-u",
                    &remote,
                    &upstream,
                ])
                .output()?;
            if !push.status.success() {
                bail!(
                    "git push failed: {}",
                    String::from_utf8_lossy(&push.stderr).trim()
                );
            }
            let verified = remote_branch_sha(ctx.root, &remote, &upstream)?
                .context("remote upstream branch is missing after push")?;
            if verified != head {
                bail!("remote SHA {verified} does not match local {head}");
            }
            let event = mdboard_core::process::Event {
                id: loaded.next_event_id("upstream-push", None),
                at: mdboard_driver::process::now(),
                action: "upstream-push".to_owned(),
                card: None,
                from: None,
                to: None,
                actor: actor.clone(),
                executor: actor,
                authorised_by: auth.authorised_by.clone(),
                authorization: auth.authorization.clone(),
                reason: Some(format!("push {upstream} to {remote}")),
                commit: Some(head.clone()),
                metadata: std::collections::BTreeMap::from([
                    ("remote".to_owned(), remote.clone()),
                    ("branch".to_owned(), upstream.clone()),
                    ("remote_sha".to_owned(), verified.clone()),
                    ("url".to_owned(), url.clone()),
                ]),
            };
            loaded.write_event(&event)?;
            println!("pushed {upstream} to {remote}/{upstream} at {verified} ({url})");
        }
        UpstreamCommand::Merge { auth } => {
            let actor = require_actor(ctx.actor)?;
            require_owner_or_delegated(ctx.root, &actor, &auth)?;
            let mut loaded = ProcessLoaded::load(ctx.root)?;
            let record = loaded
                .upstream
                .clone()
                .context("no upstream iteration is open")?;
            if record.status != mdboard_core::process::IterationStatus::Open {
                bail!("the upstream iteration is not open");
            }
            if loaded.active_batches().next().is_some() {
                bail!("a batch is still in breakdown, doing or handover");
            }
            if loaded
                .cards
                .iter()
                .any(|card| card.state == ProcessState::Blocked && card.archived_at.is_none())
            {
                bail!("a batch is blocked");
            }
            if !mdboard_git::is_clean(ctx.root)? {
                bail!("the working tree is dirty; commit or stash changes before merging");
            }
            let upstream = loaded.policy.branches.upstream.clone();
            let nightly = loaded.policy.branches.nightly.clone();
            if !mdboard_git::branch_exists(ctx.root, &nightly)? {
                mdboard_git::switch_create(ctx.root, &nightly)?;
            } else {
                mdboard_git::switch(ctx.root, &nightly)?;
            }
            let merge_result = mdboard_git::merge_no_ff(
                ctx.root,
                &upstream,
                &format!("Merge upstream iteration {}", record.iteration),
            );
            if let Err(error) = merge_result {
                let _ = write_conflict_report(
                    &loaded,
                    &format!("upstream iteration {} → {nightly}", record.iteration),
                    &error,
                );
                let _ = mdboard_git::switch(ctx.root, &upstream);
                return Err(error);
            }
            let merge_commit = mdboard_git::head(ctx.root)?;
            let mut closed = record.clone();
            closed.status = mdboard_core::process::IterationStatus::Merged;
            closed.merged_at = Some(mdboard_driver::process::now());
            loaded.write_upstream(&closed)?;
            let event = mdboard_core::process::Event {
                id: loaded.next_event_id("upstream-merge", None),
                at: mdboard_driver::process::now(),
                action: "upstream-merge".to_owned(),
                card: None,
                from: None,
                to: None,
                actor: actor.clone(),
                executor: actor,
                authorised_by: auth.authorised_by.clone(),
                authorization: auth.authorization.clone(),
                reason: None,
                commit: Some(merge_commit.clone()),
                metadata: Default::default(),
            };
            loaded.write_event(&event)?;
            refresh_views(ctx)?;
            if !mdboard_git::commit_all(
                ctx.root,
                &format!("Close upstream iteration {}", record.iteration),
            )? {
                bail!("could not commit the upstream iteration closure");
            }
            mdboard_git::switch(ctx.root, &upstream)?;
            // Bring the closure commit back to upstream so the next iteration starts clean.
            mdboard_git::merge_ff_only(ctx.root, &nightly)?;
            println!(
                "iteration {} merged into {nightly} at {merge_commit}",
                record.iteration
            );
        }
        UpstreamCommand::Release { auth } => {
            let actor = require_actor(ctx.actor)?;
            require_owner_or_delegated(ctx.root, &actor, &auth)?;
            let mut loaded = ProcessLoaded::load(ctx.root)?;
            if !mdboard_git::is_clean(ctx.root)? {
                bail!("the working tree is dirty; commit or stash changes before releasing");
            }
            let nightly = loaded.policy.branches.nightly.clone();
            let stable = loaded.policy.branches.stable.clone();
            if !mdboard_git::branch_exists(ctx.root, &nightly)? {
                bail!("the nightly branch `{nightly}` does not exist");
            }
            if !mdboard_git::branch_exists(ctx.root, &stable)? {
                mdboard_git::create_branch(ctx.root, &stable, &nightly)?;
                println!("upstream release: created lifecycle branch {stable} from {nightly}");
            }
            let project_version = std::fs::read_to_string(ctx.root.join("VERSION"))
                .map(|value| value.trim().to_owned())
                .unwrap_or_else(|_| generated_version::VERSION.to_owned());
            let tag = format!("v{project_version}");
            if mdboard_git::tag_exists(ctx.root, &tag)? {
                bail!("release tag `{tag}` already exists");
            }
            let nightly_commit = mdboard_git::rev_parse(ctx.root, &nightly)?;
            mdboard_git::switch(ctx.root, &stable)?;
            let merge_result =
                mdboard_git::merge_no_ff(ctx.root, &nightly, &format!("Release {project_version}"));
            if let Err(error) = merge_result {
                let _ = write_conflict_report(
                    &loaded,
                    &format!("release {nightly} → {stable}"),
                    &error,
                );
                let _ = mdboard_git::switch(ctx.root, &nightly);
                return Err(error);
            }
            let merged_commit = mdboard_git::head(ctx.root)?;
            let releases = loaded.process_root().join("releases");
            std::fs::create_dir_all(&releases)?;
            let notes_path = releases.join(format!("{tag}.md"));
            let owner_line = match auth.authorised_by.as_deref() {
                Some(by) => format!("- Owner: {by} (executed by {actor})"),
                None => format!("- Owner: {actor}"),
            };
            let mut notes = format!(
                "# Release {tag}\n\n- Date: {}\n- Nightly: `{nightly_commit}`\n- Stable merge: `{merged_commit}`\n{owner_line}\n\n## Completed batches\n\n",
                mdboard_driver::process::now()
            );
            let mut completed = 0;
            for card in loaded
                .cards
                .iter()
                .filter(|card| card.state == ProcessState::Completed)
            {
                completed += 1;
                let report = card.report.as_deref().unwrap_or("no report");
                notes.push_str(&format!(
                    "- {} — {} ([report]({report}))\n",
                    card.id, card.title
                ));
            }
            if completed == 0 {
                notes.push_str("- No completed batches in this release.\n");
            }
            std::fs::write(&notes_path, notes)?;
            if !mdboard_git::commit_all(ctx.root, &format!("Release notes {tag}"))? {
                bail!("release notes could not be committed");
            }
            let release_commit = mdboard_git::head(ctx.root)?;
            mdboard_git::tag(ctx.root, &tag)?;
            let event = mdboard_core::process::Event {
                id: loaded.next_event_id("upstream-release", None),
                at: mdboard_driver::process::now(),
                action: "upstream-release".to_owned(),
                card: None,
                from: None,
                to: None,
                actor: actor.clone(),
                executor: actor,
                authorised_by: auth.authorised_by.clone(),
                authorization: auth.authorization.clone(),
                reason: Some(format!("release {tag}")),
                commit: Some(release_commit.clone()),
                metadata: std::collections::BTreeMap::from([
                    ("tag".to_owned(), tag.clone()),
                    ("nightly".to_owned(), nightly.clone()),
                    ("stable".to_owned(), stable.clone()),
                ]),
            };
            loaded.write_event(&event)?;
            if !mdboard_git::commit_all(ctx.root, &format!("Record release {tag}"))? {
                bail!("could not commit the release event");
            }
            println!(
                "released {stable} from {nightly} at {release_commit} ({tag}); notes in {}",
                notes_path.display()
            );
            let _ = mdboard_git::switch(ctx.root, &loaded.policy.branches.upstream);
        }
    }
    refresh_views(ctx)?;
    Ok(())
}

fn write_conflict_report(
    loaded: &ProcessLoaded,
    context: &str,
    error: &anyhow::Error,
) -> Result<()> {
    let directory = loaded.process_root().join("reports");
    std::fs::create_dir_all(&directory)?;
    let stamp = chrono::Utc::now().format("%Y%m%dT%H%M%S").to_string();
    let path = directory.join(format!("conflict-{stamp}.md"));
    let content = format!(
        "# Merge conflict\n\n- Context: {context}\n- Time: {}\n- Working tree: {}\n\n## Error\n\n```text\n{error:#}\n```\n\nThe merge was aborted. A human must decide the resolution; no side was chosen automatically.\n",
        mdboard_driver::process::now(),
        loaded.root.display()
    );
    std::fs::write(&path, content)?;
    eprintln!("conflict report: {}", path.display());
    Ok(())
}

fn full_commit(root: &Path, commit: &str) -> Result<String> {
    let output = std::process::Command::new("git")
        .args([
            "-C",
            root.to_string_lossy().as_ref(),
            "rev-parse",
            "--verify",
            &format!("{commit}^{{commit}}"),
        ])
        .output()?;
    if !output.status.success() {
        bail!("commit `{commit}` does not resolve to a commit");
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

fn validate_commit_paths(
    class: CommitClass,
    paths: &[String],
    explicit_identity: bool,
) -> Result<()> {
    if paths.is_empty() {
        return Ok(());
    }
    let is_generated = |path: &str| {
        matches!(
            path,
            "BOARD.md"
                | "ROADMAP.md"
                | "VERSION"
                | "TAG"
                | "BUILD"
                | "BUILD_DATE"
                | "RELEASE"
                | "CHANGELOG.md"
        )
    };
    let is_code = |path: &str| {
        path.starts_with("crates/")
            || path.starts_with("web/")
            || path.starts_with("sbin/")
            || path == "Cargo.toml"
            || path == "Cargo.lock"
            || path == "Dockerfile"
            || path.starts_with(".github/")
    };
    for path in paths {
        match class {
            CommitClass::Mdboard if is_code(path) => {
                bail!("mdboard identity cannot commit source code: {path}")
            }
            CommitClass::Agent if explicit_identity && is_generated(path) => {
                bail!(
                    "agent identity cannot commit generated output: {path}; use --identity mdboard"
                )
            }
            CommitClass::Human if is_code(path) => {
                bail!("human identity cannot commit source code: {path}")
            }
            _ => {}
        }
    }
    Ok(())
}

fn commit_identity(entry: &mdboard_core::actor::Actor) -> (Option<String>, Option<String>) {
    let agent = entry.kind == mdboard_core::actor::ActorKind::Agent;
    // The CI overrides belong to the agent identity class only; a human author
    // must never be replaced by the agent's environment.
    let env_name = agent
        .then(|| std::env::var("MDBOARD_AGENT_GIT_NAME").ok())
        .flatten();
    let env_email = agent
        .then(|| std::env::var("MDBOARD_AGENT_GIT_EMAIL").ok())
        .flatten();
    (
        env_name
            .or_else(|| entry.git_names.first().cloned())
            .or_else(|| agent.then(|| "agent".to_owned())),
        env_email
            .or_else(|| entry.git_emails.first().cloned())
            .or_else(|| agent.then(|| "no-replay@example.com".to_owned())),
    )
}

/// The configured board-state directory, defaulting to `.mdboard`.
fn board_dir(root: &Path) -> PathBuf {
    let configured = std::fs::read_to_string(root.join("mdboard.toml"))
        .ok()
        .and_then(|text| toml::from_str::<toml::Value>(&text).ok())
        .and_then(|value| {
            value
                .get("board")
                .and_then(|board| board.get("root"))
                .and_then(toml::Value::as_str)
                .map(str::to_owned)
        })
        .unwrap_or_else(|| ".mdboard".to_owned());
    root.join(configured)
}

fn actors_path(root: &Path) -> Result<PathBuf> {
    // Parsing mdboard.toml is cheap. Loading the whole board here made every
    // command that touches the actor registry pay for a full board scan.
    Ok(board_dir(root).join("actors.toml"))
}

/// The configured upstream branch, read from mdboard.toml without loading the
/// whole board; the branch guard only needs this one value.
fn configured_upstream(root: &Path) -> String {
    std::fs::read_to_string(root.join("mdboard.toml"))
        .ok()
        .and_then(|text| toml::from_str::<toml::Value>(&text).ok())
        .and_then(|value| {
            value
                .get("git")
                .and_then(|git| git.get("upstream"))
                .and_then(toml::Value::as_str)
                .map(str::to_owned)
        })
        .unwrap_or_else(|| "upstream".to_owned())
}

fn require_process_role(root: &Path, actor: &str, roles: &[&str]) -> Result<()> {
    let actors = Actors::load_optional(&actors_path(root)?)?;
    let entry = actors
        .get(actor)
        .with_context(|| format!("actor `{actor}` is not configured"))?;
    if entry.retired {
        bail!("actor `{actor}` is retired");
    }
    let allowed = roles.iter().any(|role| match *role {
        "agent" => entry.kind == mdboard_core::actor::ActorKind::Agent,
        "human" => entry.kind == mdboard_core::actor::ActorKind::Human,
        "owner" => entry.role_at_least(mdboard_core::actor::HumanRole::Maintainer),
        other => entry.has_role(other),
    });
    if !allowed {
        bail!("actor `{actor}` does not have the required role");
    }
    Ok(())
}

fn run_meeting_command(ctx: &CliRef, command: MeetingCommand) -> Result<()> {
    let actor = require_actor(ctx.actor)?;
    match command {
        MeetingCommand::List => {
            let loaded = ProcessLoaded::load(ctx.root)?;
            if ctx.json {
                println!("{}", serde_json::to_string_pretty(&loaded.meetings)?);
            } else if loaded.meetings.is_empty() {
                println!("no meetings");
            } else {
                for meeting in &loaded.meetings {
                    println!(
                        "{} {:?} {:?} — {}",
                        meeting.id, meeting.kind, meeting.status, meeting.trigger
                    );
                }
            }
        }
        MeetingCommand::Open {
            kind,
            batch,
            trigger,
        } => {
            let trigger = if trigger.trim().is_empty() {
                "on-demand meeting".to_owned()
            } else {
                trigger
            };
            let meeting =
                mdboard_actions::process::meeting_open(ctx.root, &actor, kind, &batch, &trigger)?;
            println!("opened {} ({:?}) for {}", meeting.id, meeting.kind, batch);
        }
        MeetingCommand::Question { command } => match command {
            QuestionCommand::Add { meeting, text } => {
                let meeting =
                    mdboard_actions::process::meeting_question(ctx.root, &actor, &meeting, &text)?;
                println!("question added to {}", meeting.id);
            }
            QuestionCommand::Resolve { meeting, question } => {
                let meeting = mdboard_actions::process::meeting_resolve(
                    ctx.root, &actor, &meeting, &question,
                )?;
                println!("resolved {} in {}", question, meeting.id);
            }
        },
        MeetingCommand::Resolve { meeting, question } => {
            let meeting =
                mdboard_actions::process::meeting_resolve(ctx.root, &actor, &meeting, &question)?;
            println!("resolved {} in {}", question, meeting.id);
        }
        MeetingCommand::Accept { meeting } => {
            let meeting = mdboard_actions::process::meeting_accept(ctx.root, &actor, &meeting)?;
            println!("accepted {}", meeting.id);
        }
        MeetingCommand::Defer { meeting, until } => {
            let meeting =
                mdboard_actions::process::meeting_defer(ctx.root, &actor, &meeting, &until)?;
            println!("deferred {} until {}", meeting.id, until);
        }
        MeetingCommand::Dismiss { meeting, reason } => {
            let meeting =
                mdboard_actions::process::meeting_dismiss(ctx.root, &actor, &meeting, &reason)?;
            println!("dismissed {}", meeting.id);
        }
    }
    refresh_views(ctx)?;
    Ok(())
}

fn parse_findings(raw: &[String]) -> Result<Vec<(String, String)>> {
    let mut findings = Vec::new();
    for value in raw {
        let (id, text) = value
            .split_once(':')
            .with_context(|| format!("finding `{value}` must be ID:TEXT"))?;
        findings.push((id.trim().to_owned(), text.trim().to_owned()));
    }
    Ok(findings)
}

fn parse_verdict(value: &str) -> std::result::Result<Verdict, String> {
    match value {
        "accepted" => Ok(Verdict::Accepted),
        "changes-required" => Ok(Verdict::ChangesRequired),
        other => Err(format!(
            "unknown verdict `{other}`; use accepted or changes-required"
        )),
    }
}

fn parse_meeting_kind(
    value: &str,
) -> std::result::Result<mdboard_core::process::MeetingKind, String> {
    match value {
        "consortium" => Ok(mdboard_core::process::MeetingKind::Consortium),
        "breakdown-clarification" => Ok(mdboard_core::process::MeetingKind::BreakdownClarification),
        "handover-review" => Ok(mdboard_core::process::MeetingKind::HandoverReview),
        "release-readiness" => Ok(mdboard_core::process::MeetingKind::ReleaseReadiness),
        "recovery" => Ok(mdboard_core::process::MeetingKind::Recovery),
        other => Err(format!("unknown meeting kind `{other}`")),
    }
}

/// Validate the top-level shape of an audit findings document.
fn validate_findings_document(value: &serde_json::Value, audit: &str) -> Result<()> {
    let schema = value
        .get("schema")
        .and_then(serde_json::Value::as_u64)
        .unwrap_or(0);
    if schema != 1 {
        bail!("findings JSON must declare schema 1");
    }
    let declared = value
        .get("audit")
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default();
    if declared != audit {
        bail!("findings JSON is for `{declared}`, not `{audit}`");
    }
    let Some(findings) = value.get("findings").and_then(serde_json::Value::as_array) else {
        bail!("findings JSON must contain a findings array");
    };
    // Fix creation is idempotent on the finding id. Fail closed before writing any
    // card when an id is missing or a placeholder, instead of collapsing distinct
    // findings onto one card or duplicating unkeyed bodies.
    for (index, item) in findings.iter().enumerate() {
        let id = item
            .get("id")
            .and_then(serde_json::Value::as_str)
            .map(str::trim);
        if id.is_none_or(|id| id.is_empty() || id.eq_ignore_ascii_case("unknown")) {
            bail!("finding {index} needs a non-empty, non-placeholder `id`");
        }
    }
    Ok(())
}

fn main() -> ExitCode {
    let args = std::env::args_os().skip(1).collect::<Vec<_>>();
    if args.len() == 1 && (args[0] == "--version" || args[0] == "-V") {
        println!("{}", generated_version::banner());
        println!("{}", generated_version::qualified());
        println!("{}", generated_version::VERSION_STRING);
        return ExitCode::SUCCESS;
    }
    let cli = Cli::parse();
    match run(cli) {
        Ok(code) => ExitCode::from(code),
        Err(error) => {
            eprintln!("error: {error:#}");
            ExitCode::FAILURE
        }
    }
}

fn run(cli: Cli) -> Result<u8> {
    if !matches!(&cli.command, Command::Init { .. }) {
        project_version::guard(&cli.root)?;
    }
    let ctx = CliRef {
        root: &cli.root,
        json: cli.json,
        actor: cli.actor.as_deref(),
    };

    guard_branch_policy(&ctx, &cli.command)?;

    match cli.command {
        Command::Init {
            dir,
            force,
            upstream,
            nightly,
            stable,
            branch_base,
            subscription,
            eur_per_million_tokens,
            roadmap_limit,
            init_git,
            owner_name,
            owner_email,
            agent_git_name,
            agent_git_email,
            no_prompt,
            ssh_key,
        } => init(
            &dir,
            force,
            upstream.as_deref(),
            nightly.as_deref(),
            stable.as_deref(),
            branch_base.as_deref(),
            subscription.as_deref(),
            eur_per_million_tokens,
            roadmap_limit,
            init_git,
            owner_name,
            owner_email,
            agent_git_name,
            agent_git_email,
            no_prompt,
            ssh_key.as_deref(),
        )?,
        Command::Update {
            check,
            accept_migration,
            dry_run,
        } => {
            update_check(&cli.root)?;
            if check {
                return Ok(0);
            }
            if !dry_run && let Some(applied) = apply_pending_update_plan(&cli.root)? {
                println!("applied update plan: project mdboard version is now {applied}");
            }
            println!("mdBoard role model v2");
            println!("human roles: observer < contributor < reviewer < maintainer");
            println!("offices: guardian, co-guardian, stakeholder");
            println!("agent: audit/task execution only; no human roles");
            println!("cards: creator (executor) + initiator (human requester)");
            if dry_run {
                migrate_role_model(&cli.root, true)?;
                return Ok(0);
            }
            if !accept_migration {
                bail!("role model migration requires --accept-migration");
            }
            if migrate_role_model(&cli.root, false)? {
                println!("role model migration applied");
            }
        }
        Command::Status => {
            let loaded = ProcessLoaded::load(&cli.root)?;
            print_process_context(&loaded, cli.json, false)?;
            if let Some(notice) = project_version::release_notice(&cli.root) {
                eprintln!("{notice}");
            }
        }
        Command::Check { git } => {
            let loaded = ProcessLoaded::load(&cli.root)?;
            let findings = process_check(&loaded, git);
            if cli.json {
                println!("{}", serde_json::to_string_pretty(&findings)?);
            } else if findings.is_empty() {
                println!("mdboard check: ok ({} cards)", loaded.cards.len());
            } else {
                for finding in &findings {
                    println!("{} {}: {}", finding.level, finding.code, finding.message);
                }
            }
            if findings.iter().any(|finding| finding.level == "error") {
                return Ok(1);
            }
        }
        Command::Migrate { to, yes, dry_run } => {
            migrate_config(&cli.root, to, yes, dry_run)?;
        }
        Command::MigrateEvents {
            pack,
            unpack,
            verify,
            auth,
        } => {
            let flags = u8::from(pack) + u8::from(unpack) + u8::from(verify);
            if flags != 1 {
                bail!("pass exactly one of --pack, --unpack or --verify");
            }
            if pack || unpack {
                governance_authorization(ctx.root, ctx.actor, &auth)?;
            }
            let loaded = ProcessLoaded::load(ctx.root)?;
            let events_dir = loaded.process_root().join(&loaded.paths.events);
            if verify {
                mdboard_driver::packed_events::verify_packed(&events_dir)?;
                println!("packed events verified");
            } else if pack {
                if mdboard_driver::packed_events::is_packed(&events_dir) {
                    bail!("events are already packed");
                }
                let events = loaded.events.clone();
                let index = mdboard_driver::packed_events::write_packed(&events_dir, &events)?;
                mdboard_driver::packed_events::verify_packed(&events_dir)?;
                let mut removed = 0_usize;
                for entry in std::fs::read_dir(&events_dir)?.flatten() {
                    let path = entry.path();
                    if path.extension().and_then(|ext| ext.to_str()) == Some("md") {
                        std::fs::remove_file(&path)?;
                        removed += 1;
                    }
                }
                mdboard_driver::cache::bump_generation(ctx.root);
                println!(
                    "packed {} events into {} segment(s); removed {removed} event file(s)",
                    index.events.len(),
                    index.segments.len()
                );
            } else {
                if !mdboard_driver::packed_events::is_packed(&events_dir) {
                    bail!("events are not packed");
                }
                let written = mdboard_driver::packed_events::unpack(&events_dir, &events_dir)?;
                for entry in std::fs::read_dir(&events_dir)?.flatten() {
                    let path = entry.path();
                    let packed = path.extension().and_then(|ext| ext.to_str()) == Some("seg")
                        || path.file_name().and_then(|name| name.to_str())
                            == Some(mdboard_driver::packed_events::INDEX_FILE);
                    if packed {
                        std::fs::remove_file(&path)?;
                    }
                }
                mdboard_driver::cache::bump_generation(ctx.root);
                println!("unpacked {written} events into one file each");
            }
        }
        Command::Render { check } => {
            let loaded = ProcessLoaded::load(&cli.root)?;
            if !loaded.cards_dir().is_dir() {
                bail!(
                    "cards directory {} is missing; run `mdboard check` for layout details",
                    loaded.cards_dir().display()
                );
            }
            let views = process_views(&loaded);
            if check {
                let mut differences = Vec::new();
                for (path, content) in &views {
                    match std::fs::read_to_string(path) {
                        Ok(existing) if existing == *content => {}
                        Ok(_) => differences.push(path.display().to_string()),
                        Err(_) => differences.push(path.display().to_string()),
                    }
                }
                if differences.is_empty() {
                    println!("mdboard render --check: ok");
                } else {
                    for path in differences {
                        println!("stale: {path}");
                    }
                    return Ok(1);
                }
            } else {
                for (path, content) in &views {
                    mdboard_driver::process::write_contained_text(ctx.root, path, content)?;
                    println!("mdboard render: wrote {}", path.display());
                }
            }
        }
        Command::Schema => {
            let kinds = Kind::ALL
                .iter()
                .map(|kind| {
                    serde_json::json!({
                        "kind": kind.as_str(),
                        "states": kind.states().iter().map(|state| state.as_str()).collect::<Vec<_>>(),
                    })
                })
                .collect::<Vec<_>>();
            let transitions = TRANSITIONS
                .iter()
                .map(|rule| {
                    serde_json::json!({
                        "action": rule.action.as_str(),
                        "from": rule.from.as_str(),
                        "to": rule.to.as_str(),
                        "from_kind": rule.from_kind.as_str(),
                        "to_kind": rule.to_kind.map(|kind| kind.as_str()),
                        "authority": rule.authority.as_str(),
                        "guard": rule.guard,
                    })
                })
                .collect::<Vec<_>>();
            println!(
                "{}",
                serde_json::to_string_pretty(&serde_json::json!({
                    "schema": 2,
                    "kinds": kinds,
                    "transitions": transitions,
                }))?
            );
        }
        Command::Context { compact } => {
            let loaded = ProcessLoaded::load(&cli.root)?;
            print_process_context(&loaded, cli.json, compact)?;
        }
        Command::Runbook {
            section,
            list_sections,
        } => {
            let loaded = ProcessLoaded::load(ctx.root)?;
            if list_sections {
                for section in mdboard_actions::process::runbook_sections() {
                    println!("{} — {}", section.slug, section.heading);
                }
                println!("active-standing-orders — Active standing orders");
            } else if section.is_empty() {
                println!("{}", mdboard_actions::process::RUNBOOK);
                let orders = active_orders_text(&loaded);
                if !orders.is_empty() {
                    print!("\n{orders}");
                }
            } else {
                let sections = mdboard_actions::process::runbook_sections();
                let mut valid = sections
                    .iter()
                    .map(|section| section.slug.clone())
                    .collect::<Vec<_>>();
                valid.push("active-standing-orders".to_owned());
                let mut wanted = std::collections::BTreeSet::new();
                for slug in &section {
                    if !valid.iter().any(|candidate| candidate == slug) {
                        bail!(
                            "unknown section `{slug}`; valid sections: {}",
                            valid.join(", ")
                        );
                    }
                    wanted.insert(slug.clone());
                }
                for section in &sections {
                    if wanted.contains(&section.slug) {
                        print!("{}", section.text);
                    }
                }
                if wanted.contains("active-standing-orders") {
                    print!("{}", active_orders_text(&loaded));
                }
            }
        }
        Command::Serve { socket } => serve_daemon(&ctx, &socket)?,
        Command::Brief { compact } => {
            if compact && cli.json {
                bail!("--compact is text-only; compact JSON is not implemented");
            }
            let root = ctx
                .root
                .canonicalize()
                .unwrap_or_else(|_| ctx.root.to_path_buf())
                .to_string_lossy()
                .into_owned();
            let daemon = std::env::var_os("MDBOARD_SOCKET")
                .map(std::path::PathBuf::from)
                .and_then(|socket| {
                    daemon_request(
                        &socket,
                        &serde_json::json!({
                            "command": "brief",
                            "json": cli.json,
                            "compact": compact,
                            "root": root,
                        }),
                    )
                });
            if let Some(response) = daemon
                && response.get("ok").and_then(serde_json::Value::as_bool) == Some(true)
                && let Some(output) = response.get("output").and_then(serde_json::Value::as_str)
            {
                print!("{output}");
            } else {
                print_brief_stateless(&ctx, cli.json, compact)?;
            }
        }
        Command::CleanupAck { freed, notes } => {
            let actor = require_actor(ctx.actor)?;
            require_process_role(ctx.root, &actor, &["agent"])?;
            if freed.trim().is_empty() || notes.trim().is_empty() {
                bail!("cleanup acknowledgement requires --freed and --notes");
            }
            let mut loaded = ProcessLoaded::load(ctx.root)?;
            let mut metadata = std::collections::BTreeMap::new();
            metadata.insert("freed".to_owned(), freed.clone());
            metadata.insert("notes".to_owned(), notes.clone());
            let event = mdboard_core::process::Event {
                id: loaded.next_event_id("cleanup-ack", None),
                at: mdboard_driver::process::now(),
                action: "cleanup-ack".to_owned(),
                card: None,
                from: None,
                to: None,
                actor: actor.clone(),
                executor: actor,
                authorised_by: None,
                authorization: None,
                reason: Some(format!("freed {freed}: {notes}")),
                commit: None,
                metadata,
            };
            loaded.write_event(&event)?;
            println!("cleanup acknowledged: freed {freed}");
        }
        Command::Actions { id } => {
            let loaded = ProcessLoaded::load(ctx.root)?;
            print_process_actions(&loaded, &id, cli.json)?;
        }
        Command::FollowUp {
            card,
            title,
            body,
            instruction,
        } => {
            let actor = require_actor(ctx.actor)?;
            let follow_up = mdboard_actions::process::create_follow_up(
                ctx.root,
                &actor,
                &card,
                &title,
                &body,
                &instruction,
            )?;
            println!(
                "created follow-up {} for {}",
                follow_up.id,
                follow_up.follows.as_deref().unwrap_or("?")
            );
            refresh_views(&ctx)?;
        }
        Command::Labels { card, label } => {
            let loaded = ProcessLoaded::load(ctx.root)?;
            if let Some(label) = label {
                let cards = loaded
                    .cards
                    .iter()
                    .filter(|card| card.labels.iter().any(|existing| existing == &label))
                    .collect::<Vec<_>>();
                for card in cards {
                    println!("{} {} — {}", card.id, card.state, card.title);
                }
            } else if let Some(card) = card {
                let card = loaded
                    .find(&card)
                    .ok_or_else(|| anyhow::anyhow!("card `{card}` not found"))?;
                for label in &card.labels {
                    println!("{label}");
                }
            } else {
                let mut counts = std::collections::BTreeMap::new();
                for card in &loaded.cards {
                    for label in &card.labels {
                        *counts.entry(label.clone()).or_insert(0usize) += 1;
                    }
                }
                for (label, count) in counts {
                    println!("{label} {count}");
                }
            }
        }
        Command::Questionnaire { command } => {
            let actor = require_actor(ctx.actor)?;
            match command {
                RefinementQuestionnaireCommand::Enable => {
                    mdboard_actions::process::enable_questionnaires(ctx.root, &actor)?;
                    println!("questionnaire enforcement enabled");
                }
                RefinementQuestionnaireCommand::Start { card } => {
                    let path =
                        mdboard_actions::process::questionnaire_start(ctx.root, &actor, &card)?;
                    println!("questionnaire started for {card}: {}", path.display());
                }
                RefinementQuestionnaireCommand::Round { card, file } => {
                    let content = std::fs::read_to_string(&file)?;
                    let total = mdboard_actions::process::questionnaire_round(
                        ctx.root, &actor, &card, &content,
                    )?;
                    println!("recorded round for {card}: {total} question(s) so far");
                }
                RefinementQuestionnaireCommand::Reduce {
                    card,
                    questions,
                    reason,
                } => {
                    mdboard_actions::process::questionnaire_reduce(
                        ctx.root, &actor, &card, questions, &reason,
                    )?;
                    println!("recorded reduction for {card} to {questions} question(s)");
                }
                RefinementQuestionnaireCommand::Agree {
                    card,
                    human_statement,
                    classification,
                    rationale,
                    accept_reduction,
                    authorised_by,
                    authorization,
                } => {
                    mdboard_actions::process::questionnaire_agree(
                        ctx.root,
                        &actor,
                        &card,
                        &human_statement,
                        &classification,
                        &rationale,
                        accept_reduction,
                        authorised_by.as_deref(),
                        authorization.as_deref(),
                    )?;
                    println!("questionnaire agreed for {card}");
                }
                RefinementQuestionnaireCommand::Show { card } => {
                    let loaded = ProcessLoaded::load(ctx.root)?;
                    let path = loaded
                        .attachments_dir(&card)?
                        .join("refinement-questionnaire.md");
                    print!("{}", std::fs::read_to_string(&path)?);
                }
                RefinementQuestionnaireCommand::Split {
                    card,
                    title,
                    body,
                    reason,
                } => {
                    let follow_up = mdboard_actions::process::split_card(
                        ctx.root, &actor, &card, &title, &body, &reason,
                    )?;
                    println!("split {card} into follow-up {}", follow_up.id);
                    refresh_views(&ctx)?;
                }
            }
        }
        Command::Label { command } => {
            let actor = require_actor(ctx.actor)?;
            match command {
                LabelCommand::Add {
                    card,
                    label,
                    instruction,
                } => {
                    let updated = mdboard_actions::process::add_label(
                        ctx.root,
                        &actor,
                        &card,
                        &label,
                        &instruction,
                    )?;
                    println!("{} labels: {}", updated.id, updated.labels.join(", "));
                }
                LabelCommand::Remove {
                    card,
                    label,
                    instruction,
                } => {
                    let updated = mdboard_actions::process::remove_label(
                        ctx.root,
                        &actor,
                        &card,
                        &label,
                        &instruction,
                    )?;
                    println!("{} labels: {}", updated.id, updated.labels.join(", "));
                }
                LabelCommand::Backfill => {
                    let changed = mdboard_actions::process::backfill_labels(ctx.root, &actor)?;
                    println!("backfilled labels on {changed} card(s)");
                }
            }
        }
        Command::Attachment { command } => {
            let loaded = ProcessLoaded::load(ctx.root)?;
            match command {
                AttachmentCommand::List { id } => {
                    loaded.require(&id)?;
                    let files = loaded.attachment_files(&id)?;
                    let files = files
                        .iter()
                        .map(|path| relative_display(&loaded.root, path))
                        .collect::<Vec<_>>();
                    if cli.json {
                        println!("{}", serde_json::to_string_pretty(&files)?);
                    } else {
                        for file in files {
                            println!("{file}");
                        }
                    }
                }
                AttachmentCommand::Path { id, name } => {
                    loaded.require(&id)?;
                    let path = loaded.attachment_path(&id, &name)?;
                    if !path.is_file() {
                        bail!("attachment `{name}` for {id} is missing");
                    }
                    println!("{}", relative_display(&loaded.root, &path));
                }
            }
        }
        Command::Obsolete { id, reason } => {
            run_transition(&ctx, &id, Action::Obsolete, Some(&reason), None, None, None)?
        }
        Command::ReopenTask { id, reason } => run_transition(
            &ctx,
            &id,
            Action::ReopenTask,
            Some(&reason),
            None,
            None,
            None,
        )?,
        Command::ActorRemove {
            actor_id,
            retire,
            delete,
            auth,
        } => {
            governance_authorization(ctx.root, ctx.actor, &auth)?;
            actor_remove(ctx.root, &actor_id, retire, delete)?;
            println!(
                "actor {actor_id} {}",
                if retire { "retired" } else { "deleted" }
            );
        }
        Command::Office { command } => match command {
            OfficeCommand::Grant {
                office,
                actor_id,
                auth,
            } => {
                governance_authorization(ctx.root, ctx.actor, &auth)?;
                office_grant(ctx.root, &office, &actor_id)?;
                println!("office {office} granted to {actor_id}");
            }
            OfficeCommand::Revoke {
                office,
                actor_id,
                auth,
            } => {
                governance_authorization(ctx.root, ctx.actor, &auth)?;
                office_revoke(ctx.root, &office, &actor_id)?;
                println!("office {office} revoked from {actor_id}");
            }
            OfficeCommand::List => office_list(ctx.root)?,
        },
        Command::Actor { command } => match command {
            ActorCommand::Add {
                actor_id,
                display_name,
                role,
                kind,
                git_email,
                email,
                organisation,
                auth,
            } => {
                governance_authorization(ctx.root, ctx.actor, &auth)?;
                person_add(
                    ctx.root,
                    &actor_id,
                    &display_name,
                    &role,
                    &kind,
                    git_email.as_deref(),
                    email.as_deref(),
                    organisation.as_deref(),
                    None,
                    None,
                    false,
                    false,
                )?;
                println!("actor {actor_id} added");
            }
            ActorCommand::Remove {
                actor_id,
                retire,
                delete,
                auth,
            } => {
                governance_authorization(ctx.root, ctx.actor, &auth)?;
                actor_remove(ctx.root, &actor_id, retire, delete)?;
                println!(
                    "actor {actor_id} {}",
                    if retire { "retired" } else { "deleted" }
                );
            }
            ActorCommand::Unretire { actor_id, auth } => {
                governance_authorization(ctx.root, ctx.actor, &auth)?;
                person_unretire(ctx.root, &actor_id)?;
                println!("actor {actor_id} unretired");
            }
            ActorCommand::Update {
                actor_id,
                display_name,
                email,
                organisation,
                auth,
            } => {
                governance_authorization(ctx.root, ctx.actor, &auth)?;
                actor_update(
                    ctx.root,
                    &actor_id,
                    display_name.as_deref(),
                    email.as_deref(),
                    organisation.as_deref(),
                )?;
                println!("actor {actor_id} updated");
            }
        },
        Command::Role { command } => match command {
            RoleCommand::Set {
                actor_id,
                role,
                auth,
            } => {
                let role: mdboard_core::actor::HumanRole = role.parse().map_err(|_| {
                    anyhow::anyhow!(
                        "invalid human role `{role}`; valid roles: observer, contributor, reviewer, maintainer. Guardian is a governance office, not a human role."
                    )
                })?;
                governance_authorization(ctx.root, ctx.actor, &auth)?;
                set_actor_role(ctx.root, &actor_id, role.as_str())?;
                println!("role set: {actor_id} → {}", role.as_str());
            }
            RoleCommand::Clear { actor_id, auth } => {
                repair_authorization(ctx.root, ctx.actor, &auth)?;
                if clear_actor_role(ctx.root, &actor_id)? {
                    println!("role cleared: {actor_id}");
                } else {
                    println!("actor {actor_id} already has no role");
                }
            }
            RoleCommand::Show { actor_id } => {
                let actors = Actors::load_optional(&actors_path(ctx.root)?)?;
                let actor = actors.get(&actor_id).context("actor not found")?;
                println!("{}: {}", actor_id, actor.role_names().join(", "));
            }
            RoleCommand::List => {
                let actors = Actors::load_optional(&actors_path(ctx.root)?)?;
                for (id, actor) in &actors.actors {
                    if actor.kind == mdboard_core::actor::ActorKind::Human {
                        println!("{id}: {}", actor.role_names().join(", "));
                    }
                }
            }
        },
        Command::Person { command } => match command {
            PersonCommand::Role { .. } => {
                bail!("`person role` was removed; use `mdboard role set <actor> <role>`");
            }
            PersonCommand::Unretire { actor_id, auth } => {
                governance_authorization(ctx.root, ctx.actor, &auth)?;
                person_unretire(ctx.root, &actor_id)?;
                println!("person {actor_id} unretired");
            }
            PersonCommand::Git {
                actor_id,
                name,
                email,
                auth,
            } => {
                governance_authorization(ctx.root, ctx.actor, &auth)?;
                person_git(ctx.root, &actor_id, &name, &email)?;
                println!("person {actor_id} git identity updated");
            }
            PersonCommand::Add {
                actor_id,
                display_name,
                role,
                kind,
                git_email,
                email,
                organisation,
                seats,
                until,
                guardian,
                co_guardian,
                auth,
            } => {
                governance_authorization(ctx.root, ctx.actor, &auth)?;
                person_add(
                    ctx.root,
                    &actor_id,
                    &display_name,
                    &role,
                    &kind,
                    git_email.as_deref(),
                    email.as_deref(),
                    organisation.as_deref(),
                    seats,
                    until.as_deref(),
                    guardian,
                    co_guardian,
                )?;
                println!("person {actor_id} added");
            }
        },
        Command::Archive { id, reason, auth } => {
            let card = mdboard_actions::process::archive_card(
                &cli.root,
                &require_actor(ctx.actor)?,
                &id,
                reason.as_deref(),
                auth.authorised_by.as_deref(),
                auth.authorization.as_deref(),
            )?;
            print_process_card(&card, cli.json)?;
            refresh_views(&ctx)?;
        }
        Command::Unarchive { id, auth } => {
            let card = mdboard_actions::process::unarchive_card(
                &cli.root,
                &require_actor(ctx.actor)?,
                &id,
                auth.authorised_by.as_deref(),
                auth.authorization.as_deref(),
            )?;
            print_process_card(&card, cli.json)?;
            refresh_views(&ctx)?;
        }
        Command::History { id, limit, since } => {
            let loaded = ProcessLoaded::load(ctx.root)?;
            print_process_history(&loaded, &id, cli.json, limit, since.as_deref())?;
        }
        Command::Edit {
            id,
            title,
            body_file,
            expect_updated_at,
            auth,
        } => {
            let actor = require_actor(ctx.actor)?;
            let body = body_file
                .map(|path| {
                    std::fs::read_to_string(&path)
                        .with_context(|| format!("cannot read body file {}", path.display()))
                })
                .transpose()?;
            let card = mdboard_actions::process::edit_card(
                ctx.root,
                &actor,
                &id,
                title.as_deref(),
                body.as_deref(),
                auth.authorised_by.as_deref(),
                auth.authorization.as_deref(),
                expect_updated_at.as_deref(),
            )?;
            print_process_card(&card, ctx.json)?;
            refresh_views(&ctx)?;
        }
        Command::New {
            kind,
            title,
            body,
            initiator,
            private,
        } => {
            let actor = require_actor(ctx.actor)?;
            let mut session = mdboard_actions::process::Session::load(ctx.root, &actor)?;
            let card = mdboard_actions::process::new_intent_in(
                &mut session,
                kind.into(),
                &title,
                &body,
                &initiator,
                private,
            )?;
            print_process_card(&card, cli.json)?;
            refresh_views_from(&ctx, &session.loaded)?;
        }
        Command::Next { batch } => {
            let loaded = ProcessLoaded::load(ctx.root)?;
            let card = loaded
                .find(&batch)
                .ok_or_else(|| anyhow::anyhow!("batch `{batch}` not found"))?;
            if card.kind != mdboard_core::process::Kind::Batch {
                bail!("`{batch}` is not a batch");
            }
            let tasks: Vec<_> = loaded
                .cards
                .iter()
                .filter(|task| {
                    task.parent.as_deref() == Some(card.id.as_str()) && task.archived_at.is_none()
                })
                .collect();
            let next = tasks.iter().find(|task| {
                task.state == ProcessState::Pending
                    && task.depends_on.iter().all(|dependency| {
                        loaded.find(dependency).is_some_and(|parent| {
                            matches!(parent.state, ProcessState::Done | ProcessState::Obsolete)
                        })
                    })
            });
            let remaining: Vec<_> = tasks
                .iter()
                .filter(|task| {
                    task.state == ProcessState::Pending || task.state == ProcessState::Working
                })
                .map(|task| task.id.clone())
                .collect();
            let payload = serde_json::json!({
                "batch": card.id,
                "state": card.state,
                "next": next.map(|task| task.id.clone()),
                "remaining": remaining,
                "reason": if next.is_none() { Some("no ready task; handover or a blocker is next") } else { None },
            });
            println!("{}", serde_json::to_string_pretty(&payload)?);
            if next.is_none() {
                std::process::exit(1);
            }
        }
        Command::BatchStatus { batch } => {
            let loaded = ProcessLoaded::load(ctx.root)?;
            let card = loaded
                .find(&batch)
                .ok_or_else(|| anyhow::anyhow!("batch `{batch}` not found"))?;
            let tasks: Vec<_> = loaded
                .cards
                .iter()
                .filter(|task| {
                    task.parent.as_deref() == Some(card.id.as_str()) && task.archived_at.is_none()
                })
                .collect();
            let count =
                |state: ProcessState| tasks.iter().filter(|task| task.state == state).count();
            let payload = serde_json::json!({
                "batch": card.id,
                "state": card.state,
                "total": tasks.len(),
                "done": count(ProcessState::Done),
                "pending": count(ProcessState::Pending),
                "working": count(ProcessState::Working),
                "blocked": count(ProcessState::Blocked),
                "obsolete": count(ProcessState::Obsolete),
                "canceled": count(ProcessState::Canceled),
            });
            println!("{}", serde_json::to_string_pretty(&payload)?);
        }
        Command::QualityGate {
            card,
            passed,
            findings,
        } => {
            mdboard_actions::process::record_quality_gate(
                &cli.root,
                &require_actor(ctx.actor)?,
                &card,
                passed,
                &findings,
            )?;
            println!(
                "quality gate {} for {card}",
                if passed { "passed" } else { "failed" }
            );
        }
        Command::Decision { command } => {
            let actor = require_actor(ctx.actor)?;
            match command {
                DecisionCommand::Record {
                    card,
                    chosen,
                    alternatives,
                    recommendation,
                    agent_default,
                    rationale,
                    supersedes,
                    auth,
                } => {
                    let mut record = DecisionRecord::new(
                        chosen,
                        alternatives,
                        recommendation,
                        agent_default,
                        supersedes,
                    );
                    if let Some(rationale) = rationale {
                        record = record.with_rationale(rationale);
                    }
                    let event = mdboard_actions::process::record_decision(
                        &cli.root,
                        &actor,
                        &card,
                        &record,
                        auth.authorised_by.as_deref(),
                        auth.authorization.as_deref(),
                    )?;
                    println!("recorded decision {} on {card}", event.id);
                }
                DecisionCommand::List { card } => {
                    let loaded = mdboard_driver::process::ProcessLoaded::load(&cli.root)?;
                    for event in loaded.events.iter().filter(|event| {
                        event.action == DECISION_ACTION
                            && event.card.as_deref() == Some(card.as_str())
                    }) {
                        let record = DecisionRecord::from_event(event)?;
                        let kind = if record.agent_default {
                            "agent-default"
                        } else {
                            "decision"
                        };
                        println!(
                            "{} {kind}: {} [{}]",
                            event.id,
                            record.chosen,
                            record.alternatives.join(" | ")
                        );
                    }
                }
            }
        }
        Command::Question { command } => {
            let actor = require_actor(ctx.actor)?;
            match command {
                QuestionnaireCommand::Open { card, text, id } => {
                    let question = id
                        .unwrap_or_else(|| format!("Q-{}", chrono::Utc::now().timestamp_millis()));
                    mdboard_actions::process::open_question(
                        &cli.root, &actor, &card, &question, &text,
                    )?;
                    println!("{question}");
                }
                QuestionnaireCommand::Close {
                    card,
                    question,
                    resolution,
                    notes,
                    decision,
                } => {
                    mdboard_actions::process::close_question(
                        &cli.root,
                        &actor,
                        &card,
                        &question,
                        &resolution,
                        notes.as_deref(),
                        decision.as_deref(),
                    )?;
                    println!("closed {question} as {resolution}");
                }
                QuestionnaireCommand::List { card } => {
                    let loaded = mdboard_driver::process::ProcessLoaded::load(&cli.root)?;
                    for event in pending_questions(&loaded.events) {
                        if let Some(card) = &card
                            && event.card.as_deref() != Some(card.as_str())
                        {
                            continue;
                        }
                        println!(
                            "{} {} ({})",
                            event.metadata.get("question").map_or("", String::as_str),
                            event.metadata.get("text").map_or("", String::as_str),
                            event.card.as_deref().unwrap_or("")
                        );
                    }
                }
            }
        }
        Command::Sandbox { command } => match command {
            SandboxCommand::Create { name } => {
                let loaded = ProcessLoaded::load(ctx.root)?;
                if !mdboard_git::is_clean(ctx.root)? {
                    bail!("sandbox create requires a clean working tree");
                }
                let current = mdboard_git::current_branch(ctx.root)?;
                if current != loaded.policy.branches.upstream {
                    bail!(
                        "sandbox create must start from `{}`",
                        loaded.policy.branches.upstream
                    );
                }
                let branch = format!("sandbox/{name}");
                let status = std::process::Command::new("git")
                    .current_dir(ctx.root)
                    .args(["switch", "-c", &branch, &loaded.policy.branches.upstream])
                    .status()?;
                if !status.success() {
                    bail!("cannot create sandbox `{branch}`");
                }
                println!("sandbox {branch} created");
            }
            SandboxCommand::Status => {
                let branch = mdboard_git::current_branch(ctx.root)?;
                if branch.starts_with("sandbox/") {
                    println!("MODE: SANDBOX — playground only");
                    println!("branch: {branch}");
                    println!("return: mdboard sandbox leave");
                } else {
                    println!("not in a sandbox (branch {branch})");
                }
            }
            SandboxCommand::Leave => {
                let loaded = ProcessLoaded::load(ctx.root)?;
                if !mdboard_git::is_clean(ctx.root)? {
                    bail!("sandbox leave requires a clean working tree");
                }
                mdboard_git::switch(ctx.root, &loaded.policy.branches.upstream)?;
                println!("returned to {}", loaded.policy.branches.upstream);
            }
            SandboxCommand::Reset { name, yes } => {
                if !yes {
                    bail!("sandbox reset is destructive; pass --yes");
                }
                let loaded = ProcessLoaded::load(ctx.root)?;
                if !mdboard_git::is_clean(ctx.root)? {
                    bail!("sandbox reset requires a clean working tree");
                }
                let branch = format!("sandbox/{name}");
                mdboard_git::switch(ctx.root, &branch)?;
                let status = std::process::Command::new("git")
                    .current_dir(ctx.root)
                    .args(["reset", "--hard", &loaded.policy.branches.upstream])
                    .status()?;
                if !status.success() {
                    bail!("cannot reset `{branch}`");
                }
                println!("{branch} reset to {}", loaded.policy.branches.upstream);
            }
            SandboxCommand::Delete { name, force } => {
                let loaded = ProcessLoaded::load(ctx.root)?;
                if !mdboard_git::is_clean(ctx.root)? {
                    bail!("sandbox delete requires a clean working tree");
                }
                let branch = format!("sandbox/{name}");
                mdboard_git::switch(ctx.root, &loaded.policy.branches.upstream)?;
                let mut cmd = std::process::Command::new("git");
                cmd.current_dir(ctx.root);
                if force {
                    cmd.args(["branch", "-D", &branch]);
                } else {
                    cmd.args(["branch", "-d", &branch]);
                }
                if !cmd.status()?.success() {
                    bail!("cannot delete `{branch}`; use --force if unmerged");
                }
                println!("deleted {branch}");
            }
        },
        Command::Rotation { command } => match command {
            RotationCommand::Next { key } => {
                let loaded = ProcessLoaded::load(ctx.root)?;
                let rotations = loaded
                    .rotations
                    .as_ref()
                    .ok_or_else(|| anyhow::anyhow!("no rotations configured"))?;
                let rotation = rotations
                    .rotations
                    .get(&key)
                    .ok_or_else(|| anyhow::anyhow!("rotation `{key}` not found"))?;
                let participants = rotations.effective_participants(&key)?;
                if participants.is_empty() {
                    bail!("rotation `{key}` has no participants");
                }
                let next = match rotation.strategy {
                    mdboard_core::process::RotationStrategy::Manual => {
                        bail!("rotation `{key}` is manual; use `rotation set`")
                    }
                    mdboard_core::process::RotationStrategy::RoundRobin => {
                        let index = participants
                            .iter()
                            .position(|person| person.email.eq_ignore_ascii_case(&rotation.current))
                            .unwrap_or(0);
                        participants[(index + 1) % participants.len()]
                    }
                    mdboard_core::process::RotationStrategy::Random => {
                        let eligible: Vec<_> = participants
                            .iter()
                            .filter(|person| !person.email.eq_ignore_ascii_case(&rotation.current))
                            .collect();
                        if eligible.is_empty() {
                            participants[0]
                        } else {
                            let nanos = std::time::SystemTime::now()
                                .duration_since(std::time::UNIX_EPOCH)
                                .map_or(0, |value| value.subsec_nanos() as usize);
                            eligible[nanos % eligible.len()]
                        }
                    }
                };
                let actor = require_actor(ctx.actor)?;
                let path = board_dir(ctx.root).join("rotations.toml");
                let previous_text = std::fs::read_to_string(&path)?;
                let mut value: toml::Value = toml::from_str(&previous_text)?;
                let entry = value
                    .get_mut("rotations")
                    .and_then(toml::Value::as_table_mut)
                    .and_then(|rotations| rotations.get_mut(&key))
                    .and_then(toml::Value::as_table_mut)
                    .ok_or_else(|| anyhow::anyhow!("rotation `{key}` not found in file"))?;
                entry.insert(
                    "current".to_owned(),
                    toml::Value::String(next.email.clone()),
                );
                entry.insert(
                    "last_rotated".to_owned(),
                    toml::Value::String(chrono::Utc::now().to_rfc3339()),
                );
                let mut metadata = std::collections::BTreeMap::new();
                metadata.insert("rotation".to_owned(), key.clone());
                metadata.insert("previous".to_owned(), rotation.current.clone());
                metadata.insert("holder".to_owned(), next.email.clone());
                metadata.insert("trigger".to_owned(), "next".to_owned());
                let mut loaded = ProcessLoaded::load(ctx.root)?;
                let event = mdboard_core::process::Event {
                    id: loaded.next_event_id("rotation", None),
                    at: mdboard_driver::process::now(),
                    action: "rotation".to_owned(),
                    card: None,
                    from: None,
                    to: None,
                    actor: actor.clone(),
                    executor: actor.clone(),
                    authorised_by: None,
                    authorization: None,
                    reason: Some("next participant".to_owned()),
                    commit: None,
                    metadata,
                };
                std::fs::write(&path, toml::to_string_pretty(&value)?)?;
                if let Err(error) = loaded.write_event(&event) {
                    let _ = std::fs::write(&path, &previous_text);
                    return Err(error);
                }
                println!(
                    "{}: {} -> {} ({})",
                    key, rotation.current, next.email, next.name
                );
                refresh_views(&ctx)?;
            }
            RotationCommand::Set { key, person } => {
                let loaded = ProcessLoaded::load(ctx.root)?;
                let rotations = loaded
                    .rotations
                    .as_ref()
                    .ok_or_else(|| anyhow::anyhow!("no rotations configured"))?;
                let rotation = rotations
                    .rotations
                    .get(&key)
                    .ok_or_else(|| anyhow::anyhow!("rotation `{key}` not found"))?;
                let participants = rotations.effective_participants(&key)?;
                let next = participants
                    .iter()
                    .find(|candidate| candidate.email.eq_ignore_ascii_case(&person))
                    .ok_or_else(|| anyhow::anyhow!("`{person}` is not an effective participant"))?;
                let actor = require_actor(ctx.actor)?;
                let path = board_dir(ctx.root).join("rotations.toml");
                let previous_text = std::fs::read_to_string(&path)?;
                let mut value: toml::Value = toml::from_str(&previous_text)?;
                let entry = value
                    .get_mut("rotations")
                    .and_then(toml::Value::as_table_mut)
                    .and_then(|rotations| rotations.get_mut(&key))
                    .and_then(toml::Value::as_table_mut)
                    .ok_or_else(|| anyhow::anyhow!("rotation `{key}` not found in file"))?;
                entry.insert(
                    "current".to_owned(),
                    toml::Value::String(next.email.clone()),
                );
                entry.insert(
                    "last_rotated".to_owned(),
                    toml::Value::String(chrono::Utc::now().to_rfc3339()),
                );
                let mut metadata = std::collections::BTreeMap::new();
                metadata.insert("rotation".to_owned(), key.clone());
                metadata.insert("previous".to_owned(), rotation.current.clone());
                metadata.insert("holder".to_owned(), next.email.clone());
                metadata.insert("trigger".to_owned(), "manual".to_owned());
                let mut loaded = ProcessLoaded::load(ctx.root)?;
                let event = mdboard_core::process::Event {
                    id: loaded.next_event_id("rotation", None),
                    at: mdboard_driver::process::now(),
                    action: "rotation".to_owned(),
                    card: None,
                    from: None,
                    to: None,
                    actor: actor.clone(),
                    executor: actor.clone(),
                    authorised_by: None,
                    authorization: None,
                    reason: Some("manual set".to_owned()),
                    commit: None,
                    metadata,
                };
                std::fs::write(&path, toml::to_string_pretty(&value)?)?;
                if let Err(error) = loaded.write_event(&event) {
                    let _ = std::fs::write(&path, &previous_text);
                    return Err(error);
                }
                println!(
                    "{}: {} -> {} ({})",
                    key, rotation.current, next.email, next.name
                );
                refresh_views(&ctx)?;
            }
            RotationCommand::Auto => {
                let actor = require_actor(ctx.actor)?;
                let loaded = ProcessLoaded::load(ctx.root)?;
                if let Some(rotations) = &loaded.rotations {
                    let mut due = Vec::new();
                    for (key, rotation) in &rotations.rotations {
                        let Some(days) = rotation.auto_rotate_days else {
                            continue;
                        };
                        let Some(last) = &rotation.last_rotated else {
                            continue;
                        };
                        let Ok(last) = chrono::DateTime::parse_from_rfc3339(last) else {
                            continue;
                        };
                        if chrono::Utc::now() >= last + chrono::Duration::days(i64::from(days)) {
                            due.push(key.clone());
                        }
                    }
                    for key in due {
                        let mut command = std::process::Command::new(std::env::current_exe()?);
                        command.args([
                            "--root",
                            &ctx.root.to_string_lossy(),
                            "--actor",
                            &actor,
                            "rotation",
                            "next",
                            &key,
                        ]);
                        let status = command.status()?;
                        if !status.success() {
                            bail!("rotation `{key}` failed");
                        }
                    }
                } else {
                    println!("no rotations configured");
                }
                refresh_views(&ctx)?;
            }
            RotationCommand::Due => {
                let loaded = ProcessLoaded::load(ctx.root)?;
                if let Some(rotations) = &loaded.rotations {
                    for (key, rotation) in &rotations.rotations {
                        let Some(days) = rotation.auto_rotate_days else {
                            continue;
                        };
                        let Some(last) = &rotation.last_rotated else {
                            continue;
                        };
                        let Ok(last) = chrono::DateTime::parse_from_rfc3339(last) else {
                            continue;
                        };
                        let due = last + chrono::Duration::days(i64::from(days));
                        if chrono::Utc::now() >= due {
                            println!("{key} due since {}", due.to_rfc3339());
                        }
                    }
                } else {
                    println!("no rotations configured");
                }
            }
            RotationCommand::History { key } => {
                let loaded = ProcessLoaded::load(ctx.root)?;
                let mut found = false;
                for event in loaded.events.iter().filter(|event| {
                    event.action == "rotation"
                        && event.metadata.get("rotation").map(String::as_str) == Some(key.as_str())
                }) {
                    found = true;
                    println!(
                        "{} — {} -> {}",
                        event.at,
                        event
                            .metadata
                            .get("previous")
                            .map(String::as_str)
                            .unwrap_or("?"),
                        event
                            .metadata
                            .get("holder")
                            .map(String::as_str)
                            .unwrap_or("?")
                    );
                }
                if !found {
                    println!("no history for rotation `{key}`");
                }
            }
            RotationCommand::Show { key } => {
                let loaded = ProcessLoaded::load(ctx.root)?;
                let rotations = loaded
                    .rotations
                    .as_ref()
                    .ok_or_else(|| anyhow::anyhow!("no rotations configured"))?;
                let rotation = rotations
                    .rotations
                    .get(&key)
                    .ok_or_else(|| anyhow::anyhow!("rotation `{key}` not found"))?;
                println!("{} — {}", key, rotation.title);
                println!("{}", rotation.description);
                println!("strategy: {:?}", rotation.strategy);
                println!("current: {}", rotation.current);
                if let Some(days) = rotation.auto_rotate_days {
                    println!("auto_rotate_days: {days}");
                }
            }
            RotationCommand::List => {
                let loaded = ProcessLoaded::load(ctx.root)?;
                if let Some(rotations) = &loaded.rotations {
                    for (key, rotation) in &rotations.rotations {
                        println!(
                            "{} — {} — current {}",
                            key, rotation.title, rotation.current
                        );
                    }
                } else {
                    println!("no rotations configured");
                }
            }
        },
        Command::Archived => {
            let loaded = ProcessLoaded::load(ctx.root)?;
            for card in loaded
                .cards
                .iter()
                .filter(|card| card.archived_at.is_some())
            {
                println!(
                    "{} — {} — archived {}",
                    card.id,
                    card.title,
                    card.archived_at.as_deref().unwrap_or("")
                );
            }
        }
        Command::HandoverPrompt { card } => {
            let loaded = ProcessLoaded::load(ctx.root)?;
            let branch = mdboard_git::current_branch(ctx.root)?;
            let dirty = mdboard_git::is_dirty(ctx.root)?;
            println!("Continue mdBoard in {}.", ctx.root.display());
            println!("\nStart by recovering state from the repository, not from memory:");
            println!(
                "  mdboard runbook\n  mdboard context\n  mdboard brief\n  git status --short && git log --oneline -12"
            );
            if let Some(card) = &card {
                println!(
                    "  mdboard actions '{card}'\n  cat {}/cards/{}.md",
                    loaded.paths.root.trim_end_matches('/'),
                    card.trim_start_matches('#')
                );
            }
            println!("\nBoard state");
            println!("- branch: {branch}");
            println!("- worktree: {}", if dirty { "dirty" } else { "clean" });
            println!(
                "- iteration: {}",
                loaded
                    .upstream
                    .as_ref()
                    .map_or("none".to_owned(), |cycle| format!(
                        "{} ({:?})",
                        cycle.iteration, cycle.status
                    ))
            );
            println!(
                "- roadmap: {} of {}",
                loaded.roadmap_count(),
                loaded.roadmap_limit()
            );
            let active_batches = loaded.active_batches_in_priority_order();
            if let Some(active) = active_batches.first() {
                println!("- active batch: {} ({})", active.id, active.state);
                for extra in active_batches.iter().skip(1) {
                    println!("- additional active batch: {} ({})", extra.id, extra.state);
                }
                if active_batches.len() > 1 {
                    println!("- WARNING: {} active batches", active_batches.len());
                }
            }
            if let Some(working) = loaded.working_tasks().next() {
                println!("- working task: {}", working.id);
            }
            println!(
                "- context reserve: {}%",
                loaded.policy.context.handover_reserve_percent
            );
            println!("\nNext steps");
            if let Some(active) = loaded.active_batches_in_priority_order().first() {
                println!(
                    "1. mdboard batch-status '{}'; continue the active batch.",
                    active.id
                );
            } else {
                println!("1. Review the open cards and choose the next action.");
            }
            println!("\nBuild/test notes");
            println!("- cargo fmt --all -- --check");
            println!("- cargo clippy --workspace --all-targets -- -D warnings");
            println!("- cargo test --workspace");
            println!("- mdboard check --git && mdboard render --check");
            println!("\nProcess constraints");
            println!("- mdBoard is the process: named actions only.");
            println!("- No merge, release or push; the owner does those.");
        }
        Command::Push {
            profile,
            confirm_first_push,
            allow_existing,
            auth,
        } => {
            let actor = require_actor(ctx.actor)?;
            require_owner_or_delegated(ctx.root, &actor, &auth)?;
            let authorised_by = auth
                .authorised_by
                .clone()
                .filter(|value| !value.trim().is_empty())
                .context("push requires --authorised-by (the human owner)")?;
            let authorization = auth
                .authorization
                .clone()
                .filter(|value| !value.trim().is_empty())
                .context("push requires --authorization (the human's own statement)")?;
            let loaded = ProcessLoaded::load(ctx.root)?;
            let branch = mdboard_git::current_branch(ctx.root)?;
            let configured = [
                &loaded.policy.branches.nightly,
                &loaded.policy.branches.stable,
            ];
            if !configured.contains(&&branch) {
                bail!("push must run from the configured nightly or stable branch, not {branch}");
            }
            if !mdboard_git::is_clean(ctx.root)? {
                bail!("push requires a clean worktree");
            }
            let options = |dry_run: bool| mirror::MirrorOptions {
                profile: Some(profile.clone()),
                to: None,
                branch: None,
                dry_run,
                push: !dry_run,
                force: false,
                confirm_first_push,
                snapshot: false,
                allow_existing,
                tag: None,
                authorised_by: Some(authorised_by.clone()),
                authorization: Some(authorization.clone()),
            };
            // Preflight the mirror before touching either remote, so a refused
            // first push or existing-history decision leaves them unchanged.
            mirror::preflight(ctx.root, &options(true)).context("mirror preflight failed")?;
            let remote = &loaded.policy.branches.remote;
            let status = std::process::Command::new("git")
                .current_dir(ctx.root)
                .args(["push", remote, &format!("HEAD:{branch}")])
                .status()?;
            if !status.success() {
                bail!("git push failed");
            }
            println!("pushed {branch}");
            match mirror::run(ctx.root, &options(false)) {
                Ok(()) => println!("nightly mirror complete"),
                Err(error) => bail!("nightly push succeeded but public mirror failed: {error:#}"),
            }
        }
        Command::Explain => {
            println!("mdBoard lifecycle delegation");
            println!("- close: mdboard upstream merge --authorised-by owner --authorization ...");
            println!(
                "- push: mdboard push --confirm-first-push --authorised-by owner --authorization ..."
            );
            println!(
                "- release: mdboard upstream release --authorised-by owner --authorization ..."
            );
            println!(
                "- mirror: mdboard mirror --profile public --push --allow-existing --authorised-by owner --authorization ..."
            );
            println!("The agent must not run these without an explicit human instruction.");
        }
        Command::NextActions => {
            let loaded = ProcessLoaded::load(ctx.root)?;
            let active = loaded.active_batches_in_priority_order();
            if let Some(card) = active.first() {
                println!("- active batch: {} ({})", card.id, card.state);
            } else if loaded.roadmap_count() > 0 {
                println!("- no active batch; choose a roadmap batch");
            } else {
                println!("- no active work; refine or pitch a proposal");
            }
            if loaded
                .upstream
                .as_ref()
                .is_some_and(|u| u.status == mdboard_core::process::IterationStatus::Open)
                && active.is_empty()
            {
                println!("- iteration close may be possible after review");
            }
        }
        Command::UpdatePlan { to, auth } => {
            let _: mdboard_core::version::Version = to
                .parse()
                .map_err(|_| anyhow::anyhow!("`{to}` is not a version"))?;
            governance_authorization(ctx.root, ctx.actor, &auth)?;
            let from = std::fs::read_to_string(ctx.root.join("MDBOARD"))
                .ok()
                .and_then(|text| {
                    text.lines().find_map(|line| {
                        line.strip_prefix("version = \"")
                            .map(|v| v.trim_end_matches('\"').to_owned())
                    })
                })
                .unwrap_or_else(|| "unknown".to_owned());
            let directory = board_dir(ctx.root).join("updates");
            std::fs::create_dir_all(&directory)?;
            let stamp = mdboard_driver::process::now().replace([':', '-'], "");
            let path = directory.join(format!("{stamp}.toml"));
            let authorised_by = auth.authorised_by.clone().unwrap_or_default();
            let authorization = auth.authorization.clone().unwrap_or_default();
            let record = format!(
                "from = {from:?}\nto = {to:?}\nrequested_at = {:?}\nauthorised_by = {authorised_by:?}\nauthorization = {authorization:?}\nstatus = \"pending\"\n",
                mdboard_driver::process::now(),
            );
            std::fs::write(&path, record)?;
            if let Ok(entries) = std::fs::read_dir(&directory) {
                for entry in entries.flatten() {
                    let other = entry.path();
                    if other == path {
                        continue;
                    }
                    let Ok(text) = std::fs::read_to_string(&other) else {
                        continue;
                    };
                    let Ok(mut value) = toml::from_str::<toml::Value>(&text) else {
                        continue;
                    };
                    if value.get("status").and_then(toml::Value::as_str) == Some("pending")
                        && let Some(table) = value.as_table_mut()
                    {
                        table.insert(
                            "status".to_owned(),
                            toml::Value::String("superseded".to_owned()),
                        );
                        let _ = std::fs::write(&other, toml::to_string_pretty(&value)?);
                    }
                }
            }
            println!("update plan: {}", path.display());
        }
        Command::Audit { command } => match command {
            AuditCommand::Template { version, raw: _ } => {
                if let Some(version) = version
                    && version != AUDIT_TEMPLATE_VERSION
                {
                    bail!("unknown audit template version `{version}`");
                }
                print!("{}", include_str!("../assets/audit-template.md"));
            }
            AuditCommand::Prompt { id, raw } => {
                let loaded = mdboard_driver::process::ProcessLoaded::load(ctx.root)?;
                let card = loaded
                    .cards
                    .iter()
                    .find(|card| card.id == id)
                    .with_context(|| format!("unknown card `{id}`"))?;
                if card.kind != mdboard_core::process::Kind::Audit {
                    bail!("{id} is not an audit card");
                }
                let template = include_str!("../assets/audit-template.md");
                if raw {
                    print!("{template}");
                } else {
                    let field = |name: &str| {
                        card.body
                            .lines()
                            .find_map(|line| line.strip_prefix(&format!("{name}: ")).map(str::trim))
                            .unwrap_or("unknown")
                            .to_owned()
                    };
                    let module = field("Module");
                    let slug = module.to_ascii_lowercase().replace(' ', "-");
                    let hash = format!("{:x}", sha2::Sha256::digest(template.as_bytes()));
                    let rendered = template
                        .replace("{{template_version}}", AUDIT_TEMPLATE_VERSION)
                        .replace("{{template_hash}}", &hash)
                        .replace("{{audit_id}}", &card.id)
                        .replace("{{module_name}}", &module)
                        .replace("{{module_slug}}", &slug)
                        .replace("{{module_path}}", &field("Path"))
                        .replace("{{ecosystem}}", &field("Ecosystem"))
                        .replace("{{package_name}}", &field("Package"))
                        .replace("{{revision}}", "recorded by mdboard at execution")
                        .replace("{{working_tree_state}}", "must be clean before execution")
                        .replace("{{validation_commands}}", "declared by the audit context")
                        .replace(
                            "{{report_path}}",
                            &format!(
                                "{}/attachments/{}/{}-audit-<run>.md",
                                loaded.paths.root.trim_end_matches('/'),
                                card.id.trim_start_matches('#'),
                                slug
                            ),
                        )
                        .replace(
                            "{{findings_path}}",
                            &format!(
                                "{}/attachments/{}/{}-findings-<run>.json",
                                loaded.paths.root.trim_end_matches('/'),
                                card.id.trim_start_matches('#'),
                                slug
                            ),
                        );
                    print!("{rendered}");
                }
                if let Some(actor) = ctx.actor {
                    mdboard_actions::process::record_prompt_read(ctx.root, actor, &card.id)?;
                    eprintln!("audit prompt read recorded for {}", card.id);
                }
            }
            AuditCommand::Execute {
                audit,
                report,
                findings,
            } => {
                let actor = require_actor(ctx.actor)?;
                let loaded = mdboard_driver::process::ProcessLoaded::load(ctx.root)?;
                let card = loaded
                    .cards
                    .iter()
                    .find(|card| card.id == audit)
                    .with_context(|| format!("unknown card `{audit}`"))?;
                if card.kind != mdboard_core::process::Kind::Audit
                    || card.state != mdboard_core::process::State::Doing
                {
                    bail!("audit {audit} must be a started audit in doing");
                }
                let exe = std::env::current_exe()?;
                let run = |args: &[&str]| -> Result<()> {
                    let status = std::process::Command::new(&exe)
                        .args(["--root", &ctx.root.to_string_lossy()])
                        .args(["--actor", &actor])
                        .args(args)
                        .status()?;
                    if !status.success() {
                        bail!("audit step failed: {}", args.join(" "));
                    }
                    Ok(())
                };
                run(&[
                    "audit",
                    "report",
                    &audit,
                    "--report",
                    &report.to_string_lossy(),
                ])?;
                if let Some(findings) = &findings {
                    run(&[
                        "audit",
                        "fixes",
                        &audit,
                        "--findings",
                        &findings.to_string_lossy(),
                    ])?;
                }
                run(&["handover", &audit])?;
                println!("audit {audit} handed over");
            }
            AuditCommand::Report {
                audit,
                report,
                findings,
            } => {
                let audit_actor = require_actor(ctx.actor)?;
                let loaded = mdboard_driver::process::ProcessLoaded::load(ctx.root)?;
                let card = loaded
                    .cards
                    .iter()
                    .find(|card| card.id == audit)
                    .with_context(|| format!("unknown card `{audit}`"))?;
                if card.kind != mdboard_core::process::Kind::Audit {
                    bail!("{audit} is not an audit card");
                }
                if card.state != mdboard_core::process::State::Doing {
                    bail!("{audit} must be in `doing` before its report is recorded");
                }
                let prompt_read = loaded.events.iter().any(|event| {
                    event.action == "audit-prompt-read"
                        && event.card.as_deref() == Some(audit.as_str())
                        && event.executor == audit_actor.as_str()
                });
                if !prompt_read {
                    bail!("run `mdboard audit prompt {audit}` before recording a report");
                }
                let directory = loaded.attachments_dir(&card.id)?;
                std::fs::create_dir_all(&directory)?;
                let stamp = mdboard_driver::process::now().replace([':', '-'], "");
                let report_path = directory.join(format!("audit-{stamp}.md"));
                std::fs::copy(&report, &report_path)?;
                println!("report: {}", report_path.display());
                if let Some(findings) = findings {
                    let findings_path = directory.join(format!("findings-{stamp}.json"));
                    std::fs::copy(&findings, &findings_path)?;
                    println!("findings: {}", findings_path.display());
                }
            }
            AuditCommand::Fixes { audit, findings } => {
                let text = std::fs::read_to_string(&findings)?;
                let value: serde_json::Value = serde_json::from_str(&text)?;
                validate_findings_document(&value, &audit)?;
                let items = value
                    .get("findings")
                    .and_then(serde_json::Value::as_array)
                    .context("findings JSON must contain a findings array")?;
                let rank = |item: &serde_json::Value, key: &str| match key {
                    "severity" => match item.get(key).and_then(serde_json::Value::as_str) {
                        Some("Critical") => 0,
                        Some("High") => 1,
                        Some("Medium") => 2,
                        Some("Low") => 3,
                        _ => 4,
                    },
                    "priority" => match item.get(key).and_then(serde_json::Value::as_str) {
                        Some("P0") => 0,
                        Some("P1") => 1,
                        Some("P2") => 2,
                        Some("P3") => 3,
                        _ => 4,
                    },
                    "confidence" => match item.get(key).and_then(serde_json::Value::as_str) {
                        Some("Confirmed") => 0,
                        Some("High") => 1,
                        Some("Medium") => 2,
                        _ => 3,
                    },
                    "effort" => match item.get(key).and_then(serde_json::Value::as_str) {
                        Some("XS") => 0,
                        Some("S") => 1,
                        Some("M") => 2,
                        Some("L") => 3,
                        _ => 4,
                    },
                    _ => 4,
                };
                let mut ranked = items.iter().collect::<Vec<_>>();
                ranked.sort_by_key(|item| {
                    (
                        rank(item, "severity"),
                        rank(item, "priority"),
                        rank(item, "confidence"),
                        rank(item, "effort"),
                    )
                });
                let cap = mdboard_driver::process::ProcessLoaded::load(ctx.root)?
                    .auto_audit
                    .fix_card_cap;
                let mut created = 0_usize;
                for item in &ranked {
                    let title = item
                        .get("title")
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or("Untitled finding");
                    if item
                        .get("confidence")
                        .and_then(serde_json::Value::as_str)
                        .is_some_and(|confidence| confidence == "Low")
                    {
                        println!("skipped (Low confidence): {title}");
                        continue;
                    }
                    if created >= cap {
                        println!("deferred: {title}");
                        continue;
                    }
                    let body = format!(
                        "## Finding

Audit: {audit}
Finding: {}
Category: {}
Severity: {}
Priority: {}
Confidence: {}
Effort: {}

## Problem

{}

## Evidence

{}

## Impact

{}

## Desired outcome

{}

## Acceptance criteria

{}

## Verification

{}

## Limitations and assumptions

{}
",
                        item.get("id")
                            .and_then(serde_json::Value::as_str)
                            .unwrap_or("unknown"),
                        item.get("category")
                            .and_then(serde_json::Value::as_str)
                            .unwrap_or("Investigation"),
                        item.get("severity")
                            .and_then(serde_json::Value::as_str)
                            .unwrap_or("Medium"),
                        item.get("priority")
                            .and_then(serde_json::Value::as_str)
                            .unwrap_or("P2"),
                        item.get("confidence")
                            .and_then(serde_json::Value::as_str)
                            .unwrap_or("Medium"),
                        item.get("effort")
                            .and_then(serde_json::Value::as_str)
                            .unwrap_or("M"),
                        item.get("problem")
                            .and_then(serde_json::Value::as_str)
                            .unwrap_or("Not specified"),
                        item.get("evidence")
                            .and_then(serde_json::Value::as_str)
                            .unwrap_or("Not specified"),
                        item.get("impact")
                            .and_then(serde_json::Value::as_str)
                            .unwrap_or("Not specified"),
                        item.get("desired_outcome")
                            .and_then(serde_json::Value::as_str)
                            .unwrap_or("Not specified"),
                        item.get("acceptance_criteria")
                            .map(|v| v.to_string())
                            .unwrap_or_default(),
                        item.get("verification")
                            .map(|v| v.to_string())
                            .unwrap_or_default(),
                        item.get("limitations")
                            .and_then(serde_json::Value::as_str)
                            .unwrap_or("None identified"),
                    );
                    let card = mdboard_actions::process::create_fix(
                        ctx.root,
                        &require_actor(ctx.actor)?,
                        &audit,
                        title,
                        &body,
                    )?;
                    println!("created {} — {}", card.id, card.title);
                    created += 1;
                }
            }
            AuditCommand::Fix {
                audit,
                title,
                body_file,
            } => {
                let body = std::fs::read_to_string(body_file)?;
                let card = mdboard_actions::process::create_fix(
                    ctx.root,
                    &require_actor(ctx.actor)?,
                    &audit,
                    &title,
                    &body,
                )?;
                println!("created {} — {}", card.id, card.title);
            }
        },
        Command::AutoAudit { command } => match command {
            AutoAuditCommand::Enable { auth } => {
                governance_authorization(ctx.root, ctx.actor, &auth)?;
                set_auto_audit(ctx.root, Some(true), None)?;
                println!("auto-audit enabled");
            }
            AutoAuditCommand::Disable { auth } => {
                governance_authorization(ctx.root, ctx.actor, &auth)?;
                set_auto_audit(ctx.root, Some(false), None)?;
                println!("auto-audit disabled");
            }
            AutoAuditCommand::Cap { value, auth } => {
                governance_authorization(ctx.root, ctx.actor, &auth)?;
                set_auto_audit(ctx.root, None, Some(value))?;
                println!("auto-audit fix-card cap set to {value}");
            }
            AutoAuditCommand::Status => {
                let loaded = mdboard_driver::process::ProcessLoaded::load(ctx.root)?;
                println!("enabled: {}", loaded.auto_audit.enabled);
                println!("fix_card_cap: {}", loaded.auto_audit.fix_card_cap);
            }
            AutoAuditCommand::Plan { dry_run, auth } => {
                let actor = require_actor(ctx.actor)?;
                if !dry_run {
                    require_owner_or_delegated(ctx.root, &actor, &auth)?;
                }
                let initiator = auth.authorised_by.clone().unwrap_or_else(|| actor.clone());
                let modules = mdboard_core::audit::discover(ctx.root)?;
                if modules.is_empty() {
                    bail!("no modules discovered");
                }
                if dry_run {
                    for module in modules {
                        println!("would create Audit: {} Engineering audit", module.name);
                    }
                } else {
                    let mut session = mdboard_actions::process::Session::load(ctx.root, &actor)?;
                    for module in modules {
                        let card = mdboard_actions::process::create_audit_in(
                            &mut session,
                            &module,
                            &initiator,
                        )?;
                        println!("created {} — {}", card.id, card.title);
                    }
                    refresh_views_from(&ctx, &session.loaded)?;
                }
            }
            AutoAuditCommand::Now { auth } => {
                require_owner_or_delegated(ctx.root, &require_actor(ctx.actor)?, &auth)?;
                let actor = require_actor(ctx.actor)?;
                let initiator = auth.authorised_by.clone().unwrap_or_else(|| actor.clone());
                let modules = mdboard_core::audit::discover(ctx.root)?;
                if modules.is_empty() {
                    bail!("no modules discovered");
                }
                let mut session = mdboard_actions::process::Session::load(ctx.root, &actor)?;
                for module in modules {
                    let card = mdboard_actions::process::create_audit_in(
                        &mut session,
                        &module,
                        &initiator,
                    )?;
                    println!("created {} — {}", card.id, card.title);
                }
                refresh_views_from(&ctx, &session.loaded)?;
            }
            AutoAuditCommand::Discover => {
                let modules = mdboard_core::audit::discover(ctx.root)?;
                if ctx.json {
                    println!("{}", serde_json::to_string_pretty(&modules)?);
                } else {
                    for module in modules {
                        println!(
                            "{} [{}] {} ({})",
                            module.name, module.ecosystem, module.path, module.package
                        );
                    }
                }
            }
        },
        Command::Artefact { command } => {
            if let ArtefactCommand::New {
                id,
                description,
                output,
                format,
                force,
            } = &command
            {
                let dir = artefact_directory(ctx.root, id)?;
                let manifest_path = dir.join("artefact.toml");
                if !matches!(format.as_str(), "mdbook" | "latex") {
                    bail!("unsupported artefact output format `{format}`; use mdbook or latex");
                }
                if manifest_path.exists() && !force {
                    bail!("artefact already exists: {}", manifest_path.display());
                }
                let output_path = ctx.root.join(output);
                if output_path.exists() {
                    bail!("artefact output already exists: {}", output_path.display());
                }
                let description = description
                    .clone()
                    .unwrap_or_else(|| format!("Artefact {id}"));
                let manifest = mdboard_core::artefact::ArtefactManifest {
                    schema: 1,
                    id: id.clone(),
                    version: "0.1.0".into(),
                    description,
                    tags: vec![],
                    project_types: vec![],
                    languages: vec![],
                    frameworks: vec![],
                    source: mdboard_core::artefact::ArtefactSource::Local { path: ".".into() },
                    outputs: vec![mdboard_core::artefact::ArtefactOutput {
                        path: output.clone(),
                        format: format.clone(),
                        generator: None,
                    }],
                    prompts: vec![],
                    references: vec![],
                    required_for_handover: false,
                };
                manifest.validate()?;
                std::fs::create_dir_all(dir.join("prompts"))?;
                std::fs::create_dir_all(dir.join("assets"))?;
                std::fs::create_dir_all(&output_path)?;
                if format == "mdbook" {
                    std::fs::write(
                        output_path.join("book.toml"),
                        "[book]\ntitle = \"Artefact output\"\n",
                    )?;
                    std::fs::create_dir_all(output_path.join("src"))?;
                    std::fs::write(output_path.join("src/SUMMARY.md"), "# Summary\n")?;
                } else {
                    std::fs::write(
                        output_path.join("main.tex"),
                        "\\documentclass{article}\n\\begin{document}\n\\end{document}\n",
                    )?;
                }
                std::fs::write(&manifest_path, toml::to_string_pretty(&manifest)?)?;
                std::fs::write(
                    dir.join("README.md"),
                    format!("# {id}\n\nLocal artefact scaffold.\n"),
                )?;
                println!("created {}", manifest_path.display());
                println!("next: mdboard artefact verify {id}");
                return Ok(0);
            }
            if let ArtefactCommand::Suggest {
                registry,
                project_type,
                language,
            } = &command
            {
                let index_path = registry.join(mdboard_core::registry::INDEX_TOML);
                let text = std::fs::read_to_string(&index_path)?;
                let index: mdboard_core::registry::RegistryIndex = toml::from_str(&text)?;
                let mut shown = 0;
                for entry in &index.artefacts {
                    let type_ok = project_type.as_ref().is_none_or(|wanted| {
                        entry
                            .project_types
                            .iter()
                            .any(|value| format!("{value:?}").eq_ignore_ascii_case(wanted))
                    });
                    let lang_ok = language.as_ref().is_none_or(|wanted| {
                        entry
                            .languages
                            .iter()
                            .any(|value| format!("{value:?}").eq_ignore_ascii_case(wanted))
                    });
                    if !type_ok || !lang_ok {
                        continue;
                    }
                    println!("{} {} — {}", entry.id, entry.version, entry.description);
                    println!("  tags: {}", entry.tags.join(", "));
                    println!("  source: {}", entry.source);
                    shown += 1;
                    if shown >= 5 {
                        break;
                    }
                }
                if shown == 0 {
                    println!("no matching artefacts");
                }
                return Ok(0);
            }
            if let ArtefactCommand::Customize {
                path,
                prompt,
                body_file,
            } = &command
            {
                let manifest = mdboard_core::artefact::ArtefactManifest::parse(
                    &std::fs::read_to_string(path)?,
                )?;
                manifest.validate()?;
                if !manifest.prompts.iter().any(|item| &item.id == prompt) {
                    bail!("unknown prompt `{prompt}`");
                }
                let body = std::fs::read_to_string(body_file)?;
                let mut overrides = mdboard_core::artefact::ArtefactOverrides::load(path)?;
                overrides.prompt.insert(prompt.clone(), body);
                overrides.save(path)?;
                println!("prompt `{prompt}` overridden locally");
                return Ok(0);
            }
            if let ArtefactCommand::Schema = command {
                println!("{}", artefact_schema());
                return Ok(0);
            }
            if matches!(command, ArtefactCommand::Status) {
                let lock = mdboard_core::artefact::ArtefactLock::load(ctx.root)?;
                let states = lock.verify(ctx.root);
                let mut stale = false;
                for (id, state) in &states {
                    println!("{id} {state:?}");
                    stale |= !matches!(state, mdboard_core::artefact::Freshness::Fresh);
                }
                return Ok(if stale { 1 } else { 0 });
            }
            if matches!(command, ArtefactCommand::List) {
                let lock = mdboard_core::artefact::ArtefactLock::load(ctx.root)?;
                let installed = lock
                    .artefacts
                    .iter()
                    .map(|entry| entry.id.as_str())
                    .collect::<std::collections::BTreeSet<_>>();
                let mut seen = std::collections::BTreeMap::new();
                for (path, manifest) in discover_local_artefacts(ctx.root)? {
                    if let Some(previous) = seen.insert(manifest.id.clone(), path.clone()) {
                        bail!(
                            "duplicate artefact id `{}` at {} and {}",
                            manifest.id,
                            previous.display(),
                            path.display()
                        );
                    }
                    let status = if installed.contains(manifest.id.as_str()) {
                        lock.verify(ctx.root)
                            .into_iter()
                            .find(|(id, _)| id == &manifest.id)
                            .map(|(_, state)| format!("{state:?}").to_lowercase())
                            .unwrap_or_else(|| "installed".to_owned())
                    } else {
                        "local".to_owned()
                    };
                    println!("{} {} {}", manifest.id, manifest.version, status);
                }
                return Ok(0);
            }
            if let ArtefactCommand::Index { dir, check } = &command {
                let index =
                    mdboard_core::registry::RegistryIndex::scan(dir).map_err(anyhow::Error::msg)?;
                if *check {
                    index.check(dir).map_err(anyhow::Error::msg)?;
                    println!("registry index ok: {} artefacts", index.artefacts.len());
                } else {
                    index.write(dir)?;
                    println!(
                        "registry index written: {} artefacts",
                        index.artefacts.len()
                    );
                }
                return Ok(0);
            }
            let (path, verify, install, show_prompts, show_refs) = match command {
                ArtefactCommand::Show {
                    path,
                    prompts,
                    references,
                } => (path, false, false, prompts, references),
                ArtefactCommand::Verify { path } => (path, true, false, false, false),
                ArtefactCommand::Install { path } => (path, false, true, false, false),
                ArtefactCommand::New { .. }
                | ArtefactCommand::List
                | ArtefactCommand::Status
                | ArtefactCommand::Customize { .. }
                | ArtefactCommand::Suggest { .. }
                | ArtefactCommand::Index { .. }
                | ArtefactCommand::Schema => unreachable!(),
            };
            let path = resolve_artefact_manifest(ctx.root, &path)?;
            let text = std::fs::read_to_string(&path)?;
            let manifest = mdboard_core::artefact::ArtefactManifest::parse(&text)?;
            manifest.validate()?;
            if install {
                let entry = mdboard_core::artefact::install(ctx.root, &path, &manifest)?;
                println!(
                    "installed {} at {} ({})",
                    entry.id, entry.hash, entry.source
                );
            } else if verify {
                println!("artefact manifest ok: {}", manifest.id);
            } else if ctx.json {
                println!("{}", serde_json::to_string_pretty(&manifest)?);
            } else {
                println!("{} — {}", manifest.id, manifest.description);
                println!("  version: {}", manifest.version);
                println!("  tags: {}", manifest.tags.join(", "));
                println!(
                    "  outputs: {}",
                    manifest
                        .outputs
                        .iter()
                        .map(|o| &o.path)
                        .cloned()
                        .collect::<Vec<_>>()
                        .join(", ")
                );
                if show_prompts {
                    let overrides = mdboard_core::artefact::ArtefactOverrides::load(&path)?;
                    for prompt in &manifest.prompts {
                        let body = if let Some(body) = overrides.prompt.get(&prompt.id) {
                            body.clone()
                        } else if !prompt.body.trim().is_empty() {
                            prompt.body.clone()
                        } else {
                            let relative = prompt.path.as_deref().unwrap_or("");
                            std::fs::read_to_string(
                                path.parent()
                                    .unwrap_or_else(|| Path::new("."))
                                    .join(relative),
                            )
                            .with_context(|| {
                                format!("cannot read prompt `{}` at {relative}", prompt.id)
                            })?
                        };
                        println!("  prompt {}: {}", prompt.id, prompt.title);
                        println!("    {}", body.replace('\n', "\n    "));
                    }
                }
                if show_refs {
                    for reference in &manifest.references {
                        println!("  reference: {}", reference.title);
                    }
                }
            }
        }
        Command::Goal { command } => {
            let batch = match &command {
                GoalCommand::Show { batch } | GoalCommand::Remove { batch, .. } => batch.clone(),
            };
            let id = batch.trim_start_matches('#').to_owned();
            if id.is_empty() || !id.chars().all(|ch| ch.is_ascii_digit()) {
                bail!("goal batch must be a numeric card id");
            }
            let loaded = ProcessLoaded::load(ctx.root)?;
            let path = loaded
                .process_root()
                .join("goals")
                .join(format!("{id}.json"));
            match command {
                GoalCommand::Show { .. } => {
                    println!("{}", std::fs::read_to_string(path)?);
                }
                GoalCommand::Remove { reason, auth, .. } => {
                    governance_authorization(ctx.root, ctx.actor, &auth)?;
                    let text = std::fs::read_to_string(&path)?;
                    let mut value: serde_json::Value = serde_json::from_str(&text)
                        .with_context(|| format!("cannot parse {}", path.display()))?;
                    value["status"] = serde_json::Value::String("removed".to_owned());
                    value["removed_at"] = serde_json::Value::String(mdboard_driver::process::now());
                    value["removed_by"] = serde_json::Value::String(require_actor(ctx.actor)?);
                    value["reason"] = serde_json::Value::String(reason);
                    std::fs::write(&path, serde_json::to_string_pretty(&value)? + "\n")?;
                    println!("goal removed for {batch}");
                }
            }
        }
        Command::FastTrack { id, estimate } => {
            let actor = require_actor(ctx.actor)?;
            let card = mdboard_actions::process::fast_track(
                ctx.root,
                &actor,
                &id,
                (
                    estimate.tokens_optimistic,
                    estimate.tokens_realistic,
                    estimate.tokens_pessimistic,
                    estimate.agent_hours_optimistic,
                    estimate.agent_hours_realistic,
                    estimate.agent_hours_pessimistic,
                ),
            )?;
            print_process_card(&card, ctx.json)?;
            refresh_views(&ctx)?;
        }
        Command::Visibility { command } => {
            let actor = require_actor(ctx.actor)?;
            match command {
                VisibilityCommand::Set { id, value, auth } => {
                    let visibility = match value.as_str() {
                        "public" => mdboard_core::process::Visibility::Public,
                        "private" => mdboard_core::process::Visibility::Private,
                        _ => bail!("visibility must be `public` or `private`"),
                    };
                    let card = mdboard_actions::process::set_visibility(
                        ctx.root,
                        &actor,
                        &id,
                        visibility,
                        auth.authorised_by.as_deref(),
                        auth.authorization.as_deref(),
                    )?;
                    println!("{} visibility: {:?}", card.id, card.visibility);
                }
            }
            refresh_views(&ctx)?;
        }
        Command::ChangeType { id, value, auth } => {
            governance_authorization(ctx.root, ctx.actor, &auth)?;
            let allowed = ["Added", "Changed", "Fixed", "Maintained", "Misc"];
            if !allowed.contains(&value.as_str()) {
                bail!("change type must be one of Added, Changed, Fixed, Maintained, Misc");
            }
            let mut loaded = ProcessLoaded::load(ctx.root)?;
            let mut card = loaded.require(&id)?.clone();
            if !card.kind.is_batch_like() {
                bail!("change type applies to batch-like cards");
            }
            card.change_type = Some(value.clone());
            loaded.save_card(&mut card)?;
            println!("change type for {id}: {value}");
        }
        Command::NoCode { id, reason, auth } => {
            governance_authorization(ctx.root, ctx.actor, &auth)?;
            let card = mdboard_actions::process::set_no_code_reason(
                ctx.root,
                &require_actor(ctx.actor)?,
                &id,
                &reason,
            )?;
            println!("no-code reason recorded for {}", card.id);
        }
        Command::CommitsBackfill => {
            let changed = mdboard_actions::process::backfill_code_commits(
                ctx.root,
                &require_actor(ctx.actor)?,
            )?;
            for id in changed {
                println!("backfilled {id}");
            }
        }
        Command::CommitsSupersede { id, old, new } => {
            let card = mdboard_actions::process::supersede_commit(
                ctx.root,
                &require_actor(ctx.actor)?,
                &id,
                &old,
                &new,
            )?;
            println!("superseded {old} with {new} on {}", card.id);
        }
        Command::Changelog { command } => {
            let loaded = ProcessLoaded::load(ctx.root)?;
            let directory = loaded.changelog.directory.clone();
            let path = ctx.root.join("CHANGELOG.md");
            let mut text = match std::fs::read_to_string(&path) {
                Ok(text) => text,
                Err(_) if matches!(command, ChangelogCommand::Backfill { .. }) => {
                    "# Changelog\n\n## [Unreleased]\n\n".to_owned()
                }
                Err(error) => {
                    return Err(error).with_context(|| format!("cannot read {}", path.display()));
                }
            };
            match command {
                ChangelogCommand::Backfill { apply } => {
                    let cards = loaded
                        .cards
                        .iter()
                        .filter(|card| card.state == mdboard_core::process::State::Completed)
                        .filter(|card| {
                            card.kind.is_batch_like()
                                && !matches!(
                                    card.visibility,
                                    mdboard_core::process::Visibility::Private
                                )
                        })
                        .cloned()
                        .collect::<Vec<_>>();
                    if apply {
                        std::fs::create_dir_all(ctx.root.join(&directory))?;
                    }
                    for card in cards {
                        let report = format!(
                            "# {}\n\n## Before\n\n{}\n\n## Change\n\n{}\n\n## Now\n\nSee the card report and commit history.\n\n## CLI\n\nSee the card report for command changes.\n\n## Source files\n\nSee the card report and commit list.\n\n## Verification\n\nSee the card report.\n\n## Limitations\n\nGenerated from card metadata; review the card for exact scope.\n",
                            card.title,
                            card.body.trim(),
                            card.body.trim()
                        );
                        let path = ctx
                            .root
                            .join(&directory)
                            .join(format!("R{}.md", card.id.trim_start_matches('#')));
                        if apply {
                            std::fs::write(&path, report)?;
                        } else {
                            println!("would update {}", path.display());
                        }
                    }
                }
                ChangelogCommand::Show { since, until } => {
                    let sections = changelog_sections(&text);
                    if since.is_some() || until.is_some() {
                        let selected = sections
                            .into_iter()
                            .filter(|(version, _)| {
                                let Some(version) = version
                                    .as_deref()
                                    .and_then(|value| versioning::Version::parse(value).ok())
                                else {
                                    return false;
                                };
                                since.as_ref().is_none_or(|since| {
                                    versioning::Version::parse(since).is_ok_and(|since| {
                                        (version.major, version.minor, version.patch)
                                            >= (since.major, since.minor, since.patch)
                                    })
                                }) && until.as_ref().is_none_or(|until| {
                                    versioning::Version::parse(until).is_ok_and(|until| {
                                        (version.major, version.minor, version.patch)
                                            <= (until.major, until.minor, until.patch)
                                    })
                                })
                            })
                            .collect::<Vec<_>>();
                        if selected.is_empty() {
                            bail!("no versioned changelog sections in range");
                        }
                        for (version, body) in selected {
                            println!("## {}", version.unwrap_or_else(|| "Unreleased".to_owned()));
                            println!("{body}");
                        }
                    } else {
                        print!("{text}");
                    }
                }
                ChangelogCommand::Migrate => {
                    std::fs::create_dir_all(ctx.root.join(&directory))?;
                    for line in text.lines().map(str::to_owned).collect::<Vec<_>>() {
                        let Some(start) = line.find(".mdboard/reports/R") else {
                            continue;
                        };
                        let rest = &line[start + ".mdboard/reports/R".len()..];
                        let number: String =
                            rest.chars().take_while(char::is_ascii_digit).collect();
                        if number.is_empty() {
                            continue;
                        }
                        let id = format!("#{number:0>4}");
                        let title = loaded
                            .find(&id)
                            .map_or("Completed change", |card| card.title.as_str());
                        let entry = format!("# {title}\n\nPublic changelog entry for {id}.\n");
                        std::fs::write(
                            ctx.root.join(&directory).join(format!("R{number}.md")),
                            entry,
                        )?;
                        let old = format!(".mdboard/reports/R{number}.md");
                        let new = format!("{directory}/R{number}.md");
                        text = text.replace(&old, &new);
                    }
                    std::fs::write(&path, text)?;
                    println!("changelog migrated to {directory}");
                }
                ChangelogCommand::Check => {
                    if text.contains(".mdboard/") {
                        bail!("CHANGELOG.md still contains private .mdboard links");
                    }
                    for line in text.lines() {
                        let mut rest = line;
                        while let Some(start) = rest.find("](") {
                            rest = &rest[start + 2..];
                            let Some(end) = rest.find(')') else {
                                break;
                            };
                            let target = &rest[..end];
                            rest = &rest[end + 1..];
                            if target.starts_with("http") || target.starts_with('#') {
                                continue;
                            }
                            if !ctx.root.join(target).is_file() {
                                bail!("CHANGELOG.md links to missing file `{target}`");
                            }
                            let name = target.rsplit('/').next().unwrap_or(target);
                            if let Some(number) =
                                name.strip_prefix('R').and_then(|v| v.strip_suffix(".md"))
                            {
                                let id = format!("#{number:0>4}");
                                if let Some(card) = loaded.find(&id)
                                    && !loaded.is_public(card)
                                {
                                    bail!("CHANGELOG.md exposes private card {id}");
                                }
                            }
                        }
                    }
                    println!("changelog links are public and present");
                }
            }
        }
        Command::Branch { command } => {
            let actor = require_actor(ctx.actor)?;
            match command {
                BranchCommand::Show => {
                    println!("branch: {}", mdboard_git::current_branch(ctx.root)?)
                }
                BranchCommand::Switch { auth } => {
                    let _session = mdboard_actions::process::Session::load(ctx.root, &actor)?;
                    if !mdboard_git::is_clean(ctx.root)? {
                        bail!("branch switch requires a clean worktree");
                    }
                    let upstream = ProcessLoaded::load(ctx.root)?
                        .policy
                        .branches
                        .upstream
                        .clone();
                    require_owner_or_delegated(ctx.root, &actor, &auth)?;
                    mdboard_git::switch(ctx.root, &upstream)?;
                    println!("switched to {upstream}");
                }
            }
        }
        Command::Version { command } => match command {
            VersionCommand::Show => versioning::show(ctx.root)?,
            VersionCommand::Bump { part, auth } => {
                let actor = require_actor(ctx.actor)?;
                let branch = mdboard_git::current_branch(ctx.root)?;
                let owner = actor_is_owner(ctx.root, &actor)?;
                if part == versioning::Part::Major {
                    governance_authorization(ctx.root, ctx.actor, &auth)?;
                } else if part == versioning::Part::Minor && !owner {
                    bail!("minor bumps require the owner");
                }
                let upstream = ProcessLoaded::load(ctx.root)?
                    .policy
                    .branches
                    .upstream
                    .clone();
                if part == versioning::Part::Patch && branch != upstream && !owner {
                    bail!("agent patch bumps are only allowed on upstream");
                }
                let version = versioning::bump(ctx.root, part)?;
                println!("VERSION: {version}");
            }
            VersionCommand::Set { version, auth: _ } => {
                let actor = require_actor(ctx.actor)?;
                let owner = actor_is_owner(ctx.root, &actor)?;
                if !owner {
                    bail!("version set requires the owner");
                }
                let version = versioning::set_version(ctx.root, &version)?;
                println!("VERSION: {version}");
            }
            VersionCommand::Forecast { next: _ } => {
                let version = versioning::read_version(ctx.root)?.bump(versioning::Part::Minor);
                println!("{version}");
            }
            VersionCommand::CloseIteration { auth } => {
                let actor = require_actor(ctx.actor)?;
                require_owner_or_delegated(ctx.root, &actor, &auth)?;
                let version = versioning::close_iteration(ctx.root)?;
                println!("VERSION: {version}");
            }
            VersionCommand::PrepareBuild => {
                let branch = mdboard_git::current_branch(ctx.root)?;
                let build = versioning::prepare_build(ctx.root, &branch)?;
                println!("BUILD: {build}");
            }
            VersionCommand::Check { fresh } => {
                let branch = mdboard_git::current_branch(ctx.root)?;
                versioning::check_fresh(ctx.root, &branch)?;
                if fresh {
                    println!("version metadata is fresh");
                }
            }
        },
        Command::Tag { command } => {
            let actor = require_actor(ctx.actor)?;
            let branch = mdboard_git::current_branch(ctx.root)?;
            match command {
                TagCommand::Show => println!("TAG: {}", versioning::read_tag(ctx.root)?),
                TagCommand::Sync => println!("TAG: {}", versioning::sync_tag(ctx.root, &branch)?),
                TagCommand::Set { tag, auth: _ } => {
                    if !actor_is_owner(ctx.root, &actor)? {
                        bail!("tag set requires the owner");
                    }
                    versioning::write_tag(ctx.root, &tag)?;
                    println!("TAG: {tag}");
                }
            }
        }
        Command::Build { command } => match command {
            BuildCommand::Metadata => versioning::show(ctx.root)?,
            BuildCommand::Release => println!("{}", versioning::write_release(ctx.root)?),
        },
        Command::Kinds => {
            for kind in mdboard_core::process::Kind::ALL {
                println!(
                    "{}{}",
                    kind.as_str(),
                    if kind.is_intent() {
                        ""
                    } else {
                        " (system-created)"
                    }
                );
            }
        }
        Command::Refine { id, ids, auth } => {
            let targets = transition_targets(id.as_deref(), ids.as_deref())?;
            run_transition_batch(
                &ctx,
                &targets,
                Action::Refine,
                None,
                auth.authorised_by.as_deref(),
                auth.authorization.as_deref(),
                None,
            )?
        }
        Command::Pitch {
            id,
            ids,
            force_quality_gate,
            reason,
            auth,
        } => {
            let targets = transition_targets(id.as_deref(), ids.as_deref())?;
            if force_quality_gate {
                if targets.len() != 1 {
                    bail!("--force-quality-gate needs a single card id");
                }
                mdboard_actions::process::override_quality_gate(
                    &cli.root,
                    &require_actor(ctx.actor)?,
                    &targets[0],
                    reason.as_deref().unwrap_or("forced pitch"),
                    auth.authorised_by.as_deref(),
                    auth.authorization.as_deref(),
                )?;
            }
            run_transition_batch(
                &ctx,
                &targets,
                Action::Pitch,
                None,
                auth.authorised_by.as_deref(),
                auth.authorization.as_deref(),
                None,
            )?;
        }
        Command::Accept { id, ids, auth } => {
            let targets = transition_targets(id.as_deref(), ids.as_deref())?;
            run_transition_batch(
                &ctx,
                &targets,
                Action::AcceptIdea,
                None,
                auth.authorised_by.as_deref(),
                auth.authorization.as_deref(),
                None,
            )?
        }
        Command::RejectIdea { id, reason, auth } => run_transition(
            &ctx,
            &id,
            Action::RejectIdea,
            Some(&reason),
            auth.authorised_by.as_deref(),
            auth.authorization.as_deref(),
            None,
        )?,
        Command::Park { id, reason, auth } => run_transition(
            &ctx,
            &id,
            Action::Park,
            Some(&reason),
            auth.authorised_by.as_deref(),
            auth.authorization.as_deref(),
            None,
        )?,
        Command::Reopen { id, reason, auth } => run_transition(
            &ctx,
            &id,
            Action::Reopen,
            Some(&reason),
            auth.authorised_by.as_deref(),
            auth.authorization.as_deref(),
            None,
        )?,
        Command::Estimate { id, ids, estimate } => {
            let targets = transition_targets(id.as_deref(), ids.as_deref())?;
            let actor = require_actor(ctx.actor)?;
            let mut session = mdboard_actions::process::Session::load(ctx.root, &actor)?;
            for target in &targets {
                let card = mdboard_actions::process::estimate_in(
                    &mut session,
                    target,
                    (
                        estimate.tokens_optimistic,
                        estimate.tokens_realistic,
                        estimate.tokens_pessimistic,
                    ),
                    (
                        estimate.agent_hours_optimistic,
                        estimate.agent_hours_realistic,
                        estimate.agent_hours_pessimistic,
                    ),
                    false,
                    None,
                    None,
                    None,
                )
                .with_context(|| format!("batch estimate failed for {target}"))?;
                print_process_card(&card, ctx.json)?;
            }
            refresh_views_from(&ctx, &session.loaded)?;
        }
        Command::Reestimate {
            id,
            estimate,
            reason,
            auth,
        } => {
            let actor = require_actor(ctx.actor)?;
            let card = mdboard_actions::process::estimate(
                &cli.root,
                &actor,
                &id,
                (
                    estimate.tokens_optimistic,
                    estimate.tokens_realistic,
                    estimate.tokens_pessimistic,
                ),
                (
                    estimate.agent_hours_optimistic,
                    estimate.agent_hours_realistic,
                    estimate.agent_hours_pessimistic,
                ),
                true,
                Some(&reason),
                auth.authorised_by.as_deref(),
                auth.authorization.as_deref(),
            )?;
            print_process_card(&card, cli.json)?;
            refresh_views(&ctx)?;
        }
        Command::Roadmap { id, ids, auth } => {
            let targets = transition_targets(id.as_deref(), ids.as_deref())?;
            run_transition_batch(
                &ctx,
                &targets,
                Action::Roadmap,
                None,
                auth.authorised_by.as_deref(),
                auth.authorization.as_deref(),
                None,
            )?
        }
        Command::Unroadmap { id, auth } => run_transition(
            &ctx,
            &id,
            Action::Unroadmap,
            None,
            auth.authorised_by.as_deref(),
            auth.authorization.as_deref(),
            None,
        )?,
        Command::Breakdown { id, auth } => run_transition(
            &ctx,
            &id,
            Action::Breakdown,
            None,
            auth.authorised_by.as_deref(),
            auth.authorization.as_deref(),
            None,
        )?,
        Command::AbortBreakdown { id, reason, auth } => run_transition(
            &ctx,
            &id,
            Action::AbortBreakdown,
            Some(&reason),
            auth.authorised_by.as_deref(),
            auth.authorization.as_deref(),
            None,
        )?,
        Command::Start { id, ids, auth } => {
            let targets = transition_targets(id.as_deref(), ids.as_deref())?;
            run_transition_batch(
                &ctx,
                &targets,
                Action::Start,
                None,
                auth.authorised_by.as_deref(),
                auth.authorization.as_deref(),
                None,
            )?
        }
        Command::Handover { id } => {
            run_transition(&ctx, &id, Action::Handover, None, None, None, None)?
        }
        Command::Commit {
            message,
            identity,
            as_actor,
            allow_no_iteration,
            auth,
        } => {
            let actor = require_actor(ctx.actor)?;
            if allow_no_iteration {
                let staged = mdboard_git::staged_paths(ctx.root)?;
                let board = board_dir(ctx.root);
                let board_prefix = format!(
                    "{}/",
                    board
                        .strip_prefix(ctx.root)
                        .unwrap_or(&board)
                        .to_string_lossy()
                        .replace('\\', "/")
                );
                if staged.is_empty()
                    || staged
                        .iter()
                        .any(|path| !path.starts_with(board_prefix.as_str()))
                {
                    bail!("--allow-no-iteration is only valid for staged board files");
                }
            } else {
                // Loading the session enforces the open iteration and writer lease.
                let _session = mdboard_actions::process::Session::load(ctx.root, &actor)?;
            }
            if message.trim().is_empty() {
                bail!("--message must not be empty");
            }
            let actors = Actors::load_optional(&actors_path(ctx.root)?)?;
            let executing_actor = actors
                .get(&actor)
                .with_context(|| format!("unknown executing actor `{actor}`"))?;
            if executing_actor.retired {
                bail!("executing actor `{actor}` is retired");
            }
            let explicit_identity = identity.is_some();
            let class = identity.unwrap_or_else(|| {
                if as_actor.is_some()
                    || executing_actor.kind == mdboard_core::actor::ActorKind::Human
                {
                    CommitClass::Human
                } else {
                    CommitClass::Agent
                }
            });

            let (author, author_name, author_email) = match class {
                CommitClass::Mdboard => (
                    "mdboard".to_owned(),
                    Some("mdboard".to_owned()),
                    Some("no-reply@mdboard.io".to_owned()),
                ),
                CommitClass::Human => {
                    let author = as_actor.unwrap_or_else(|| actor.clone());
                    let author_actor = actors
                        .get(&author)
                        .with_context(|| format!("unknown human author `{author}`"))?
                        .clone();
                    if author_actor.kind != mdboard_core::actor::ActorKind::Human {
                        bail!("human identity requires a human actor");
                    }
                    if author_actor.retired {
                        bail!("human author `{author}` is retired");
                    }
                    if author != actor {
                        if executing_actor.kind == mdboard_core::actor::ActorKind::Human {
                            bail!("a human actor may only commit as themselves");
                        }
                        let statement = auth.authorization.as_deref().unwrap_or("").trim();
                        if auth.authorised_by.as_deref() != Some(author.as_str())
                            || statement.is_empty()
                        {
                            bail!("human identity requires --authorised-by and --authorization");
                        }
                    }
                    let (name, email) = commit_identity(&author_actor);
                    if name.is_none() || email.is_none() {
                        bail!("configure git_name and git_email for human actor `{author}`");
                    }
                    (author, name, email)
                }
                CommitClass::Agent => {
                    if executing_actor.kind != mdboard_core::actor::ActorKind::Agent {
                        bail!("agent identity requires an agent executing actor");
                    }
                    if as_actor.is_some() {
                        bail!("--as is only valid with human identity");
                    }
                    let (name, email) = commit_identity(executing_actor);
                    (actor.clone(), name, email)
                }
            };

            let staged = if allow_no_iteration {
                mdboard_git::staged_paths(ctx.root)?
            } else {
                project_version::write_mdboard(ctx.root)?;
                let changed = mdboard_git::dirty_paths(ctx.root)?;
                validate_commit_paths(class, &changed, explicit_identity)?;
                mdboard_git::stage_all(ctx.root)?;
                mdboard_git::staged_paths(ctx.root)?
            };
            validate_commit_paths(class, &staged, explicit_identity)?;

            let (committer_name, committer_email) = if class == CommitClass::Mdboard {
                (
                    Some("mdboard".to_owned()),
                    Some("no-reply@mdboard.io".to_owned()),
                )
            } else {
                commit_identity(executing_actor)
            };
            let mut commit_message = message.trim().to_owned();
            if class == CommitClass::Mdboard {
                commit_message.push_str("\n\nGenerated-by: mdboard");
            } else if author != actor {
                let statement = auth
                    .authorization
                    .as_deref()
                    .unwrap_or("")
                    .trim()
                    .replace('\n', " ");
                commit_message.push_str(&format!(
                    "\n\nAuthorised-by: {author}\nAuthorization: {statement}\nPerformed-by: {actor}"
                ));
            }

            if !mdboard_git::commit_staged_with_identities(
                ctx.root,
                &commit_message,
                Some((author_name.as_deref(), author_email.as_deref())),
                Some((committer_name.as_deref(), committer_email.as_deref())),
            )? {
                println!("nothing to commit");
            } else {
                let commit = mdboard_git::head(ctx.root)?;
                println!("committed {commit}");
                if !allow_no_iteration
                    && class != CommitClass::Mdboard
                    && ctx.root.join("VERSION").is_file()
                    && ctx.root.join("Cargo.toml").is_file()
                {
                    match versioning::bump(ctx.root, versioning::Part::Patch) {
                        Ok(version) => {
                            let message = format!("chore: bump preview version to {version}");
                            mdboard_git::stage_all(ctx.root)?;
                            mdboard_git::commit_staged_with_identities(
                                ctx.root,
                                &message,
                                Some((Some("mdboard"), Some("no-reply@mdboard.io"))),
                                Some((Some("mdboard"), Some("no-reply@mdboard.io"))),
                            )?;
                            println!("version: {version}");
                        }
                        Err(error) => {
                            eprintln!("warning: version bump skipped: {error:#}");
                        }
                    }
                }
            }
        }
        Command::Work { id } => run_transition(&ctx, &id, Action::Work, None, None, None, None)?,
        Command::Done { id, ids, commit } => {
            let status = std::process::Command::new("git")
                .args([
                    "-C",
                    ctx.root.to_string_lossy().as_ref(),
                    "cat-file",
                    "-e",
                    &format!("{commit}^{{commit}}"),
                ])
                .status()?;
            if !status.success() {
                bail!("commit `{commit}` does not exist in this repository");
            }
            let commit = full_commit(ctx.root, &commit)?;
            let targets = transition_targets(id.as_deref(), ids.as_deref())?;
            run_transition_batch(
                &ctx,
                &targets,
                Action::Done,
                None,
                None,
                None,
                Some(&commit),
            )?
        }
        Command::Fail { id, reason } => {
            run_transition(&ctx, &id, Action::Fail, Some(&reason), None, None, None)?
        }
        Command::Recover { id, auth } => run_transition(
            &ctx,
            &id,
            Action::Recover,
            None,
            auth.authorised_by.as_deref(),
            auth.authorization.as_deref(),
            None,
        )?,
        Command::Task { command } => run_task_command(&ctx, command)?,
        Command::Vote { command } => match command {
            VoteCommand::Open { id, auth } => {
                let vote = mdboard_actions::process::open_vote(
                    &cli.root,
                    &require_actor(ctx.actor)?,
                    &id,
                    auth.authorised_by.as_deref(),
                    auth.authorization.as_deref(),
                )?;
                print_vote(&vote, cli.json)?;
            }
            VoteCommand::Record {
                id,
                email,
                choice,
                auth,
            } => {
                let vote = mdboard_actions::process::record_vote(
                    &cli.root,
                    &require_actor(ctx.actor)?,
                    &id,
                    &email,
                    choice.into(),
                    auth.authorised_by.as_deref(),
                    auth.authorization.as_deref(),
                )?;
                print_vote(&vote, cli.json)?;
            }
            VoteCommand::Veto { id, reason, auth } => {
                let vote = mdboard_actions::process::veto_vote(
                    &cli.root,
                    &require_actor(ctx.actor)?,
                    &id,
                    &reason,
                    auth.authorised_by.as_deref(),
                    auth.authorization.as_deref(),
                )?;
                print_vote(&vote, cli.json)?;
            }
            VoteCommand::Resolve {
                id,
                tie_break,
                auth,
            } => {
                let vote = mdboard_actions::process::resolve_vote(
                    &cli.root,
                    &require_actor(ctx.actor)?,
                    &id,
                    tie_break.map(Into::into),
                    auth.authorised_by.as_deref(),
                    auth.authorization.as_deref(),
                )?;
                print_vote(&vote, cli.json)?;
            }
            VoteCommand::Unresolved { id, reason, auth } => {
                let vote = mdboard_actions::process::close_vote_unresolved(
                    &cli.root,
                    &require_actor(ctx.actor)?,
                    &id,
                    &reason,
                    auth.authorised_by.as_deref(),
                    auth.authorization.as_deref(),
                )?;
                print_vote(&vote, cli.json)?;
            }
            VoteCommand::Show { id } => {
                let loaded = ProcessLoaded::load(ctx.root)?;
                let vote = loaded
                    .latest_vote_for(&id)
                    .ok_or_else(|| anyhow::anyhow!("no vote for {id}"))?;
                print_vote(vote, cli.json)?;
                if !cli.json {
                    let marker = format!("{}:", vote.id);
                    let event = loaded.events.iter().rev().find(|event| {
                        event.action == "vote"
                            && event
                                .reason
                                .as_deref()
                                .is_some_and(|reason| reason.starts_with(&marker))
                    });
                    if let Some(event) = event {
                        if let Some(by) = &event.authorised_by {
                            println!("authorised by: {by}");
                        }
                        if let Some(statement) = &event.authorization {
                            println!("authorisation: {statement}");
                        }
                    }
                }
            }
        },
        Command::Stakeholder { command } => match command {
            StakeholderCommand::List => {
                let loaded = ProcessLoaded::load(ctx.root)?;
                for member in &loaded.policy.stakeholders.members {
                    println!(
                        "{} <{}> · {} seats · until {}",
                        member.name, member.email, member.seats, member.seat_until
                    );
                }
            }
            StakeholderCommand::Add {
                name,
                email,
                organisation,
                seats,
                until,
                auth,
            } => {
                governance_authorization(ctx.root, ctx.actor, &auth)?;
                stakeholder_add(
                    ctx.root,
                    &name,
                    &email,
                    organisation.as_deref(),
                    seats,
                    &until,
                )?;
                println!("stakeholder {email} added");
            }
            StakeholderCommand::Remove { email, auth } => {
                governance_authorization(ctx.root, ctx.actor, &auth)?;
                stakeholder_remove(ctx.root, &email)?;
                println!("stakeholder {email} removed");
            }
            StakeholderCommand::Renew { email, until, auth } => {
                governance_authorization(ctx.root, ctx.actor, &auth)?;
                let loaded = edit_config(ctx.root, |table| {
                    let stakeholders = table
                        .get_mut("stakeholders")
                        .and_then(toml::Value::as_table_mut)
                        .ok_or_else(|| anyhow::anyhow!("missing [stakeholders]"))?;
                    let term_days = stakeholders
                        .get("seat_term_days")
                        .and_then(toml::Value::as_integer)
                        .unwrap_or(365);
                    let members = stakeholders
                        .get_mut("members")
                        .and_then(toml::Value::as_array_mut)
                        .ok_or_else(|| anyhow::anyhow!("missing stakeholders.members"))?;
                    let member = members
                        .iter_mut()
                        .find(|member| {
                            member
                                .get("email")
                                .and_then(toml::Value::as_str)
                                .is_some_and(|value| value.eq_ignore_ascii_case(&email))
                        })
                        .ok_or_else(|| anyhow::anyhow!("stakeholder `{email}` not found"))?;
                    let today = chrono::Utc::now().date_naive();
                    let until = match until {
                        Some(value) => value,
                        None => (today + chrono::Duration::days(term_days)).to_string(),
                    };
                    let parsed = chrono::NaiveDate::parse_from_str(&until, "%Y-%m-%d")
                        .with_context(|| format!("invalid date `{until}`; use YYYY-MM-DD"))?;
                    if parsed <= today {
                        bail!("new seat expiry must be in the future");
                    }
                    let member = member
                        .as_table_mut()
                        .ok_or_else(|| anyhow::anyhow!("stakeholder entry is not a table"))?;
                    member.insert("seat_until".to_owned(), toml::Value::String(until.clone()));
                    Ok(())
                })?;
                let member = loaded
                    .policy
                    .stakeholders
                    .members
                    .iter()
                    .find(|member| member.email.eq_ignore_ascii_case(&email))
                    .expect("renewed member exists");
                println!(
                    "renewed {} <{}> until {}",
                    member.name, member.email, member.seat_until
                );
            }
        },
        Command::Guardian { command } => match command {
            GuardianCommand::Show => {
                let loaded = ProcessLoaded::load(ctx.root)?;
                let guardian = &loaded.policy.guardian;
                println!(
                    "{} <{}> {}",
                    guardian.name, guardian.email, guardian.organisation
                );
                if let Some(fingerprint) = &guardian.ssh_fingerprint {
                    println!("ssh fingerprint: {fingerprint}");
                }
                match active_human_email(ctx.root, &guardian.email)? {
                    Some(actor) => println!("linked actor: {actor}"),
                    None => println!(
                        "warning: no active human actor matches this e-mail; run `mdboard guardian repair`"
                    ),
                }
            }
            GuardianCommand::Repair {
                email,
                reason,
                auth,
            } => {
                guardian_repair(ctx.root, ctx.actor, &email, &reason, &auth)?;
            }
            GuardianCommand::Transfer {
                name,
                email,
                organisation,
                ssh_key,
                ssh_fingerprint,
                auth,
            } => {
                governance_authorization(ctx.root, ctx.actor, &auth)?;
                if ssh_key.is_some() != ssh_fingerprint.is_some() {
                    bail!("--ssh-key and --ssh-fingerprint must be provided together");
                }
                let actors = Actors::load_optional(&actors_path(ctx.root)?)?;
                let target = actors.actors.values().find(|actor| {
                    !actor.retired
                        && actor.kind == mdboard_core::actor::ActorKind::Human
                        && actor
                            .email
                            .as_deref()
                            .is_some_and(|candidate| candidate.eq_ignore_ascii_case(&email))
                });
                if target.is_none() {
                    bail!(
                        "no active human actor has e-mail `{email}`; add the actor before transferring guardianship"
                    );
                }
                let validated = ssh_key
                    .as_deref()
                    .map(|key| validate_guardian_public_key(key, ssh_fingerprint.as_deref()))
                    .transpose()?;
                let loaded = edit_config(ctx.root, |table| {
                    let guardian = table
                        .get_mut("guardian")
                        .and_then(toml::Value::as_table_mut)
                        .ok_or_else(|| anyhow::anyhow!("missing [guardian]"))?;
                    guardian.insert("name".to_owned(), toml::Value::String(name.clone()));
                    guardian.insert("email".to_owned(), toml::Value::String(email.clone()));
                    guardian.insert(
                        "organisation".to_owned(),
                        toml::Value::String(organisation.clone().unwrap_or_default()),
                    );
                    set_optional(
                        guardian,
                        "ssh_key",
                        validated.as_ref().map(|(key, _)| key.as_str()),
                    );
                    set_optional(
                        guardian,
                        "ssh_fingerprint",
                        validated
                            .as_ref()
                            .map(|(_, fingerprint)| fingerprint.as_str()),
                    );
                    Ok(())
                })?;
                println!(
                    "guardian transferred to {} <{}>",
                    loaded.policy.guardian.name, loaded.policy.guardian.email
                );
            }
            GuardianCommand::CoList => {
                let loaded = ProcessLoaded::load(ctx.root)?;
                for co in &loaded.policy.guardian.co_guardians {
                    println!("{} <{}> {}", co.name, co.email, co.organisation);
                }
            }
            GuardianCommand::CoAdd {
                name,
                email,
                organisation,
                ssh_key,
                ssh_fingerprint,
                auth,
            } => {
                governance_authorization(ctx.root, ctx.actor, &auth)?;
                if ssh_key.is_some() != ssh_fingerprint.is_some() {
                    bail!("--ssh-key and --ssh-fingerprint must be provided together");
                }
                let validated = ssh_key
                    .as_deref()
                    .map(|key| validate_guardian_public_key(key, ssh_fingerprint.as_deref()))
                    .transpose()?;
                let loaded = edit_config(ctx.root, |table| {
                    let guardian = table
                        .get_mut("guardian")
                        .and_then(toml::Value::as_table_mut)
                        .ok_or_else(|| anyhow::anyhow!("missing [guardian]"))?;
                    let co_guardians = guardian
                        .entry("co_guardians".to_owned())
                        .or_insert_with(|| toml::Value::Array(Vec::new()))
                        .as_array_mut()
                        .ok_or_else(|| anyhow::anyhow!("guardian.co_guardians is not an array"))?;
                    if co_guardians.iter().any(|co| {
                        co.get("email")
                            .and_then(toml::Value::as_str)
                            .is_some_and(|value| value.eq_ignore_ascii_case(&email))
                    }) {
                        bail!("a co-guardian with `{email}` already exists");
                    }
                    let mut co = toml::map::Map::new();
                    co.insert("name".to_owned(), toml::Value::String(name.clone()));
                    co.insert("email".to_owned(), toml::Value::String(email.clone()));
                    co.insert(
                        "organisation".to_owned(),
                        toml::Value::String(organisation.clone().unwrap_or_default()),
                    );
                    set_optional(
                        &mut co,
                        "ssh_key",
                        validated.as_ref().map(|(key, _)| key.as_str()),
                    );
                    set_optional(
                        &mut co,
                        "ssh_fingerprint",
                        validated
                            .as_ref()
                            .map(|(_, fingerprint)| fingerprint.as_str()),
                    );
                    co_guardians.push(toml::Value::Table(co));
                    Ok(())
                })?;
                println!("added co-guardian {name} <{email}>");
                let _ = loaded;
            }
            GuardianCommand::CoRemove { email, auth } => {
                governance_authorization(ctx.root, ctx.actor, &auth)?;
                let loaded = edit_config(ctx.root, |table| {
                    let guardian = table
                        .get_mut("guardian")
                        .and_then(toml::Value::as_table_mut)
                        .ok_or_else(|| anyhow::anyhow!("missing [guardian]"))?;
                    let co_guardians = guardian
                        .get_mut("co_guardians")
                        .and_then(toml::Value::as_array_mut)
                        .ok_or_else(|| anyhow::anyhow!("guardian.co_guardians is not an array"))?;
                    let before = co_guardians.len();
                    co_guardians.retain(|co| {
                        !co.get("email")
                            .and_then(toml::Value::as_str)
                            .is_some_and(|value| value.eq_ignore_ascii_case(&email))
                    });
                    if co_guardians.len() == before {
                        bail!("co-guardian `{email}` not found");
                    }
                    Ok(())
                })?;
                println!("removed co-guardian {email}");
                let _ = loaded;
            }
            GuardianCommand::SshAdd { email, key, auth } => {
                governance_authorization(ctx.root, ctx.actor, &auth)?;
                let public_key = std::fs::read_to_string(&key)
                    .with_context(|| format!("cannot read {}", key.display()))?;
                let (public_key, fingerprint) = validate_guardian_public_key(&public_key, None)?;
                edit_config(ctx.root, |table| {
                    let guardian = table
                        .get_mut("guardian")
                        .and_then(toml::Value::as_table_mut)
                        .ok_or_else(|| anyhow::anyhow!("missing [guardian]"))?;
                    if guardian
                        .get("email")
                        .and_then(toml::Value::as_str)
                        .is_some_and(|value| value.eq_ignore_ascii_case(&email))
                    {
                        guardian.insert(
                            "ssh_key".to_owned(),
                            toml::Value::String(public_key.clone()),
                        );
                        guardian.insert(
                            "ssh_fingerprint".to_owned(),
                            toml::Value::String(fingerprint.clone()),
                        );
                        return Ok(());
                    }
                    let co_guardians = guardian
                        .get_mut("co_guardians")
                        .and_then(toml::Value::as_array_mut)
                        .ok_or_else(|| anyhow::anyhow!("guardian.co_guardians is not an array"))?;
                    let co = co_guardians
                        .iter_mut()
                        .find(|co| {
                            co.get("email")
                                .and_then(toml::Value::as_str)
                                .is_some_and(|value| value.eq_ignore_ascii_case(&email))
                        })
                        .and_then(toml::Value::as_table_mut)
                        .ok_or_else(|| {
                            anyhow::anyhow!("guardian/co-guardian `{email}` not found")
                        })?;
                    co.insert(
                        "ssh_key".to_owned(),
                        toml::Value::String(public_key.clone()),
                    );
                    co.insert(
                        "ssh_fingerprint".to_owned(),
                        toml::Value::String(fingerprint.clone()),
                    );
                    Ok(())
                })?;
                println!("SSH key set for {email}: {fingerprint}");
            }
            GuardianCommand::SshRemove { email, auth } => {
                governance_authorization(ctx.root, ctx.actor, &auth)?;
                edit_config(ctx.root, |table| {
                    let guardian = table
                        .get_mut("guardian")
                        .and_then(toml::Value::as_table_mut)
                        .ok_or_else(|| anyhow::anyhow!("missing [guardian]"))?;
                    if guardian
                        .get("email")
                        .and_then(toml::Value::as_str)
                        .is_some_and(|value| value.eq_ignore_ascii_case(&email))
                    {
                        guardian.remove("ssh_key");
                        guardian.remove("ssh_fingerprint");
                        return Ok(());
                    }
                    let co_guardians = guardian
                        .get_mut("co_guardians")
                        .and_then(toml::Value::as_array_mut)
                        .ok_or_else(|| anyhow::anyhow!("guardian.co_guardians is not an array"))?;
                    let co = co_guardians
                        .iter_mut()
                        .find(|co| {
                            co.get("email")
                                .and_then(toml::Value::as_str)
                                .is_some_and(|value| value.eq_ignore_ascii_case(&email))
                        })
                        .and_then(toml::Value::as_table_mut)
                        .ok_or_else(|| {
                            anyhow::anyhow!("guardian/co-guardian `{email}` not found")
                        })?;
                    co.remove("ssh_key");
                    co.remove("ssh_fingerprint");
                    Ok(())
                })?;
                println!("SSH key removed for {email}");
            }
            GuardianCommand::SshShow => {
                let loaded = ProcessLoaded::load(ctx.root)?;
                let guardian = &loaded.policy.guardian;
                println!(
                    "{} <{}> {}",
                    guardian.name,
                    guardian.email,
                    guardian.ssh_fingerprint.as_deref().unwrap_or("no SSH key")
                );
                for co in &guardian.co_guardians {
                    println!(
                        "{} <{}> {}",
                        co.name,
                        co.email,
                        co.ssh_fingerprint.as_deref().unwrap_or("no SSH key")
                    );
                }
            }
            GuardianCommand::SshChallenge { card } => {
                let nonce = mdboard_actions::process::ssh_challenge(
                    &cli.root,
                    &require_actor(ctx.actor)?,
                    &card,
                )?;
                println!("{nonce}");
                eprintln!(
                    "Sign the nonce file with: ssh-keygen -Y sign -f ~/.ssh/id_ed25519 -n mdboard <file>"
                );
            }
            GuardianCommand::SshVerify {
                card,
                nonce,
                signature,
                email,
            } => {
                mdboard_actions::process::verify_ssh_signature(
                    &cli.root,
                    &require_actor(ctx.actor)?,
                    &card,
                    &nonce,
                    &signature,
                    &email,
                )?;
                println!("SSH signature verified for {card} by {email}");
            }
        },
        Command::Order { command } => match command {
            OrderCommand::List => {
                let loaded = ProcessLoaded::load(ctx.root)?;
                for order in &loaded.orders {
                    println!("{} — {:?} — {}", order.id, order.status, order.title);
                }
            }
            OrderCommand::Show { id } => {
                let loaded = ProcessLoaded::load(ctx.root)?;
                let order = loaded
                    .orders
                    .iter()
                    .find(|order| order.id == id)
                    .ok_or_else(|| anyhow::anyhow!("order `{id}` not found"))?;
                print_order(order, cli.json)?;
            }
            OrderCommand::Propose {
                title,
                instruction,
                rationale,
                consequences,
                project,
                kinds,
                states,
                cards,
                from,
                until,
                auth,
            } => {
                let scope = build_order_scope(project, &kinds, &states, &cards, from, until)?;
                let order = mdboard_actions::process::propose_order(
                    &cli.root,
                    &require_actor(ctx.actor)?,
                    &title,
                    &instruction,
                    scope,
                    &rationale,
                    &consequences,
                    auth.authorised_by.as_deref(),
                    auth.authorization.as_deref(),
                )?;
                print_order(&order, cli.json)?;
            }
            OrderCommand::Add { id, auth } => {
                let order = mdboard_actions::process::add_order(
                    &cli.root,
                    &require_actor(ctx.actor)?,
                    &id,
                    auth.authorised_by.as_deref(),
                    auth.authorization.as_deref(),
                )?;
                print_order(&order, cli.json)?;
            }
            OrderCommand::Amend {
                id,
                instruction,
                reason,
                auth,
            } => {
                let order = mdboard_actions::process::amend_order(
                    &cli.root,
                    &require_actor(ctx.actor)?,
                    &id,
                    &instruction,
                    &reason,
                    auth.authorised_by.as_deref(),
                    auth.authorization.as_deref(),
                )?;
                print_order(&order, cli.json)?;
            }
            OrderCommand::Retire { id, reason, auth } => {
                let order = mdboard_actions::process::retire_order(
                    &cli.root,
                    &require_actor(ctx.actor)?,
                    &id,
                    &reason,
                    auth.authorised_by.as_deref(),
                    auth.authorization.as_deref(),
                )?;
                print_order(&order, cli.json)?;
            }
        },
        Command::Mirror {
            profile,
            to,
            branch,
            dry_run,
            push,
            force,
            confirm_first_push,
            snapshot,
            allow_existing,
            tag,
            authorised_by,
            authorization,
        } => mirror::run(
            ctx.root,
            &mirror::MirrorOptions {
                profile,
                to,
                branch,
                dry_run,
                push,
                force,
                confirm_first_push,
                snapshot,
                allow_existing,
                tag,
                authorised_by,
                authorization,
            },
        )?,
        Command::ReviewAggregate {
            reviewer,
            authored_by,
            verdict,
            findings,
            force_owner_review,
            reason,
            dry_run,
        } => {
            if let Ok(branch) = mdboard_git::current_branch(ctx.root)
                && branch.starts_with("sandbox/")
            {
                bail!("reviews are refused in a sandbox; return to upstream first");
            }
            let actor = require_actor(ctx.actor)?;
            let loaded = mdboard_driver::process::ProcessLoaded::load(&cli.root)?;
            let batches = loaded
                .cards
                .iter()
                .filter(|card| {
                    card.kind.is_batch_like()
                        && card.state == mdboard_core::process::State::Handover
                })
                .map(|card| card.id.clone())
                .collect::<Vec<_>>();
            if batches.is_empty() {
                bail!("no batches in handover");
            }
            println!("aggregate review: {} batch(es)", batches.len());
            for batch in &batches {
                println!("  {batch}");
            }
            if dry_run {
                return Ok(0);
            }
            let findings = parse_findings(&findings)?;
            let mut session = mdboard_actions::process::Session::load(ctx.root, &actor)?;
            for batch in &batches {
                let round = session.loaded.current_review_round(batch);
                mdboard_actions::process::review_in(
                    &mut session,
                    batch,
                    &reviewer,
                    &authored_by,
                    verdict,
                    &findings,
                    round,
                    force_owner_review,
                    reason.as_deref(),
                )?;
            }
            println!("aggregate review recorded for {} batch(es)", batches.len());
        }
        Command::Review {
            batch,
            reviewer,
            authored_by,
            verdict,
            findings,
            round,
            force_owner_review,
            reason,
        } => {
            if let Ok(branch) = mdboard_git::current_branch(ctx.root)
                && branch.starts_with("sandbox/")
            {
                bail!("reviews are refused in a sandbox; return to upstream first");
            }
            let actor = require_actor(ctx.actor)?;
            let findings = parse_findings(&findings)?;
            let mut session = mdboard_actions::process::Session::load(ctx.root, &actor)?;
            let round = match round {
                Some(round) => round,
                None => session.loaded.current_review_round(&batch),
            };
            let review = mdboard_actions::process::review_in(
                &mut session,
                &batch,
                &reviewer,
                &authored_by,
                verdict,
                &findings,
                round,
                force_owner_review,
                reason.as_deref(),
            )?;
            if cli.json {
                println!("{}", serde_json::to_string_pretty(&review)?);
            } else {
                println!(
                    "review {} recorded for {}: {:?}",
                    review.id, review.batch, review.verdict
                );
            }
            refresh_views_from(&ctx, &session.loaded)?;
        }
        Command::RequestChanges { id, reason, auth } => run_transition(
            &ctx,
            &id,
            Action::RequestChanges,
            Some(&reason),
            auth.authorised_by.as_deref(),
            auth.authorization.as_deref(),
            None,
        )?,
        Command::Complete { id, auth } => run_transition(
            &ctx,
            &id,
            Action::Complete,
            None,
            auth.authorised_by.as_deref(),
            auth.authorization.as_deref(),
            None,
        )?,
        Command::Block { id, reason, auth } => run_transition(
            &ctx,
            &id,
            Action::Block,
            Some(&reason),
            auth.authorised_by.as_deref(),
            auth.authorization.as_deref(),
            None,
        )?,
        Command::Unblock { id, auth } => run_transition(
            &ctx,
            &id,
            Action::Unblock,
            None,
            auth.authorised_by.as_deref(),
            auth.authorization.as_deref(),
            None,
        )?,
        Command::Cancel { id, reason, auth } => run_transition(
            &ctx,
            &id,
            Action::Cancel,
            Some(&reason),
            auth.authorised_by.as_deref(),
            auth.authorization.as_deref(),
            None,
        )?,
        Command::Upstream { command } => run_upstream_command(&ctx, command)?,
        Command::Meeting { command } => run_meeting_command(&ctx, command)?,
        Command::Plugin { command } => run_plugin_command(&ctx, command)?,
        Command::Stats => {
            let loaded = ProcessLoaded::load(&cli.root)?;
            print_process_context(&loaded, cli.json, false)?;
        }
        Command::Whoami => {
            let loaded = ProcessLoaded::load(&cli.root)?;
            let actors = Actors::load_optional(&loaded.process_root().join("actors.toml"))?;
            if actors.actors.is_empty() {
                println!(
                    "no actors configured (add {}/actors.toml)",
                    loaded.paths.root
                );
            } else if cli.json {
                println!("{}", serde_json::to_string_pretty(&actors)?);
            } else {
                for (id, actor) in &actors.actors {
                    println!(
                        "{id}: {:?} — {} [{}]",
                        actor.kind,
                        actor.display_name,
                        actor.role_names().join(", ")
                    );
                }
            }
        }
    }
    Ok(0)
}

#[allow(clippy::too_many_arguments)]
fn apply_pending_update_plan(root: &Path) -> Result<Option<String>> {
    let directory = board_dir(root).join("updates");
    let Ok(entries) = std::fs::read_dir(&directory) else {
        return Ok(None);
    };
    let mut plans = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "toml"))
        .collect::<Vec<_>>();
    plans.sort();
    let mut pending: Vec<(std::path::PathBuf, toml::Value)> = Vec::new();
    for path in plans {
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        let Ok(value) = toml::from_str::<toml::Value>(&text) else {
            continue;
        };
        if value.get("status").and_then(toml::Value::as_str) == Some("pending") {
            pending.push((path, value));
        }
    }
    let Some((path, mut plan)) = pending.pop() else {
        return Ok(None);
    };
    let Some(target) = plan
        .get("to")
        .and_then(toml::Value::as_str)
        .map(str::to_owned)
    else {
        return Ok(None);
    };
    edit_config(root, |table| {
        table.insert("mdboard".to_owned(), toml::Value::String(target.clone()));
        Ok(())
    })?;
    project_version::write_mdboard(root)?;
    if let Some(table) = plan.as_table_mut() {
        table.insert(
            "status".to_owned(),
            toml::Value::String("applied".to_owned()),
        );
        table.insert(
            "applied_at".to_owned(),
            toml::Value::String(mdboard_driver::process::now()),
        );
        table.insert(
            "applied_by".to_owned(),
            toml::Value::String(generated_version::VERSION.to_owned()),
        );
    }
    std::fs::write(&path, toml::to_string_pretty(&plan)?)?;
    for (other, mut value) in pending {
        if let Some(table) = value.as_table_mut() {
            table.insert(
                "status".to_owned(),
                toml::Value::String("superseded".to_owned()),
            );
        }
        std::fs::write(&other, toml::to_string_pretty(&value)?)?;
    }
    Ok(Some(target))
}

fn update_check(root: &Path) -> Result<()> {
    use mdboard_core::version::Version;
    let version_path = root.join("VERSION");
    let project = std::fs::read_to_string(&version_path).with_context(|| {
        format!(
            "cannot read VERSION at {}; create it with a version such as 0.1.0",
            version_path.display()
        )
    })?;
    let project = project
        .trim()
        .parse::<Version>()
        .map_err(anyhow::Error::msg)?;
    let installed = env!("CARGO_PKG_VERSION")
        .parse::<Version>()
        .map_err(anyhow::Error::msg)?;
    let tag = std::fs::read_to_string(root.join("TAG")).unwrap_or_default();
    let tag = tag.trim();
    let stable = std::process::Command::new("git")
        .current_dir(root)
        .args(["show", "origin/stable:VERSION"])
        .output()
        .ok()
        .filter(|out| out.status.success())
        .map(|out| {
            String::from_utf8_lossy(&out.stdout)
                .trim()
                .parse::<Version>()
                .map_err(anyhow::Error::msg)
        })
        .transpose()?;
    let pin = project_version::declared_pin(root);
    println!("installed: {installed}");
    println!("product:   {project} (VERSION)");
    let project_mdboard = pin.unwrap_or(project);
    println!("project:   {project_mdboard}");
    println!(
        "stable:    {}",
        stable
            .clone()
            .map_or("unknown".to_owned(), |value| value.to_string())
    );
    println!("tag:       {tag}");
    let Some(stable) = stable else {
        println!("no stable release configured; project uses the installed preview build");
        return Ok(());
    };
    if installed == stable && project_mdboard == stable {
        println!("up to date");
    } else if stable > installed {
        println!("update available from stable; owner approval required");
    } else if installed > stable {
        println!("stable is behind the installed build; do not downgrade");
        if (tag == "dev" || tag == "preview") && project_mdboard < installed {
            println!("preview build may migrate the project; ask the owner");
        } else if project_mdboard == installed {
            println!("project matches the installed preview build");
        } else if project_mdboard > stable {
            println!("inconsistent state: flag it");
        }
    } else {
        println!("no action");
    }
    Ok(())
}

/// Encode a TOML table key: a bare key when it is safe, otherwise a quoted key.
fn toml_key(value: &str) -> String {
    if !value.is_empty()
        && value.chars().all(|character| {
            character.is_ascii_alphanumeric() || character == '_' || character == '-'
        })
    {
        value.to_owned()
    } else {
        toml_string(value)
    }
}

/// Encode a value as a TOML basic string, escaping control characters.
///
/// `{:?}` is Rust debug syntax (`\u{1}`), which is not valid TOML; the template
/// must use TOML escapes (`\u0001`).
fn toml_string(value: &str) -> String {
    let mut output = String::with_capacity(value.len() + 2);
    output.push('"');
    for character in value.chars() {
        match character {
            '"' => output.push_str("\\\""),
            '\\' => output.push_str("\\\\"),
            '\n' => output.push_str("\\n"),
            '\r' => output.push_str("\\r"),
            '\t' => output.push_str("\\t"),
            '\u{08}' => output.push_str("\\b"),
            '\u{0c}' => output.push_str("\\f"),
            character if (character as u32) < 0x20 || character as u32 == 0x7f => {
                output.push_str(&format!("\\u{:04X}", character as u32));
            }
            character => output.push(character),
        }
    }
    output.push('"');
    output
}

#[allow(clippy::too_many_arguments)]
fn init(
    dir: &Path,
    force: bool,
    upstream: Option<&str>,
    nightly: Option<&str>,
    stable: Option<&str>,
    branch_base: Option<&str>,
    subscription: Option<&str>,
    eur_per_million_tokens: Option<f64>,
    roadmap_limit: u32,
    init_git: bool,
    owner_name: Option<String>,
    owner_email: Option<String>,
    mut agent_git_name: Option<String>,
    mut agent_git_email: Option<String>,
    no_prompt: bool,
    ssh_key: Option<&Path>,
) -> Result<()> {
    let interactive = std::io::stdin().is_terminal() && !no_prompt;
    let mut four_eyes = true;
    let mut reviewer_actors = String::new();
    if interactive {
        eprint!("Review mode [team/solo] [team]: ");
        use std::io::Write;
        std::io::stderr().flush()?;
        let mut mode = String::new();
        std::io::stdin().read_line(&mut mode)?;
        if mode.trim().eq_ignore_ascii_case("solo") {
            four_eyes = false;
        }
        loop {
            eprint!("Add a human reviewer? [y/N]: ");
            std::io::stderr().flush()?;
            let mut add = String::new();
            std::io::stdin().read_line(&mut add)?;
            if !add.trim().eq_ignore_ascii_case("y") {
                break;
            }
            eprint!("Reviewer actor id: ");
            std::io::stderr().flush()?;
            let mut id = String::new();
            std::io::stdin().read_line(&mut id)?;
            eprint!("Reviewer display name: ");
            std::io::stderr().flush()?;
            let mut name = String::new();
            std::io::stdin().read_line(&mut name)?;
            eprint!("Reviewer e-mail: ");
            std::io::stderr().flush()?;
            let mut email = String::new();
            std::io::stdin().read_line(&mut email)?;
            eprint!("Reviewer organisation: ");
            std::io::stderr().flush()?;
            let mut org = String::new();
            std::io::stdin().read_line(&mut org)?;
            if id.trim().is_empty() || name.trim().is_empty() || email.trim().is_empty() {
                bail!("reviewer id, display name and e-mail must not be empty");
            }
            reviewer_actors.push_str(&format!(
                "[actors.{}]\nkind = \"human\"\ndisplay_name = {}\nrole = \"reviewer\"\nemail = {}\norganisation = {}\n\n",
                toml_key(id.trim()),
                toml_string(name.trim()),
                toml_string(email.trim()),
                toml_string(org.trim())
            ));
        }
    }
    let mut owner_name = owner_name.unwrap_or_else(|| "Owner".to_owned());
    let mut owner_email = owner_email.unwrap_or_else(|| "owner@example.com".to_owned());
    if interactive {
        eprint!("Owner/guardian name [{owner_name}]: ");
        use std::io::Write;
        std::io::stderr().flush()?;
        let mut input = String::new();
        std::io::stdin().read_line(&mut input)?;
        let value = input.trim();
        if !value.is_empty() {
            owner_name = value.to_owned();
        }
        eprint!("Owner/guardian e-mail [{owner_email}]: ");
        std::io::stderr().flush()?;
        input.clear();
        std::io::stdin().read_line(&mut input)?;
        let value = input.trim();
        if !value.is_empty() {
            owner_email = value.to_owned();
        }
    }
    if owner_name.trim().is_empty() || owner_email.trim().is_empty() {
        bail!("owner name and e-mail must not be empty");
    }
    if mdboard_core::process::canonical_email(&owner_email).is_none() {
        bail!("owner e-mail `{owner_email}` is not a valid address");
    }

    if agent_git_name.is_none() || agent_git_email.is_none() {
        let interactive = std::io::stdin().is_terminal() && !no_prompt;
        eprintln!(
            "agent commits default to `{} <{}>`",
            agent_git_name.as_deref().unwrap_or("agent"),
            agent_git_email
                .as_deref()
                .unwrap_or("no-replay@example.com")
        );
        if interactive {
            if agent_git_name.is_none() {
                eprint!("agent git name (blank = default): ");
                let mut input = String::new();
                std::io::stdin().read_line(&mut input)?;
                agent_git_name = Some(input.trim().to_owned()).filter(|value| !value.is_empty());
            }
            if agent_git_email.is_none() {
                eprint!("agent git e-mail (blank = default): ");
                let mut input = String::new();
                std::io::stdin().read_line(&mut input)?;
                agent_git_email = Some(input.trim().to_owned()).filter(|value| !value.is_empty());
            }
        }
    }
    if roadmap_limit == 0 {
        bail!("--roadmap-limit must be greater than zero");
    }
    std::fs::create_dir_all(dir)?;
    let config_path = dir.join("mdboard.toml");
    if config_path.exists() && !force {
        bail!(
            "{} already exists; pass --force to overwrite the configuration",
            config_path.display()
        );
    }
    ensure_git_repository(dir, init_git)?;
    let (upstream, nightly, stable) =
        resolve_lifecycle_branches(dir, upstream, nightly, stable, branch_base, no_prompt)?;
    let (subscription, eur_per_million_tokens) =
        select_cost_model(subscription, eur_per_million_tokens, no_prompt)?;
    for path in [
        ".mdboard/cards",
        ".mdboard/events",
        ".mdboard/meetings",
        ".mdboard/reviews",
        ".mdboard/reports",
    ] {
        std::fs::create_dir_all(dir.join(path))?;
    }
    validate_upstream_branch(&upstream)?;
    let (guardian_ssh_key, guardian_ssh_fingerprint) = match ssh_key {
        Some(path) => {
            let public_key = std::fs::read_to_string(path)
                .with_context(|| format!("cannot read {}", path.display()))?
                .trim()
                .to_owned();
            if public_key.contains("PRIVATE KEY") || public_key.starts_with("-----BEGIN") {
                bail!("--ssh-key must be a public key, not a private key");
            }
            let output = std::process::Command::new("ssh-keygen")
                .args(["-lf"])
                .arg(path)
                .output()
                .context("cannot run ssh-keygen")?;
            if !output.status.success() {
                bail!(
                    "invalid SSH public key: {}",
                    String::from_utf8_lossy(&output.stderr).trim()
                );
            }
            let fingerprint = String::from_utf8_lossy(&output.stdout)
                .split_whitespace()
                .nth(1)
                .ok_or_else(|| anyhow::anyhow!("cannot read SSH fingerprint"))?
                .to_owned();
            (Some(public_key), Some(fingerprint))
        }
        None => (None, None),
    };
    let guardian_ssh = match (guardian_ssh_key, guardian_ssh_fingerprint) {
        (Some(key), Some(fingerprint)) => {
            format!(
                "ssh_key = {}\nssh_fingerprint = {}\n",
                toml_string(&key),
                toml_string(&fingerprint)
            )
        }
        _ => String::new(),
    };
    let version_toml = toml_string(generated_version::VERSION);
    let owner_name_toml = toml_string(&owner_name);
    let owner_email_toml = toml_string(&owner_email);
    let stable_toml = toml_string(&stable);
    let nightly_toml = toml_string(&nightly);
    let upstream_toml = toml_string(&upstream);
    let subscription_toml = toml_string(&subscription);
    let config = format!(
        "mdboard = {version_toml}\nschema = 3\n\n\
         [board]\nroot = \".mdboard\"\ncards = \"cards\"\nevents = \"events\"\n\
         meetings = \"meetings\"\nreviews = \"reviews\"\nreports = \"reports\"\nvotes = \"votes\"\norders = \"orders\"\n\
         attachments = \"attachments\"\n\
         upstream = \"upstream.md\"\nroadmap_override = \"roadmap-override.md\"\n\n\
         [stakeholders]\nmax_seats = 5\nquorum_seats = 3\nseat_term_days = 365\nseat_warning_days = 90\n\n\
         [guardian]\nname = {owner_name_toml}\nemail = {owner_email_toml}\norganisation = \"\"\n{guardian_ssh}\n\
         [git]\nremote = \"origin\"\nstable = {stable_toml}\nnightly = {nightly_toml}\nupstream = {upstream_toml}\n\n\
         [review]\nfour_eyes = {four_eyes}\n\n         [limits]\nroadmap = {roadmap_limit}\n\n\
         [refinement]\nminimum_questions = 50\n\n\
         [approval]\nmode = \"chat\"\n\n\
         [meetings]\nconsortium = \"weekly\"\nrelease = \"biweekly\"\n\n\
         [costs]\nsubscription = {subscription_toml}\neur_per_million_tokens = {eur_per_million_tokens}\n",
    );
    std::fs::write(&config_path, config)?;
    project_version::write_mdboard(dir)?;
    let version_path = dir.join("VERSION");
    if !version_path.exists() {
        std::fs::write(&version_path, format!("{}\n", generated_version::VERSION))?;
    }
    let tag_path = dir.join("TAG");
    if !tag_path.exists() {
        std::fs::write(&tag_path, "preview\n")?;
    }
    let actors_file = dir.join(".mdboard/actors.toml");
    if !actors_file.exists() {
        std::fs::write(
            &actors_file,
            format!(
                "[actors.owner]\nkind = \"human\"\ndisplay_name = {owner_name_toml}\nrole = \"maintainer\"\nemail = {owner_email_toml}\n\n\
             [actors.agent]\nkind = \"agent\"\ndisplay_name = \"Coding agent\"\ngit_emails = [{}]\ngit_names = [{}]\n\n{reviewer_actors}",
                toml_string(
                    agent_git_email
                        .as_deref()
                        .unwrap_or("no-replay@example.com")
                ),
                toml_string(agent_git_name.as_deref().unwrap_or("agent")),
                reviewer_actors = reviewer_actors
            ),
        )?;
    } else {
        println!(
            "mdboard init: preserving existing {}",
            actors_file.display()
        );
    }
    let ignore_path = dir.join(".mdboardignore");
    if !ignore_path.exists() {
        std::fs::write(
            &ignore_path,
            "# Paths never copied to a public mirror.\n.mdboard/\n.mdboardignore\n.env\n.env.*\n*.pem\n*.key\n*.p12\n.DS_Store\n.idea/\n.vscode/\n",
        )?;
    }
    let sample_path = dir.join(".mdboard/cards/0001.md");
    if !sample_path.exists() {
        let mut sample = ProcessCard::new_idea(
            "#0001",
            "First idea",
            "owner",
            mdboard_driver::process::now(),
        );
        sample.body =
            "## Intent\n\nDescribe the change you want the agent to shape and build.\n".to_owned();
        sample.validate()?;
        std::fs::write(&sample_path, sample.to_markdown()?)?;
    }
    let loaded = ProcessLoaded::load(dir)
        .map_err(|error| anyhow::anyhow!("the scaffolded board did not load: {error}"))?;
    {
        for (path, content) in process_views(&loaded) {
            std::fs::write(&path, content)?;
        }
    }
    let agent_note = ensure_agent_guidance(dir)?;
    println!("mdboard init: wrote {}", config_path.display());
    println!("mdboard init: upstream branch {upstream}");
    println!("mdboard init: nightly branch {nightly}");
    println!("mdboard init: stable branch {stable}");
    println!(
        "mdboard init: cost model {subscription} at €{eur_per_million_tokens:.2} / 1M blended tokens"
    );
    if agent_note {
        println!("mdboard init: wrote AGENTS.md");
    }
    Ok(())
}

const AGENT_GUIDANCE_BEGIN: &str = "<!-- mdboard:agent-guidance:begin -->";
const AGENT_GUIDANCE_END: &str = "<!-- mdboard:agent-guidance:end -->";

const AGENT_GUIDANCE: &str = r#"<!-- mdboard:agent-guidance:begin -->
## This project is managed with mdBoard

This repository uses **mdBoard** for human intent, agent execution, review and Git-backed
decisions. `mdboard` must be installed and on `PATH`. If it is not, stop and ask the human owner
to install it; do not manage the board by editing its files by hand.

You are the **agent**. Humans own intent and decisions; you operate mdBoard and implement the
work. The humans talk to you; mdBoard coordinates both of you.

Begin every session with:

```sh
mdboard runbook
mdboard context
```

The runbook is normative: it defines your authority, the state machines, review, meetings and
branch rules. `context` is the current board. `actions <card>` tells you what is legal before you
act.

Rules:

1. Work only on the open `upstream` iteration. Do not create feature branches or worktrees.
   One agent writer holds the upstream lease.
2. Use named mdBoard actions. Never edit cards, events, reports or generated views by hand.
3. Act autonomously only where the runbook allows it: refine content in `refine`, estimate, break
   down, work tasks and hand over a batch. Create a spark only on explicit human instruction.
4. For every human-gated action, restate the effect, get an explicit human decision, and record
   the authoriser and the statement. Human gates include accepting/rejecting an idea, re-estimating
   a batch, putting it on the roadmap, starting implementation, accepting a batch review, merging
   and releasing. Record only what the human actually said; never invent consent.
5. Never merge `upstream -> nightly` or `nightly -> stable`; never release. The owner executes those
   operations. Never self-approve or accept your own work.
6. Review is per batch at `handover`, not per task. A reviewer must differ from the intent owner.
   Changes return the batch to `doing` and create rework tasks.
7. Respect one active batch in `breakdown`/`doing` and one task `working`. Finish, block or cancel
   before starting another.
8. Surface pending meeting gates in every brief. Never silently drop a meeting.
9. Refuse illegal requests and offer the legal alternative. Never delete a card, bypass a review or
   edit a generated view.
9a. Publication privacy: new cards default to public. When creating commercial, legal or partner
   cards, state that they can be private and how to mark them private. Never publish private card
   details, reports or attachments. Public issues/PRs may reference public cards only. Until the
   privacy/changelog cards are implemented, ask the owner before publishing.
10. After every state change, run `mdboard brief` and tell the human what changed, what needs them
    and what happens next.
11. Commit at task and batch boundaries with `mdboard commit -m "…"`; leave the working tree clean
    before the owner merges or releases.

Generated views are `BOARD.md` and `ROADMAP.md`; never hand-edit them.

Useful commands:

```sh
mdboard runbook
mdboard context
mdboard actions '#0007'
mdboard brief
mdboard history '#0007'
mdboard commit -m "message"
mdboard upstream status
```

Documentation: https://mdboard.io/guide/
Runbook guide: https://mdboard.io/guide/runbook
Repository: https://github.com/mdboard-io/mdboard
<!-- mdboard:agent-guidance:end -->"#;

fn ensure_git_repository(dir: &Path, init_git: bool) -> Result<()> {
    if std::process::Command::new("git")
        .arg("--version")
        .output()
        .is_err()
    {
        bail!("git is required by mdboard but is not available on PATH");
    }
    let inside = std::process::Command::new("git")
        .args(["rev-parse", "--is-inside-work-tree"])
        .current_dir(dir)
        .output()
        .ok()
        .is_some_and(|output| output.status.success());
    if inside {
        return Ok(());
    }
    let initialize = init_git || {
        if !std::io::stdin().is_terminal() {
            bail!(
                "{} is not a Git repository; run `git init` or pass --init-git",
                dir.display()
            );
        }
        eprint!(
            "Initialize an empty Git repository in {}? [y/N]: ",
            dir.display()
        );
        use std::io::Write;
        std::io::stderr().flush()?;
        let mut answer = String::new();
        std::io::stdin().read_line(&mut answer)?;
        matches!(answer.trim().to_ascii_lowercase().as_str(), "y" | "yes")
    };
    if !initialize {
        bail!("mdboard requires a Git repository; initialization aborted");
    }
    let status = std::process::Command::new("git")
        .args(["init", "-b", "main"])
        .current_dir(dir)
        .status()
        .context("cannot run git init")?;
    if !status.success() {
        let fallback = std::process::Command::new("git")
            .arg("init")
            .current_dir(dir)
            .status()
            .context("cannot run git init")?;
        if !fallback.success() {
            bail!("git init failed");
        }
    }
    Ok(())
}

fn create_lifecycle_branch(
    dir: &Path,
    name: &str,
    from: &str,
    has_head: bool,
    branches: &mut Vec<String>,
) -> Result<()> {
    if !has_head || branches.iter().any(|branch| branch == name) {
        return Ok(());
    }
    let status = std::process::Command::new("git")
        .args(["switch", "-C", name, from])
        .current_dir(dir)
        .status()
        .context("cannot create lifecycle branch")?;
    if !status.success() {
        bail!("cannot create branch `{name}` from `{from}`");
    }
    branches.push(name.to_owned());
    Ok(())
}

fn resolve_lifecycle_branches(
    dir: &Path,
    upstream: Option<&str>,
    nightly: Option<&str>,
    stable: Option<&str>,
    branch_base: Option<&str>,
    no_prompt: bool,
) -> Result<(String, String, String)> {
    let mut branches = mdboard_git::branches(dir).unwrap_or_default();
    let current = mdboard_git::current_branch(dir).ok();
    let has_head = mdboard_git::head(dir).is_ok();
    let base = branch_base
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
        .or_else(|| current.clone())
        .unwrap_or_else(|| "HEAD".to_owned());
    let interactive = std::io::stdin().is_terminal() && !no_prompt;

    let upstream_name = select_upstream(dir, upstream, no_prompt)?;
    validate_upstream_branch(&upstream_name)?;

    if !branches.iter().any(|branch| branch == &upstream_name) {
        if !has_head {
            let status = std::process::Command::new("git")
                .args(["switch", "--orphan", &upstream_name])
                .current_dir(dir)
                .status()
                .context("cannot create upstream branch")?;
            if !status.success() {
                bail!("cannot create upstream branch `{upstream_name}`");
            }
            branches.push(upstream_name.clone());
        } else {
            create_lifecycle_branch(dir, &upstream_name, &base, has_head, &mut branches)?;
            println!("mdboard init: created {upstream_name} from {base}");
        }
    }

    let resolve = |label: &str, explicit: Option<&str>, default: &str| -> String {
        if let Some(value) = explicit {
            return value.trim().to_owned();
        }
        if !interactive {
            return default.to_owned();
        }
        eprint!("{label} branch [{default}]: ");
        use std::io::Write;
        let _ = std::io::stderr().flush();
        let mut input = String::new();
        let _ = std::io::stdin().read_line(&mut input);
        let value = input.trim();
        if value.is_empty() {
            default.to_owned()
        } else {
            value.to_owned()
        }
    };
    let nightly_name = resolve("Nightly", nightly, "nightly");
    validate_upstream_branch(&nightly_name)?;
    if !has_head {
        println!(
            "mdboard init: nightly is created by `upstream merge`; stable by `upstream release`"
        );
    } else if !branches.iter().any(|branch| branch == &nightly_name) {
        create_lifecycle_branch(dir, &nightly_name, &upstream_name, has_head, &mut branches)?;
        println!("mdboard init: created {nightly_name} from {upstream_name}");
    }
    let stable_name = resolve("Stable", stable, "stable");
    validate_upstream_branch(&stable_name)?;
    if has_head && !branches.iter().any(|branch| branch == &stable_name) {
        create_lifecycle_branch(dir, &stable_name, &nightly_name, has_head, &mut branches)?;
        println!("mdboard init: created {stable_name} from {nightly_name}");
    }
    if upstream_name == nightly_name || upstream_name == stable_name || nightly_name == stable_name
    {
        bail!("upstream, nightly and stable branches must be distinct");
    }
    if has_head {
        let status = std::process::Command::new("git")
            .args(["switch", &upstream_name])
            .current_dir(dir)
            .status()
            .context("cannot switch to upstream")?;
        if !status.success() {
            bail!("cannot switch to upstream branch `{upstream_name}`");
        }
    }
    Ok((upstream_name, nightly_name, stable_name))
}

fn select_upstream(dir: &Path, explicit: Option<&str>, no_prompt: bool) -> Result<String> {
    let branches = mdboard_git::branches(dir).unwrap_or_default();
    let current = mdboard_git::current_branch(dir).ok();
    let preference = ["develop", "development", "main", "master"];
    let lifecycle = ["nightly", "stable"];
    let default = preference
        .iter()
        .find(|candidate| branches.iter().any(|branch| branch == *candidate))
        .map(|candidate| (*candidate).to_owned())
        .or_else(|| {
            branches
                .iter()
                .find(|branch| !lifecycle.contains(&branch.as_str()))
                .cloned()
        })
        .or_else(|| {
            current
                .clone()
                .filter(|branch| !lifecycle.contains(&branch.as_str()))
        })
        .unwrap_or_else(|| "upstream".to_owned());

    if let Some(branch) = explicit {
        let branch = branch.trim();
        validate_upstream_branch(branch)?;
        return Ok(branch.to_owned());
    }

    if no_prompt || !std::io::stdin().is_terminal() {
        return Ok(default);
    }
    use std::io::Write;
    if branches.is_empty() {
        eprint!("Upstream branch [{default}]: ");
    } else {
        eprint!(
            "Upstream branch [{}] (available: {}): ",
            default,
            branches.join(", ")
        );
    }
    std::io::stderr().flush()?;
    let mut input = String::new();
    std::io::stdin().read_line(&mut input)?;
    let selected = input.trim();
    let selected = if selected.is_empty() {
        default
    } else {
        selected.to_owned()
    };
    validate_upstream_branch(&selected)?;
    Ok(selected)
}

fn validate_upstream_branch(branch: &str) -> Result<()> {
    let invalid = branch.is_empty()
        || branch.starts_with('-')
        || branch.contains("..")
        || branch.contains(['"', '\\'])
        || branch.chars().any(char::is_whitespace);
    if invalid {
        bail!("invalid upstream branch `{branch}`");
    }
    Ok(())
}

fn select_cost_model(
    subscription: Option<&str>,
    eur_per_million_tokens: Option<f64>,
    no_prompt: bool,
) -> Result<(String, f64)> {
    let default_subscription = mdboard_core::config::DEFAULT_SUBSCRIPTION;
    let default_cost = mdboard_core::config::DEFAULT_EUR_PER_MILLION_TOKENS;

    let mut subscription = match subscription {
        Some(value) => {
            let value = value.trim();
            if value.is_empty() {
                bail!("subscription must not be empty");
            }
            Some(value.to_owned())
        }
        None => None,
    };
    let mut cost = eur_per_million_tokens;
    if let Some(value) = cost
        && (!value.is_finite() || value < 0.0)
    {
        bail!("cost per million tokens must be finite and non-negative");
    }

    if std::io::stdin().is_terminal() && !no_prompt {
        use std::io::Write;
        if subscription.is_none() {
            eprint!(
                "Subscription or payment model [{default_subscription}] (e.g. DeepSeek V4 Flash On-Demand): "
            );
            std::io::stderr().flush()?;
            let mut input = String::new();
            std::io::stdin().read_line(&mut input)?;
            let value = input.trim();
            if !value.is_empty() {
                subscription = Some(value.to_owned());
            }
        }
        if cost.is_none() {
            eprint!(
                "Blended cost in EUR per 1M tokens [{default_cost}] (input + output; e.g. DeepSeek V4 Flash 0.21, Claude Opus 5.5 6.19): "
            );
            std::io::stderr().flush()?;
            let mut input = String::new();
            std::io::stdin().read_line(&mut input)?;
            let value = input.trim();
            if !value.is_empty() {
                let parsed = value
                    .replace(',', ".")
                    .parse::<f64>()
                    .with_context(|| format!("invalid cost per million tokens `{value}`"))?;
                if !parsed.is_finite() || parsed < 0.0 {
                    bail!("cost per million tokens must be finite and non-negative");
                }
                cost = Some(parsed);
            }
        }
    }

    let subscription = subscription.unwrap_or_else(|| default_subscription.to_owned());
    let cost = cost.unwrap_or(default_cost);
    if subscription.trim().is_empty() {
        bail!("subscription must not be empty");
    }
    Ok((subscription, cost))
}

fn ensure_agent_guidance(dir: &Path) -> Result<bool> {
    let path = dir.join("AGENTS.md");
    if !path.exists() {
        std::fs::write(&path, format!("# Agent instructions\n\n{AGENT_GUIDANCE}\n"))
            .with_context(|| format!("cannot write {}", path.display()))?;
        return Ok(true);
    }
    let text = std::fs::read_to_string(&path)
        .with_context(|| format!("cannot read {}", path.display()))?;
    if let Some(begin) = text.find(AGENT_GUIDANCE_BEGIN) {
        let end = text[begin..]
            .find(AGENT_GUIDANCE_END)
            .map(|end| begin + end + AGENT_GUIDANCE_END.len())
            .with_context(|| {
                format!(
                    "{} has a begin marker without an end marker after it",
                    path.display()
                )
            })?;
        if &text[begin..end] == AGENT_GUIDANCE {
            return Ok(false);
        }
        let mut updated = String::with_capacity(text.len());
        updated.push_str(&text[..begin]);
        updated.push_str(AGENT_GUIDANCE);
        updated.push_str(&text[end..]);
        std::fs::write(&path, updated)
            .with_context(|| format!("cannot write {}", path.display()))?;
        return Ok(true);
    }
    let mut file = std::fs::OpenOptions::new()
        .append(true)
        .open(&path)
        .with_context(|| format!("cannot append to {}", path.display()))?;
    use std::io::Write;
    write!(file, "\n\n{AGENT_GUIDANCE}\n")
        .with_context(|| format!("cannot write {}", path.display()))?;
    Ok(true)
}

mod generated_version {
    include!(concat!(env!("OUT_DIR"), "/version.rs"));
}

#[cfg(test)]
mod agent_guidance_tests {
    use super::{AGENT_GUIDANCE, ensure_agent_guidance};
    use std::fs;
    use tempfile::TempDir;

    #[test]
    fn fresh_file_gets_current_guidance() {
        let dir = TempDir::new().unwrap();
        assert!(ensure_agent_guidance(dir.path()).unwrap());
        let text = fs::read_to_string(dir.path().join("AGENTS.md")).unwrap();
        assert!(text.starts_with("# Agent instructions"));
        assert!(text.contains("You are the **agent**"));
        assert!(text.contains("mdboard runbook"));
        assert!(text.contains("Review is per batch at `handover`"));
    }

    #[test]
    fn existing_marked_block_is_replaced_and_custom_text_kept() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("AGENTS.md");
        fs::write(
            &path,
            "# Agent instructions\n\n<!-- mdboard:agent-guidance:begin -->\nold\n<!-- mdboard:agent-guidance:end -->\n\n## Custom\n\nkeep me\n",
        )
        .unwrap();
        assert!(ensure_agent_guidance(dir.path()).unwrap());
        let text = fs::read_to_string(&path).unwrap();
        assert!(!text.contains("old\n"));
        assert!(text.contains("You are the **agent**"));
        assert!(text.contains("keep me"));
    }

    #[test]
    fn current_block_is_idempotent() {
        let dir = TempDir::new().unwrap();
        assert!(ensure_agent_guidance(dir.path()).unwrap());
        assert!(!ensure_agent_guidance(dir.path()).unwrap());
    }

    #[test]
    fn custom_file_is_appended() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("AGENTS.md");
        fs::write(&path, "# My project\n\nCustom rule.\n").unwrap();
        assert!(ensure_agent_guidance(dir.path()).unwrap());
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.starts_with("# My project"));
        assert!(text.contains("Custom rule."));
        assert!(text.contains("mdboard:agent-guidance:begin"));
    }

    #[test]
    fn malformed_marker_is_an_error() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("AGENTS.md");
        fs::write(&path, "# X\n\n<!-- mdboard:agent-guidance:begin -->\nold\n").unwrap();
        assert!(ensure_agent_guidance(dir.path()).is_err());
    }

    #[test]
    fn guidance_has_no_removed_process_terms() {
        for term in [
            "draft",
            "refinement",
            "ready",
            "DEVLOG",
            "OWNER_REPORTS",
            "KAIZEN",
            "card claim",
            "space new",
            "space merge",
        ] {
            assert!(!AGENT_GUIDANCE.contains(term), "stale term: {term}");
        }
    }
}

#[cfg(test)]
mod guardian_key_tests {
    use super::validate_guardian_public_key;

    fn keypair() -> Option<(String, String)> {
        let dir = tempfile::TempDir::new().ok()?;
        let path = dir.path().join("id_ed25519");
        let status = std::process::Command::new("ssh-keygen")
            .args(["-q", "-t", "ed25519", "-N", "", "-f"])
            .arg(&path)
            .status()
            .ok()?;
        if !status.success() {
            return None;
        }
        let public = std::fs::read_to_string(path.with_extension("pub")).ok()?;
        let private = std::fs::read_to_string(&path).ok()?;
        Some((public, private))
    }

    #[test]
    fn rejects_private_keys() {
        let Some((_, private)) = keypair() else {
            return;
        };
        assert!(validate_guardian_public_key(&private, None).is_err());
    }

    #[test]
    fn rejects_a_fingerprint_that_does_not_match() {
        let Some((public, _)) = keypair() else {
            return;
        };
        assert!(
            validate_guardian_public_key(
                &public,
                Some("SHA256:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA")
            )
            .is_err()
        );
    }

    #[test]
    fn accepts_a_public_key_and_computes_its_fingerprint() {
        let Some((public, _)) = keypair() else {
            return;
        };
        let (key, fingerprint) = validate_guardian_public_key(&public, None).unwrap();
        assert!(fingerprint.starts_with("SHA256:"));
        let (again_key, again_fingerprint) =
            validate_guardian_public_key(&public, Some(&fingerprint)).unwrap();
        assert_eq!(key, public.trim());
        assert_eq!(again_key, key);
        assert_eq!(again_fingerprint, fingerprint);
    }
}

#[cfg(test)]
mod agent_actor_tests {
    use super::agent_actor_id;
    use std::path::Path;

    fn copy_dir(source: &Path, target: &Path) {
        std::fs::create_dir_all(target).unwrap();
        for entry in std::fs::read_dir(source).unwrap() {
            let entry = entry.unwrap();
            let destination = target.join(entry.file_name());
            if entry.path().is_dir() {
                copy_dir(&entry.path(), &destination);
            } else {
                std::fs::copy(entry.path(), destination).unwrap();
            }
        }
    }

    #[test]
    fn picks_the_configured_agent_not_the_literal_name() {
        let dir = tempfile::TempDir::new().unwrap();
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/minimal");
        copy_dir(&fixture, dir.path());
        let actors = dir.path().join(".mdboard/actors.toml");
        let text = std::fs::read_to_string(&actors)
            .unwrap()
            .replace("[actors.agent]", "[actors.ops]");
        std::fs::write(&actors, text).unwrap();
        assert_eq!(agent_actor_id(dir.path()).unwrap(), "ops");
    }

    #[test]
    fn refuses_a_board_without_an_active_agent() {
        let dir = tempfile::TempDir::new().unwrap();
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/minimal");
        copy_dir(&fixture, dir.path());
        let actors = dir.path().join(".mdboard/actors.toml");
        let text = std::fs::read_to_string(&actors)
            .unwrap()
            .replace("kind = \"agent\"", "kind = \"agent\"\nretired = true");
        std::fs::write(&actors, text).unwrap();
        assert!(agent_actor_id(dir.path()).is_err());
    }
}

#[cfg(test)]
mod toml_key_tests {
    use super::toml_key;

    #[test]
    fn bare_keys_stay_bare_and_others_are_quoted() {
        assert_eq!(toml_key("reviewer"), "reviewer");
        assert_eq!(toml_key("rev-1_a"), "rev-1_a");
        assert_eq!(toml_key("first.last"), "\"first.last\"");
        assert_eq!(toml_key("with space"), "\"with space\"");
        assert_eq!(toml_key(""), "\"\"");
        let mut registry = String::from("[actors.");
        registry.push_str(&toml_key("first.last"));
        registry.push_str("]\nkind = \"human\"\ndisplay_name = \"X\"\n");
        let parsed: toml::Value = toml::from_str(&registry).unwrap();
        assert_eq!(
            parsed["actors"]["first.last"]["kind"].as_str(),
            Some("human")
        );
    }
}

#[cfg(test)]
mod findings_document_tests {
    use super::validate_findings_document;

    #[test]
    fn validates_schema_audit_and_findings_shape() {
        let good = serde_json::json!({"schema": 1, "audit": "#0001", "findings": []});
        validate_findings_document(&good, "#0001").unwrap();
        let bad_schema = serde_json::json!({"schema": 2, "audit": "#0001", "findings": []});
        assert!(validate_findings_document(&bad_schema, "#0001").is_err());
        let bad_audit = serde_json::json!({"schema": 1, "audit": "#0002", "findings": []});
        assert!(validate_findings_document(&bad_audit, "#0001").is_err());
        let bad_shape = serde_json::json!({"schema": 1, "audit": "#0001", "findings": {}});
        assert!(validate_findings_document(&bad_shape, "#0001").is_err());
    }

    #[test]
    fn requires_a_usable_finding_id() {
        let missing = serde_json::json!({
            "schema": 1,
            "audit": "#0001",
            "findings": [{"title": "no id"}]
        });
        assert!(validate_findings_document(&missing, "#0001").is_err());
        let placeholder = serde_json::json!({
            "schema": 1,
            "audit": "#0001",
            "findings": [{"id": "unknown", "title": "placeholder"}]
        });
        assert!(validate_findings_document(&placeholder, "#0001").is_err());
        let keyed = serde_json::json!({
            "schema": 1,
            "audit": "#0001",
            "findings": [{"id": "demo-001", "title": "keyed"}]
        });
        validate_findings_document(&keyed, "#0001").unwrap();
    }
}

#[cfg(test)]
mod changelog_section_tests {
    use super::changelog_sections;

    #[test]
    fn parses_bracketed_release_headings_with_a_trailing_date() {
        let sections = changelog_sections(
            "## [Unreleased]\n\npending\n\n## [0.2024.0] - 2026-12-08\n\nreleased\n",
        );
        assert_eq!(sections[0].0, None);
        assert_eq!(sections[1].0.as_deref(), Some("0.2024.0"));
        assert!(sections[1].1.contains("released"));
    }

    #[test]
    fn keeps_plain_and_malformed_headings_on_the_fallback() {
        let sections = changelog_sections(
            "## 0.2021.0\n\nold\n\n## [broken\n\nodd\n\n## [0.2023.0] notes\n\nnewer\n",
        );
        assert_eq!(sections[0].0.as_deref(), Some("0.2021.0"));
        assert_eq!(sections[1].0.as_deref(), Some("[broken"));
        assert_eq!(sections[2].0.as_deref(), Some("0.2023.0"));
    }
}
