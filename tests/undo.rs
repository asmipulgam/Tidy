use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use tempfile::TempDir;
use tidy::approval::{ApprovedPlan, approve_without_asking};
use tidy::journal::undo::undo;
use tidy::journal::{Entry, Journal, Status};
use tidy::plan::Plan;
use tidy::plan::validate::validate;
use tidy::safety::sandbox::Sandbox;
use tidy::scan::hash_file;
use tidy::tools::apply_plan::apply;
use walkdir::WalkDir;

fn setup() -> (TempDir, Sandbox) {
    let dir = TempDir::new().unwrap();
    fs::create_dir(dir.path().join("school")).unwrap();
    fs::write(dir.path().join("notes.txt"), "notes").unwrap();
    fs::write(dir.path().join("photo.jpg"), "photo").unwrap();
    fs::write(dir.path().join("school/copy.jpg"), "photo").unwrap();
    let sandbox = Sandbox::new(dir.path()).unwrap();
    (dir, sandbox)
}

fn approved_plan(sandbox: &Sandbox) -> ApprovedPlan {
    let mut plan = Plan::new(sandbox);
    plan.add_move(sandbox, "notes.txt", "Docs/2026/notes.txt", "test")
        .unwrap();
    plan.add_duplicate(sandbox, "school/copy.jpg", "photo.jpg")
        .unwrap();
    approve_without_asking(validate(plan, sandbox).unwrap())
}

/// Every file (with its hash) and folder, except Tidy's own `.tidy/`.
fn snapshot(root: &Path) -> BTreeMap<PathBuf, Option<String>> {
    WalkDir::new(root)
        .into_iter()
        .filter_entry(|e| e.file_name() != ".tidy")
        .map(|e| e.unwrap().into_path())
        .map(|p| (p.clone(), p.is_file().then(|| hash_file(&p).unwrap())))
        .collect()
}

#[test]
fn apply_then_undo_restores_the_folder_exactly() {
    let (dir, sandbox) = setup();
    let before = snapshot(dir.path());

    let report = apply(&approved_plan(&sandbox), &sandbox).unwrap();
    assert_eq!(report.moved, 2);
    assert!(dir.path().join("Docs/2026/notes.txt").exists());
    assert!(dir.path().join("_duplicates/school/copy.jpg").exists());

    assert_eq!(undo(&sandbox, None).unwrap().restored, 2);
    assert_eq!(snapshot(dir.path()), before);
    assert!(
        undo(&sandbox, None).is_err(),
        "nothing should be left to undo"
    );
}

#[test]
fn files_changed_after_planning_are_skipped() {
    let (dir, sandbox) = setup();
    let plan = approved_plan(&sandbox);
    fs::write(dir.path().join("notes.txt"), "edited").unwrap();

    let report = apply(&plan, &sandbox).unwrap();

    assert_eq!((report.moved, report.skipped.len()), (1, 1));
    assert!(dir.path().join("notes.txt").exists());
}

#[test]
fn the_same_plan_cannot_be_applied_twice() {
    let (_dir, sandbox) = setup();
    let plan = approved_plan(&sandbox);
    apply(&plan, &sandbox).unwrap();
    assert!(apply(&plan, &sandbox).is_err());
}

#[test]
fn undo_leaves_edited_files_and_taken_locations_alone() {
    let (dir, sandbox) = setup();
    apply(&approved_plan(&sandbox), &sandbox).unwrap();
    fs::write(dir.path().join("Docs/2026/notes.txt"), "edited").unwrap();
    fs::write(dir.path().join("school/copy.jpg"), "new file").unwrap();

    let report = undo(&sandbox, None).unwrap();

    assert_eq!((report.restored, report.skipped.len()), (0, 2));
    let read = |name| fs::read_to_string(dir.path().join(name)).unwrap();
    assert_eq!(read("Docs/2026/notes.txt"), "edited");
    assert_eq!(read("school/copy.jpg"), "new file");
}

/// Simulates a crash: the last journal entry never got past "pending".
fn crash(sandbox: &Sandbox, file_was_moved: bool) {
    let root = sandbox.root();
    let entry = Entry {
        run_id: "crashed".into(),
        seq: 1,
        from: "notes.txt".into(),
        to: "Docs/notes.txt".into(),
        hash: hash_file(&root.join("notes.txt")).unwrap(),
        created_dirs: vec!["Docs".into()],
        status: Status::Pending,
    };
    Journal::open(sandbox).unwrap().append(&entry).unwrap();
    fs::create_dir(root.join("Docs")).unwrap();
    if file_was_moved {
        fs::rename(root.join("notes.txt"), root.join("Docs/notes.txt")).unwrap();
    }
    // The crash also cut off a journal line.
    let mut file = fs::OpenOptions::new()
        .append(true)
        .open(root.join(".tidy/journal.jsonl"))
        .unwrap();
    file.write_all(b"{\"run_id\": \"cra").unwrap();
}

#[test]
fn a_crashed_run_can_be_undone() {
    for file_was_moved in [true, false] {
        let (dir, sandbox) = setup();
        let before = snapshot(dir.path());
        crash(&sandbox, file_was_moved);

        let report = undo(&sandbox, None).unwrap();

        assert!(report.skipped.is_empty());
        assert_eq!(snapshot(dir.path()), before);
        assert!(undo(&sandbox, None).is_err());
    }
}
