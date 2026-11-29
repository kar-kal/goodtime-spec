//! Application policy: every mutation crosses one validated transaction boundary.

use gts_capability::{Action, CapabilityError, authorize};
use gts_evidence::{
    CheckReport, argv_for, assess, capture_tree_scoped, file_hash, run_command, run_test,
};
use gts_model::{
    ActorIdentity, DeliveryDefinition, Event, EventBody, EventLog, EvidenceScope, EvidenceStrength,
    ExecutionPolicy, Gate, ModelError, Node, ObservationData, Requirement, Run, RunGraph, RunKind,
    RunnerKind, Scenario, SemanticDisposition, SemanticKind, SemanticRun, TestDecl, Verdict, now,
};
use gts_store::{Snapshot, Store, StoreError};
use gts_workflow::{Projection, RunStatus, project};
use serde::Deserialize;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::time::Duration;

#[derive(Debug, thiserror::Error)]
pub enum AppError {
    #[error("{0}")]
    Rejected(String),
    #[error("{0}")]
    Io(String),
    #[error("{0}")]
    Model(#[from] ModelError),
    #[error("{0}")]
    Store(StoreError),
    #[error("{0}")]
    Evidence(#[from] gts_evidence::EvidenceError),
    #[error("{0}")]
    Workflow(#[from] gts_workflow::WorkflowError),
    #[error("{0}")]
    Capability(#[from] CapabilityError),
    #[error("{0}")]
    Json(#[from] serde_json::Error),
    #[error("workspace changed during operation; retry")]
    Conflict,
}

impl From<StoreError> for AppError {
    fn from(error: StoreError) -> Self {
        match error {
            StoreError::Conflict => AppError::Conflict,
            other => AppError::Store(other),
        }
    }
}

pub struct NewTest {
    pub text: String,
    pub node: Option<String>,
    pub verifies: Vec<String>,
    pub scenarios: Vec<String>,
    pub runner: RunnerKind,
    pub file: Option<String>,
    pub selector: Option<String>,
    pub external: bool,
    pub custom_argv: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PolicyKey {
    AllowCustomRunner,
    AllowExternalTests,
    RequireTestFile,
}

pub struct App {
    pub root: PathBuf,
    pub store: Store,
}

impl App {
    pub fn open(root: impl Into<PathBuf>) -> Self {
        let root = root.into();
        Self {
            store: Store::new(&root),
            root,
        }
    }

    pub fn init(
        &self,
        name: &str,
        kind: RunKind,
        profile: gts_model::Profile,
    ) -> Result<RunGraph, AppError> {
        if name.trim().is_empty() {
            return Err(reject("run name must not be empty"));
        }
        let slug = slug(name);
        let graph = RunGraph::new(Run {
            id: format!("001-{slug}"),
            name: name.into(),
            kind,
            profile,
            workspace: ".".into(),
            created: now(),
        });
        self.store.init(&graph)?;
        Ok(graph)
    }

    pub fn snapshot(&self) -> Result<Snapshot, AppError> {
        Ok(self.store.load()?)
    }

    pub fn status(&self) -> Result<serde_json::Value, AppError> {
        let snapshot = self.snapshot()?;
        let workflow = project(&snapshot.graph, &snapshot.events)?;
        let report = assess(&snapshot.graph, &snapshot.events, &self.root)?;
        let semantic: Vec<_> = snapshot
            .events
            .events
            .iter()
            .filter_map(|event| match &event.body {
                EventBody::Semantic {
                    provider,
                    kind,
                    strength,
                    tree_sha256,
                    run,
                    ..
                } => Some(serde_json::json!({
                    "provider": provider,
                    "kind": kind,
                    "strength": strength,
                    "observed": run.is_some(),
                    "tree_sha256": tree_sha256,
                })),
                _ => None,
            })
            .collect();
        Ok(serde_json::json!({
            "run": snapshot.graph.run.id,
            "kind": snapshot.graph.run.kind,
            "profile": snapshot.graph.run.profile,
            "policy": snapshot.graph.policy,
            "scope": snapshot.graph.scope,
            "run_status": workflow.run_status,
            "nodes": workflow.statuses,
            "semantic": semantic,
            "delivery_ok": report.ok,
            "tree_sha256": report.tree_sha256,
            "failures": report.failures,
        }))
    }

    pub fn update_scope(
        &self,
        actor: &ActorIdentity,
        include: Option<Vec<String>>,
        exclude: Option<Vec<String>>,
        reinclude: Option<Vec<String>>,
    ) -> Result<EvidenceScope, AppError> {
        authorize(actor, Action::MutateDeclarations)?;
        self.mutate_graph(actor, move |graph| {
            if let Some(include) = include {
                graph.scope.include = include;
            }
            if let Some(exclude) = exclude {
                graph.scope.exclude = exclude;
            }
            if let Some(reinclude) = reinclude {
                graph.scope.reinclude = reinclude;
            }
            Ok(graph.scope.clone())
        })
    }

    pub fn set_policy(
        &self,
        actor: &ActorIdentity,
        key: PolicyKey,
        value: bool,
    ) -> Result<ExecutionPolicy, AppError> {
        authorize(actor, Action::MutateDeclarations)?;
        self.mutate_graph(actor, move |graph| {
            match key {
                PolicyKey::AllowCustomRunner => graph.policy.allow_custom_runner = value,
                PolicyKey::AllowExternalTests => graph.policy.allow_external_tests = value,
                PolicyKey::RequireTestFile => graph.policy.require_test_file = value,
            }
            Ok(graph.policy.clone())
        })
    }

    pub fn add_requirement(
        &self,
        actor: &ActorIdentity,
        text: &str,
        priority: &str,
    ) -> Result<Requirement, AppError> {
        authorize(actor, Action::MutateDeclarations)?;
        self.mutate_graph(actor, |graph| {
            let id = gts_model::next_numeric_id(
                "FR-",
                graph.requirements.iter().map(|item| item.id.clone()),
            )?;
            let requirement = Requirement {
                id,
                text: text.into(),
                priority: priority.into(),
                clarified: false,
                scenarios: Vec::new(),
            };
            graph.requirements.push(requirement.clone());
            Ok(requirement)
        })
    }

    pub fn clarify_requirement(
        &self,
        actor: &ActorIdentity,
        id: &str,
        question: &str,
        answer: &str,
    ) -> Result<(), AppError> {
        authorize(actor, Action::MutateDeclarations)?;
        self.mutate_graph(actor, move |graph| {
            let requirement = graph
                .requirement_mut(id)
                .ok_or_else(|| reject(format!("unknown requirement {id}")))?;
            if question.trim().is_empty() || answer.trim().is_empty() {
                return Err(reject("question and answer must not be empty"));
            }
            requirement.clarified = true;
            Ok(())
        })
    }

    pub fn add_scenario(
        &self,
        actor: &ActorIdentity,
        requirement: &str,
        given: &str,
        when: &str,
        then: &str,
    ) -> Result<Scenario, AppError> {
        authorize(actor, Action::MutateDeclarations)?;
        self.mutate_graph(actor, move |graph| {
            let target = graph
                .requirement_mut(requirement)
                .ok_or_else(|| reject(format!("unknown requirement {requirement}")))?;
            let id = gts_model::next_scenario_id(requirement, &target.scenarios)?;
            let scenario = Scenario {
                id,
                requirement: requirement.into(),
                given: given.into(),
                when: when.into(),
                then: then.into(),
            };
            target.scenarios.push(scenario.clone());
            Ok(scenario)
        })
    }

    pub fn add_node(
        &self,
        actor: &ActorIdentity,
        text: &str,
        implements: Vec<String>,
        artifact: Option<String>,
        depends_on: Vec<String>,
    ) -> Result<Node, AppError> {
        authorize(actor, Action::MutateDeclarations)?;
        self.mutate_graph(actor, move |graph| {
            let id =
                gts_model::next_numeric_id("N-", graph.nodes.iter().map(|item| item.id.clone()))?;
            let node = Node {
                id,
                text: text.into(),
                implements,
                artifact,
                depends_on,
                owner: gts_model::ActorRole::Object,
            };
            graph.nodes.push(node.clone());
            Ok(node)
        })
    }

    pub fn add_test(&self, actor: &ActorIdentity, new: NewTest) -> Result<TestDecl, AppError> {
        authorize(actor, Action::MutateDeclarations)?;
        self.mutate_graph(actor, move |graph| {
            let id = gts_model::next_numeric_id(
                "TEST-",
                graph.tests.iter().map(|item| item.id.clone()),
            )?;
            let test = TestDecl {
                id,
                text: new.text,
                node: new.node,
                verifies: new.verifies,
                scenarios: new.scenarios,
                runner: new.runner,
                file: new.file,
                selector: new.selector,
                external: new.external,
                custom_argv: new.custom_argv,
            };
            graph.tests.push(test.clone());
            Ok(test)
        })
    }

    pub fn add_gate(
        &self,
        actor: &ActorIdentity,
        node: &str,
        operation: &str,
        scope: &str,
    ) -> Result<Gate, AppError> {
        authorize(actor, Action::MutateDeclarations)?;
        self.mutate_graph(actor, move |graph| {
            let id =
                gts_model::next_numeric_id("G-", graph.gates.iter().map(|item| item.id.clone()))?;
            let gate = Gate {
                id,
                node: node.into(),
                operation: operation.into(),
                scope: scope.into(),
            };
            graph.gates.push(gate.clone());
            Ok(gate)
        })
    }

    pub fn set_delivery(
        &self,
        actor: &ActorIdentity,
        delivery: DeliveryDefinition,
    ) -> Result<(), AppError> {
        authorize(actor, Action::MutateDeclarations)?;
        self.mutate_graph(actor, move |graph| {
            graph.delivery = delivery;
            Ok(())
        })
    }

    pub fn start(&self, actor: &ActorIdentity, node: &str) -> Result<Event, AppError> {
        authorize(actor, Action::StartWork)?;
        let snapshot = self.snapshot()?;
        let workflow = project(&snapshot.graph, &snapshot.events)?;
        ensure_active(&workflow)?;
        let declaration = snapshot
            .graph
            .node(node)
            .ok_or_else(|| reject(format!("unknown node {node}")))?;
        if declaration.owner != actor.role {
            return Err(reject(format!(
                "{node} is owned by {:?}",
                declaration.owner
            )));
        }
        if snapshot.graph.run.kind == RunKind::Code {
            for test in snapshot
                .graph
                .tests
                .iter()
                .filter(|test| test.node.as_deref() == Some(node))
            {
                ensure_red(&snapshot, test, &self.root)?;
            }
        }
        let round = workflow.rounds.get(node).copied().unwrap_or(0) + 1;
        self.append(
            actor,
            EventBody::Started {
                node: node.into(),
                round,
            },
            false,
        )
    }

    pub fn produce(&self, actor: &ActorIdentity, node: &str) -> Result<Event, AppError> {
        authorize(actor, Action::ProduceWork)?;
        let snapshot = self.snapshot()?;
        let workflow = project(&snapshot.graph, &snapshot.events)?;
        ensure_active(&workflow)?;
        let round = workflow.rounds.get(node).copied().unwrap_or(0);
        self.append(
            actor,
            EventBody::Produced {
                node: node.into(),
                round,
            },
            false,
        )
    }

    pub fn review(
        &self,
        actor: &ActorIdentity,
        node: &str,
        verdict: Verdict,
        report: &str,
    ) -> Result<Event, AppError> {
        authorize(actor, Action::Review)?;
        let snapshot = self.snapshot()?;
        if !gts_evidence::evidence_excluded(report, &snapshot.graph.scope)? {
            return Err(reject(
                "review report must be outside the evidence scope (for example reviews/N-001.md)",
            ));
        }
        let workflow = project(&snapshot.graph, &snapshot.events)?;
        let round = workflow.rounds.get(node).copied().unwrap_or(0);
        let report_hash = read_report_hash(&self.root, report)?;
        self.append(
            actor,
            EventBody::Review {
                node: node.into(),
                round,
                verdict,
                report: report.into(),
                report_sha256: report_hash,
            },
            true,
        )
    }

    pub fn block(
        &self,
        actor: &ActorIdentity,
        node: &str,
        reason: &str,
    ) -> Result<Event, AppError> {
        authorize(actor, Action::MutateDeclarations)?;
        self.append(
            actor,
            EventBody::Blocked {
                node: node.into(),
                reason: reason.into(),
            },
            false,
        )
    }

    pub fn retry(&self, actor: &ActorIdentity, node: &str) -> Result<Event, AppError> {
        authorize(actor, Action::StartWork)?;
        let snapshot = self.snapshot()?;
        let workflow = project(&snapshot.graph, &snapshot.events)?;
        ensure_active(&workflow)?;
        let round = workflow.rounds.get(node).copied().unwrap_or(0) + 1;
        self.append(
            actor,
            EventBody::Retried {
                node: node.into(),
                round,
            },
            false,
        )
    }

    pub fn observe(
        &self,
        actor: &ActorIdentity,
        test: &str,
    ) -> Result<(Event, ObservationData), AppError> {
        authorize(actor, Action::Observe)?;
        let snapshot = self.snapshot()?;
        let data = run_test(&self.root, &snapshot.graph, test)?;
        let event = self.append(actor, EventBody::Observation(data.clone()), true)?;
        Ok((event, data))
    }

    pub fn red(
        &self,
        actor: &ActorIdentity,
        test: &str,
    ) -> Result<(Event, ObservationData), AppError> {
        authorize(actor, Action::Observe)?;
        let snapshot = self.snapshot()?;
        let data = run_test(&self.root, &snapshot.graph, test)?;
        if data.exit_code == 0 {
            return Err(reject(format!(
                "{test} is green; red evidence requires a failing run"
            )));
        }
        let event = self.append(actor, EventBody::RedObservation(data.clone()), true)?;
        Ok((event, data))
    }

    pub fn semantic_record(&self, actor: &ActorIdentity, report: &str) -> Result<Event, AppError> {
        authorize(actor, Action::Semantic)?;
        let snapshot = self.snapshot()?;
        if snapshot.graph.run.kind != RunKind::Code {
            return Err(reject("semantic record requires a code run"));
        }
        if !gts_evidence::evidence_excluded(report, &snapshot.graph.scope)? {
            return Err(reject(
                "semantic report must be outside the evidence scope (for example dist/mutation.json)",
            ));
        }
        let bytes = read_inside(&self.root, report)?;
        let parsed: SemanticReport = serde_json::from_slice(&bytes)
            .map_err(|error| reject(format!("invalid semantic report: {error}")))?;
        validate_semantic_report(&snapshot.graph, &parsed, &self.root)?;
        let tree = capture_tree_scoped(&self.root, &snapshot.graph.scope)?;
        let provider = next_provider(&snapshot.events, "SEM-")?;
        self.append(
            actor,
            EventBody::Semantic {
                provider,
                kind: SemanticKind::Mutation,
                frs: parsed.frs,
                tree_sha256: tree.tree_sha256,
                report_sha256: gts_model::sha256_hex(&bytes),
                report: report.into(),
                strength: EvidenceStrength::Attested,
                run: None,
            },
            true,
        )
    }

    pub fn semantic_run(
        &self,
        actor: &ActorIdentity,
        argv: Vec<String>,
        report: &str,
        timeout: Duration,
    ) -> Result<Event, AppError> {
        authorize(actor, Action::Semantic)?;
        if argv.is_empty() || argv.iter().any(|part| part.is_empty()) {
            return Err(reject("semantic gate argv must be non-empty strings"));
        }
        if timeout.is_zero() {
            return Err(reject("semantic gate timeout must be positive"));
        }
        let before = self.snapshot()?;
        if before.graph.run.kind != RunKind::Code {
            return Err(reject("semantic run requires a code run"));
        }
        if !gts_evidence::evidence_excluded(report, &before.graph.scope)? {
            return Err(reject(
                "semantic report must be outside the evidence scope (for example dist/mutation.json)",
            ));
        }
        if self.root.join(report).exists() {
            return Err(reject(format!(
                "report already exists: {report}; the gate must produce it"
            )));
        }
        let before_tree = capture_tree_scoped(&self.root, &before.graph.scope)?;
        let output = match run_command(&argv, &self.root, timeout) {
            Ok(output) => output,
            Err(gts_evidence::EvidenceError::TimedOut) => {
                return Err(reject("semantic gate timed out; nothing recorded"));
            }
            Err(error) => return Err(error.into()),
        };
        let after_tree = capture_tree_scoped(&self.root, &before.graph.scope)?;
        if after_tree.tree_sha256 != before_tree.tree_sha256 {
            return Err(reject(
                "semantic gate changed project files; nothing recorded",
            ));
        }
        let after = self.snapshot()?;
        if after.graph != before.graph {
            return Err(reject(
                "run declarations changed during semantic gate; nothing recorded",
            ));
        }
        if output.exit_code != 0 {
            return Err(reject(format!(
                "semantic gate exited {}; nothing recorded",
                output.exit_code
            )));
        }
        let bytes = read_inside(&self.root, report)?;
        let parsed: SemanticReport = serde_json::from_slice(&bytes)
            .map_err(|error| reject(format!("invalid semantic report: {error}")))?;
        validate_semantic_report(&after.graph, &parsed, &self.root)?;
        let provider = next_provider(&after.events, "SEM-")?;
        let mut combined = Vec::new();
        combined.extend_from_slice(&output.stdout);
        combined.extend_from_slice(&output.stderr);
        self.append(
            actor,
            EventBody::Semantic {
                provider,
                kind: SemanticKind::Mutation,
                frs: parsed.frs,
                tree_sha256: before_tree.tree_sha256,
                report_sha256: gts_model::sha256_hex(&bytes),
                report: report.into(),
                strength: EvidenceStrength::Observed,
                run: Some(SemanticRun {
                    argv,
                    exit_code: output.exit_code,
                    output_sha256: gts_model::sha256_hex(&combined),
                    output_truncated: output.output_truncated,
                    at: now(),
                }),
            },
            true,
        )
    }

    pub fn semantic_review(
        &self,
        actor: &ActorIdentity,
        provider: &str,
        mutant: &str,
        disposition: SemanticDisposition,
        reason: &str,
        reviewed_by: &str,
    ) -> Result<Event, AppError> {
        authorize(actor, Action::SemanticReview)?;
        if reason.trim().is_empty() || reviewed_by.trim().is_empty() {
            return Err(reject("semantic review needs a reason and reviewer"));
        }
        if actor.session != reviewed_by {
            return Err(reject("reviewed-by must match the actor session"));
        }
        let snapshot = self.snapshot()?;
        let tree = capture_tree_scoped(&self.root, &snapshot.graph.scope)?;
        let event = snapshot.events.events.iter().rev().find(|event| {
            matches!(&event.body, EventBody::Semantic { provider: id, .. } if id == provider)
        }).ok_or_else(|| reject(format!("unknown semantic provider {provider}")))?;
        let EventBody::Semantic {
            kind,
            tree_sha256,
            report_sha256,
            report,
            ..
        } = &event.body
        else {
            return Err(reject("provider is not semantic evidence"));
        };
        if *kind != SemanticKind::Mutation {
            return Err(reject("only mutation evidence can have survivor reviews"));
        }
        if *tree_sha256 != tree.tree_sha256 {
            return Err(reject(
                "semantic measurement is stale; record a new measurement first",
            ));
        }
        let bytes = read_inside(&self.root, report)?;
        if gts_model::sha256_hex(&bytes) != *report_sha256 {
            return Err(reject("semantic report hash drifted"));
        }
        let parsed: SemanticReport = serde_json::from_slice(&bytes)
            .map_err(|error| reject(format!("invalid semantic report: {error}")))?;
        validate_semantic_report(&snapshot.graph, &parsed, &self.root)?;
        let target = parsed
            .mutants
            .iter()
            .find(|item| item.mutant == mutant)
            .ok_or_else(|| reject(format!("unknown mutant {mutant} in {provider}")))?;
        match target.status.as_str() {
            "survived" => {}
            "killed" => {
                return Err(reject(format!(
                    "{mutant} was killed; no disposition is needed"
                )));
            }
            "no_tests" | "other" => {
                return Err(reject(format!("{mutant} cannot be reviewed away")));
            }
            _ => return Err(reject("mutant status is invalid")),
        }
        self.append(
            actor,
            EventBody::SemanticReviewed {
                provider: provider.into(),
                mutant: mutant.into(),
                tree_sha256: tree.tree_sha256,
                disposition,
                reason: reason.into(),
                reviewed_by: reviewed_by.into(),
            },
            true,
        )
    }

    pub fn semantic_exempt(
        &self,
        actor: &ActorIdentity,
        frs: Vec<String>,
        reason: &str,
        owner: &str,
    ) -> Result<Event, AppError> {
        authorize(actor, Action::Semantic)?;
        let snapshot = self.snapshot()?;
        if snapshot.graph.run.kind != RunKind::Docs {
            return Err(reject("semantic exempt requires a docs run"));
        }
        if reason.trim().is_empty() || owner.trim().is_empty() || frs.is_empty() {
            return Err(reject("exemption needs requirements, reason, and owner"));
        }
        for fr in &frs {
            if snapshot.graph.requirement(fr).is_none() {
                return Err(reject(format!("unknown requirement {fr}")));
            }
        }
        let tree = capture_tree_scoped(&self.root, &snapshot.graph.scope)?;
        let provider = next_provider(&snapshot.events, "SEM-")?;
        let report = serde_json::json!({ "frs": frs, "reason": reason, "owner": owner });
        self.append(
            actor,
            EventBody::Semantic {
                provider,
                kind: SemanticKind::Exemption,
                frs: report["frs"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|item| item.as_str().unwrap().to_string())
                    .collect(),
                tree_sha256: tree.tree_sha256,
                report_sha256: gts_model::sha256_hex(&serde_json::to_vec(&report)?),
                report: String::new(),
                strength: EvidenceStrength::Attested,
                run: None,
            },
            true,
        )
    }

    pub fn approve(
        &self,
        actor: &ActorIdentity,
        gate: &str,
        approved_by: &str,
    ) -> Result<Event, AppError> {
        authorize(actor, Action::Approve)?;
        if actor.session != approved_by {
            return Err(reject("approved-by must match the actor session"));
        }
        let snapshot = self.snapshot()?;
        if snapshot.graph.gates.iter().all(|item| item.id != gate) {
            return Err(reject(format!("unknown gate {gate}")));
        }
        self.append(
            actor,
            EventBody::Approved {
                gate: gate.into(),
                approved_by: approved_by.into(),
            },
            true,
        )
    }

    pub fn check(&self) -> Result<CheckReport, AppError> {
        let snapshot = self.snapshot()?;
        Ok(assess(&snapshot.graph, &snapshot.events, &self.root)?)
    }

    pub fn deliver(&self, actor: &ActorIdentity) -> Result<Event, AppError> {
        authorize(actor, Action::Deliver)?;
        let report = self.check()?;
        if !report.ok {
            return Err(reject(format!(
                "delivery blocked by {} failing rule(s)",
                report.failures.len()
            )));
        }
        self.append(actor, EventBody::Delivered, false)
    }

    pub fn reopen(&self, actor: &ActorIdentity, reason: &str) -> Result<Event, AppError> {
        authorize(actor, Action::Reopen)?;
        if reason.trim().is_empty() {
            return Err(reject("reopen requires a reason"));
        }
        let snapshot = self.snapshot()?;
        let workflow = project(&snapshot.graph, &snapshot.events)?;
        if workflow.run_status != RunStatus::Delivered {
            return Err(reject("only a delivered run can be reopened"));
        }
        self.append(
            actor,
            EventBody::Reopened {
                reason: reason.into(),
            },
            false,
        )
    }

    fn mutate_graph<T>(
        &self,
        _actor: &ActorIdentity,
        mutation: impl FnOnce(&mut RunGraph) -> Result<T, AppError>,
    ) -> Result<T, AppError> {
        let snapshot = self.snapshot()?;
        let workflow = project(&snapshot.graph, &snapshot.events)?;
        ensure_active(&workflow)?;
        let expected = snapshot.fingerprint()?;
        let mut graph = snapshot.graph.clone();
        let result = mutation(&mut graph)?;
        graph.validate()?;
        self.store
            .commit_expected(&graph, &snapshot.events, &expected)?;
        Ok(result)
    }

    fn append(
        &self,
        actor: &ActorIdentity,
        body: EventBody,
        allow_delivered: bool,
    ) -> Result<Event, AppError> {
        let snapshot = self.snapshot()?;
        let workflow = project(&snapshot.graph, &snapshot.events)?;
        if !allow_delivered && workflow.run_status == RunStatus::Delivered {
            return Err(reject(
                "run is delivered; reopen before changing workflow claims",
            ));
        }
        let expected = snapshot.fingerprint()?;
        let mut events = snapshot.events.clone();
        let event = events.append(actor.clone(), body)?;
        project(&snapshot.graph, &events)?;
        self.store
            .commit_expected(&snapshot.graph, &events, &expected)?;
        Ok(event)
    }
}

fn ensure_active(workflow: &Projection) -> Result<(), AppError> {
    if workflow.run_status == RunStatus::Delivered {
        return Err(reject(
            "run is delivered; reopen before changing workflow claims",
        ));
    }
    Ok(())
}

fn ensure_red(snapshot: &Snapshot, test: &TestDecl, root: &Path) -> Result<(), AppError> {
    let argv = argv_for(test)?;
    let current_file = test
        .file
        .as_ref()
        .map(|file| file_hash(root, file))
        .transpose()?;
    let red = snapshot
        .events
        .events
        .iter()
        .rev()
        .find_map(|event| match &event.body {
            EventBody::RedObservation(data) if data.test == test.id => Some(data),
            _ => None,
        });
    match red {
        Some(data)
            if data.exit_code != 0 && data.argv == argv && data.file_sha256 == current_file =>
        {
            Ok(())
        }
        Some(_) => Err(reject(format!(
            "{} red evidence no longer matches its verifier or file",
            test.id
        ))),
        None => Err(reject(format!("{} has no red evidence", test.id))),
    }
}

fn read_inside(root: &Path, relative: &str) -> Result<Vec<u8>, AppError> {
    let path = Path::new(relative);
    if path.is_absolute() {
        return Err(reject("path must be workspace-relative"));
    }
    let root = root
        .canonicalize()
        .map_err(|error| AppError::Io(error.to_string()))?;
    let canonical = root
        .join(path)
        .canonicalize()
        .map_err(|error| AppError::Io(error.to_string()))?;
    if !canonical.starts_with(&root) {
        return Err(reject("path escapes workspace"));
    }
    std::fs::read(canonical).map_err(|error| AppError::Io(error.to_string()))
}

fn read_report_hash(root: &Path, relative: &str) -> Result<String, AppError> {
    Ok(gts_model::sha256_hex(&read_inside(root, relative)?))
}

fn next_provider(events: &EventLog, prefix: &str) -> Result<String, AppError> {
    let existing = events.events.iter().filter_map(|event| match &event.body {
        EventBody::Semantic { provider, .. } => Some(provider.clone()),
        _ => None,
    });
    Ok(gts_model::next_numeric_id(prefix, existing)?)
}

fn slug(name: &str) -> String {
    let words: Vec<String> = name
        .split(|ch: char| !ch.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .take(4)
        .map(str::to_lowercase)
        .collect();
    if words.is_empty() {
        "run".into()
    } else {
        words.join("-")
    }
}

fn reject(message: impl Into<String>) -> AppError {
    AppError::Rejected(message.into())
}

#[derive(Debug, Deserialize)]
struct SemanticReport {
    frs: Vec<String>,
    mutants: Vec<Mutant>,
}

#[derive(Debug, Deserialize)]
struct Mutant {
    mutant: String,
    file: String,
    line: usize,
    status: String,
}

fn validate_semantic_report(
    graph: &RunGraph,
    report: &SemanticReport,
    root: &Path,
) -> Result<(), AppError> {
    if report.frs.is_empty() || report.mutants.is_empty() {
        return Err(reject("semantic report needs requirements and mutants"));
    }
    let known: BTreeSet<_> = graph
        .requirements
        .iter()
        .map(|item| item.id.as_str())
        .collect();
    for fr in &report.frs {
        if !known.contains(fr.as_str()) {
            return Err(reject(format!("unknown requirement {fr}")));
        }
    }
    let mut mutant_ids = BTreeSet::new();
    for mutant in &report.mutants {
        if mutant.mutant.trim().is_empty() || !mutant_ids.insert(mutant.mutant.clone()) {
            return Err(reject("mutant ids must be non-empty and unique"));
        }
        if mutant.line == 0
            || !matches!(
                mutant.status.as_str(),
                "killed" | "survived" | "no_tests" | "other"
            )
        {
            return Err(reject("mutant line/status is invalid"));
        }
        let bytes = read_inside(root, &mutant.file)?;
        let lines = String::from_utf8_lossy(&bytes).lines().count();
        if mutant.line > lines {
            return Err(reject(format!(
                "{}:{} does not exist",
                mutant.file, mutant.line
            )));
        }
    }
    Ok(())
}
