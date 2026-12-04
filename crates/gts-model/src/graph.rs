use super::*;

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
