use clap::{Args, Parser, Subcommand, ValueEnum};
use gts_kernel::PolicyKey;
use gts_model::{
    ActorIdentity, ActorRole, DEFAULT_EFFECT_TIMEOUT_SECS, DEFAULT_TEST_TIMEOUT_SECS, Profile,
    RunKind, RunnerKind, SemanticDisposition, Verdict,
};
use std::path::PathBuf;

#[derive(Debug, Parser)]
#[command(name = "gts", version, about = "goodtime-spec native runtime")]
pub(crate) struct Cli {
    #[arg(long, default_value = ".")]
    pub(crate) root: PathBuf,
    #[arg(long, global = true)]
    pub(crate) json: bool,
    #[arg(long, global = true)]
    pub(crate) operation_id: Option<String>,
    #[arg(long = "worker-command", global = true)]
    pub(crate) worker_command: Option<PathBuf>,
    #[arg(long = "worker-timeout-secs", global = true)]
    pub(crate) worker_timeout_secs: Option<u64>,
    #[arg(long = "worker-pool-size", global = true)]
    pub(crate) worker_pool_size: Option<usize>,
    #[arg(long = "worker-max-response-bytes", global = true)]
    pub(crate) worker_max_response_bytes: Option<usize>,
    #[arg(long = "worker-journal", global = true)]
    pub(crate) worker_journal: Option<PathBuf>,
    #[arg(long = "worker-retries", global = true)]
    pub(crate) worker_retries: Option<usize>,
    #[arg(long = "worker-authority-key", global = true)]
    pub(crate) worker_authority_key: Option<PathBuf>,
    #[arg(long = "worker-public-key", global = true)]
    pub(crate) worker_public_key: Option<PathBuf>,
    #[command(subcommand)]
    pub(crate) command: Command,
}

#[derive(Debug, Subcommand)]
pub(crate) enum Command {
    Init {
        #[arg(long)]
        name: String,
        #[arg(long, default_value = "code")]
        kind: KindArg,
        #[arg(long, default_value = "standard")]
        profile: ProfileArg,
    },
    PluginHost,
    Opencode {
        #[command(subcommand)]
        command: OpencodeCommand,
    },
    Export {
        #[arg(long)]
        output: PathBuf,
        #[arg(long)]
        compress: bool,
    },
    SignBundle {
        bundle: PathBuf,
        #[arg(long)]
        signing_key: PathBuf,
    },
    SignFile {
        file: PathBuf,
        #[arg(long)]
        signing_key: PathBuf,
        #[arg(long)]
        signature: Option<PathBuf>,
    },
    VerifyFile {
        file: PathBuf,
        #[arg(long)]
        public_key: PathBuf,
        #[arg(long)]
        signature: Option<PathBuf>,
    },
    Artifact {
        #[command(subcommand)]
        command: ArtifactCommand,
    },
    VerifyBundle {
        bundle: PathBuf,
        #[arg(long)]
        public_key: Option<PathBuf>,
    },
    Federate {
        node: String,
        #[arg(long)]
        bundle: PathBuf,
        #[arg(long)]
        public_key: PathBuf,
        #[command(flatten)]
        actor: ActorArgs,
    },
    Snapshot {
        node: String,
        #[arg(long)]
        file: String,
        #[arg(long)]
        summary: String,
        #[command(flatten)]
        actor: ActorArgs,
    },
    Effect {
        #[command(subcommand)]
        command: EffectCommand,
    },
    Worktree {
        #[command(subcommand)]
        command: WorktreeCommand,
    },
    Req {
        #[command(subcommand)]
        command: ReqCommand,
    },
    Scenario {
        #[command(subcommand)]
        command: ScenarioCommand,
    },
    Node {
        #[command(subcommand)]
        command: NodeCommand,
    },
    Test {
        #[command(subcommand)]
        command: TestCommand,
    },
    Gate {
        #[command(subcommand)]
        command: GateCommand,
    },
    Delivery {
        #[command(subcommand)]
        command: DeliveryCommand,
    },
    Policy {
        #[command(subcommand)]
        command: PolicyCommand,
    },
    Scope {
        #[command(subcommand)]
        command: ScopeCommand,
    },
    Session {
        #[command(subcommand)]
        command: SessionCommand,
    },
    Escalate {
        node: String,
        #[arg(long)]
        reason: String,
        #[arg(long)]
        impact: String,
        #[arg(long)]
        options: String,
        #[command(flatten)]
        actor: ActorArgs,
    },
    Escalation {
        #[command(subcommand)]
        command: EscalationCommand,
    },
    Plan {
        #[command(subcommand)]
        command: PlanCommand,
    },
    Cycle {
        #[command(subcommand)]
        command: CycleCommand,
    },
    Start {
        node: String,
        #[arg(long)]
        lease: Option<std::path::PathBuf>,
        #[arg(long = "lease-use")]
        lease_use: Option<std::path::PathBuf>,
        #[command(flatten)]
        actor: ActorArgs,
    },
    Lease {
        #[command(subcommand)]
        command: LeaseCommand,
    },
    Worker {
        #[command(subcommand)]
        command: WorkerCommand,
    },
    Authority {
        #[command(subcommand)]
        command: AuthorityCommand,
    },
    Produce {
        node: String,
        #[command(flatten)]
        actor: ActorArgs,
    },
    Review {
        node: String,
        #[arg(long, default_value = "pass")]
        verdict: VerdictArg,
        #[arg(long)]
        report: String,
        #[arg(long)]
        attestation: Option<std::path::PathBuf>,
        #[command(flatten)]
        actor: ActorArgs,
    },
    Block {
        node: String,
        #[arg(long)]
        reason: String,
        #[command(flatten)]
        actor: ActorArgs,
    },
    Retry {
        node: String,
        #[command(flatten)]
        actor: ActorArgs,
    },
    Red {
        test: String,
        #[command(flatten)]
        actor: ActorArgs,
    },
    Observe {
        test: String,
        #[command(flatten)]
        actor: ActorArgs,
    },
    Semantic {
        #[command(subcommand)]
        command: SemanticCommand,
    },
    Approve {
        gate: String,
        #[arg(long)]
        approved_by: String,
        #[arg(long)]
        details: Option<String>,
        #[command(flatten)]
        actor: ActorArgs,
    },
    Check,
    Report {
        #[arg(long)]
        proof: bool,
    },
    Next,
    Doctor,
    Journal {
        #[arg(long)]
        dir: Option<PathBuf>,
    },
    Audit {
        #[arg(long)]
        output: Option<PathBuf>,
    },
    Checkpoint {
        #[command(subcommand)]
        command: CheckpointCommand,
    },
    Workers,
    Status,
    DeliveryCheck,
    Deliver {
        #[command(flatten)]
        actor: ActorArgs,
    },
    Reopen {
        #[arg(long)]
        reason: String,
        #[command(flatten)]
        actor: ActorArgs,
    },
}

#[derive(Debug, Subcommand)]
pub(crate) enum OpencodeCommand {
    Install {
        #[arg(long)]
        config: Option<PathBuf>,
        #[arg(long)]
        adapter: Option<PathBuf>,
        #[arg(long)]
        binary: Option<PathBuf>,
        #[arg(long)]
        global: bool,
        #[arg(long)]
        dry_run: bool,
    },
}

#[derive(Debug, Subcommand)]
pub(crate) enum ArtifactCommand {
    Plan {
        #[arg(long = "bundle")]
        bundles: Vec<PathBuf>,
        #[arg(long = "public-key")]
        public_keys: Vec<PathBuf>,
    },
    Prune {
        #[arg(long = "bundle")]
        bundles: Vec<PathBuf>,
        #[arg(long = "public-key")]
        public_keys: Vec<PathBuf>,
        #[arg(long)]
        apply: bool,
        #[arg(long)]
        reason: Option<String>,
        #[arg(long)]
        details: Option<String>,
        #[command(flatten)]
        actor: Option<ActorArgs>,
    },
}

#[derive(Debug, Subcommand)]
pub(crate) enum ReqCommand {
    Add {
        #[arg(long)]
        text: String,
        #[arg(long, default_value = "P1")]
        priority: String,
        #[command(flatten)]
        actor: ActorArgs,
    },
    Clarify {
        id: String,
        #[arg(long)]
        question: String,
        #[arg(long)]
        answer: String,
        #[command(flatten)]
        actor: ActorArgs,
    },
}

#[derive(Debug, Subcommand)]
pub(crate) enum ScenarioCommand {
    Add {
        #[arg(long)]
        requirement: String,
        #[arg(long)]
        given: String,
        #[arg(long)]
        when: String,
        #[arg(long)]
        then: String,
        #[command(flatten)]
        actor: ActorArgs,
    },
}

#[derive(Debug, Subcommand)]
pub(crate) enum NodeCommand {
    Add {
        #[arg(long)]
        text: String,
        #[arg(long)]
        implements: String,
        #[arg(long)]
        artifact: Option<String>,
        #[arg(long)]
        depends_on: Option<String>,
        #[command(flatten)]
        actor: ActorArgs,
    },
}

#[derive(Debug, Subcommand)]
pub(crate) enum TestCommand {
    Add {
        #[arg(long)]
        text: String,
        #[arg(long)]
        node: Option<String>,
        #[arg(long)]
        verifies: Option<String>,
        #[arg(long)]
        scenario: Vec<String>,
        #[arg(long, default_value = "unittest")]
        runner: RunnerArg,
        #[arg(long)]
        file: Option<String>,
        #[arg(long)]
        selector: Option<String>,
        #[arg(long)]
        external: bool,
        #[arg(long)]
        custom_argv: Option<String>,
        #[arg(long, default_value_t = DEFAULT_TEST_TIMEOUT_SECS)]
        timeout: u64,
        #[command(flatten)]
        actor: ActorArgs,
    },
}

#[derive(Debug, Subcommand)]
pub(crate) enum GateCommand {
    Add {
        #[arg(long)]
        node: String,
        #[arg(long)]
        operation: String,
        #[arg(long)]
        scope: String,
        #[command(flatten)]
        actor: ActorArgs,
    },
}

#[derive(Debug, Subcommand)]
pub(crate) enum EffectCommand {
    Prepare {
        node: String,
        #[arg(long)]
        argv: String,
        #[arg(long)]
        rollback: String,
        #[arg(long, default_value_t = DEFAULT_EFFECT_TIMEOUT_SECS)]
        timeout: u64,
        #[command(flatten)]
        actor: ActorArgs,
    },
    Execute {
        id: String,
        #[arg(long)]
        digest: String,
        #[arg(long)]
        gate: String,
        #[command(flatten)]
        actor: ActorArgs,
    },
}

#[derive(Debug, Subcommand)]
pub(crate) enum WorktreeCommand {
    Allocate {
        node: String,
        #[arg(long)]
        session: String,
        #[command(flatten)]
        actor: ActorArgs,
    },
    Sync {
        node: String,
        #[arg(long)]
        session: String,
        #[command(flatten)]
        actor: ActorArgs,
    },
    Reconcile {
        node: String,
        #[arg(long)]
        session: String,
        #[arg(long, default_value = "manual")]
        strategy: String,
        #[command(flatten)]
        actor: ActorArgs,
    },
}

#[derive(Debug, Subcommand)]
pub(crate) enum DeliveryCommand {
    Set {
        #[arg(long)]
        final_artifacts: Option<String>,
        #[arg(long)]
        global_acceptance: Option<String>,
        #[arg(long)]
        non_goals: Option<String>,
        #[arg(long)]
        constraints: Option<String>,
        #[arg(long)]
        reversibility: Option<String>,
        #[command(flatten)]
        actor: ActorArgs,
    },
}

#[derive(Debug, Subcommand)]
pub(crate) enum SessionCommand {
    Wait {
        session: String,
    },
    Cancel {
        session: String,
        #[arg(long)]
        reason: String,
        #[command(flatten)]
        actor: ActorArgs,
    },
    Timeout {
        session: String,
        #[arg(long)]
        reason: String,
        #[command(flatten)]
        actor: ActorArgs,
    },
}

#[derive(Debug, Subcommand)]
pub(crate) enum EscalationCommand {
    Resolve {
        id: String,
        #[arg(long)]
        decision: String,
        #[arg(long)]
        details: Option<String>,
        #[command(flatten)]
        actor: ActorArgs,
    },
}

#[derive(Debug, Subcommand)]
pub(crate) enum PlanCommand {
    Revise {
        #[arg(long)]
        reason: String,
        #[arg(long)]
        summary: String,
        #[arg(long)]
        details: Option<String>,
        #[command(flatten)]
        actor: ActorArgs,
    },
}

#[derive(Debug, Subcommand)]
pub(crate) enum CycleCommand {
    Close {
        #[arg(long)]
        reason: String,
        #[arg(long)]
        details: Option<String>,
        #[command(flatten)]
        actor: ActorArgs,
    },
    Renew {
        #[arg(long)]
        name: String,
        #[arg(long, default_value = "code")]
        kind: KindArg,
        #[arg(long, default_value = "standard")]
        profile: ProfileArg,
        #[command(flatten)]
        actor: ActorArgs,
    },
}

#[derive(Debug, Subcommand)]
pub(crate) enum ScopeCommand {
    Set {
        #[arg(long)]
        include: Option<String>,
        #[arg(long)]
        exclude: Option<String>,
        #[arg(long)]
        reinclude: Option<String>,
        #[command(flatten)]
        actor: ActorArgs,
    },
}

#[derive(Debug, Subcommand)]
pub(crate) enum PolicyCommand {
    Set {
        key: PolicyKeyArg,
        value: String,
        #[command(flatten)]
        actor: ActorArgs,
    },
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub(crate) enum PolicyKeyArg {
    AllowCustomRunner,
    AllowExternalTests,
    RequireTestFile,
}

impl From<PolicyKeyArg> for PolicyKey {
    fn from(value: PolicyKeyArg) -> Self {
        match value {
            PolicyKeyArg::AllowCustomRunner => Self::AllowCustomRunner,
            PolicyKeyArg::AllowExternalTests => Self::AllowExternalTests,
            PolicyKeyArg::RequireTestFile => Self::RequireTestFile,
        }
    }
}

#[derive(Debug, Subcommand)]
pub(crate) enum SemanticCommand {
    Record {
        #[arg(long)]
        report: String,
        #[command(flatten)]
        actor: ActorArgs,
    },
    Run {
        #[arg(long)]
        argv: String,
        #[arg(long)]
        report: String,
        #[arg(long, default_value_t = 600)]
        timeout: u64,
        #[command(flatten)]
        actor: ActorArgs,
    },
    Exempt {
        #[arg(long)]
        frs: String,
        #[arg(long)]
        reason: String,
        #[arg(long)]
        owner: String,
        #[command(flatten)]
        actor: ActorArgs,
    },
    Review {
        provider: String,
        #[arg(long)]
        mutant: String,
        #[arg(long = "as")]
        disposition: DispositionArg,
        #[arg(long)]
        reason: String,
        #[arg(long)]
        reviewed_by: String,
        #[command(flatten)]
        actor: ActorArgs,
    },
}

#[derive(Debug, Subcommand)]
pub(crate) enum WorkerCommand {
    Enroll {
        #[arg(long)]
        principal: String,
        #[arg(long = "worker-key")]
        worker_key: std::path::PathBuf,
        #[arg(long, default_value = "test,command")]
        actions: String,
        #[arg(long = "run-id")]
        run_id: Option<String>,
        #[arg(long)]
        node: Option<String>,
        #[arg(long = "ttl-seconds", default_value = "86400")]
        ttl_seconds: i64,
        #[arg(long)]
        out: std::path::PathBuf,
        #[command(flatten)]
        actor: ActorArgs,
    },
    Revoke {
        #[arg(long)]
        grant: std::path::PathBuf,
        #[arg(long)]
        reason: String,
        #[command(flatten)]
        actor: ActorArgs,
    },
}

#[derive(Debug, Subcommand)]
pub(crate) enum CheckpointCommand {
    Create {
        #[arg(long)]
        output: PathBuf,
    },
    Verify {
        checkpoint: PathBuf,
        #[arg(long = "authority-key")]
        authority_key: Option<PathBuf>,
        #[arg(long = "witness")]
        witnesses: Vec<PathBuf>,
        #[arg(long = "witness-threshold", default_value_t = 0)]
        witness_threshold: usize,
    },
    Witness {
        checkpoint: PathBuf,
        #[arg(long)]
        key: PathBuf,
        #[arg(long)]
        principal: String,
        #[arg(long)]
        output: PathBuf,
    },
}

#[derive(Debug, Subcommand)]
pub(crate) enum AuthorityCommand {
    Create {
        #[arg(long)]
        name: String,
        #[arg(long, default_value = "code")]
        kind: KindArg,
        #[arg(long, default_value = "standard")]
        profile: ProfileArg,
        #[arg(long = "authority-root", default_value = ".")]
        authority_root: PathBuf,
    },
    List {
        #[arg(long = "authority-root", default_value = ".")]
        authority_root: PathBuf,
    },
}

#[derive(Debug, Subcommand)]
pub(crate) enum LeaseCommand {
    Rotate {
        #[command(flatten)]
        actor: ActorArgs,
    },
    Revoke {
        #[arg(long)]
        lease: std::path::PathBuf,
        #[arg(long)]
        reason: String,
        #[command(flatten)]
        actor: ActorArgs,
    },
    Issue {
        #[arg(long)]
        node: String,
        #[arg(long)]
        worker: String,
        #[arg(long = "worker-session")]
        worker_session: String,
        #[arg(long = "worker-key")]
        worker_key: std::path::PathBuf,
        #[arg(long, default_value = "start,produce")]
        actions: String,
        #[arg(long = "ttl-seconds", default_value = "3600")]
        ttl_seconds: i64,
        #[arg(long)]
        out: std::path::PathBuf,
        #[command(flatten)]
        actor: ActorArgs,
    },
}

#[derive(Debug, Args)]
pub(crate) struct ActorArgs {
    #[arg(long)]
    pub(crate) actor: RoleArg,
    #[arg(long)]
    pub(crate) actor_session: String,
    #[arg(long)]
    pub(crate) capability: Option<String>,
}

impl ActorArgs {
    pub(crate) fn identity(&self) -> ActorIdentity {
        ActorIdentity {
            role: self.actor.into(),
            session: self.actor_session.clone(),
        }
    }

    pub(crate) fn capability(&self) -> Option<&str> {
        self.capability.as_deref()
    }
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub(crate) enum RoleArg {
    Meta,
    Object,
    Review,
    Operator,
}
impl From<RoleArg> for ActorRole {
    fn from(value: RoleArg) -> Self {
        match value {
            RoleArg::Meta => Self::Meta,
            RoleArg::Object => Self::Object,
            RoleArg::Review => Self::Review,
            RoleArg::Operator => Self::Operator,
        }
    }
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub(crate) enum KindArg {
    Code,
    Docs,
    Research,
    Operation,
}
impl From<KindArg> for RunKind {
    fn from(value: KindArg) -> Self {
        match value {
            KindArg::Code => Self::Code,
            KindArg::Docs => Self::Docs,
            KindArg::Research => Self::Research,
            KindArg::Operation => Self::Operation,
        }
    }
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub(crate) enum ProfileArg {
    Light,
    Standard,
    Strict,
}
impl From<ProfileArg> for Profile {
    fn from(value: ProfileArg) -> Self {
        match value {
            ProfileArg::Light => Self::Light,
            ProfileArg::Standard => Self::Standard,
            ProfileArg::Strict => Self::Strict,
        }
    }
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub(crate) enum RunnerArg {
    Unittest,
    Pytest,
    Go,
    Node,
    Custom,
}
impl From<RunnerArg> for RunnerKind {
    fn from(value: RunnerArg) -> Self {
        match value {
            RunnerArg::Unittest => Self::Unittest,
            RunnerArg::Pytest => Self::Pytest,
            RunnerArg::Go => Self::Go,
            RunnerArg::Node => Self::Node,
            RunnerArg::Custom => Self::Custom,
        }
    }
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub(crate) enum DispositionArg {
    Equivalent,
    Accepted,
    TestGap,
    Unknown,
}

impl From<DispositionArg> for SemanticDisposition {
    fn from(value: DispositionArg) -> Self {
        match value {
            DispositionArg::Equivalent => Self::Equivalent,
            DispositionArg::Accepted => Self::Accepted,
            DispositionArg::TestGap => Self::TestGap,
            DispositionArg::Unknown => Self::Unknown,
        }
    }
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub(crate) enum VerdictArg {
    Pass,
    Fail,
}
impl From<VerdictArg> for Verdict {
    fn from(value: VerdictArg) -> Self {
        match value {
            VerdictArg::Pass => Self::Pass,
            VerdictArg::Fail => Self::Fail,
        }
    }
}
