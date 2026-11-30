//! Read-only assessments, next-action guidance, and doctor diagnostics.

use super::*;

impl App {
    pub(super) fn assessment(&self) -> Result<(Snapshot, CheckReport), AppError> {
        let snapshot = self.snapshot()?;
        let report = assess(&snapshot.graph, &snapshot.events, &self.root)?;
        Ok((snapshot, report))
    }

    pub fn check(&self) -> Result<CheckReport, AppError> {
        Ok(self.assessment()?.1)
    }

    pub fn report(&self) -> Result<CheckReport, AppError> {
        self.check()
    }

    pub fn next(&self) -> Result<NextReport, AppError> {
        let (snapshot, report) = self.assessment()?;
        let workflow = project(&snapshot.graph, &snapshot.events)?;
        if workflow.run_status == RunStatus::Closed {
            return Ok(NextReport {
                run_status: RunStatus::Closed,
                delivery_ok: false,
                actions: vec![NextAction {
                    command: "none: run is closed".into(),
                    reason: "cycle is closed".into(),
                }],
            });
        }
        let mut actions = Vec::new();
        let mut seen = BTreeSet::new();
        let actor = "--actor meta --actor-session meta-1";

        for requirement in &snapshot.graph.requirements {
            if !requirement.clarified {
                push_action(
                    &mut actions,
                    &mut seen,
                    format!(
                        "gts req clarify {} --question ... --answer ... {actor}",
                        requirement.id
                    ),
                    format!("{} is not clarified", requirement.id),
                );
            }
            if requirement.scenarios.is_empty() {
                push_action(
                    &mut actions,
                    &mut seen,
                    format!(
                        "gts scenario add --requirement {} --given ... --when ... --then ... {actor}",
                        requirement.id
                    ),
                    format!("{} has no scenarios", requirement.id),
                );
            }
            if !snapshot
                .graph
                .nodes
                .iter()
                .any(|node| node.implements.contains(&requirement.id))
            {
                push_action(
                    &mut actions,
                    &mut seen,
                    format!(
                        "gts node add --text ... --implements {} {actor}",
                        requirement.id
                    ),
                    format!("{} has no implementing node", requirement.id),
                );
            }
            for scenario in &requirement.scenarios {
                if snapshot.graph.run.kind == RunKind::Code
                    && !snapshot
                        .graph
                        .tests
                        .iter()
                        .any(|test| test.scenarios.contains(&scenario.id))
                {
                    push_action(
                        &mut actions,
                        &mut seen,
                        format!("gts test add --text ... --scenario {} {actor}", scenario.id),
                        format!("{} has no covering test", scenario.id),
                    );
                }
            }
        }

        for test in &report.tests {
            match test.state {
                gts_evidence::TestState::Current => {}
                gts_evidence::TestState::Stale | gts_evidence::TestState::Failing => {
                    push_action(
                        &mut actions,
                        &mut seen,
                        format!(
                            "gts observe {} --actor review --actor-session review-1",
                            test.test
                        ),
                        format!("{} is {:?}", test.test, test.state),
                    );
                }
                gts_evidence::TestState::Untested => {
                    if test.red_current {
                        push_action(
                            &mut actions,
                            &mut seen,
                            format!(
                                "gts observe {} --actor review --actor-session review-1",
                                test.test
                            ),
                            format!("{} has no green observation", test.test),
                        );
                    } else {
                        push_action(
                            &mut actions,
                            &mut seen,
                            format!(
                                "gts red {} --actor review --actor-session review-1",
                                test.test
                            ),
                            format!("{} needs red evidence", test.test),
                        );
                    }
                }
            }
        }

        for (id, state) in &workflow.escalations {
            if state.status == "pending" {
                push_action(
                    &mut actions,
                    &mut seen,
                    format!(
                        "gts escalation challenge {id} --decision ... --actor operator --actor-session operator-1"
                    ),
                    format!("{id} is pending"),
                );
            }
        }
        if report
            .failures
            .iter()
            .any(|item| item.detail.contains("plan revision"))
        {
            push_action(
                &mut actions,
                &mut seen,
                "gts plan revise --reason ... --summary ... --actor meta --actor-session meta-1"
                    .into(),
                "resolved escalation requires a plan revision",
            );
        }

        for node in &snapshot.graph.nodes {
            match workflow.status(&node.id) {
                Some(gts_workflow::NodeStatus::Todo) => push_action(
                    &mut actions,
                    &mut seen,
                    format!(
                        "gts start {} --actor object --actor-session object-1",
                        node.id
                    ),
                    format!("{} is todo", node.id),
                ),
                Some(gts_workflow::NodeStatus::Producing) => push_action(
                    &mut actions,
                    &mut seen,
                    format!(
                        "gts produce {} --actor object --actor-session object-1",
                        node.id
                    ),
                    format!("{} needs production", node.id),
                ),
                Some(gts_workflow::NodeStatus::Reviewing) => push_action(
                    &mut actions,
                    &mut seen,
                    format!(
                        "gts review {} --verdict pass --report reviews/{}.md --actor review --actor-session review-1",
                        node.id, node.id
                    ),
                    format!("{} needs review", node.id),
                ),
                Some(gts_workflow::NodeStatus::Blocked | gts_workflow::NodeStatus::Unmet) => {
                    push_action(
                        &mut actions,
                        &mut seen,
                        format!(
                            "gts retry {} --actor object --actor-session object-1",
                            node.id
                        ),
                        format!("{} is blocked or unmet", node.id),
                    )
                }
                Some(gts_workflow::NodeStatus::Passed) => {
                    let review_failure = report
                        .failures
                        .iter()
                        .any(|item| item.rule == "R8" && item.detail.starts_with(&node.id));
                    if review_failure {
                        push_action(
                            &mut actions,
                            &mut seen,
                            format!(
                                "gts review {} --verdict pass --report reviews/{}.md --actor review --actor-session review-1",
                                node.id, node.id
                            ),
                            format!("{} has no passing review", node.id),
                        );
                    }
                }
                None => {}
            }
        }

        for semantic in &report.semantics {
            if semantic.current {
                continue;
            }
            if semantic.unresolved > 0 {
                push_action(
                    &mut actions,
                    &mut seen,
                    format!(
                        "gts semantic review {} --mutant ... --as equivalent --reason ... --reviewed-by review-1 --actor review --actor-session review-1",
                        semantic.provider
                    ),
                    format!("{} has unresolved semantic findings", semantic.provider),
                );
            } else if snapshot.graph.run.kind == RunKind::Code {
                push_action(
                    &mut actions,
                    &mut seen,
                    "gts semantic run --argv ... --report dist/mutation.json --actor review --actor-session review-1".into(),
                    format!("{} is not current", semantic.provider),
                );
            }
        }
        for requirement in &snapshot.graph.requirements {
            let covered = report
                .semantics
                .iter()
                .any(|semantic| semantic.current && semantic.frs.contains(&requirement.id));
            if !covered {
                let command = match snapshot.graph.run.kind {
                    RunKind::Code => "gts semantic run --argv ... --report dist/mutation.json --actor review --actor-session review-1".to_string(),
                    RunKind::Docs => format!("gts semantic exempt --frs {} --reason ... --owner ... --actor review --actor-session review-1", requirement.id),
                    RunKind::Research | RunKind::Operation => "gts snapshot N-001 --file <SNAPSHOT> --summary ... --actor review --actor-session review-1".to_string(),
                };
                push_action(
                    &mut actions,
                    &mut seen,
                    command,
                    format!("{} has no current semantic evidence", requirement.id),
                );
            }
        }

        let approved: BTreeSet<_> = snapshot
            .events
            .events
            .iter()
            .filter_map(|event| match &event.body {
                EventBody::Approved { gate, .. } => Some(gate.as_str()),
                _ => None,
            })
            .collect();
        for gate in &snapshot.graph.gates {
            if !approved.contains(gate.id.as_str()) {
                push_action(
                    &mut actions,
                    &mut seen,
                    format!(
                        "gts approve {} --approved-by operator-1 --actor operator --actor-session operator-1",
                        gate.id
                    ),
                    format!("{} is not approved", gate.id),
                );
            }
        }
        for artifact in &snapshot.graph.delivery.final_artifacts {
            if !self.root.join(artifact).exists() {
                push_action(
                    &mut actions,
                    &mut seen,
                    format!("create {artifact}"),
                    "final artifact is missing",
                );
            }
        }

        if actions.is_empty() && report.ok {
            let command = match workflow.run_status {
                RunStatus::Delivered => "none: delivery is current".into(),
                RunStatus::Active | RunStatus::Reopened => {
                    "gts deliver --actor operator --actor-session operator-1".into()
                }
                RunStatus::Closed => "none: run is closed".into(),
            };
            push_action(&mut actions, &mut seen, command, "all gates are green");
        }
        if actions.is_empty() {
            push_action(
                &mut actions,
                &mut seen,
                "gts check".into(),
                "inspect remaining gate failures",
            );
        }
        Ok(NextReport {
            run_status: workflow.run_status,
            delivery_ok: report.ok,
            actions,
        })
    }

    pub fn doctor(&self) -> Result<DoctorReport, AppError> {
        let mut problems = Vec::new();
        let mut warnings = Vec::new();
        let snapshot = match self.snapshot() {
            Ok(snapshot) => snapshot,
            Err(error) => {
                problems.push(error.to_string());
                return Ok(DoctorReport {
                    ok: false,
                    problems,
                    warnings,
                    info: serde_json::json!({}),
                });
            }
        };
        let report = match assess(&snapshot.graph, &snapshot.events, &self.root) {
            Ok(report) => report,
            Err(error) => {
                problems.push(error.to_string());
                return Ok(DoctorReport {
                    ok: false,
                    problems,
                    warnings,
                    info: serde_json::json!({}),
                });
            }
        };
        if !report.ok {
            warnings.push(format!(
                "{} gate failure(s); run gts check",
                report.failures.len()
            ));
        }
        let mut reviews = BTreeMap::new();
        let mut semantics = BTreeMap::new();
        for event in &snapshot.events.events {
            match &event.body {
                EventBody::Review {
                    node,
                    report,
                    report_sha256,
                    ..
                } => {
                    reviews.insert(node.clone(), (report, report_sha256));
                }
                EventBody::Semantic {
                    provider,
                    kind: SemanticKind::Mutation,
                    report,
                    report_sha256,
                    ..
                } => {
                    semantics.insert(provider.clone(), (report, report_sha256));
                }
                _ => {}
            }
        }
        for (node, (report, hash)) in reviews {
            if let Err(error) = read_evidence_artifact(&self.root, report, hash) {
                problems.push(format!(
                    "{node}: review artifact unreadable or corrupt: {error}"
                ));
            }
        }
        for (provider, (report, hash)) in semantics {
            if let Err(error) = read_evidence_artifact(&self.root, report, hash) {
                problems.push(format!(
                    "{provider}: semantic artifact unreadable or corrupt: {error}"
                ));
            }
        }
        for artifact in &snapshot.graph.delivery.final_artifacts {
            if !self.root.join(artifact).exists() {
                warnings.push(format!("final artifact missing: {artifact}"));
            }
        }
        Ok(DoctorReport {
            ok: problems.is_empty(),
            problems,
            warnings,
            info: serde_json::json!({
                "run": snapshot.graph.run.id,
                "events": snapshot.events.events.len(),
                "tree_sha256": report.tree_sha256,
                "policy": snapshot.graph.policy,
                "scope": snapshot.graph.scope,
            }),
        })
    }
}

pub(super) fn failed_assessment(message: String) -> CheckReport {
    CheckReport {
        projection_version: gts_model::PROJECTION_VERSION.into(),
        ok: false,
        run_status: "invalid".into(),
        tree_sha256: String::new(),
        nodes: BTreeMap::new(),
        tests: Vec::new(),
        semantics: Vec::new(),
        failures: vec![RuleVerdict {
            rule: "BUNDLE".into(),
            ok: false,
            detail: message,
        }],
        warnings: Vec::new(),
    }
}

fn push_action(
    actions: &mut Vec<NextAction>,
    seen: &mut BTreeSet<String>,
    command: String,
    reason: impl Into<String>,
) {
    if seen.insert(command.clone()) {
        actions.push(NextAction {
            command,
            reason: reason.into(),
        });
    }
}
