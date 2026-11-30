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
        authorize(actor, Action::ManageWorktree)?;
        validate_worktree_session(session)?;
        let snapshot = self.store.load()?;
        let workflow = project(&snapshot.graph, &snapshot.events)?;
        ensure_active(&workflow)?;
        let (rel_path, branch) = active_worktree(&snapshot.events, node, session)
            .ok_or_else(|| reject(format!("no active worktree for {node} session {session}")))?;
        let abs_path = self.root.join(&rel_path);
        if !abs_path.is_dir() {
            return Err(reject(format!("worktree directory missing at {rel_path}")));
        }
        let dirty = git_stdout(&abs_path, &["status", "--porcelain"])?;
        if !dirty.trim().is_empty() {
            return Err(reject(format!(
                "worktree {rel_path} has uncommitted changes; commit before reconciling"
            )));
        }
        if let Err(err) = git_run(&self.root, &["merge", "--no-edit", &branch]) {
            let _ = git_run(&self.root, &["merge", "--abort"]);
            return Err(err);
        }
        let merged_commit = git_stdout(&self.root, &["rev-parse", "HEAD"])?;
        let abs_str = abs_path.to_string_lossy().into_owned();
        git_run(&self.root, &["worktree", "remove", &abs_str])?;
        git_run(&self.root, &["branch", "-d", &branch])?;
        let tree = capture_tree_scoped(&self.root, &snapshot.graph.scope)?;
        let report = WorktreeReconcileReport {
            node: node.into(),
            session: session.into(),
            path: rel_path.clone(),
            merged_commit: merged_commit.clone(),
            tree_sha256: tree.tree_sha256.clone(),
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
