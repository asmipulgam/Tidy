use std::fs;
use std::path::Path;

use tempfile::TempDir;
use tidy::plan::Plan;
use tidy::plan::validate::{CheckedPlan, validate};
use tidy::safety::guards;
use tidy::safety::sandbox::Sandbox;

fn setup(files: &[(&str, &str)]) -> (TempDir, Sandbox) {
    let dir = TempDir::new().unwrap();
    for (name, content) in files {
        let path = dir.path().join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
    }
    let sandbox = Sandbox::new(dir.path()).unwrap();
    (dir, sandbox)
}

/// Validates a plan made of plain moves.
fn check(sandbox: &Sandbox, moves: &[(&str, &str)]) -> CheckedPlan {
    let mut plan = Plan::new(sandbox);
    for (from, to) in moves {
        plan.add_move(sandbox, from, to, "test").unwrap();
    }
    validate(plan, sandbox).unwrap()
}

#[test]
fn sandbox_rejects_paths_outside_the_folder() {
    let (_dir, sandbox) = setup(&[]);
    for bad in ["../x", "a/../../x", "/etc/passwd", "..", ""] {
        assert!(sandbox.resolve(Path::new(bad)).is_err(), "allowed {bad:?}");
    }
    assert!(sandbox.resolve(Path::new("Finance/2026/a.pdf")).is_ok());
}

#[cfg(unix)]
#[test]
fn sandbox_rejects_links() {
    let outside = TempDir::new().unwrap();
    let (dir, sandbox) = setup(&[]);
    std::os::unix::fs::symlink(outside.path(), dir.path().join("link")).unwrap();
    assert!(sandbox.resolve(Path::new("link/file.txt")).is_err());
}

#[test]
fn bad_targets_are_rejected() {
    let (_dir, sandbox) = setup(&[("a.txt", "a"), ("report.pdf", "important")]);
    for bad in [
        "../a.txt",
        "/tmp/a.txt",
        ".ssh/a.txt",
        ".tidy/a.txt",
        "report.pdf",
    ] {
        let plan = check(&sandbox, &[("a.txt", bad)]);
        assert_eq!(plan.rejected.len(), 1, "allowed {bad}");
        assert!(plan.items.is_empty());
    }
}

#[test]
fn hidden_and_protected_files_are_rejected() {
    let (_dir, sandbox) = setup(&[(".env", "key"), ("TIDY.md", "rules")]);
    let plan = check(&sandbox, &[(".env", "x.txt"), ("TIDY.md", "Docs/TIDY.md")]);
    assert_eq!(plan.rejected.len(), 2);
}

#[test]
fn conflicts_inside_the_plan_are_rejected() {
    let (_dir, sandbox) = setup(&[("a.txt", "a"), ("b.txt", "b")]);
    // Same target, differing only in upper and lower case.
    let plan = check(
        &sandbox,
        &[("a.txt", "Docs/x.txt"), ("b.txt", "Docs/X.txt")],
    );
    assert_eq!((plan.items.len(), plan.rejected.len()), (1, 1));
    // Same file twice.
    let plan = check(&sandbox, &[("a.txt", "1.txt"), ("a.txt", "2.txt")]);
    assert_eq!((plan.items.len(), plan.rejected.len()), (1, 1));
}

#[test]
fn false_duplicates_are_rejected() {
    let (_dir, sandbox) = setup(&[("a.txt", "same"), ("b.txt", "same"), ("c.txt", "diff")]);

    let mut plan = Plan::new(&sandbox);
    plan.add_duplicate(&sandbox, "b.txt", "a.txt").unwrap();
    plan.add_duplicate(&sandbox, "c.txt", "a.txt").unwrap();
    let plan = validate(plan, &sandbox).unwrap();
    assert_eq!((plan.items.len(), plan.rejected.len()), (1, 1));

    // Both copies point at each other, so no original would stay.
    let mut plan = Plan::new(&sandbox);
    plan.add_duplicate(&sandbox, "a.txt", "b.txt").unwrap();
    plan.add_duplicate(&sandbox, "b.txt", "a.txt").unwrap();
    assert!(validate(plan, &sandbox).unwrap().items.is_empty());
}

#[test]
fn more_than_500_moves_are_blocked() {
    assert!(guards::check_move_count(500).is_ok());
    assert!(guards::check_move_count(501).is_err());
}

#[test]
fn move_file_never_overwrites() {
    let (dir, _sandbox) = setup(&[("a.txt", "new"), ("b.txt", "old")]);
    let (a, b) = (dir.path().join("a.txt"), dir.path().join("b.txt"));
    assert!(guards::move_file(&a, &b).is_err());
    assert_eq!(fs::read_to_string(a).unwrap(), "new");
    assert_eq!(fs::read_to_string(b).unwrap(), "old");
}
