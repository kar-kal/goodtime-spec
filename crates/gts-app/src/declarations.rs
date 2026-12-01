//! Graph declaration mutations.

use super::*;

impl App {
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
        let snapshot = self.snapshot()?;
        let workflow = project(&snapshot.graph, &snapshot.events)?;
        ensure_active(&workflow)?;
        if let Some(id) = self.current_operation_id() {
            if snapshot
                .events
                .events
                .iter()
                .any(|event| event.operation_id.as_deref() == Some(&id))
            {
                return Err(reject(format!("operation id {id} was already applied")));
            }
        }
        let expected = snapshot.fingerprint()?;
        let mut graph = snapshot.graph.clone();
        let (key_name, old_value) = match key {
            PolicyKey::AllowCustomRunner => {
                let previous = graph.policy.allow_custom_runner;
                graph.policy.allow_custom_runner = value;
                ("allow_custom_runner", previous)
            }
            PolicyKey::AllowExternalTests => {
                let previous = graph.policy.allow_external_tests;
                graph.policy.allow_external_tests = value;
                ("allow_external_tests", previous)
            }
            PolicyKey::RequireTestFile => {
                let previous = graph.policy.require_test_file;
                graph.policy.require_test_file = value;
                ("require_test_file", previous)
            }
        };
        graph.validate()?;
        let operation_id = self.current_operation_id();
        let mut events = snapshot.events.clone();
        events.append_with_operation(
            actor.clone(),
            EventBody::DeclarationMutated {
                summary: "run declaration changed".into(),
            },
            operation_id.clone(),
        )?;
        if old_value != value {
            events.append_with_operation(
                actor.clone(),
                EventBody::PolicyChanged {
                    key: key_name.into(),
                    old_value,
                    new_value: value,
                },
                operation_id,
            )?;
        }
        project(&graph, &events)?;
        self.store.commit_expected(&graph, &events, &expected)?;
        Ok(graph.policy)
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
                timeout_secs: new.timeout_secs,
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
}
