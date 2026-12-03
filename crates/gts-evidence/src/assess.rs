use super::*;

pub fn scenario_hash(graph: &RunGraph, test: &TestDecl) -> Result<String, EvidenceError> {
    let mut scenarios = Vec::new();
    for requirement in &graph.requirements {
        for scenario in &requirement.scenarios {
            if test.scenarios.contains(&scenario.id) {
                scenarios.push(serde_json::json!({
                    "id": scenario.id,
                    "given": scenario.given,
                    "when": scenario.when,
                    "then": scenario.then,
                }));
            }
        }
    }
    let bytes =
        serde_json::to_vec(&scenarios).map_err(|error| EvidenceError::Io(error.to_string()))?;
    Ok(gts_model::sha256_hex(&bytes))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RuleVerdict {
    pub rule: String,
    pub ok: bool,
    pub detail: String,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TestState {
    Current,
    Stale,
    Failing,
    Untested,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TestAssessment {
    pub test: String,
    pub state: TestState,
    pub exit_code: Option<i32>,
    pub tree_sha256: Option<String>,
    pub verifier: Vec<String>,
    pub red_current: bool,
    pub stale_reasons: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SemanticAssessment {
    pub provider: String,
    pub kind: SemanticKind,
    pub strength: EvidenceStrength,
    pub observed: bool,
    pub frs: Vec<String>,
    pub current: bool,
    pub survivors: usize,
    pub unresolved: usize,
    pub problems: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CheckReport {
    pub projection_version: String,
    pub ok: bool,
    pub run_status: String,
    pub tree_sha256: String,
    pub nodes: BTreeMap<String, NodeStatus>,
    pub tests: Vec<TestAssessment>,
    pub semantics: Vec<SemanticAssessment>,
    pub failures: Vec<RuleVerdict>,
    pub warnings: Vec<RuleVerdict>,
}

pub fn assess(
    graph: &RunGraph,
    events: &EventLog,
    root: &Path,
) -> Result<CheckReport, EvidenceError> {
    graph.validate()?;
    let tree = capture_tree_scoped(root, &graph.scope)?;
    assess_with_tree(graph, events, root, tree)
}

pub fn assess_with_tree(
    graph: &RunGraph,
    events: &EventLog,
    root: &Path,
    tree: TreeSnapshot,
) -> Result<CheckReport, EvidenceError> {
    graph.validate()?;
    let workflow: Projection = project(graph, events)?;
    let mut failures = Vec::new();
    let mut warnings = Vec::new();
    if graph.requirements.is_empty() {
        failures.push(rule("R3", "feature has no requirements"));
    }
    if graph.nodes.is_empty() {
        failures.push(rule("R10", "feature has no nodes"));
    }
    if workflow.run_status == gts_workflow::RunStatus::Closed {
        failures.push(rule("R10", "run is closed"));
    }
    let mut observations = BTreeMap::new();
    let mut reds = BTreeMap::new();
    let mut reviews = BTreeMap::new();
    let mut current_review_passes: BTreeMap<(String, u32), BTreeMap<String, (String, String)>> =
        BTreeMap::new();
    let mut current_review_fails: BTreeSet<(String, u32)> = BTreeSet::new();
    let mut fragile_nodes: BTreeSet<String> = BTreeSet::new();
    let mut dispositions: BTreeMap<(String, String), (SemanticDisposition, String)> =
        BTreeMap::new();
    let mut approvals = BTreeSet::new();
    let mut needs_plan_revision = false;
    let mut latest_snapshot: Option<(&str, &str, &str)> = None;

    for event in &events.events {
        match &event.body {
            EventBody::Observation(data) => {
                observations.insert(data.test.clone(), data);
            }
            EventBody::RedObservation(data) => {
                reds.insert(data.test.clone(), data);
            }
            EventBody::Review {
                node,
                round,
                verdict,
                report,
                report_sha256,
                tree_sha256,
                attestation,
            } => {
                let verdict_text = match verdict {
                    Verdict::Pass => "pass",
                    Verdict::Fail => "fail",
                };
                let mut valid_attestation = false;
                let mut reviewer = event.actor.session.clone();
                match attestation {
                    Some(attestation) => {
                        let verified = gts_identity::verify_review(attestation).and_then(|()| {
                            attestation.claim.validate_for(
                                node,
                                *round,
                                verdict_text,
                                report_sha256,
                                tree_sha256,
                            )
                        });
                        match verified {
                            Ok(()) => {
                                valid_attestation = true;
                                reviewer = attestation.claim.principal.clone();
                            }
                            Err(error) => failures.push(rule(
                                "R8",
                                format!("{node} review attestation invalid: {error}"),
                            )),
                        }
                    }
                    None if graph.run.profile == gts_model::Profile::Strict => {
                        failures.push(rule(
                            "R8",
                            format!("{node} strict review must carry a principal attestation"),
                        ));
                    }
                    None => {}
                }
                if attestation.is_some() && !valid_attestation {
                    // An invalid attestation never counts toward quorum.
                } else if *tree_sha256 == tree.tree_sha256 {
                    let key = (node.clone(), *round);
                    if *verdict == Verdict::Pass {
                        current_review_passes
                            .entry(key)
                            .or_default()
                            .insert(reviewer, (report.clone(), report_sha256.clone()));
                    } else {
                        current_review_fails.insert(key);
                    }
                }
                if *verdict == Verdict::Fail {
                    fragile_nodes.insert(node.clone());
                }
                reviews.insert(node.clone(), (verdict, report, report_sha256, tree_sha256));
            }
            EventBody::SemanticReviewed {
                provider,
                mutant,
                tree_sha256,
                disposition,
                ..
            } => {
                dispositions.insert(
                    (provider.clone(), mutant.clone()),
                    (*disposition, tree_sha256.clone()),
                );
            }
            EventBody::Approved { gate, .. } => {
                approvals.insert(gate.clone());
            }
            EventBody::EscalationResolved { .. } => needs_plan_revision = true,
            EventBody::PlanRevised { .. } => needs_plan_revision = false,
            EventBody::SnapshotAttested {
                subject_kind: gts_model::EvidenceSubjectKind::ExternalSnapshot,
                snapshot_path,
                snapshot_sha256,
                tree_sha256,
                ..
            } => {
                latest_snapshot = Some((
                    snapshot_path.as_str(),
                    snapshot_sha256.as_str(),
                    tree_sha256.as_str(),
                ));
            }
            _ => {}
        }
    }

    if needs_plan_revision {
        failures.push(rule(
            "R12",
            "resolved escalation requires a later plan revision",
        ));
    }

    for requirement in &graph.requirements {
        if !requirement.clarified {
            failures.push(rule("R3", format!("{} is not clarified", requirement.id)));
        }
        if requirement.scenarios.is_empty() {
            failures.push(rule("R3", format!("{} has no scenarios", requirement.id)));
        }
        let nodes: Vec<_> = graph
            .nodes
            .iter()
            .filter(|node| node.implements.contains(&requirement.id))
            .collect();
        if nodes.is_empty() {
            failures.push(rule(
                "R4",
                format!("{} has no implementing node", requirement.id),
            ));
        }
        for scenario in &requirement.scenarios {
            let tests: Vec<_> = graph
                .tests
                .iter()
                .filter(|test| test.scenarios.contains(&scenario.id))
                .collect();
            if graph.run.kind == gts_model::RunKind::Code && tests.is_empty() {
                failures.push(rule("R15", format!("{} has no covering test", scenario.id)));
            }
        }
    }

    let mut checked_review_artifacts = BTreeSet::new();
    for node in &graph.nodes {
        if workflow.status(&node.id) != Some(NodeStatus::Passed) {
            failures.push(rule("R10", format!("{} has not passed", node.id)));
        }
        let Some((verdict, report, hash, review_tree)) = reviews.get(&node.id) else {
            failures.push(rule("R8", format!("{} has no passing review", node.id)));
            continue;
        };
        if **verdict != Verdict::Pass {
            failures.push(rule("R8", format!("{} latest review failed", node.id)));
            continue;
        }
        if **review_tree != tree.tree_sha256 {
            failures.push(rule("R8", format!("{} review is stale", node.id)));
        }
        let round = workflow.rounds.get(&node.id).copied().unwrap_or(0);
        let review_key = (node.id.clone(), round);
        let passing = current_review_passes
            .get(&review_key)
            .map(BTreeMap::len)
            .unwrap_or(0);
        let required_passes = if fragile_nodes.contains(&node.id) {
            gts_workflow::required_reviews(graph.run.profile).max(2)
        } else {
            gts_workflow::required_reviews(graph.run.profile)
        };
        if current_review_fails.contains(&review_key) || passing < required_passes {
            failures.push(rule(
                "R8",
                format!("{} lacks enough current-tree passing reviews", node.id),
            ));
        }
        if checked_review_artifacts.insert((report.to_string(), hash.to_string())) {
            match read_evidence_artifact(root, report, hash) {
                Ok(_) => {}
                Err(error) => failures.push(rule(
                    "R8",
                    format!("{} review unreadable or corrupt: {error}", node.id),
                )),
            }
        }
        if let Some(passes) = current_review_passes.get(&review_key) {
            for (report, hash) in passes.values() {
                if !checked_review_artifacts.insert((report.clone(), hash.clone())) {
                    continue;
                }
                if let Err(error) = read_evidence_artifact(root, report, hash) {
                    failures.push(rule(
                        "R8",
                        format!("{} review unreadable or corrupt: {error}", node.id),
                    ));
                }
            }
        }
    }

    if graph.run.kind == gts_model::RunKind::Code {
        for test in &graph.tests {
            if test.node.is_none() && !test.external {
                failures.push(rule("R4", format!("{} has no implementing node", test.id)));
            }
            let argv = argv_for(test)?;
            let current_file = test
                .file
                .as_ref()
                .map(|file| file_hash(root, file))
                .transpose()?;
            let Some(red) = reds.get(&test.id) else {
                failures.push(rule("R17", format!("{} has no red evidence", test.id)));
                continue;
            };
            if red.exit_code == 0 {
                failures.push(rule("R17", format!("{} red evidence is green", test.id)));
            }
            if red.argv != argv || red.file_sha256 != current_file {
                failures.push(rule(
                    "R17",
                    format!(
                        "{} red evidence no longer matches its verifier or file",
                        test.id
                    ),
                ));
            }
            let Some(observation) = observations.get(&test.id) else {
                failures.push(rule("R7", format!("{} has no observation", test.id)));
                continue;
            };
            if observation.exit_code != 0 {
                failures.push(rule("R7", format!("{} latest observation is red", test.id)));
            }
            if observation.tree_sha256 != tree.tree_sha256 {
                failures.push(rule("R14", format!("{} evidence is stale", test.id)));
            }
            if observation.argv != argv {
                failures.push(rule("R14", format!("{} verifier changed", test.id)));
            }
            if let Some(file) = &test.file {
                if observation.file_sha256.as_deref() != Some(file_hash(root, file)?.as_str()) {
                    failures.push(rule("R14", format!("{} test file changed", test.id)));
                }
            }
        }
    }

    if graph.run.kind == gts_model::RunKind::Operation && graph.gates.is_empty() {
        failures.push(rule(
            "R17",
            "operation run requires at least one declared approval gate",
        ));
    }

    let snapshot_valid = match latest_snapshot {
        Some((snapshot_path, snapshot_sha256, snap_tree)) => {
            if snap_tree != tree.tree_sha256 {
                Err(rule("R16", "external snapshot evidence is stale"))
            } else if !snapshot_matches(root, snapshot_path, snapshot_sha256) {
                Err(rule("R16", "external snapshot file changed or missing"))
            } else {
                Ok(true)
            }
        }
        None => Ok(false),
    };

    let required_kind = match graph.run.kind {
        gts_model::RunKind::Code => Some(SemanticKind::Mutation),
        gts_model::RunKind::Docs => Some(SemanticKind::Exemption),
        gts_model::RunKind::Research => match &snapshot_valid {
            Ok(true) => None,
            Ok(false) => Some(SemanticKind::Exemption),
            Err(failure) => {
                failures.push(failure.clone());
                None
            }
        },
        gts_model::RunKind::Operation => {
            match &snapshot_valid {
                Ok(true) => {}
                Ok(false) => failures.push(rule(
                    "R16",
                    "operation run has no external preflight snapshot",
                )),
                Err(failure) => failures.push(failure.clone()),
            }
            None
        }
    };
    if let Some(required_kind) = required_kind {
        for requirement in &graph.requirements {
            let latest = events.events.iter().rev().find(|event| {
                matches!(
                    &event.body,
                    EventBody::Semantic { frs, .. } if frs.contains(&requirement.id)
                )
            });
            let Some(event) = latest else {
                failures.push(rule(
                    "R16",
                    format!("{} has no current semantic evidence", requirement.id),
                ));
                continue;
            };
            let EventBody::Semantic {
                provider,
                kind,
                frs,
                tree_sha256,
                report_sha256,
                report,
                ..
            } = &event.body
            else {
                continue;
            };
            if *kind != required_kind {
                failures.push(rule("R16", "semantic kind does not match run kind"));
            } else if *tree_sha256 != tree.tree_sha256 {
                failures.push(rule("R16", "semantic evidence is stale"));
            } else if *kind == SemanticKind::Mutation {
                match read_evidence_artifact(root, report, report_sha256) {
                    Err(error) => {
                        failures.push(rule("R16", format!("semantic report unreadable: {error}")))
                    }
                    Ok(bytes) => match serde_json::from_slice::<SemanticReportFile>(&bytes) {
                        Err(error) => failures
                            .push(rule("R16", format!("semantic report malformed: {error}"))),
                        Ok(parsed) if parsed.frs != *frs => {
                            failures.push(rule("R16", "semantic report requirements changed"));
                        }
                        Ok(parsed) => {
                            for mutant in &parsed.mutants {
                                match mutant.status.as_str() {
                                    "killed" => {}
                                    "survived" => {
                                        let review = dispositions
                                            .get(&(provider.clone(), mutant.mutant.clone()));
                                        match review {
                                            Some((disposition, review_tree))
                                                if matches!(
                                                    disposition,
                                                    SemanticDisposition::Equivalent
                                                        | SemanticDisposition::Accepted
                                                ) && review_tree == tree_sha256 => {}
                                            Some(_) => failures.push(rule(
                                                "R16",
                                                format!(
                                                    "{} has a blocking survivor disposition",
                                                    mutant.mutant
                                                ),
                                            )),
                                            None => failures.push(rule(
                                                "R16",
                                                format!(
                                                    "{} has no survivor disposition",
                                                    mutant.mutant
                                                ),
                                            )),
                                        }
                                    }
                                    "no_tests" | "other" => failures.push(rule(
                                        "R16",
                                        format!("{} cannot be reviewed away", mutant.mutant),
                                    )),
                                    _ => failures.push(rule(
                                        "R16",
                                        format!("{} has invalid status", mutant.mutant),
                                    )),
                                }
                            }
                        }
                    },
                }
            }
        }
    }

    let test_assessments = graph
        .tests
        .iter()
        .map(|test| {
            test_assessment(
                graph,
                test,
                observations.get(&test.id),
                reds.get(&test.id),
                &tree,
                root,
            )
        })
        .collect::<Result<Vec<_>, _>>()?;
    let semantic_assessments = semantic_assessments(graph, events, root, &tree, &dispositions)?;

    for gate in &graph.gates {
        if !approvals.contains(&gate.id) {
            failures.push(rule("R12", format!("{} is not approved", gate.id)));
        }
    }
    for artifact in &graph.delivery.final_artifacts {
        if !tree.files.contains_key(artifact) && !root.join(artifact).exists() {
            failures.push(rule("R10", format!("final artifact missing: {artifact}")));
        }
    }
    if graph.delivery.global_acceptance.is_empty() {
        warnings.push(rule("R10", "global acceptance is empty"));
    }

    let ok = failures.is_empty();
    Ok(CheckReport {
        projection_version: gts_model::PROJECTION_VERSION.into(),
        ok,
        run_status: format!("{:?}", workflow.run_status).to_ascii_lowercase(),
        tree_sha256: tree.tree_sha256,
        nodes: workflow.statuses,
        tests: test_assessments,
        semantics: semantic_assessments,
        failures,
        warnings,
    })
}

fn test_assessment(
    _graph: &RunGraph,
    test: &TestDecl,
    observation: Option<&&ObservationData>,
    red: Option<&&ObservationData>,
    tree: &TreeSnapshot,
    root: &Path,
) -> Result<TestAssessment, EvidenceError> {
    let argv = argv_for(test)?;
    let current_file = test
        .file
        .as_ref()
        .map(|file| file_hash(root, file))
        .transpose()?;
    let red_current = red.is_some_and(|entry| {
        entry.exit_code != 0 && entry.argv == argv && entry.file_sha256 == current_file
    });
    let mut stale_reasons = Vec::new();
    let (state, exit_code, tree_sha256) = match observation {
        None => (TestState::Untested, None, None),
        Some(entry) => {
            if entry.tree_sha256 != tree.tree_sha256 {
                stale_reasons.push("project tree changed".into());
            }
            if entry.argv != argv {
                stale_reasons.push("verifier changed".into());
            }
            if let Some(file) = &test.file {
                if entry.file_sha256.as_deref() != Some(file_hash(root, file)?.as_str()) {
                    stale_reasons.push("test file changed".into());
                }
            }
            let state = if entry.exit_code != 0 {
                TestState::Failing
            } else if stale_reasons.is_empty() {
                TestState::Current
            } else {
                TestState::Stale
            };
            (
                state,
                Some(entry.exit_code),
                Some(entry.tree_sha256.clone()),
            )
        }
    };
    Ok(TestAssessment {
        test: test.id.clone(),
        state,
        exit_code,
        tree_sha256,
        verifier: argv,
        red_current,
        stale_reasons,
    })
}

fn semantic_assessments(
    graph: &RunGraph,
    events: &EventLog,
    root: &Path,
    tree: &TreeSnapshot,
    dispositions: &BTreeMap<(String, String), (SemanticDisposition, String)>,
) -> Result<Vec<SemanticAssessment>, EvidenceError> {
    let mut latest: BTreeMap<String, &EventBody> = BTreeMap::new();
    for event in &events.events {
        if let EventBody::Semantic { provider, .. } = &event.body {
            latest.insert(provider.clone(), &event.body);
        }
    }
    let required_kind = match graph.run.kind {
        gts_model::RunKind::Code => SemanticKind::Mutation,
        gts_model::RunKind::Docs | gts_model::RunKind::Research | gts_model::RunKind::Operation => {
            SemanticKind::Exemption
        }
    };
    let mut out = Vec::new();
    for (provider, body) in latest {
        let EventBody::Semantic {
            kind,
            frs,
            tree_sha256,
            report_sha256,
            report,
            strength,
            run,
            ..
        } = body
        else {
            continue;
        };
        let mut problems = Vec::new();
        let mut current = *kind == required_kind && *tree_sha256 == tree.tree_sha256;
        if *kind != required_kind {
            problems.push("semantic kind does not match run".into());
        }
        if *tree_sha256 != tree.tree_sha256 {
            problems.push("semantic evidence is stale".into());
        }
        let mut survivors = 0;
        let mut unresolved = 0;
        if *kind == SemanticKind::Mutation {
            match read_evidence_artifact(root, report, report_sha256) {
                Err(error) => problems.push(format!("report unreadable: {error}")),
                Ok(bytes) => match serde_json::from_slice::<SemanticReportFile>(&bytes) {
                    Err(error) => problems.push(format!("report malformed: {error}")),
                    Ok(parsed) if parsed.frs != *frs => {
                        problems.push("report requirements changed".into());
                    }
                    Ok(parsed) => {
                        for mutant in &parsed.mutants {
                            match mutant.status.as_str() {
                                "killed" => {}
                                "survived" => {
                                    survivors += 1;
                                    let review = dispositions
                                        .get(&(provider.clone(), mutant.mutant.clone()));
                                    let accepted = matches!(
                                        review,
                                        Some((disposition, review_tree))
                                            if matches!(
                                                disposition,
                                                SemanticDisposition::Equivalent
                                                    | SemanticDisposition::Accepted
                                            ) && review_tree == tree_sha256
                                    );
                                    if !accepted {
                                        unresolved += 1;
                                        problems.push(format!(
                                            "{} has no accepting survivor review",
                                            mutant.mutant
                                        ));
                                    }
                                }
                                "no_tests" | "other" => {
                                    survivors += 1;
                                    unresolved += 1;
                                    problems
                                        .push(format!("{} cannot be reviewed away", mutant.mutant));
                                }
                                _ => {
                                    unresolved += 1;
                                    problems.push(format!("{} has invalid status", mutant.mutant));
                                }
                            }
                        }
                    }
                },
            }
        }
        if !problems.is_empty() {
            current = false;
        }
        out.push(SemanticAssessment {
            provider,
            kind: *kind,
            strength: *strength,
            observed: run.is_some(),
            frs: frs.clone(),
            current,
            survivors,
            unresolved,
            problems,
        });
    }
    Ok(out)
}

#[derive(Debug, Deserialize)]
struct SemanticReportFile {
    frs: Vec<String>,
    mutants: Vec<SemanticMutant>,
}

#[derive(Debug, Deserialize)]
struct SemanticMutant {
    mutant: String,
    status: String,
}

fn snapshot_matches(root: &Path, relative: &str, expected_hash: &str) -> bool {
    match read_workspace_file(root, relative) {
        Ok(bytes) => gts_model::sha256_hex(&bytes) == expected_hash,
        Err(_) => gts_artifact::ArtifactStore::new(root)
            .get(expected_hash)
            .ok()
            .flatten()
            .is_some(),
    }
}

pub fn read_evidence_artifact(
    root: &Path,
    relative: &str,
    expected_hash: &str,
) -> std::result::Result<Vec<u8>, String> {
    if let Ok(bytes) = read_workspace_file(root, relative) {
        if gts_model::sha256_hex(&bytes) == expected_hash {
            return Ok(bytes);
        }
    }
    gts_artifact::ArtifactStore::new(root)
        .get(expected_hash)
        .map_err(|error| error.to_string())?
        .ok_or_else(|| "artifact not found".into())
}

pub(crate) fn read_workspace_file(
    root: &Path,
    relative: &str,
) -> std::result::Result<Vec<u8>, String> {
    let path = Path::new(relative);
    if path.is_absolute() {
        return Err("path must be workspace-relative".into());
    }
    let root = root.canonicalize().map_err(|error| error.to_string())?;
    let canonical = root
        .join(path)
        .canonicalize()
        .map_err(|error| error.to_string())?;
    if !canonical.starts_with(&root) {
        return Err("path escapes workspace".into());
    }
    let metadata = std::fs::metadata(&canonical).map_err(|error| error.to_string())?;
    if metadata.len() > MAX_EVIDENCE_READ_BYTES {
        return Err(format!(
            "evidence file exceeds the {MAX_EVIDENCE_READ_BYTES}-byte read limit"
        ));
    }
    std::fs::read(canonical).map_err(|error| error.to_string())
}

fn rule(id: &str, detail: impl Into<String>) -> RuleVerdict {
    RuleVerdict {
        rule: id.into(),
        ok: false,
        detail: detail.into(),
    }
}

pub(crate) fn git(root: &Path, args: &[&str]) -> Option<Vec<u8>> {
    let output = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(args)
        .output()
        .ok()?;
    output.status.success().then_some(output.stdout)
}

pub(crate) fn collect_walk(
    root: &Path,
    dir: &Path,
    paths: &mut BTreeSet<String>,
) -> Result<(), EvidenceError> {
    for entry in std::fs::read_dir(dir).map_err(|error| EvidenceError::Io(error.to_string()))? {
        let entry = entry.map_err(|error| EvidenceError::Io(error.to_string()))?;
        let path = entry.path();
        let rel = path
            .strip_prefix(root)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        let metadata = std::fs::symlink_metadata(&path)
            .map_err(|error| EvidenceError::Io(format!("{rel}: {error}")))?;
        if metadata.file_type().is_symlink() {
            paths.insert(rel);
        } else if metadata.is_dir() {
            if !SAFETY_DIRS.contains(&entry.file_name().to_string_lossy().as_ref()) {
                collect_walk(root, &path, paths)?;
            }
        } else {
            paths.insert(rel);
        }
    }
    Ok(())
}

pub fn evidence_excluded(rel: &str, scope: &EvidenceScope) -> Result<bool, EvidenceError> {
    Ok(!ScopeMatcher::new(scope)?.holds(rel))
}

pub(crate) fn diff(before: &TreeSnapshot, after: &TreeSnapshot) -> String {
    let mut changed = Vec::new();
    for (path, hash) in &before.files {
        if after.files.get(path) != Some(hash) {
            changed.push(path.clone());
        }
    }
    for path in after.files.keys() {
        if !before.files.contains_key(path) {
            changed.push(path.clone());
        }
    }
    changed.truncate(8);
    changed.join(", ")
}
