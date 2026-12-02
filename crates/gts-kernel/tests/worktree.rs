use gts_kernel::{App, WorktreeConflictStrategy};
use gts_model::{ActorIdentity, ActorRole, EventBody, Profile, RunKind};
use std::fs;
use std::path::Path;
use std::process::Command;

fn actor(role: ActorRole, session: &str) -> ActorIdentity {
    ActorIdentity {
        role,
        session: session.into(),
    }
}

fn git(dir: &Path, args: &[&str]) {
    let out = Command::new("git")
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "git {} failed: {}",
        args.join(" "),
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn parallel_worktrees_isolate_edits_and_reconcile_into_main_tree() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    git(root, &["init"]);
    git(root, &["config", "core.autocrlf", "false"]);
    git(root, &["config", "user.name", "Test"]);
    git(root, &["config", "user.email", "test@example.com"]);
    fs::write(root.join("README.md"), "# base\n").unwrap();
    git(root, &["add", "README.md"]);
    git(root, &["commit", "-m", "init"]);

    let app = App::open(root);
    let meta = actor(ActorRole::Meta, "meta-1");
    let object1 = actor(ActorRole::Object, "object-1");
    app.init("parallel", RunKind::Docs, Profile::Standard)
        .unwrap();
    app.add_requirement(&meta, "Parallel nodes SHALL isolate", "P1")
        .unwrap();
    app.clarify_requirement(&meta, "FR-001", "How?", "Worktree")
        .unwrap();
    app.add_scenario(&meta, "FR-001", "two workers", "reconciled", "both present")
        .unwrap();
    app.add_node(
        &meta,
        "Write A",
        vec!["FR-001".into()],
        Some("a.md".into()),
        vec![],
    )
    .unwrap();
    app.add_node(
        &meta,
        "Write B",
        vec!["FR-001".into()],
        Some("b.md".into()),
        vec![],
    )
    .unwrap();

    // Object cannot allocate worktrees.
    assert!(
        app.allocate_worktree(&object1, "N-001", "object-1")
            .is_err()
    );

    let wt1 = app.allocate_worktree(&meta, "N-001", "object-1").unwrap();
    let wt2 = app.allocate_worktree(&meta, "N-002", "object-2").unwrap();
    let wt1_abs = root.join(&wt1.path);
    let wt2_abs = root.join(&wt2.path);

    // Edits in wt1/wt2 are isolated from main workspace.
    fs::write(wt1_abs.join("a.md"), "A\n").unwrap();
    fs::write(wt2_abs.join("b.md"), "B\n").unwrap();
    assert!(!root.join("a.md").exists());
    assert!(!root.join("b.md").exists());

    // Uncommitted worktree fails closed on reconcile.
    assert!(app.reconcile_worktree(&meta, "N-001", "object-1").is_err());

    // Commit in both worktrees and reconcile cleanly.
    git(&wt1_abs, &["add", "a.md"]);
    git(&wt1_abs, &["commit", "-m", "node 1"]);
    git(&wt2_abs, &["add", "b.md"]);
    git(&wt2_abs, &["commit", "-m", "node 2"]);

    let r1 = app.reconcile_worktree(&meta, "N-001", "object-1").unwrap();
    let r2 = app.reconcile_worktree(&meta, "N-002", "object-2").unwrap();
    assert_ne!(r1.tree_sha256, r2.tree_sha256);
    assert_eq!(fs::read_to_string(root.join("a.md")).unwrap(), "A\n");
    assert_eq!(fs::read_to_string(root.join("b.md")).unwrap(), "B\n");
    assert!(!wt1_abs.exists());
    assert!(!wt2_abs.exists());

    let snap = app.snapshot().unwrap();
    let reconciled_count = snap
        .events
        .events
        .iter()
        .filter(|e| matches!(e.body, EventBody::WorktreeReconciled { .. }))
        .count();
    assert_eq!(reconciled_count, 2);
}

#[test]
fn worktree_conflict_fails_closed_then_resolves_via_isolated_sync() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    git(root, &["init"]);
    git(root, &["config", "core.autocrlf", "false"]);
    git(root, &["config", "user.name", "Test"]);
    git(root, &["config", "user.email", "test@example.com"]);
    fs::write(root.join("shared.txt"), "base\n").unwrap();
    git(root, &["add", "shared.txt"]);
    git(root, &["commit", "-m", "init"]);

    let app = App::open(root);
    let meta = actor(ActorRole::Meta, "meta-1");
    let object1 = actor(ActorRole::Object, "object-1");
    app.init("conflict-sync", RunKind::Docs, Profile::Standard)
        .unwrap();
    app.add_requirement(&meta, "Parallel conflicts SHALL resolve safely", "P1")
        .unwrap();
    app.clarify_requirement(&meta, "FR-001", "How?", "Isolated sync")
        .unwrap();
    app.add_scenario(&meta, "FR-001", "conflict", "synced", "resolved")
        .unwrap();
    app.add_node(
        &meta,
        "Edit shared A",
        vec!["FR-001".into()],
        Some("shared.txt".into()),
        vec![],
    )
    .unwrap();
    app.add_node(
        &meta,
        "Edit shared B",
        vec!["FR-001".into()],
        Some("shared.txt".into()),
        vec![],
    )
    .unwrap();

    let wt1 = app.allocate_worktree(&meta, "N-001", "object-1").unwrap();
    let wt2 = app.allocate_worktree(&meta, "N-002", "object-2").unwrap();
    let wt1_abs = root.join(&wt1.path);
    let wt2_abs = root.join(&wt2.path);

    fs::write(wt1_abs.join("shared.txt"), "from-1\n").unwrap();
    git(&wt1_abs, &["add", "shared.txt"]);
    git(&wt1_abs, &["commit", "-m", "edit 1"]);

    fs::write(wt2_abs.join("shared.txt"), "from-2\n").unwrap();
    git(&wt2_abs, &["add", "shared.txt"]);
    git(&wt2_abs, &["commit", "-m", "edit 2"]);

    // First reconcile succeeds cleanly.
    app.reconcile_worktree(&meta, "N-001", "object-1").unwrap();

    // Object cannot sync or reconcile with strategy.
    assert!(app.sync_worktree(&object1, "N-002", "object-2").is_err());
    assert!(
        app.reconcile_worktree_with_strategy(
            &object1,
            "N-002",
            "object-2",
            WorktreeConflictStrategy::Theirs
        )
        .is_err()
    );

    // Default manual reconcile fails closed, keeps main clean, and records conflict.
    let err = app
        .reconcile_worktree(&meta, "N-002", "object-2")
        .unwrap_err()
        .to_string();
    assert!(err.contains("shared.txt"), "unexpected error: {err}");
    assert_eq!(
        fs::read_to_string(root.join("shared.txt")).unwrap(),
        "from-1\n"
    );

    // Sync pulls main into the isolated worktree and reports the conflict there.
    let sync = app.sync_worktree(&meta, "N-002", "object-2").unwrap();
    assert!(!sync.clean);
    assert_eq!(sync.conflicted_files, vec!["shared.txt".to_string()]);
    assert_eq!(
        fs::read_to_string(root.join("shared.txt")).unwrap(),
        "from-1\n"
    );

    // Reconcile and second sync fail closed while merge is unresolved in wt2.
    assert!(app.reconcile_worktree(&meta, "N-002", "object-2").is_err());
    assert!(app.sync_worktree(&meta, "N-002", "object-2").is_err());

    // Resolve inside isolated worktree and commit, then reconcile cleanly.
    fs::write(wt2_abs.join("shared.txt"), "from-1\nfrom-2\n").unwrap();
    git(&wt2_abs, &["add", "shared.txt"]);
    git(&wt2_abs, &["commit", "-m", "resolve shared"]);

    let reconciled = app.reconcile_worktree(&meta, "N-002", "object-2").unwrap();
    assert_eq!(
        fs::read_to_string(root.join("shared.txt")).unwrap(),
        "from-1\nfrom-2\n"
    );
    assert!(reconciled.resolved_strategy.is_none());
    assert!(!wt2_abs.exists());

    let snap = app.snapshot().unwrap();
    assert!(snap.events.events.iter().any(|e| matches!(
        &e.body,
        EventBody::WorktreeConflictDetected { node, conflicted_files, .. }
            if node == "N-002" && conflicted_files == &vec!["shared.txt".to_string()]
    )));
}

#[test]
fn worktree_conflict_resolves_with_explicit_strategy() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    git(root, &["init"]);
    git(root, &["config", "core.autocrlf", "false"]);
    git(root, &["config", "user.name", "Test"]);
    git(root, &["config", "user.email", "test@example.com"]);
    fs::write(root.join("shared.txt"), "base\n").unwrap();
    git(root, &["add", "shared.txt"]);
    git(root, &["commit", "-m", "init"]);

    assert!(WorktreeConflictStrategy::parse("invalid").is_err());

    let app = App::open(root);
    let meta = actor(ActorRole::Meta, "meta-1");
    app.init("conflict-strategy", RunKind::Docs, Profile::Standard)
        .unwrap();
    app.add_requirement(&meta, "Strategy SHALL be explicit", "P1")
        .unwrap();
    app.clarify_requirement(&meta, "FR-001", "How?", "Explicit strategy")
        .unwrap();
    app.add_scenario(&meta, "FR-001", "conflict", "theirs", "wins")
        .unwrap();
    app.add_node(
        &meta,
        "Edit shared A",
        vec!["FR-001".into()],
        Some("shared.txt".into()),
        vec![],
    )
    .unwrap();
    app.add_node(
        &meta,
        "Edit shared B",
        vec!["FR-001".into()],
        Some("shared.txt".into()),
        vec![],
    )
    .unwrap();

    let wt1 = app.allocate_worktree(&meta, "N-001", "object-1").unwrap();
    let wt2 = app.allocate_worktree(&meta, "N-002", "object-2").unwrap();
    let wt1_abs = root.join(&wt1.path);
    let wt2_abs = root.join(&wt2.path);

    fs::write(wt1_abs.join("shared.txt"), "from-1\n").unwrap();
    git(&wt1_abs, &["add", "shared.txt"]);
    git(&wt1_abs, &["commit", "-m", "edit 1"]);

    fs::write(wt2_abs.join("shared.txt"), "from-2\n").unwrap();
    git(&wt2_abs, &["add", "shared.txt"]);
    git(&wt2_abs, &["commit", "-m", "edit 2"]);

    app.reconcile_worktree(&meta, "N-001", "object-1").unwrap();

    let report = app
        .reconcile_worktree_with_strategy(
            &meta,
            "N-002",
            "object-2",
            WorktreeConflictStrategy::Theirs,
        )
        .unwrap();
    assert_eq!(report.resolved_strategy.as_deref(), Some("theirs"));
    assert_eq!(report.conflicted_files, vec!["shared.txt".to_string()]);
    assert_eq!(
        fs::read_to_string(root.join("shared.txt")).unwrap(),
        "from-2\n"
    );

    let snap = app.snapshot().unwrap();
    assert!(snap.events.events.iter().any(|e| matches!(
        &e.body,
        EventBody::WorktreeConflictResolved { node, strategy, conflicted_files, .. }
            if node == "N-002" && strategy == "theirs" && conflicted_files == &vec!["shared.txt".to_string()]
    )));
}
