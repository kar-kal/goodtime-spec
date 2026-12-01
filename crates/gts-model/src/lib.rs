//! Core declarations and hash-chained facts for goodtime-spec.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

pub const RUN_SCHEMA: &str = "goodtime-spec/run/v1";
pub const EVENT_SCHEMA_V1: &str = "goodtime-spec/events/v1";
pub const EVENT_SCHEMA_V2: &str = "goodtime-spec/events/v2";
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
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SemanticExemption {
    pub reason: String,
    pub owner: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum EventBody {
    Started {
        node: String,
        round: u32,
    },
    Produced {
        node: String,
        round: u32,
    },
    Review {
        node: String,
        round: u32,
        verdict: Verdict,
        report: String,
        report_sha256: String,
        tree_sha256: String,
    },
    Observation(ObservationData),
    RedObservation(ObservationData),
    Semantic {
        provider: String,
        kind: SemanticKind,
        frs: Vec<String>,
        tree_sha256: String,
        report_sha256: String,
        report: String,
        strength: EvidenceStrength,
        #[serde(default)]
        run: Option<SemanticRun>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        exemption: Option<SemanticExemption>,
    },
    SemanticReviewed {
        provider: String,
        mutant: String,
        tree_sha256: String,
        disposition: SemanticDisposition,
        reason: String,
        reviewed_by: String,
    },
    Approved {
        gate: String,
        approved_by: String,
    },
    Blocked {
        node: String,
        reason: String,
    },
    Retried {
        node: String,
        round: u32,
    },
    Reopened {
        reason: String,
    },
    SessionStarted {
        session: String,
        node: String,
        round: u32,
        parent: String,
    },
    SessionFinished {
        session: String,
        node: String,
        round: u32,
        outcome: SessionOutcome,
        reason: String,
    },
    Escalated {
        id: String,
        node: String,
        reason: String,
        impact: String,
        options: Vec<String>,
    },
    EscalationResolved {
        id: String,
        node: String,
        decision: String,
        approved_by: String,
    },
    PlanRevised {
        id: String,
        reason: String,
        summary: String,
    },
    CycleClosed {
        run_id: String,
        reason: String,
        archive: String,
    },
    ArtifactsPruned {
        hashes: Vec<String>,
        reason: String,
        #[serde(default)]
        trash_path: Option<String>,
    },
    DeclarationMutated {
        summary: String,
    },
    FederatedAttested {
        node: String,
        round: u32,
        subject_kind: EvidenceSubjectKind,
        subject_run_id: String,
        bundle_sha256: String,
        manifest_sha256: String,
        merkle_root: String,
        public_key_sha256: String,
        tree_sha256: String,
    },
    SnapshotAttested {
        node: String,
        round: u32,
        subject_kind: EvidenceSubjectKind,
        snapshot_path: String,
        snapshot_sha256: String,
        tree_sha256: String,
        summary: String,
    },
    EffectPrepared {
        id: String,
        node: String,
        command: Vec<String>,
        effect_sha256: String,
        rollback_hint: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        timeout_secs: Option<u64>,
    },
    EffectExecuted {
        id: String,
        node: String,
        effect_sha256: String,
        gate: String,
        exit_code: i32,
        output_sha256: String,
    },
    WorktreeAssigned {
        node: String,
        session: String,
        path: String,
        branch: String,
        base_commit: String,
    },
    WorktreeReconciled {
        node: String,
        session: String,
        path: String,
        merged_commit: String,
        tree_sha256: String,
    },
    WorktreeConflictDetected {
        node: String,
        session: String,
        path: String,
        branch: String,
        conflicted_files: Vec<String>,
    },
    WorktreeConflictResolved {
        node: String,
        session: String,
        path: String,
        branch: String,
        strategy: String,
        conflicted_files: Vec<String>,
    },
    PolicyChanged {
        key: String,
        old_value: bool,
        new_value: bool,
    },
    Delivered,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Event {
    pub seq: u64,
    pub at: String,
    pub actor: ActorIdentity,
    pub body: EventBody,
    #[serde(default)]
    pub operation_id: Option<String>,
    pub hash: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EventLog {
    pub schema: String,
    pub run_id: String,
    pub events: Vec<Event>,
}

impl EventLog {
    pub fn empty(run_id: impl Into<String>) -> Self {
        Self {
            schema: EVENT_SCHEMA.into(),
            run_id: run_id.into(),
            events: Vec::new(),
        }
    }

    pub fn append(&mut self, actor: ActorIdentity, body: EventBody) -> Result<Event> {
        self.append_with_operation(actor, body, None)
    }

    pub fn append_with_operation(
        &mut self,
        actor: ActorIdentity,
        body: EventBody,
        operation_id: Option<String>,
    ) -> Result<Event> {
        if self.schema != EVENT_SCHEMA {
            return Err(ModelError::Invalid(format!(
                "cannot append to legacy event schema {}; run gts migrate",
                self.schema
            )));
        }
        actor.validate()?;
        let seq = self.events.len() as u64 + 1;
        let prev = self
            .events
            .last()
            .map(|event| event.hash.as_str())
            .unwrap_or("");
        let at = Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
        let mut event = Event {
            seq,
            at,
            actor,
            body,
            operation_id,
            hash: String::new(),
        };
        event.hash = event.compute_hash(prev, &self.run_id);
        self.events.push(event.clone());
        Ok(event)
    }

    pub fn validate(&self, run_id: &str) -> Result<()> {
        if self.schema != EVENT_SCHEMA
            && self.schema != EVENT_SCHEMA_V1
            && self.schema != EVENT_SCHEMA_V2
        {
            return Err(ModelError::Invalid(format!(
                "event schema must be {EVENT_SCHEMA}, {EVENT_SCHEMA_V2}, or {EVENT_SCHEMA_V1}"
            )));
        }
        if self.run_id != run_id {
            return Err(ModelError::Invalid(format!(
                "event run id must be {run_id}"
            )));
        }
        let legacy = self.schema != EVENT_SCHEMA;
        let mut prev = "";
        for (index, event) in self.events.iter().enumerate() {
            let expected_seq = index as u64 + 1;
            if event.seq != expected_seq {
                return Err(ModelError::Invalid(format!(
                    "event {} has seq {}, expected {expected_seq}",
                    index + 1,
                    event.seq
                )));
            }
            event.actor.validate()?;
            let computed = if legacy {
                event.compute_hash_v2(prev)
            } else {
                event.compute_hash(prev, &self.run_id)
            };
            if event.hash != computed {
                return Err(ModelError::Invalid(format!(
                    "event {} hash chain is broken",
                    event.seq
                )));
            }
            prev = &event.hash;
        }
        Ok(())
    }

    pub fn rehash(&mut self, run_id: &str) -> Result<()> {
        if self.run_id != run_id {
            return Err(ModelError::Invalid(format!(
                "event run id must be {run_id}"
            )));
        }
        self.validate(run_id)?;
        let mut prev = String::new();
        for event in &mut self.events {
            let hash = event.compute_hash(&prev, run_id);
            event.hash = hash.clone();
            prev = hash;
        }
        self.schema = EVENT_SCHEMA.into();
        Ok(())
    }
}

impl Event {
    fn compute_hash(&self, prev: &str, run_id: &str) -> String {
        #[derive(Serialize)]
        struct Chain<'a> {
            run_id: &'a str,
            prev: &'a str,
            seq: u64,
            at: &'a str,
            actor: &'a ActorIdentity,
            body: &'a EventBody,
            operation_id: &'a Option<String>,
        }
        let chain = Chain {
            run_id,
            prev,
            seq: self.seq,
            at: &self.at,
            actor: &self.actor,
            body: &self.body,
            operation_id: &self.operation_id,
        };
        let bytes = serde_json::to_vec(&chain).expect("event serialization cannot fail");
        format!("{:x}", Sha256::digest(bytes))
    }

    fn compute_hash_v2(&self, prev: &str) -> String {
        #[derive(Serialize)]
        struct Chain<'a> {
            prev: &'a str,
            seq: u64,
            at: &'a str,
            actor: &'a ActorIdentity,
            body: &'a EventBody,
            operation_id: &'a Option<String>,
        }
        let chain = Chain {
            prev,
            seq: self.seq,
            at: &self.at,
            actor: &self.actor,
            body: &self.body,
            operation_id: &self.operation_id,
        };
        let bytes = serde_json::to_vec(&chain).expect("event serialization cannot fail");
        format!("{:x}", Sha256::digest(bytes))
    }
}

impl RunGraph {
    pub fn new(run: Run) -> Self {
        Self {
            schema: RUN_SCHEMA.into(),
            run,
            requirements: Vec::new(),
            nodes: Vec::new(),
            tests: Vec::new(),
            gates: Vec::new(),
            delivery: DeliveryDefinition::default(),
            policy: ExecutionPolicy::default(),
            scope: EvidenceScope::default(),
        }
    }

    pub fn validate(&self) -> Result<()> {
        if self.schema != RUN_SCHEMA {
            return Err(ModelError::Invalid(format!(
                "run schema must be {RUN_SCHEMA}"
            )));
        }
        validate_run_id(&self.run.id)?;
        if self.run.name.trim().is_empty() || self.run.workspace.trim().is_empty() {
            return Err(ModelError::Invalid(
                "run name and workspace must not be empty".into(),
            ));
        }
        if !is_timestamp(&self.run.created) {
            return Err(ModelError::Invalid("run.created must be RFC3339".into()));
        }
        if self.scope.include.is_empty()
            || self
                .scope
                .include
                .iter()
                .any(|pattern| pattern.trim().is_empty())
            || [&self.scope.exclude, &self.scope.reinclude]
                .iter()
                .flat_map(|patterns| patterns.iter())
                .any(|pattern| pattern.trim().is_empty())
        {
            return Err(ModelError::Invalid(
                "evidence scope patterns must be non-empty strings".into(),
            ));
        }

        let mut requirement_ids = BTreeSet::new();
        let mut scenario_ids = BTreeSet::new();
        let mut scenario_owner = BTreeMap::new();
        for requirement in &self.requirements {
            validate_fr_id(&requirement.id)?;
            if !requirement_ids.insert(requirement.id.clone()) {
                return Err(ModelError::Invalid(format!(
                    "duplicate requirement {}",
                    requirement.id
                )));
            }
            if requirement.text.trim().is_empty() {
                return Err(ModelError::Invalid(format!(
                    "{} text must not be empty",
                    requirement.id
                )));
            }
            if !matches!(requirement.priority.as_str(), "P1" | "P2" | "P3") {
                return Err(ModelError::Invalid(format!(
                    "{} priority must be P1/P2/P3",
                    requirement.id
                )));
            }
            for scenario in &requirement.scenarios {
                validate_scenario_id(&scenario.id)?;
                if !scenario.id.starts_with(&format!("{}-S", requirement.id)) {
                    return Err(ModelError::Invalid(format!(
                        "{} does not belong to {}",
                        scenario.id, requirement.id
                    )));
                }
                if !scenario_ids.insert(scenario.id.clone()) {
                    return Err(ModelError::Invalid(format!(
                        "duplicate scenario {}",
                        scenario.id
                    )));
                }
                if [&scenario.given, &scenario.when, &scenario.then]
                    .iter()
                    .any(|value| value.trim().is_empty())
                {
                    return Err(ModelError::Invalid(format!(
                        "{} given/when/then must not be empty",
                        scenario.id
                    )));
                }
                scenario_owner.insert(scenario.id.clone(), requirement.id.clone());
            }
        }

        let mut node_ids = BTreeSet::new();
        for node in &self.nodes {
            validate_node_id(&node.id)?;
            if !node_ids.insert(node.id.clone()) {
                return Err(ModelError::Invalid(format!("duplicate node {}", node.id)));
            }
            if node.text.trim().is_empty() || node.implements.is_empty() {
                return Err(ModelError::Invalid(format!(
                    "{} needs text and at least one implemented requirement",
                    node.id
                )));
            }
            for fr in &node.implements {
                if !requirement_ids.contains(fr) {
                    return Err(ModelError::Invalid(format!(
                        "{} implements unknown {fr}",
                        node.id
                    )));
                }
            }
            for dependency in &node.depends_on {
                if !node_ids.contains(dependency) && dependency != &node.id {
                    return Err(ModelError::Invalid(format!(
                        "{} depends on unknown or later node {dependency}",
                        node.id
                    )));
                }
            }
        }

        let mut test_ids = BTreeSet::new();
        for test in &self.tests {
            validate_test_id(&test.id)?;
            if !test_ids.insert(test.id.clone()) {
                return Err(ModelError::Invalid(format!("duplicate test {}", test.id)));
            }
            if test.text.trim().is_empty() || test.verifies.is_empty() {
                return Err(ModelError::Invalid(format!(
                    "{} needs text and at least one verified requirement",
                    test.id
                )));
            }
            if test.timeout_secs == 0 {
                return Err(ModelError::Invalid(format!(
                    "{} timeout_secs must be positive",
                    test.id
                )));
            }
            if let Some(node) = &test.node {
                if !node_ids.contains(node) {
                    return Err(ModelError::Invalid(format!(
                        "{} references unknown node {node}",
                        test.id
                    )));
                }
            }
            for fr in &test.verifies {
                if !requirement_ids.contains(fr) {
                    return Err(ModelError::Invalid(format!(
                        "{} verifies unknown {fr}",
                        test.id
                    )));
                }
            }
            if let Some(node_id) = &test.node {
                let node = self.node(node_id).ok_or_else(|| {
                    ModelError::Invalid(format!("{} references unknown node {node_id}", test.id))
                })?;
                if !node.implements.iter().any(|fr| test.verifies.contains(fr)) {
                    return Err(ModelError::Invalid(format!(
                        "{} node {node_id} implements none of its verified requirements",
                        test.id
                    )));
                }
            }
            for scenario in &test.scenarios {
                if !scenario_owner.contains_key(scenario) {
                    return Err(ModelError::Invalid(format!(
                        "{} covers unknown scenario {scenario}",
                        test.id
                    )));
                }
                if !test.verifies.contains(&scenario_owner[scenario]) {
                    return Err(ModelError::Invalid(format!(
                        "{} covers {scenario} but does not verify its requirement",
                        test.id
                    )));
                }
            }
            if test.runner == RunnerKind::Custom && !self.policy.allow_custom_runner {
                return Err(ModelError::Invalid(format!(
                    "{} custom runner is not allowed by policy",
                    test.id
                )));
            }
            if test.external && !self.policy.allow_external_tests {
                return Err(ModelError::Invalid(format!(
                    "{} external test is not allowed by policy",
                    test.id
                )));
            }
            if self.policy.require_test_file && !test.external && test.file.is_none() {
                return Err(ModelError::Invalid(format!(
                    "{} needs a test file while require_test_file is true",
                    test.id
                )));
            }
            if test.runner == RunnerKind::Custom && test.custom_argv.is_empty() {
                return Err(ModelError::Invalid(format!(
                    "{} custom runner needs argv",
                    test.id
                )));
            }
        }

        let mut gate_ids = BTreeSet::new();
        for gate in &self.gates {
            if gate.id.trim().is_empty() || !gate_ids.insert(gate.id.clone()) {
                return Err(ModelError::Invalid(format!(
                    "duplicate or empty gate id {}",
                    gate.id
                )));
            }
            if !node_ids.contains(&gate.node) {
                return Err(ModelError::Invalid(format!(
                    "{} references unknown node {}",
                    gate.id, gate.node
                )));
            }
            if gate.operation.trim().is_empty() || gate.scope.trim().is_empty() {
                return Err(ModelError::Invalid(format!(
                    "{} operation and scope must not be empty",
                    gate.id
                )));
            }
        }
        Ok(())
    }

    pub fn requirement(&self, id: &str) -> Option<&Requirement> {
        self.requirements.iter().find(|item| item.id == id)
    }

    pub fn requirement_mut(&mut self, id: &str) -> Option<&mut Requirement> {
        self.requirements.iter_mut().find(|item| item.id == id)
    }

    pub fn node(&self, id: &str) -> Option<&Node> {
        self.nodes.iter().find(|item| item.id == id)
    }

    pub fn test(&self, id: &str) -> Option<&TestDecl> {
        self.tests.iter().find(|item| item.id == id)
    }
}

pub fn now() -> String {
    Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

pub fn next_numeric_id(prefix: &str, existing: impl IntoIterator<Item = String>) -> Result<String> {
    let highest = existing
        .into_iter()
        .filter_map(|id| {
            id.strip_prefix(prefix)
                .and_then(|rest| rest.parse::<u32>().ok())
        })
        .max()
        .unwrap_or(0);
    if highest >= 999 {
        return Err(ModelError::Invalid(format!("{prefix} id space exhausted")));
    }
    Ok(format!("{prefix}{:03}", highest + 1))
}

pub fn next_scenario_id(fr: &str, existing: &[Scenario]) -> Result<String> {
    let prefix = format!("{fr}-S");
    let highest = existing
        .iter()
        .filter_map(|scenario| {
            scenario
                .id
                .strip_prefix(&prefix)
                .and_then(|rest| rest.parse::<u32>().ok())
        })
        .max()
        .unwrap_or(0);
    if highest >= 99 {
        return Err(ModelError::Invalid(format!(
            "{fr} scenario space exhausted"
        )));
    }
    Ok(format!("{prefix}{:02}", highest + 1))
}

fn validate_run_id(id: &str) -> Result<()> {
    let mut parts = id.split('-');
    let number = parts.next().unwrap_or("");
    let slug = parts.next().unwrap_or("");
    if number.len() != 3
        || !number.bytes().all(|byte| byte.is_ascii_digit())
        || slug.is_empty()
        || !id
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
    {
        return Err(ModelError::Invalid(format!("invalid run id {id}")));
    }
    Ok(())
}

fn validate_fr_id(id: &str) -> Result<()> {
    if !is_fixed_numeric_id(id, "FR-", 3) {
        return Err(ModelError::Invalid(format!("invalid requirement id {id}")));
    }
    Ok(())
}

fn validate_scenario_id(id: &str) -> Result<()> {
    let Some((fr, scenario)) = id.split_once("-S") else {
        return Err(ModelError::Invalid(format!("invalid scenario id {id}")));
    };
    if !is_fixed_numeric_id(fr, "FR-", 3) || !is_fixed_numeric_id(scenario, "", 2) {
        return Err(ModelError::Invalid(format!("invalid scenario id {id}")));
    }
    Ok(())
}

fn validate_node_id(id: &str) -> Result<()> {
    if !is_fixed_numeric_id(id, "N-", 3) {
        return Err(ModelError::Invalid(format!("invalid node id {id}")));
    }
    Ok(())
}

fn validate_test_id(id: &str) -> Result<()> {
    if !is_fixed_numeric_id(id, "TEST-", 3) {
        return Err(ModelError::Invalid(format!("invalid test id {id}")));
    }
    Ok(())
}

fn is_fixed_numeric_id(id: &str, prefix: &str, width: usize) -> bool {
    let Some(rest) = id.strip_prefix(prefix) else {
        return false;
    };
    rest.len() == width && rest.bytes().all(|byte| byte.is_ascii_digit())
}

fn is_timestamp(value: &str) -> bool {
    DateTime::parse_from_rfc3339(value).is_ok()
}

impl fmt::Display for RunKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}",
            serde_json::to_value(self).unwrap().as_str().unwrap()
        )
    }
}

impl fmt::Display for RunnerKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}",
            serde_json::to_value(self).unwrap().as_str().unwrap()
        )
    }
}
