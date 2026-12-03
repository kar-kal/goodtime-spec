# ADR-0117: Native child sessions, separate adapter install, and automatic plugin registration

- Status: accepted
- Date: 2026-12-03
- Validation: PASS

## Context

ADR-0113 installed the OpenCode adapter inside the skill directory and created a
custom review agent. ADR-0116 made the installer self-contained but still left
the plugin unregistered. The adapter also created child sessions with an
explicit agent name, which forced users to define a review agent even though
the OpenCode session API makes the agent field optional.

Three problems followed:

- the skill directory contained plugin code;
- one-command install did not make the plugin active;
- a custom review agent was required even though OpenCode already provides
  child sessions and built-in general/explore subagents.

## Options

| Option | Benefit | Cost | Decision |
|---|---|---|---|
| Keep a custom review agent and manual child sessions | Strong profile-level separation | Extra config, install not usable out of the box | Rejected |
| Use only the native subagent tool and no adapter child sessions | Most platform-native | Adapter cannot attach GTS role metadata or per-session permissions | Rejected |
| Create child sessions without an agent, install the adapter separately, and register the plugin globally | No custom agents; role metadata and permissions preserved; one-command install | Child uses the default agent profile | Chosen |

## Decision

1. The adapter creates child sessions with parentID, metadata, and permissions,
   but no agent field. OpenCode selects the default agent.
2. The adapter does not create, require, or modify a review agent.
3. Review independence is enforced by child metadata, per-session permission
   rules, the broker review actor, and attestation. It is not enforced by an
   agent name.
4. Release packaging puts the skill at share/goodtime-spec and the adapter at
   share/goodtime-spec-opencode.
5. The installer copies the adapter to PREFIX/share/goodtime-spec/opencode.
6. The installer registers the plugin in the global OpenCode config by default;
   the entry omits workspace so the adapter follows the session directory.
7. GTS_NO_OPENCODE=1 skips registration. gts opencode install --global performs
   the same merge explicitly. Project-local registration remains available.
8. gts opencode install no longer creates or updates agents.
9. Version 0.1.7 carries this change.

## Assumptions

- A1: OpenCode accepts a child session without an agent and uses the default
  agent.
- A2: Session permissions are applied on top of the default agent's rules and
  can deny shell and task-artifact edits while allowing reviews/**.
- A3: The global OpenCode config is at XDG_CONFIG_HOME/opencode or
  ~/.config/opencode; Windows uses the user profile fallback.
- A4: A global plugin without workspace can resolve each session directory.

## Consequences

- Positive: one install command installs binaries, skill, adapter, and plugin
  registration.
- Positive: no custom OpenCode agent is created.
- Positive: the skill directory contains only skill content.
- Positive: review workers still have role metadata and hard permissions.
- Negative: review children use the default agent profile, so there is no
  review-specific system prompt by default.
- Negative: session permission precedence must be covered by a live test.

## Validation

| ID | Claim | Check | Evidence | Result |
|---|---|---|---|---|
| V-1 | Child sessions are created without an agent name | TypeScript unit test | host.test.ts asserts create input.agent is undefined | PASS |
| V-2 | No review agent is created | Rust unit test | global_install_omits_the_workspace_and_does_not_create_agents | PASS |
| V-3 | Default-agent review child can write reviews and cannot edit artifacts | Live OpenCode test | live.test.ts review flow with local mock provider | PASS |
| V-4 | Installer separates skill and adapter and registers the plugin | Installer smoke | tools/install_smoke.py and release workflow | PASS |
| V-5 | Global registration omits workspace | Rust unit test | global_install_omits_the_workspace_and_does_not_create_agents | PASS |

## Revisit triggers

- OpenCode changes default-agent behavior for child sessions.
- Session permission precedence changes.
- Native subagent metadata hooks become available.
- Global plugin registration needs a different config path.

## Rollback

Restore explicit agent selection and the project-local installer path. The Rust
core and CLI remain usable without the plugin.
