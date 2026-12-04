use super::*;

pub const RUN_SCHEMA: &str = "goodtime-spec/run/v1";
pub const EVENT_SCHEMA: &str = "goodtime-spec/events/v3";
pub const PROJECTION_VERSION: &str = "1";
pub const DEFAULT_TEST_TIMEOUT_SECS: u64 = 600;
pub const DEFAULT_EFFECT_TIMEOUT_SECS: u64 = 600;

#[derive(Debug, thiserror::Error)]
pub enum ModelError {
    #[error("{0}")]
    Invalid(String),
}

pub type Result<T> = std::result::Result<T, ModelError>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RunKind {
    Code,
    Docs,
    Research,
    Operation,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Profile {
    Light,
    Standard,
    Strict,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EvidenceSubjectKind {
    WorkspaceTree,
    ExternalSnapshot,
    FederatedBundle,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ActorRole {
    Meta,
    Object,
    Review,
    Operator,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActorIdentity {
    pub role: ActorRole,
    pub session: String,
}

impl ActorIdentity {
    pub fn validate(&self) -> Result<()> {
        if self.session.trim().is_empty() {
            return Err(ModelError::Invalid(
                "actor session must not be empty".into(),
            ));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    Pass,
    Fail,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RunnerKind {
    Unittest,
    Pytest,
    Go,
    Node,
    Custom,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SemanticKind {
    Mutation,
    Exemption,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SessionOutcome {
    Completed,
    Cancelled,
    TimedOut,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EvidenceStrength {
    Observed,
    Attested,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SemanticRun {
    pub argv: Vec<String>,
    pub exit_code: i32,
    pub output_sha256: String,
    pub output_truncated: bool,
    pub at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub worker_receipt: Option<gts_identity::WorkerReceipt>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SemanticDisposition {
    Equivalent,
    Accepted,
    TestGap,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Run {
    pub id: String,
    pub name: String,
    pub kind: RunKind,
    pub profile: Profile,
    pub workspace: String,
    pub created: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeliveryDefinition {
    pub final_artifacts: Vec<String>,
    pub global_acceptance: Vec<String>,
    pub non_goals: Vec<String>,
    pub constraints: Vec<String>,
    pub reversibility: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EvidenceScope {
    pub include: Vec<String>,
    pub exclude: Vec<String>,
    pub reinclude: Vec<String>,
}

impl Default for EvidenceScope {
    fn default() -> Self {
        Self {
            include: vec!["*".into()],
            exclude: Vec::new(),
            reinclude: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExecutionPolicy {
    pub allow_custom_runner: bool,
    pub allow_external_tests: bool,
    pub require_test_file: bool,
}

impl Default for ExecutionPolicy {
    fn default() -> Self {
        Self {
            allow_custom_runner: false,
            allow_external_tests: false,
            require_test_file: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Scenario {
    pub id: String,
    pub requirement: String,
    pub given: String,
    pub when: String,
    pub then: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Requirement {
    pub id: String,
    pub text: String,
    pub priority: String,
    pub clarified: bool,
    pub scenarios: Vec<Scenario>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Node {
    pub id: String,
    pub text: String,
    pub implements: Vec<String>,
    pub artifact: Option<String>,
    pub depends_on: Vec<String>,
    pub owner: ActorRole,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TestDecl {
    pub id: String,
    pub text: String,
    pub node: Option<String>,
    pub verifies: Vec<String>,
    pub scenarios: Vec<String>,
    pub runner: RunnerKind,
    pub file: Option<String>,
    pub selector: Option<String>,
    pub external: bool,
    pub custom_argv: Vec<String>,
    #[serde(default = "default_test_timeout_secs")]
    pub timeout_secs: u64,
}

fn default_test_timeout_secs() -> u64 {
    DEFAULT_TEST_TIMEOUT_SECS
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Gate {
    pub id: String,
    pub node: String,
    pub operation: String,
    pub scope: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunGraph {
    pub schema: String,
    pub run: Run,
    pub requirements: Vec<Requirement>,
    pub nodes: Vec<Node>,
    pub tests: Vec<TestDecl>,
    pub gates: Vec<Gate>,
    pub delivery: DeliveryDefinition,
    pub policy: ExecutionPolicy,
    pub scope: EvidenceScope,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ObservationData {
    pub test: String,
    pub argv: Vec<String>,
    pub exit_code: i32,
    pub tree_sha256: String,
    pub file_sha256: Option<String>,
    pub output_sha256: String,
    pub commit: Option<String>,
    pub dirty: BTreeMap<String, String>,
    pub scenarios_sha256: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub worker_receipt: Option<gts_identity::WorkerReceipt>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SemanticExemption {
    pub reason: String,
    pub owner: String,
}
