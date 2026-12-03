use clap::{Args, Parser, Subcommand, ValueEnum};
use gts_kernel::{App, AppError, NewTest, PolicyKey};
use gts_model::{
    ActorIdentity, ActorRole, DEFAULT_EFFECT_TIMEOUT_SECS, DEFAULT_TEST_TIMEOUT_SECS,
    DeliveryDefinition, Event, Profile, RunKind, RunnerKind, SemanticDisposition, Verdict,
};
use std::path::{Path, PathBuf};
use std::time::Duration;

#[derive(Debug, Parser)]
#[command(name = "gts", version, about = "goodtime-spec native runtime")]
struct Cli {
    #[arg(long, default_value = ".")]
    root: PathBuf,
    #[arg(long, global = true)]
    json: bool,
    #[arg(long, global = true)]
    operation_id: Option<String>,
    #[arg(long = "worker-command", global = true)]
    worker_command: Option<PathBuf>,
    #[arg(long = "worker-timeout-secs", global = true)]
    worker_timeout_secs: Option<u64>,
    #[arg(long = "worker-pool-size", global = true)]
    worker_pool_size: Option<usize>,
    #[arg(long = "worker-max-response-bytes", global = true)]
    worker_max_response_bytes: Option<usize>,
    #[arg(long = "worker-journal", global = true)]
    worker_journal: Option<PathBuf>,
    #[arg(long = "worker-retries", global = true)]
    worker_retries: Option<usize>,
    #[arg(long = "worker-authority-key", global = true)]
    worker_authority_key: Option<PathBuf>,
    #[arg(long = "worker-public-key", global = true)]
    worker_public_key: Option<PathBuf>,
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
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
enum OpencodeCommand {
    Install {
        #[arg(long)]
        config: Option<PathBuf>,
        #[arg(long)]
        adapter: Option<PathBuf>,
        #[arg(long)]
        binary: Option<PathBuf>,
        #[arg(long)]
        dry_run: bool,
    },
}

#[derive(Debug, Subcommand)]
enum ArtifactCommand {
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
enum ReqCommand {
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
enum ScenarioCommand {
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
enum NodeCommand {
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
enum TestCommand {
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
enum GateCommand {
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
enum EffectCommand {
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
enum WorktreeCommand {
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
enum DeliveryCommand {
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
enum SessionCommand {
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
enum EscalationCommand {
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
enum PlanCommand {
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
enum CycleCommand {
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
enum ScopeCommand {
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
enum PolicyCommand {
    Set {
        key: PolicyKeyArg,
        value: String,
        #[command(flatten)]
        actor: ActorArgs,
    },
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum PolicyKeyArg {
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
enum SemanticCommand {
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
enum WorkerCommand {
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
enum CheckpointCommand {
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
enum AuthorityCommand {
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
enum LeaseCommand {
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
struct ActorArgs {
    #[arg(long)]
    actor: RoleArg,
    #[arg(long)]
    actor_session: String,
    #[arg(long)]
    capability: Option<String>,
}

impl ActorArgs {
    fn identity(&self) -> ActorIdentity {
        ActorIdentity {
            role: self.actor.into(),
            session: self.actor_session.clone(),
        }
    }

    fn capability(&self) -> Option<&str> {
        self.capability.as_deref()
    }
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum RoleArg {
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
enum KindArg {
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
enum ProfileArg {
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
enum RunnerArg {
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
enum DispositionArg {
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
enum VerdictArg {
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

#[derive(Debug)]
struct CliError {
    code: u8,
    message: String,
}

pub fn run() -> std::process::ExitCode {
    let cli = Cli::parse();
    match dispatch(&cli) {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            if !error.message.is_empty() {
                eprintln!("{}", error.message);
            }
            std::process::ExitCode::from(error.code)
        }
    }
}

fn dispatch(cli: &Cli) -> Result<(), CliError> {
    if matches!(cli.command, Command::PluginHost) {
        return run_plugin_host(&cli.root);
    }
    if let Command::Opencode { command } = &cli.command {
        return dispatch_opencode(command, &cli.root, cli.json);
    }
    if let Command::Authority { command } = &cli.command {
        return dispatch_authority(command, cli.json);
    }
    let mut app = App::open_with_durable_grants(&cli.root).map_err(map_app)?;
    if let Some(worker) = &cli.worker_command {
        let mut command = vec![worker.display().to_string()];
        if let Some(journal) = &cli.worker_journal {
            command.push("--journal-dir".into());
            command.push(journal.display().to_string());
        }
        let mut runner = crate::worker::RemoteTestRunner::new(command);
        if let Some(seconds) = cli.worker_timeout_secs {
            runner = runner.with_timeout(std::time::Duration::from_secs(seconds));
        }
        if let Some(size) = cli.worker_pool_size {
            runner = runner.with_pool_size(size);
        }
        if let Some(max) = cli.worker_max_response_bytes {
            runner = runner.with_max_response_bytes(max);
        }
        if let Some(retries) = cli.worker_retries {
            runner = runner.with_retries(retries);
        }
        if let Ok(token) = std::env::var("GTS_WORKER_TOKEN") {
            runner = runner.with_auth_token(token);
        }
        if let Some(path) = &cli.worker_authority_key {
            let pem = std::fs::read_to_string(path).map_err(|error| CliError {
                code: 1,
                message: format!("{}: {error}", path.display()),
            })?;
            runner = runner
                .with_authority_key_pem(&pem)
                .map_err(|error| CliError {
                    code: 1,
                    message: error.to_string(),
                })?;
        }
        if let Some(path) = &cli.worker_public_key {
            let pem = std::fs::read_to_string(path).map_err(|error| CliError {
                code: 1,
                message: format!("{}: {error}", path.display()),
            })?;
            runner = runner.with_worker_key_pem(&pem).map_err(|error| CliError {
                code: 1,
                message: error.to_string(),
            })?;
        }
        let root = cli.root.clone();
        runner = runner.with_grant_source(std::sync::Arc::new(move || {
            gts_kernel::App::open(&root)
                .worker_grants()
                .map_err(|error| error.to_string())
        }));
        app = app.with_test_runner(std::sync::Arc::new(runner));
    }
    app.set_operation_id(cli.operation_id.clone());
    match &cli.command {
        Command::Init {
            name,
            kind,
            profile,
        } => {
            let graph = app
                .init(name, (*kind).into(), (*profile).into())
                .map_err(map_app)?;
            emit(cli.json, &graph)?;
        }
        Command::Export { output, compress } => {
            let report = if *compress {
                app.export_bundle_compressed(output)
            } else {
                app.export_bundle(output)
            }
            .map_err(map_app)?;
            emit(cli.json, &report)?;
        }
        Command::SignBundle {
            bundle,
            signing_key,
        } => {
            emit(
                cli.json,
                &app.sign_bundle(bundle, signing_key).map_err(map_app)?,
            )?;
        }
        Command::SignFile {
            file,
            signing_key,
            signature,
        } => {
            emit(
                cli.json,
                &app.sign_file(file, signing_key, signature.as_deref())
                    .map_err(map_app)?,
            )?;
        }
        Command::VerifyFile {
            file,
            public_key,
            signature,
        } => {
            let report = app
                .verify_file(file, public_key, signature.as_deref())
                .map_err(map_app)?;
            emit(cli.json, &report)?;
            if !report.ok {
                return Err(CliError {
                    code: 1,
                    message: String::new(),
                });
            }
        }
        Command::Artifact { command } => match command {
            ArtifactCommand::Plan {
                bundles,
                public_keys,
            } => {
                let trusts = bundle_trusts(bundles.clone(), public_keys.clone())?;
                emit(
                    cli.json,
                    &app.artifact_retention_plan(&trusts).map_err(map_app)?,
                )?;
            }
            ArtifactCommand::Prune {
                bundles,
                public_keys,
                apply,
                reason,
                details,
                actor,
            } => {
                let trusts = bundle_trusts(bundles.clone(), public_keys.clone())?;
                if !apply {
                    emit(
                        cli.json,
                        &app.artifact_retention_plan(&trusts).map_err(map_app)?,
                    )?;
                } else {
                    let reason = reason.clone().ok_or_else(|| CliError {
                        code: 2,
                        message: "artifact prune --apply requires --reason".into(),
                    })?;
                    let actor = actor.as_ref().ok_or_else(|| CliError {
                        code: 2,
                        message: "artifact prune --apply requires --actor".into(),
                    })?;
                    let report = if let Some(token) = actor.capability() {
                        let details = details.as_deref().ok_or_else(|| CliError {
                            code: 2,
                            message: "artifact prune capability requires --details".into(),
                        })?;
                        app.artifact_gc_apply_with_capability(
                            &actor.identity(),
                            token,
                            details,
                            &trusts,
                            &reason,
                        )
                    } else {
                        app.artifact_gc_apply(&actor.identity(), &trusts, &reason)
                    }
                    .map_err(map_app)?;
                    emit(cli.json, &report)?;
                }
            }
        },
        Command::VerifyBundle { bundle, public_key } => {
            let report = app
                .verify_bundle_with_public_key(bundle, public_key.as_deref())
                .map_err(map_app)?;
            emit(cli.json, &report)?;
            if !report.ok {
                return Err(CliError {
                    code: 1,
                    message: String::new(),
                });
            }
        }
        Command::Federate {
            node,
            bundle,
            public_key,
            actor,
        } => {
            let report = if let Some(token) = actor.capability.as_deref() {
                app.federate_bundle_with_capability(
                    &actor.identity(),
                    node,
                    bundle,
                    public_key,
                    token,
                )
            } else {
                app.federate_bundle(&actor.identity(), node, bundle, public_key)
            }
            .map_err(map_app)?;
            emit(cli.json, &report)?;
        }
        Command::Snapshot {
            node,
            file,
            summary,
            actor,
        } => {
            let report = if let Some(token) = actor.capability.as_deref() {
                app.attest_snapshot_with_capability(&actor.identity(), node, file, summary, token)
            } else {
                app.attest_snapshot(&actor.identity(), node, file, summary)
            }
            .map_err(map_app)?;
            emit(cli.json, &report)?;
        }
        Command::Effect { command } => match command {
            EffectCommand::Prepare {
                node,
                argv,
                rollback,
                timeout,
                actor,
            } => {
                let command: Vec<String> =
                    serde_json::from_str(argv).map_err(|error| CliError {
                        code: 2,
                        message: format!("invalid effect argv JSON: {error}"),
                    })?;
                let report = app
                    .prepare_effect(&actor.identity(), node, command, rollback, *timeout)
                    .map_err(map_app)?;
                emit(cli.json, &report)?;
            }
            EffectCommand::Execute {
                id,
                digest,
                gate,
                actor,
            } => {
                let report = if let Some(token) = actor.capability.as_deref() {
                    app.execute_effect_with_capability(&actor.identity(), id, digest, gate, token)
                } else {
                    app.execute_effect(&actor.identity(), id, digest, gate)
                }
                .map_err(map_app)?;
                emit(cli.json, &report)?;
            }
        },
        Command::Worktree { command } => match command {
            WorktreeCommand::Allocate {
                node,
                session,
                actor,
            } => {
                let report = app
                    .allocate_worktree(&actor.identity(), node, session)
                    .map_err(map_app)?;
                emit(cli.json, &report)?;
            }
            WorktreeCommand::Sync {
                node,
                session,
                actor,
            } => {
                let report = app
                    .sync_worktree(&actor.identity(), node, session)
                    .map_err(map_app)?;
                emit(cli.json, &report)?;
            }
            WorktreeCommand::Reconcile {
                node,
                session,
                strategy,
                actor,
            } => {
                let strategy =
                    gts_kernel::WorktreeConflictStrategy::parse(strategy).map_err(map_app)?;
                let report = app
                    .reconcile_worktree_with_strategy(&actor.identity(), node, session, strategy)
                    .map_err(map_app)?;
                emit(cli.json, &report)?;
            }
        },
        Command::Req { command } => match command {
            ReqCommand::Add {
                text,
                priority,
                actor,
            } => {
                let value = app
                    .add_requirement(&actor.identity(), text, priority)
                    .map_err(map_app)?;
                emit(cli.json, &value)?;
            }
            ReqCommand::Clarify {
                id,
                question,
                answer,
                actor,
            } => {
                app.clarify_requirement(&actor.identity(), id, question, answer)
                    .map_err(map_app)?;
                emit(
                    cli.json,
                    &serde_json::json!({"requirement": id, "clarified": true}),
                )?;
            }
        },
        Command::Scenario { command } => match command {
            ScenarioCommand::Add {
                requirement,
                given,
                when,
                then,
                actor,
            } => {
                let value = app
                    .add_scenario(&actor.identity(), requirement, given, when, then)
                    .map_err(map_app)?;
                emit(cli.json, &value)?;
            }
        },
        Command::Node { command } => match command {
            NodeCommand::Add {
                text,
                implements,
                artifact,
                depends_on,
                actor,
            } => {
                let value = app
                    .add_node(
                        &actor.identity(),
                        text,
                        split(implements),
                        artifact.clone(),
                        split_opt(depends_on),
                    )
                    .map_err(map_app)?;
                emit(cli.json, &value)?;
            }
        },
        Command::Test { command } => match command {
            TestCommand::Add {
                text,
                node,
                verifies,
                scenario,
                runner,
                file,
                selector,
                external,
                custom_argv,
                timeout,
                actor,
            } => {
                let verifies = match verifies {
                    Some(value) => split(value),
                    None => scenario
                        .iter()
                        .flat_map(|item| split(item))
                        .map(|id| id.split("-S").next().unwrap().to_string())
                        .collect(),
                };
                let custom = custom_argv
                    .as_ref()
                    .map(|raw| serde_json::from_str::<Vec<String>>(raw))
                    .transpose()
                    .map_err(|error| rejected(format!("invalid custom argv: {error}")))?
                    .unwrap_or_default();
                let value = app
                    .add_test(
                        &actor.identity(),
                        NewTest {
                            text: text.clone(),
                            node: node.clone(),
                            verifies,
                            scenarios: scenario.iter().flat_map(|item| split(item)).collect(),
                            runner: (*runner).into(),
                            file: file.clone(),
                            selector: selector.clone(),
                            external: *external,
                            custom_argv: custom,
                            timeout_secs: *timeout,
                        },
                    )
                    .map_err(map_app)?;
                emit(cli.json, &value)?;
            }
        },
        Command::Gate { command } => match command {
            GateCommand::Add {
                node,
                operation,
                scope,
                actor,
            } => {
                let value = app
                    .add_gate(&actor.identity(), node, operation, scope)
                    .map_err(map_app)?;
                emit(cli.json, &value)?;
            }
        },
        Command::Delivery { command } => match command {
            DeliveryCommand::Set {
                final_artifacts,
                global_acceptance,
                non_goals,
                constraints,
                reversibility,
                actor,
            } => {
                let delivery = DeliveryDefinition {
                    final_artifacts: split_opt(final_artifacts),
                    global_acceptance: split_opt(global_acceptance),
                    non_goals: split_opt(non_goals),
                    constraints: split_opt(constraints),
                    reversibility: split_opt(reversibility),
                };
                app.set_delivery(&actor.identity(), delivery)
                    .map_err(map_app)?;
                emit(cli.json, &serde_json::json!({"delivery": "updated"}))?;
            }
        },
        Command::Scope { command } => match command {
            ScopeCommand::Set {
                include,
                exclude,
                reinclude,
                actor,
            } => {
                let scope = app
                    .update_scope(
                        &actor.identity(),
                        include.as_ref().map(|value| split(value)),
                        exclude.as_ref().map(|value| split(value)),
                        reinclude.as_ref().map(|value| split(value)),
                    )
                    .map_err(map_app)?;
                emit(cli.json, &scope)?;
            }
        },
        Command::Policy { command } => match command {
            PolicyCommand::Set { key, value, actor } => {
                let value = match value.as_str() {
                    "true" => true,
                    "false" => false,
                    _ => return Err(rejected("policy value must be true or false")),
                };
                let policy = app
                    .set_policy(&actor.identity(), (*key).into(), value)
                    .map_err(map_app)?;
                emit(cli.json, &policy)?;
            }
        },
        Command::Session { command } => match command {
            SessionCommand::Wait { session } => {
                emit(cli.json, &app.session_wait(session).map_err(map_app)?)?
            }
            SessionCommand::Cancel {
                session,
                reason,
                actor,
            } => emit_event(
                cli,
                app.cancel_session(&actor.identity(), session, reason)
                    .map_err(map_app)?,
            )?,
            SessionCommand::Timeout {
                session,
                reason,
                actor,
            } => emit_event(
                cli,
                app.timeout_session(&actor.identity(), session, reason)
                    .map_err(map_app)?,
            )?,
        },
        Command::Escalate {
            node,
            reason,
            impact,
            options,
            actor,
        } => emit_event(
            cli,
            app.escalate(&actor.identity(), node, reason, impact, split(options))
                .map_err(map_app)?,
        )?,
        Command::Escalation { command } => match command {
            EscalationCommand::Resolve {
                id,
                decision,
                details,
                actor,
            } => emit_event(
                cli,
                app.resolve_escalation_with_capability(
                    &actor.identity(),
                    actor.capability(),
                    details.as_deref().unwrap_or(""),
                    id,
                    decision,
                )
                .map_err(map_app)?,
            )?,
        },
        Command::Plan { command } => match command {
            PlanCommand::Revise {
                reason,
                summary,
                details,
                actor,
            } => emit_event(
                cli,
                app.revise_plan_with_capability(
                    &actor.identity(),
                    actor.capability(),
                    details.as_deref().unwrap_or(""),
                    reason,
                    summary,
                )
                .map_err(map_app)?,
            )?,
        },
        Command::Cycle { command } => match command {
            CycleCommand::Close {
                reason,
                details,
                actor,
            } => emit_event(
                cli,
                app.cycle_close_with_capability(
                    &actor.identity(),
                    actor.capability(),
                    details.as_deref().unwrap_or(""),
                    reason,
                )
                .map_err(map_app)?,
            )?,
            CycleCommand::Renew {
                name,
                kind,
                profile,
                actor,
            } => {
                let challenge = app
                    .cycle_renewal_challenge(
                        &actor.identity(),
                        name,
                        (*kind).into(),
                        (*profile).into(),
                    )
                    .map_err(map_app)?;
                emit(
                    cli.json,
                    &app.cycle_renew_with_capability(
                        &actor.identity(),
                        &challenge.token,
                        &challenge.details,
                        name,
                        (*kind).into(),
                        (*profile).into(),
                    )
                    .map_err(map_app)?,
                )?
            }
        },
        Command::Start {
            node,
            lease,
            lease_use,
            actor,
        } => {
            let event = match (lease, lease_use) {
                (Some(lease), Some(proof)) => {
                    let lease: gts_kernel::WorkLease = read_json(lease)?;
                    let proof: gts_kernel::WorkLeaseUse = read_json(proof)?;
                    app.start_with_lease(
                        &actor.identity(),
                        node,
                        gts_kernel::WorkLeaseExecution { lease, proof },
                    )
                }
                (None, None) => app.start(&actor.identity(), node),
                _ => Err(gts_kernel::AppError::Rejected(
                    "--lease and --lease-use must be supplied together".into(),
                )),
            }
            .map_err(map_app)?;
            emit_event(cli, event)?
        }
        Command::Worker { command } => match command {
            WorkerCommand::Enroll {
                principal,
                worker_key,
                actions,
                run_id,
                node,
                ttl_seconds,
                out,
                actor,
            } => {
                let worker_public_key =
                    std::fs::read_to_string(worker_key).map_err(|error| CliError {
                        code: 1,
                        message: format!("{}: {error}", worker_key.display()),
                    })?;
                let actions = actions
                    .split(',')
                    .map(str::trim)
                    .filter(|action| !action.is_empty())
                    .map(str::to_string)
                    .collect();
                let (grant, _) = app
                    .enroll_worker(
                        &actor.identity(),
                        gts_kernel::WorkerGrantRequest {
                            principal: principal.clone(),
                            worker_public_key,
                            actions,
                            run_id: run_id.clone(),
                            node: node.clone(),
                            ttl_seconds: *ttl_seconds,
                        },
                    )
                    .map_err(map_app)?;
                write_json_new(out, &grant)?;
                if cli.json {
                    emit(
                        true,
                        &serde_json::json!({
                            "grant_id": grant.claim.grant_id,
                            "principal": grant.claim.principal,
                            "path": out.display().to_string(),
                        }),
                    )?;
                } else {
                    println!("{}", out.display());
                }
            }
            WorkerCommand::Revoke {
                grant,
                reason,
                actor,
            } => {
                let grant: gts_kernel::WorkerGrant = read_json(grant)?;
                let event = app
                    .revoke_worker(&actor.identity(), &grant.claim.grant_id, reason)
                    .map_err(map_app)?;
                emit_event(cli, event)?;
            }
        },
        Command::Lease { command } => match command {
            LeaseCommand::Rotate { actor } => {
                let event = app
                    .rotate_authority_key(&actor.identity())
                    .map_err(map_app)?;
                emit_event(cli, event)?;
            }
            LeaseCommand::Revoke {
                lease,
                reason,
                actor,
            } => {
                let lease: gts_kernel::WorkLease = read_json(lease)?;
                let event = app
                    .revoke_work_lease(&actor.identity(), &lease, reason)
                    .map_err(map_app)?;
                emit_event(cli, event)?;
            }
            LeaseCommand::Issue {
                node,
                worker,
                worker_session,
                worker_key,
                actions,
                ttl_seconds,
                out,
                actor,
            } => {
                let worker_public_key =
                    std::fs::read_to_string(worker_key).map_err(|error| CliError {
                        code: 1,
                        message: format!("{}: {error}", worker_key.display()),
                    })?;
                let actions: Vec<String> = actions
                    .split(',')
                    .map(str::trim)
                    .filter(|action| !action.is_empty())
                    .map(str::to_string)
                    .collect();
                let lease = app
                    .issue_work_lease(
                        &actor.identity(),
                        gts_kernel::WorkLeaseRequest {
                            node: node.clone(),
                            worker: worker.clone(),
                            worker_session: worker_session.clone(),
                            worker_public_key,
                            actions,
                            ttl_seconds: *ttl_seconds,
                        },
                    )
                    .map_err(map_app)?;
                write_json_new(out, &lease)?;
                if cli.json {
                    emit(
                        true,
                        &serde_json::json!({
                            "lease_id": lease.claim.lease_id,
                            "node": lease.claim.node,
                            "round": lease.claim.round,
                            "path": out.display().to_string(),
                        }),
                    )?;
                } else {
                    println!("{}", out.display());
                }
            }
        },
        Command::Produce { node, actor } => {
            emit_event(cli, app.produce(&actor.identity(), node).map_err(map_app)?)?
        }
        Command::Review {
            node,
            verdict,
            report,
            attestation,
            actor,
        } => {
            let event = match attestation {
                Some(path) => {
                    let text =
                        std::fs::read_to_string(path.as_path()).map_err(|error| CliError {
                            code: 1,
                            message: format!("{}: {error}", path.display()),
                        })?;
                    let attestation: gts_kernel::ReviewAttestation = serde_json::from_str(&text)
                        .map_err(|error| CliError {
                            code: 1,
                            message: format!("{}: {error}", path.display()),
                        })?;
                    app.review_with_attestation(
                        &actor.identity(),
                        actor.capability(),
                        node,
                        (*verdict).into(),
                        report,
                        &attestation,
                    )
                }
                None => app.review_with_capability(
                    &actor.identity(),
                    actor.capability(),
                    node,
                    (*verdict).into(),
                    report,
                ),
            }
            .map_err(map_app)?;
            emit_event(cli, event)?
        }
        Command::Block {
            node,
            reason,
            actor,
        } => emit_event(
            cli,
            app.block(&actor.identity(), node, reason)
                .map_err(map_app)?,
        )?,
        Command::Retry { node, actor } => {
            emit_event(cli, app.retry(&actor.identity(), node).map_err(map_app)?)?
        }
        Command::Red { test, actor } => {
            let (_event, data) = app
                .red_with_capability(&actor.identity(), actor.capability(), test)
                .map_err(map_app)?;
            emit(
                cli.json,
                &serde_json::json!({"test": test, "exit_code": data.exit_code, "red": true}),
            )?;
        }
        Command::Observe { test, actor } => {
            let (_event, data) = app
                .observe_with_capability(&actor.identity(), actor.capability(), test)
                .map_err(map_app)?;
            emit(
                cli.json,
                &serde_json::json!({"test": test, "exit_code": data.exit_code, "green": data.exit_code == 0, "tree_sha256": data.tree_sha256}),
            )?;
            if data.exit_code != 0 {
                return Err(CliError {
                    code: 1,
                    message: String::new(),
                });
            }
        }
        Command::Semantic { command } => match command {
            SemanticCommand::Record { report, actor } => emit_event(
                cli,
                app.semantic_record_with_capability(&actor.identity(), actor.capability(), report)
                    .map_err(map_app)?,
            )?,
            SemanticCommand::Run {
                argv,
                report,
                timeout,
                actor,
            } => {
                let argv: Vec<String> = serde_json::from_str(argv)
                    .map_err(|error| rejected(format!("invalid semantic argv JSON: {error}")))?;
                emit_event(
                    cli,
                    app.semantic_run_with_capability(
                        &actor.identity(),
                        actor.capability(),
                        argv,
                        report,
                        Duration::from_secs(*timeout),
                    )
                    .map_err(map_app)?,
                )?;
            }
            SemanticCommand::Exempt {
                frs,
                reason,
                owner,
                actor,
            } => emit_event(
                cli,
                app.semantic_exempt_with_capability(
                    &actor.identity(),
                    actor.capability(),
                    split(frs),
                    reason,
                    owner,
                )
                .map_err(map_app)?,
            )?,
            SemanticCommand::Review {
                provider,
                mutant,
                disposition,
                reason,
                reviewed_by,
                actor,
            } => emit_event(
                cli,
                app.semantic_review_with_capability(
                    &actor.identity(),
                    actor.capability(),
                    provider,
                    mutant,
                    (*disposition).into(),
                    reason,
                    reviewed_by,
                )
                .map_err(map_app)?,
            )?,
        },
        Command::Approve {
            gate,
            approved_by,
            details,
            actor,
        } => emit_event(
            cli,
            app.approve_with_capability(
                &actor.identity(),
                actor.capability(),
                details.as_deref().unwrap_or(""),
                gate,
                approved_by,
            )
            .map_err(map_app)?,
        )?,
        Command::Check | Command::DeliveryCheck => {
            let report = app.check().map_err(map_app)?;
            emit(cli.json, &report)?;
            if !report.ok {
                return Err(CliError {
                    code: 1,
                    message: String::new(),
                });
            }
        }
        Command::Report { proof } => {
            if *proof {
                emit(cli.json, &app.proof_report().map_err(map_app)?)?;
            } else {
                emit(cli.json, &app.report().map_err(map_app)?)?;
            }
        }
        Command::Next => emit(cli.json, &app.next().map_err(map_app)?)?,
        Command::Doctor => {
            let report = app.doctor().map_err(map_app)?;
            emit(cli.json, &report)?;
            if !report.ok {
                return Err(CliError {
                    code: 1,
                    message: String::new(),
                });
            }
        }
        Command::Journal { dir } => {
            let dir = dir
                .clone()
                .or_else(|| cli.worker_journal.clone())
                .ok_or_else(|| CliError {
                    code: 1,
                    message: "journal directory required: pass --dir or --worker-journal".into(),
                })?;
            let status = crate::journal::status(&crate::journal::JournalConfig::new(dir)).map_err(
                |error| CliError {
                    code: 1,
                    message: error,
                },
            )?;
            emit(cli.json, &status)?;
        }
        Command::Audit { output } => {
            let report = app.audit_report().map_err(map_app)?;
            let mut value = serde_json::to_value(&report).map_err(|error| CliError {
                code: 1,
                message: error.to_string(),
            })?;
            if let Some(dir) = &cli.worker_journal {
                let status =
                    crate::journal::status(&crate::journal::JournalConfig::new(dir.clone()))
                        .map_err(|error| CliError {
                            code: 1,
                            message: error,
                        })?;
                value["journal"] = serde_json::to_value(status).map_err(|error| CliError {
                    code: 1,
                    message: error.to_string(),
                })?;
            }
            match output {
                Some(path) => {
                    let target = if path.is_absolute() {
                        path.clone()
                    } else {
                        cli.root.join(path)
                    };
                    write_json_new(&target, &value)?;
                    emit(
                        cli.json,
                        &serde_json::json!({
                            "path": target.display().to_string(),
                            "events": report.events.len(),
                            "artifacts": report.artifacts.len(),
                        }),
                    )?;
                }
                None => emit(cli.json, &value)?,
            }
        }
        Command::Checkpoint { command } => match command {
            CheckpointCommand::Create { output } => {
                let checkpoint = app.checkpoint().map_err(map_app)?;
                write_json_new(output, &checkpoint)?;
                emit(
                    cli.json,
                    &serde_json::json!({
                        "path": output.display().to_string(),
                        "run_id": checkpoint.claim.run_id,
                        "seq": checkpoint.claim.seq,
                        "event_head": checkpoint.claim.event_head,
                    }),
                )?;
            }
            CheckpointCommand::Verify {
                checkpoint,
                authority_key,
                witnesses,
                witness_threshold,
            } => {
                let checkpoint: gts_identity::Checkpoint = read_json(checkpoint)?;
                gts_identity::verify_checkpoint(&checkpoint).map_err(|error| CliError {
                    code: 1,
                    message: format!("FAIL: {error}"),
                })?;
                if let Some(path) = authority_key {
                    let pem = std::fs::read_to_string(path).map_err(|error| CliError {
                        code: 1,
                        message: format!("{}: {error}", path.display()),
                    })?;
                    let expected =
                        gts_identity::verifying_key_from_pem(&pem).map_err(|error| CliError {
                            code: 1,
                            message: error.to_string(),
                        })?;
                    let actual = gts_identity::verifying_key_from_pem(
                        &checkpoint.claim.authority_public_key,
                    )
                    .map_err(|error| CliError {
                        code: 1,
                        message: error.to_string(),
                    })?;
                    if expected != actual {
                        return Err(CliError {
                            code: 1,
                            message: "FAIL: checkpoint authority key does not match".into(),
                        });
                    }
                }
                let (witness_ok, witness_count) =
                    verify_checkpoint_witnesses(&checkpoint, witnesses, *witness_threshold)?;
                emit(
                    cli.json,
                    &serde_json::json!({
                        "ok": true,
                        "run_id": checkpoint.claim.run_id,
                        "seq": checkpoint.claim.seq,
                        "event_head": checkpoint.claim.event_head,
                        "witness_ok": witness_ok,
                        "witness_count": witness_count,
                    }),
                )?;
            }
            CheckpointCommand::Witness {
                checkpoint,
                key,
                principal,
                output,
            } => {
                let checkpoint: gts_identity::Checkpoint = read_json(checkpoint)?;
                gts_identity::verify_checkpoint(&checkpoint).map_err(|error| CliError {
                    code: 1,
                    message: format!("FAIL: {error}"),
                })?;
                let pem = std::fs::read_to_string(key).map_err(|error| CliError {
                    code: 1,
                    message: format!("{}: {error}", key.display()),
                })?;
                let signing =
                    gts_identity::signing_key_from_pem(&pem).map_err(|error| CliError {
                        code: 1,
                        message: error.to_string(),
                    })?;
                let claim = gts_identity::CheckpointWitnessClaim {
                    checkpoint_sha256: gts_identity::checkpoint_sha256(&checkpoint).map_err(
                        |error| CliError {
                            code: 1,
                            message: error.to_string(),
                        },
                    )?,
                    principal: principal.clone(),
                    witness_public_key: gts_identity::public_key_pem(&signing.verifying_key())
                        .map_err(|error| CliError {
                            code: 1,
                            message: error.to_string(),
                        })?,
                    issued_at: gts_model::now(),
                };
                let witness =
                    gts_identity::sign_checkpoint_witness(&signing, claim).map_err(|error| {
                        CliError {
                            code: 1,
                            message: error.to_string(),
                        }
                    })?;
                write_json_new(output, &witness)?;
                emit(
                    cli.json,
                    &serde_json::json!({
                        "path": output.display().to_string(),
                        "principal": witness.claim.principal,
                        "checkpoint_sha256": witness.claim.checkpoint_sha256,
                    }),
                )?;
            }
        },
        Command::Workers => emit(cli.json, &app.worker_registry().map_err(map_app)?)?,
        Command::Status => emit(cli.json, &app.status().map_err(map_app)?)?,
        Command::Deliver { actor } => emit_event(
            cli,
            app.deliver_with_capability(&actor.identity(), actor.capability())
                .map_err(map_app)?,
        )?,
        Command::Reopen { reason, actor } => emit_event(
            cli,
            app.reopen_with_capability(&actor.identity(), actor.capability(), reason)
                .map_err(map_app)?,
        )?,
        Command::PluginHost | Command::Opencode { .. } | Command::Authority { .. } => {
            unreachable!("handled before application composition")
        }
    }
    Ok(())
}

fn dispatch_opencode(command: &OpencodeCommand, root: &Path, json: bool) -> Result<(), CliError> {
    match command {
        OpencodeCommand::Install {
            config,
            adapter,
            binary,
            dry_run,
        } => {
            let report = crate::opencode::install(&crate::opencode::InstallOptions {
                config: config.clone(),
                adapter: adapter.clone(),
                binary: binary.clone(),
                workspace: root.to_path_buf(),
                dry_run: *dry_run,
            })
            .map_err(|message| CliError { code: 1, message })?;
            emit(
                json,
                &serde_json::json!({
                    "ok": true,
                    "dry_run": dry_run,
                    "config": report.config.display().to_string(),
                    "adapter": report.adapter.display().to_string(),
                    "binary": report.binary.display().to_string(),
                    "backup": report.backup.map(|path| path.display().to_string()),
                    "created_plugin": report.created_plugin,
                    "created_review_agent": report.created_review_agent,
                }),
            )?;
        }
    }
    Ok(())
}

fn verify_checkpoint_witnesses(
    checkpoint: &gts_identity::Checkpoint,
    witnesses: &[PathBuf],
    threshold: usize,
) -> Result<(Option<bool>, usize), CliError> {
    if witnesses.is_empty() && threshold == 0 {
        return Ok((None, 0));
    }
    if threshold == 0 {
        return Err(CliError {
            code: 1,
            message: "FAIL: witness threshold must be positive".into(),
        });
    }
    let expected = gts_identity::checkpoint_sha256(checkpoint).map_err(|error| CliError {
        code: 1,
        message: error.to_string(),
    })?;
    let mut principals = std::collections::BTreeSet::new();
    let mut keys = std::collections::BTreeSet::new();
    let mut count = 0;
    for path in witnesses {
        let witness: gts_identity::CheckpointWitness = read_json(path)?;
        gts_identity::verify_checkpoint_witness(&witness).map_err(|error| CliError {
            code: 1,
            message: format!("{}: {error}", path.display()),
        })?;
        if witness.claim.checkpoint_sha256 != expected
            || !principals.insert(witness.claim.principal.clone())
            || !keys.insert(witness.claim.witness_public_key.clone())
        {
            continue;
        }
        count += 1;
    }
    let ok = count >= threshold;
    if !ok {
        return Err(CliError {
            code: 1,
            message: format!("FAIL: witness quorum not met: {count} valid of {threshold} required"),
        });
    }
    Ok((Some(ok), count))
}

fn dispatch_authority(command: &AuthorityCommand, json: bool) -> Result<(), CliError> {
    let map = |error: crate::authority::AuthorityError| CliError {
        code: 1,
        message: error.to_string(),
    };
    match command {
        AuthorityCommand::Create {
            name,
            kind,
            profile,
            authority_root,
        } => {
            let authority =
                crate::authority::MultiRunAuthority::open(authority_root).map_err(map)?;
            let run = authority
                .create_run(name, (*kind).into(), (*profile).into())
                .map_err(map)?;
            emit(json, &run)?;
        }
        AuthorityCommand::List { authority_root } => {
            let authority =
                crate::authority::MultiRunAuthority::open(authority_root).map_err(map)?;
            emit(json, &authority.list_runs().map_err(map)?)?;
        }
    }
    Ok(())
}

fn run_plugin_host(root: &PathBuf) -> Result<(), CliError> {
    let runtime = crate::Runtime::open(root).map_err(|error| CliError {
        code: error.exit_code(),
        message: format!("FAIL: {error}"),
    })?;
    let stdin = std::io::stdin();
    let stdout = std::io::stdout();
    runtime
        .serve_plugin_host(stdin.lock(), stdout.lock())
        .map_err(|error| CliError {
            code: error.exit_code(),
            message: format!("ERROR: {error}"),
        })
}

fn emit_event(cli: &Cli, event: Event) -> Result<(), CliError> {
    emit(cli.json, &event)
}

fn emit(json: bool, value: &impl serde::Serialize) -> Result<(), CliError> {
    if json {
        println!(
            "{}",
            serde_json::to_string_pretty(value).map_err(|error| rejected(error.to_string()))?
        );
    } else {
        println!(
            "{}",
            serde_json::to_string(value).map_err(|error| rejected(error.to_string()))?
        );
    }
    Ok(())
}

fn split(value: &str) -> Vec<String> {
    value
        .split(',')
        .map(str::trim)
        .filter(|item| !item.is_empty())
        .map(str::to_string)
        .collect()
}

fn bundle_trusts(
    bundles: Vec<PathBuf>,
    public_keys: Vec<PathBuf>,
) -> Result<Vec<gts_kernel::BundleTrust>, CliError> {
    if bundles.len() != public_keys.len() {
        return Err(CliError {
            code: 2,
            message: "--bundle and --public-key must be paired".into(),
        });
    }
    Ok(bundles
        .into_iter()
        .zip(public_keys)
        .map(|(bundle, public_key)| gts_kernel::BundleTrust { bundle, public_key })
        .collect())
}

fn split_opt(value: &Option<String>) -> Vec<String> {
    value.as_deref().map(split).unwrap_or_default()
}

fn read_json<T: serde::de::DeserializeOwned>(path: &std::path::Path) -> Result<T, CliError> {
    let text = std::fs::read_to_string(path).map_err(|error| CliError {
        code: 1,
        message: format!("{}: {error}", path.display()),
    })?;
    serde_json::from_str(&text).map_err(|error| CliError {
        code: 1,
        message: format!("{}: {error}", path.display()),
    })
}

fn write_json_new<T: serde::Serialize>(path: &std::path::Path, value: &T) -> Result<(), CliError> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|error| CliError {
            code: 1,
            message: format!("{}: {error}", parent.display()),
        })?;
    }
    let bytes = serde_json::to_vec_pretty(value).map_err(|error| CliError {
        code: 1,
        message: error.to_string(),
    })?;
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|error| CliError {
            code: 1,
            message: format!("{}: {error}", path.display()),
        })?;
    use std::io::Write;
    file.write_all(&bytes).map_err(|error| CliError {
        code: 1,
        message: format!("{}: {error}", path.display()),
    })?;
    file.sync_all().map_err(|error| CliError {
        code: 1,
        message: format!("{}: {error}", path.display()),
    })?;
    Ok(())
}

fn map_app(error: AppError) -> CliError {
    match error {
        AppError::Rejected(message) => rejected(message),
        AppError::Conflict => rejected("workspace changed during operation; retry"),
        AppError::Io(message) => CliError {
            code: 3,
            message: format!("ERROR: {message}"),
        },
        AppError::Evidence(gts_evidence::EvidenceError::Runner(message)) => CliError {
            code: 3,
            message: format!("ERROR: runner failed: {message}"),
        },
        AppError::Capability(error) => rejected(error.to_string()),
        other => rejected(other.to_string()),
    }
}

fn rejected(message: impl Into<String>) -> CliError {
    CliError {
        code: 1,
        message: format!("FAIL: {}", message.into()),
    }
}
