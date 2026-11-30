use gts_app::App;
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
