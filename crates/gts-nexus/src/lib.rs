//! A small, strict Nexus declaration format for goodtime-spec runs.

use gts_model::{
    ActorRole, DeliveryDefinition, EvidenceScope, ExecutionPolicy, Gate, Node, Requirement, Run,
    RunGraph, RunKind, RunnerKind, Scenario, TestDecl,
};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::Path;

#[derive(Debug, thiserror::Error)]
pub enum NexusError {
    #[error("line {line}: {message}")]
    Parse { line: usize, message: String },
    #[error("{0}")]
    Model(#[from] gts_model::ModelError),
    #[error("cannot read {path}: {source}")]
    Io {
        path: String,
        #[source]
        source: std::io::Error,
    },
}

pub type Result<T> = std::result::Result<T, NexusError>;

pub fn parse(input: &str) -> Result<RunGraph> {
    let mut run = None;
    let mut requirements = Vec::new();
    let mut nodes = Vec::new();
    let mut tests = Vec::new();
    let mut gates = Vec::new();
    let mut delivery = DeliveryDefinition::default();
    let mut policy = ExecutionPolicy::default();
    let mut scope = EvidenceScope::default();

    for (index, raw) in input.lines().enumerate() {
        let line = index + 1;
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let tokens =
            tokenize_line(trimmed).map_err(|message| NexusError::Parse { line, message })?;
        if tokens.is_empty() {
            continue;
        }
        let kind = tokens[0].as_str();
        if kind == "schema" {
            if tokens.len() != 2 {
                return Err(NexusError::Parse {
                    line,
                    message: "schema declaration must be: schema <id>".into(),
                });
            }
            if tokens[1] != gts_model::RUN_SCHEMA {
                return Err(NexusError::Parse {
                    line,
                    message: format!("unsupported schema {}", tokens[1]),
                });
            }
            continue;
        }
        let fields =
            parse_fields(&tokens[1..]).map_err(|message| NexusError::Parse { line, message })?;
        match kind {
            "run" => {
                if run.is_some() {
                    return Err(duplicate(line, "run"));
                }
                run = Some(Run {
                    id: required(&fields, "id")?,
                    name: required(&fields, "name")?,
                    kind: match required(&fields, "kind")?.as_str() {
                        "code" => RunKind::Code,
                        "docs" => RunKind::Docs,
                        "research" => RunKind::Research,
                        "operation" => RunKind::Operation,
                        other => {
                            return Err(NexusError::Model(gts_model::ModelError::Invalid(
                                format!("unknown run kind {other}"),
                            )));
                        }
                    },
                    profile: parse_profile(required(&fields, "profile")?)?,
                    workspace: required(&fields, "workspace")?,
                    created: required(&fields, "created")?,
                });
            }
            "requirement" => requirements.push(Requirement {
                id: required(&fields, "id")?,
                text: required(&fields, "text")?,
                priority: required(&fields, "priority")?,
                clarified: parse_bool(required(&fields, "clarified")?)?,
                scenarios: Vec::new(),
            }),
            "scenario" => {
                let scenario = Scenario {
                    id: required(&fields, "id")?,
                    requirement: required(&fields, "requirement")?,
                    given: required(&fields, "given")?,
                    when: required(&fields, "when")?,
                    then: required(&fields, "then")?,
                };
                let requirement = requirements
                    .iter_mut()
                    .find(|item| item.id == scenario.requirement)
                    .ok_or_else(|| NexusError::Parse {
                        line,
                        message: format!("unknown requirement {}", scenario.requirement),
                    })?;
                requirement.scenarios.push(scenario);
            }
            "node" => nodes.push(Node {
                id: required(&fields, "id")?,
                text: required(&fields, "text")?,
                implements: parse_list(required(&fields, "implements")?),
                artifact: optional(&fields, "artifact")?,
                depends_on: parse_list(optional(&fields, "depends_on")?.unwrap_or_default()),
                owner: match optional(&fields, "owner")?.as_deref() {
                    None | Some("object") => ActorRole::Object,
                    Some("meta") => ActorRole::Meta,
                    Some("review") => ActorRole::Review,
                    Some("operator") => ActorRole::Operator,
                    Some(other) => {
                        return Err(NexusError::Parse {
                            line,
                            message: format!("unknown owner {other}"),
                        });
                    }
                },
            }),
            "test" => tests.push(TestDecl {
                id: required(&fields, "id")?,
                text: required(&fields, "text")?,
                node: optional(&fields, "node")?,
                verifies: parse_list(required(&fields, "verifies")?),
                scenarios: parse_list(optional(&fields, "scenarios")?.unwrap_or_default()),
                runner: parse_runner(required(&fields, "runner")?)?,
                file: optional(&fields, "file")?,
                selector: optional(&fields, "selector")?,
                external: parse_bool(
                    optional(&fields, "external")?.unwrap_or_else(|| "false".into()),
                )?,
                custom_argv: parse_json_list(
                    optional(&fields, "custom_argv")?.unwrap_or_else(|| "[]".into()),
                )?,
                timeout_secs: optional(&fields, "timeout_secs")?
                    .map(|value| {
                        value.parse::<u64>().map_err(|_| NexusError::Parse {
                            line,
                            message: "timeout_secs must be an unsigned integer".into(),
                        })
                    })
                    .transpose()?
                    .unwrap_or(gts_model::DEFAULT_TEST_TIMEOUT_SECS),
            }),
            "gate" => gates.push(Gate {
                id: required(&fields, "id")?,
                node: required(&fields, "node")?,
                operation: required(&fields, "operation")?,
                scope: required(&fields, "scope")?,
            }),
            "scope" => {
                scope = EvidenceScope {
                    include: parse_list(required(&fields, "include")?),
                    exclude: parse_list(optional(&fields, "exclude")?.unwrap_or_default()),
                    reinclude: parse_list(optional(&fields, "reinclude")?.unwrap_or_default()),
                };
            }
            "policy" => {
                policy = ExecutionPolicy {
                    allow_custom_runner: parse_bool(required(&fields, "allow_custom_runner")?)?,
                    allow_external_tests: parse_bool(required(&fields, "allow_external_tests")?)?,
                    require_test_file: parse_bool(required(&fields, "require_test_file")?)?,
                };
            }
            "delivery" => {
                delivery = DeliveryDefinition {
                    final_artifacts: parse_list(
                        optional(&fields, "final_artifacts")?.unwrap_or_default(),
                    ),
                    global_acceptance: parse_list(
                        optional(&fields, "global_acceptance")?.unwrap_or_default(),
                    ),
                    non_goals: parse_list(optional(&fields, "non_goals")?.unwrap_or_default()),
                    constraints: parse_list(optional(&fields, "constraints")?.unwrap_or_default()),
                    reversibility: parse_list(
                        optional(&fields, "reversibility")?.unwrap_or_default(),
                    ),
                };
            }
            other => {
                return Err(NexusError::Parse {
                    line,
                    message: format!("unknown declaration {other}"),
                });
            }
        }
    }

    let graph = RunGraph {
        schema: gts_model::RUN_SCHEMA.into(),
        run: run.ok_or_else(|| NexusError::Parse {
            line: 1,
            message: "missing run declaration".into(),
        })?,
        requirements,
        nodes,
        tests,
        gates,
        delivery,
        policy,
        scope,
    };
    graph.validate()?;
    Ok(graph)
}

pub fn load(path: impl AsRef<Path>) -> Result<RunGraph> {
    let path = path.as_ref();
    let text = std::fs::read_to_string(path).map_err(|source| NexusError::Io {
        path: path.display().to_string(),
        source,
    })?;
    parse(&text)
}

pub fn serialize(graph: &RunGraph) -> Result<String> {
    graph.validate()?;
    let mut lines = vec![format!("schema {}", graph.schema)];
    lines.push(line(
        "run",
        BTreeMap::from([
            ("id", graph.run.id.clone()),
            ("name", graph.run.name.clone()),
            ("kind", enum_text(&graph.run.kind)),
            ("profile", enum_text(&graph.run.profile)),
            ("workspace", graph.run.workspace.clone()),
            ("created", graph.run.created.clone()),
        ]),
    ));
    for requirement in &graph.requirements {
        lines.push(line(
            "requirement",
            BTreeMap::from([
                ("id", requirement.id.clone()),
                ("text", requirement.text.clone()),
                ("priority", requirement.priority.clone()),
                ("clarified", requirement.clarified.to_string()),
            ]),
        ));
        for scenario in &requirement.scenarios {
            lines.push(line(
                "scenario",
                BTreeMap::from([
                    ("id", scenario.id.clone()),
                    ("requirement", scenario.requirement.clone()),
                    ("given", scenario.given.clone()),
                    ("when", scenario.when.clone()),
                    ("then", scenario.then.clone()),
                ]),
            ));
        }
    }
    for node in &graph.nodes {
        lines.push(line(
            "node",
            BTreeMap::from([
                ("id", node.id.clone()),
                ("text", node.text.clone()),
                ("implements", node.implements.join(",")),
                ("artifact", node.artifact.clone().unwrap_or_default()),
                ("depends_on", node.depends_on.join(",")),
                ("owner", enum_text(&node.owner)),
            ]),
        ));
    }
    for test in &graph.tests {
        lines.push(line(
            "test",
            BTreeMap::from([
                ("id", test.id.clone()),
                ("text", test.text.clone()),
                ("node", test.node.clone().unwrap_or_default()),
                ("verifies", test.verifies.join(",")),
                ("scenarios", test.scenarios.join(",")),
                ("runner", enum_text(&test.runner)),
                ("file", test.file.clone().unwrap_or_default()),
                ("selector", test.selector.clone().unwrap_or_default()),
                ("external", test.external.to_string()),
                (
                    "custom_argv",
                    serde_json::to_string(&test.custom_argv).expect("argv serialization"),
                ),
                ("timeout_secs", test.timeout_secs.to_string()),
            ]),
        ));
    }
    for gate in &graph.gates {
        lines.push(line(
            "gate",
            BTreeMap::from([
                ("id", gate.id.clone()),
                ("node", gate.node.clone()),
                ("operation", gate.operation.clone()),
                ("scope", gate.scope.clone()),
            ]),
        ));
    }
    lines.push(line(
        "scope",
        BTreeMap::from([
            ("include", graph.scope.include.join(",")),
            ("exclude", graph.scope.exclude.join(",")),
            ("reinclude", graph.scope.reinclude.join(",")),
        ]),
    ));
    lines.push(line(
        "policy",
        BTreeMap::from([
            (
                "allow_custom_runner",
                graph.policy.allow_custom_runner.to_string(),
            ),
            (
                "allow_external_tests",
                graph.policy.allow_external_tests.to_string(),
            ),
            (
                "require_test_file",
                graph.policy.require_test_file.to_string(),
            ),
        ]),
    ));
    lines.push(line(
        "delivery",
        BTreeMap::from([
            ("final_artifacts", graph.delivery.final_artifacts.join(",")),
            (
                "global_acceptance",
                graph.delivery.global_acceptance.join(","),
            ),
            ("non_goals", graph.delivery.non_goals.join(",")),
            ("constraints", graph.delivery.constraints.join(",")),
            ("reversibility", graph.delivery.reversibility.join(",")),
        ]),
    ));
    Ok(format!("{}\n", lines.join("\n")))
}

fn tokenize_line(line: &str) -> std::result::Result<Vec<String>, String> {
    let bytes = line.as_bytes();
    let mut tokens = Vec::new();
    let mut index = 0;
    while index < bytes.len() {
        while index < bytes.len() && bytes[index].is_ascii_whitespace() {
            index += 1;
        }
        if index == bytes.len() {
            break;
        }
        let start = index;
        while index < bytes.len() && bytes[index] != b'=' && !bytes[index].is_ascii_whitespace() {
            index += 1;
        }
        if index < bytes.len() && bytes[index] == b'=' {
            index += 1;
            if index < bytes.len() && bytes[index] == b'"' {
                index += 1;
                let mut closed = false;
                while index < bytes.len() {
                    match bytes[index] {
                        b'\\' => index = index.saturating_add(2),
                        b'"' => {
                            index += 1;
                            closed = true;
                            break;
                        }
                        _ => index += 1,
                    }
                }
                if !closed || index > bytes.len() {
                    return Err("unterminated quoted value".into());
                }
            } else {
                while index < bytes.len() && !bytes[index].is_ascii_whitespace() {
                    index += 1;
                }
            }
        }
        tokens.push(line[start..index].to_string());
    }
    Ok(tokens)
}

fn parse_fields(tokens: &[String]) -> std::result::Result<BTreeMap<String, String>, String> {
    let mut fields = BTreeMap::new();
    for token in tokens {
        let Some((key, value)) = token.split_once('=') else {
            return Err(format!("expected key=value, got {token}"));
        };
        let value = if value.starts_with('"') {
            serde_json::from_str::<String>(value)
                .map_err(|error| format!("invalid quoted value for {key}: {error}"))?
        } else {
            value.to_string()
        };
        if key.is_empty() || fields.insert(key.to_string(), value).is_some() {
            return Err(format!("empty or duplicate field {key}"));
        }
    }
    Ok(fields)
}

fn required(fields: &BTreeMap<String, String>, key: &str) -> Result<String> {
    fields.get(key).cloned().ok_or_else(|| NexusError::Parse {
        line: 0,
        message: format!("missing field {key}"),
    })
}

fn optional(fields: &BTreeMap<String, String>, key: &str) -> Result<Option<String>> {
    Ok(fields.get(key).cloned().filter(|value| !value.is_empty()))
}

fn parse_bool(value: String) -> Result<bool> {
    match value.as_str() {
        "true" => Ok(true),
        "false" => Ok(false),
        _ => Err(NexusError::Parse {
            line: 0,
            message: format!("invalid boolean {value}"),
        }),
    }
}

fn parse_list(value: String) -> Vec<String> {
    value
        .split(',')
        .map(str::trim)
        .filter(|item| !item.is_empty())
        .map(str::to_string)
        .collect()
}

fn parse_json_list(value: String) -> Result<Vec<String>> {
    let parsed: Value = serde_json::from_str(&value).map_err(|_| NexusError::Parse {
        line: 0,
        message: format!("invalid JSON list {value}"),
    })?;
    let items = parsed.as_array().ok_or_else(|| NexusError::Parse {
        line: 0,
        message: "custom_argv must be a JSON array".into(),
    })?;
    if !items.iter().all(Value::is_string) {
        return Err(NexusError::Parse {
            line: 0,
            message: "custom_argv entries must be strings".into(),
        });
    }
    Ok(items
        .iter()
        .map(|item| item.as_str().unwrap().to_string())
        .collect())
}

fn parse_profile(value: String) -> Result<gts_model::Profile> {
    match value.as_str() {
        "light" => Ok(gts_model::Profile::Light),
        "standard" => Ok(gts_model::Profile::Standard),
        "strict" => Ok(gts_model::Profile::Strict),
        _ => Err(NexusError::Parse {
            line: 0,
            message: format!("unknown profile {value}"),
        }),
    }
}

fn parse_runner(value: String) -> Result<RunnerKind> {
    match value.as_str() {
        "unittest" => Ok(RunnerKind::Unittest),
        "pytest" => Ok(RunnerKind::Pytest),
        "go" => Ok(RunnerKind::Go),
        "node" => Ok(RunnerKind::Node),
        "custom" => Ok(RunnerKind::Custom),
        _ => Err(NexusError::Parse {
            line: 0,
            message: format!("unknown runner {value}"),
        }),
    }
}

fn line(kind: &str, fields: BTreeMap<&str, String>) -> String {
    let mut rendered = vec![kind.to_string()];
    for (key, value) in fields {
        rendered.push(format!("{key}={}", quote(&value)));
    }
    rendered.join(" ")
}

fn quote(value: &str) -> String {
    serde_json::to_string(value).expect("string serialization")
}

fn enum_text<T: Serialize>(value: &T) -> String {
    serde_json::to_value(value)
        .ok()
        .and_then(|value| value.as_str().map(str::to_string))
        .unwrap_or_default()
}

use serde::Serialize;

fn duplicate(line: usize, kind: &str) -> NexusError {
    NexusError::Parse {
        line,
        message: format!("duplicate {kind} declaration"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> RunGraph {
        parse(
            r#"schema goodtime-spec/run/v1
run id=001-demo name="Demo run" kind=code profile=standard workspace="." created="2026-01-01T00:00:00Z"
requirement id=FR-001 text="System SHALL group photos" priority=P1 clarified=false
scenario id=FR-001-S01 requirement=FR-001 given="photos" when="grouped" then="by date"
node id=N-001 text="Implement grouping" implements=FR-001 artifact="grouping.py" depends_on= owner=object
test id=TEST-001 text="Grouping test" node=N-001 verifies=FR-001 scenarios=FR-001-S01 runner=unittest file="tests/test_grouping.py" selector= external=false custom_argv=[]
delivery final_artifacts=grouping.py global_acceptance="all scenarios pass" non_goals= constraints= reversibility=local
"#,
        )
        .unwrap()
    }

    #[test]
    fn nexus_roundtrip_is_stable() {
        let graph = sample();
        let text = serialize(&graph).unwrap();
        assert_eq!(parse(&text).unwrap(), graph);
        assert_eq!(serialize(&parse(&text).unwrap()).unwrap(), text);
    }

    #[test]
    fn quoted_values_preserve_backslashes_quotes_and_newlines() {
        let mut graph = sample();
        graph.run.name = "name \"with\" \\ slash".into();
        graph.requirements[0].text = "line1\nline2 \"quoted\" C:\\tmp\\file".into();
        let text = serialize(&graph).unwrap();
        assert_eq!(parse(&text).unwrap(), graph);
        assert_eq!(serialize(&parse(&text).unwrap()).unwrap(), text);
    }

    #[test]
    fn missing_policy_defaults_deny_and_serializes_explicitly() {
        let graph = sample();
        assert!(!graph.policy.allow_custom_runner);
        assert!(!graph.policy.allow_external_tests);
        assert!(graph.policy.require_test_file);
        let text = serialize(&graph).unwrap();
        assert!(text.contains(
            "policy allow_custom_runner=\"false\" allow_external_tests=\"false\" require_test_file=\"true\""
        ));
    }

    #[test]
    fn custom_scope_roundtrips() {
        let mut graph = sample();
        graph.scope = EvidenceScope {
            include: vec!["*.py".into(), "*.json".into()],
            exclude: vec!["vendor/**".into()],
            reinclude: vec!["dist/generated.py".into()],
        };
        let text = serialize(&graph).unwrap();
        assert_eq!(parse(&text).unwrap(), graph);
    }

    #[test]
    fn test_timeout_defaults_and_roundtrips() {
        let mut graph = sample();
        assert_eq!(
            graph.tests[0].timeout_secs,
            gts_model::DEFAULT_TEST_TIMEOUT_SECS
        );
        graph.tests[0].timeout_secs = 3;
        let text = serialize(&graph).unwrap();
        assert!(text.contains("timeout_secs=\"3\""));
        assert_eq!(parse(&text).unwrap(), graph);
        graph.tests[0].timeout_secs = 0;
        assert!(
            graph
                .validate()
                .unwrap_err()
                .to_string()
                .contains("timeout_secs")
        );
    }

    #[test]
    fn unknown_declaration_is_rejected() {
        let error = parse("schema goodtime-spec/run/v1\nmystery x=1\n").unwrap_err();
        assert!(error.to_string().contains("unknown declaration"));
    }
}

#[cfg(test)]
mod fuzz_tests {
    use super::parse;
    use proptest::prelude::*;

    proptest! {
        #[test]
        fn arbitrary_text_never_panics(value in ".{0,400}") {
            let _ = parse(&value);
        }
    }
}
