use crate::cli::CliError;
use crate::cli::args::*;
use crate::cli::util::*;
use gts_kernel::{App, NewTest};
use gts_model::DeliveryDefinition;

pub(crate) fn dispatch_workflow(cli: &Cli, app: &mut App) -> Result<bool, CliError> {
    match &cli.command {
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
        _ => return Ok(false),
    }
    Ok(true)
}
