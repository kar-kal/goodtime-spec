//! Isolated git worktree sharding and reconciliation for parallel object workers.

use super::*;
use std::process::Command;

impl App {
    pub fn allocate_worktree(
        &self,
        actor: &ActorIdentity,
        node: &str,
        session: &str,
    ) -> Result<WorktreeReport, AppError> {
        authorize(actor, Action::ManageWorktree)?;
        validate_worktree_session(session)?;
        let snapshot = self.store.load()?;
        let workflow = project(&snapshot.graph, &snapshot.events)?;
        ensure_active(&workflow)?;
        if snapshot.graph.node(node).is_none() {
            return Err(reject(format!("unknown node {node}")));
        }
        if active_worktree(&snapshot.events, node, session).is_some() {
            return Err(reject(format!(
                "worktree already active for {node} session {session}"
            )));
        }
        let base_commit = git_stdout(&self.root, &["rev-parse", "HEAD"])?;
        let rel_path = format!("{}/worktrees/{node}-{session}", gts_store::STATE_DIR);
        let abs_path = self.root.join(&rel_path);
        if let Some(parent) = abs_path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|error| AppError::Io(format!("create worktree dir: {error}")))?;
        }
        let branch = format!("gts/{node}/{session}");
        let abs_str = abs_path.to_string_lossy().into_owned();
        git_run(
            &self.root,
            &["worktree", "add", "-b", &branch, &abs_str, "HEAD"],
        )?;
        let report = WorktreeReport {
            node: node.into(),
            session: session.into(),
            path: rel_path.clone(),
            branch: branch.clone(),
            base_commit: base_commit.clone(),
        };
        self.append(
            actor,
            EventBody::WorktreeAssigned {
                node: node.into(),
                session: session.into(),
                path: rel_path,
                branch,
                base_commit,
            },
            true,
        )?;
        Ok(report)
    }

    pub fn reconcile_worktree(
        &self,
        actor: &ActorIdentity,
        node: &str,
        session: &str,
    ) -> Result<WorktreeReconcileReport, AppError> {
        self.reconcile_worktree_with_strategy(
            actor,
            node,
            session,
            WorktreeConflictStrategy::Manual,
        )
    }

    pub fn reconcile_worktree_with_strategy(
        &self,
        actor: &ActorIdentity,
        node: &str,
        session: &str,
        strategy: WorktreeConflictStrategy,
    ) -> Result<WorktreeReconcileReport, AppError> {
        authorize(actor, Action::ManageWorktree)?;
        validate_worktree_session(session)?;
        let snapshot = self.store.load()?;
        let workflow = project(&snapshot.graph, &snapshot.events)?;
        ensure_active(&workflow)?;
        let (rel_path, branch) = active_worktree(&snapshot.events, node, session)
            .ok_or_else(|| reject(format!("no active worktree for {node} session {session}")))?;
        let abs_path = self.root.join(&rel_path);
        ensure_clean_worktree(&abs_path, &rel_path, "reconciling")?;
        if git_has_merge_head(&self.root) {
            return Err(reject(
                "main workspace has an unresolved merge in progress; resolve or abort before reconciling",
            ));
        }

        let (resolved_strategy, conflicted_files) = match git_run(
            &self.root,
            &["merge", "--no-edit", &branch],
        ) {
            Ok(()) => (None, Vec::new()),
            Err(merge_err) => {
                let conflicted = git_conflicted_files(&self.root)?;
                let _ = git_run(&self.root, &["merge", "--abort"]);
                if conflicted.is_empty() {
                    return Err(merge_err);
                }
                match strategy {
                    WorktreeConflictStrategy::Manual => {
                        self.append(
                            actor,
                            EventBody::WorktreeConflictDetected {
                                node: node.into(),
                                session: session.into(),
                                path: rel_path,
                                branch: branch.clone(),
                                conflicted_files: conflicted.clone(),
                            },
                            true,
                        )?;
                        return Err(reject(format!(
                            "merge conflict reconciling {node} session {session} ({branch}): {}; run `gts worktree sync {node} --session {session}` to resolve in the isolated worktree or re-run with `--strategy ours|theirs`",
                            conflicted.join(", ")
                        )));
                    }
                    WorktreeConflictStrategy::Ours | WorktreeConflictStrategy::Theirs => {
                        let x_opt = strategy.as_str();
                        if let Err(_strategy_err) =
                            git_run(&self.root, &["merge", "--no-edit", "-X", x_opt, &branch])
                        {
                            let _ = git_run(&self.root, &["merge", "--abort"]);
                            self.append(
                                actor,
                                EventBody::WorktreeConflictDetected {
                                    node: node.into(),
                                    session: session.into(),
                                    path: rel_path,
                                    branch,
                                    conflicted_files: conflicted.clone(),
                                },
                                true,
                            )?;
                            return Err(reject(format!(
                                "merge conflict reconciling {node} session {session} with strategy {x_opt} could not be auto-resolved ({}); run `gts worktree sync {node} --session {session}` to resolve manually in the isolated worktree",
                                conflicted.join(", ")
                            )));
                        }
                        (Some(x_opt.to_string()), conflicted)
                    }
                }
            }
        };

        let merged_commit = git_stdout(&self.root, &["rev-parse", "HEAD"])?;
        let abs_str = abs_path.to_string_lossy().into_owned();
        git_run(&self.root, &["worktree", "remove", &abs_str])?;
        git_run(&self.root, &["branch", "-d", &branch])?;
        let tree = capture_tree_scoped(&self.root, &snapshot.graph.scope)?;
        if let Some(ref strat) = resolved_strategy {
            self.append(
                actor,
                EventBody::WorktreeConflictResolved {
                    node: node.into(),
                    session: session.into(),
                    path: rel_path.clone(),
                    branch,
                    strategy: strat.clone(),
                    conflicted_files: conflicted_files.clone(),
                },
                true,
            )?;
        }
        let report = WorktreeReconcileReport {
            node: node.into(),
            session: session.into(),
            path: rel_path.clone(),
            merged_commit: merged_commit.clone(),
            tree_sha256: tree.tree_sha256.clone(),
            resolved_strategy,
            conflicted_files,
        };
        self.append(
            actor,
            EventBody::WorktreeReconciled {
                node: node.into(),
                session: session.into(),
                path: rel_path,
                merged_commit,
                tree_sha256: tree.tree_sha256,
            },
            true,
        )?;
        Ok(report)
    }

    pub fn sync_worktree(
        &self,
        actor: &ActorIdentity,
        node: &str,
        session: &str,
    ) -> Result<WorktreeSyncReport, AppError> {
        authorize(actor, Action::ManageWorktree)?;
        validate_worktree_session(session)?;
        let snapshot = self.store.load()?;
        let workflow = project(&snapshot.graph, &snapshot.events)?;
        ensure_active(&workflow)?;
        let (rel_path, branch) = active_worktree(&snapshot.events, node, session)
            .ok_or_else(|| reject(format!("no active worktree for {node} session {session}")))?;
        let abs_path = self.root.join(&rel_path);
        ensure_clean_worktree(&abs_path, &rel_path, "syncing")?;
        let main_head = git_stdout(&self.root, &["rev-parse", "HEAD"])?;
        match git_run(&abs_path, &["merge", "--no-edit", &main_head]) {
            Ok(()) => Ok(WorktreeSyncReport {
                node: node.into(),
                session: session.into(),
                path: rel_path,
                branch,
                synced_commit: main_head,
                clean: true,
                conflicted_files: Vec::new(),
            }),
            Err(merge_err) => {
                let conflicted = git_conflicted_files(&abs_path)?;
                if conflicted.is_empty() {
                    let _ = git_run(&abs_path, &["merge", "--abort"]);
                    return Err(merge_err);
                }
                self.append(
                    actor,
                    EventBody::WorktreeConflictDetected {
                        node: node.into(),
                        session: session.into(),
                        path: rel_path.clone(),
                        branch: branch.clone(),
                        conflicted_files: conflicted.clone(),
                    },
                    true,
                )?;
                Ok(WorktreeSyncReport {
                    node: node.into(),
                    session: session.into(),
                    path: rel_path,
                    branch,
                    synced_commit: main_head,
                    clean: false,
                    conflicted_files: conflicted,
                })
            }
        }
    }
}

fn ensure_clean_worktree(abs_path: &Path, rel_path: &str, action: &str) -> Result<(), AppError> {
    if !abs_path.is_dir() {
        return Err(reject(format!("worktree directory missing at {rel_path}")));
    }
    if git_has_merge_head(abs_path) {
        return Err(reject(format!(
            "worktree {rel_path} has an unresolved merge in progress; resolve and commit before {action}"
        )));
    }
    let dirty = git_stdout(abs_path, &["status", "--porcelain"])?;
    if !dirty.trim().is_empty() {
        return Err(reject(format!(
            "worktree {rel_path} has uncommitted changes; commit before {action}"
        )));
    }
    Ok(())
}

fn git_has_merge_head(dir: &Path) -> bool {
    Command::new("git")
        .args(["rev-parse", "--verify", "--quiet", "MERGE_HEAD"])
        .current_dir(dir)
        .output()
        .is_ok_and(|out| out.status.success())
}

fn git_conflicted_files(dir: &Path) -> Result<Vec<String>, AppError> {
    let raw = git_stdout(dir, &["diff", "--name-only", "--diff-filter=U"])?;
    let mut files: Vec<String> = raw
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(ToOwned::to_owned)
        .collect();
    files.sort();
    files.dedup();
    Ok(files)
}

fn validate_worktree_session(session: &str) -> Result<(), AppError> {
    if session.trim().is_empty()
        || session.contains('/')
        || session.contains('\\')
        || session.contains("..")
    {
        return Err(reject("worktree session id contains invalid characters"));
    }
    Ok(())
}

fn active_worktree(events: &EventLog, node: &str, session: &str) -> Option<(String, String)> {
    let mut assigned = None;
    let mut reconciled = false;
    for event in &events.events {
        match &event.body {
            EventBody::WorktreeAssigned {
                node: n,
                session: s,
                path,
                branch,
                ..
            } if n == node && s == session => {
                assigned = Some((path.clone(), branch.clone()));
                reconciled = false;
            }
            EventBody::WorktreeReconciled {
                node: n,
                session: s,
                ..
            } if n == node && s == session => {
                reconciled = true;
            }
            _ => {}
        }
    }
    if reconciled { None } else { assigned }
}

fn git_run(dir: &Path, args: &[&str]) -> Result<(), AppError> {
    let output = Command::new("git")
        .args(args)
        .current_dir(dir)
        .output()
        .map_err(|error| AppError::Io(format!("git {}: {error}", args.join(" "))))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(reject(format!(
            "git {} failed: {}",
            args.join(" "),
            stderr.trim()
        )));
    }
    Ok(())
}

fn git_stdout(dir: &Path, args: &[&str]) -> Result<String, AppError> {
    let output = Command::new("git")
        .args(args)
        .current_dir(dir)
        .output()
        .map_err(|error| AppError::Io(format!("git {}: {error}", args.join(" "))))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(reject(format!(
            "git {} failed: {}",
            args.join(" "),
            stderr.trim()
        )));
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}
