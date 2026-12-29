use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};

use crate::approval::{self, ApprovedPlan};
use crate::journal::{Entry, Journal, Status, read_latest};
use crate::memory::Rules;
use crate::plan::validate::{check_item, validate};
use crate::plan::{Plan, print_items, safe_path};
use crate::safety::guards;
use crate::safety::sandbox::Sandbox;

pub struct ApplyReport {
    pub moved: usize,
    pub skipped: Vec<(PathBuf, String)>,
}

/// Runs `tidy apply`: check the plan, show it, ask the user, then move files.
pub fn run(folder: &Path, yes: bool) -> Result<()> {
    let sandbox = Sandbox::new(folder)?;
    let plan = validate(Plan::load(&sandbox)?, &sandbox)?;

    print_items(&plan.items);
    for (item, reason) in &plan.rejected {
        println!("  Skipping {}: {reason}", safe_path(&item.from));
    }
    if plan.items.is_empty() {
        println!("Nothing to apply.");
        return Ok(());
    }

    let approved = if yes {
        approval::approve_without_asking(plan)
    } else {
        match approval::ask(plan)? {
            Some(approved) => approved,
            None => {
                println!("Cancelled. Nothing was changed.");
                return Ok(());
            }
        }
    };

    let report = apply(&approved, &sandbox)?;
    for (path, reason) in &report.skipped {
        println!("  Skipped {}: {reason}", safe_path(path));
    }
    println!(
        "Done. {} files moved in run {}.",
        report.moved,
        approved.run_id()
    );
    println!("Undo with: tidy undo <folder>");
    Ok(())
}

/// Moves the files in an approved plan. The model can never call this.
pub fn apply(plan: &ApprovedPlan, sandbox: &Sandbox) -> Result<ApplyReport> {
    guards::check_move_count(plan.items().len())?;
    let run_id = plan.run_id();
    if read_latest(sandbox)?.iter().any(|e| e.run_id == run_id) {
        bail!("run {run_id} was already applied. Make a new plan first");
    }

    // Load the rules again, in case they changed since the plan was made.
    let rules = Rules::load(sandbox)?;
    let mut journal = Journal::open(sandbox)?;
    let mut report = ApplyReport {
        moved: 0,
        skipped: Vec::new(),
    };

    for (i, item) in plan.items().iter().enumerate() {
        // Check again, because files may have changed while the user was deciding.
        let (from, to) = match check_item(item, sandbox, &rules) {
            Ok(paths) => paths,
            Err(err) => {
                report.skipped.push((item.from.clone(), format!("{err:#}")));
                continue;
            }
        };

        let mut entry = Entry {
            run_id: run_id.to_string(),
            seq: i + 1,
            from: item.from.clone(),
            to: item.to.clone(),
            hash: item.hash.clone(),
            created_dirs: missing_folders(&item.to, sandbox),
            status: Status::Pending,
        };
        journal.append(&entry)?;

        entry.status = match create_parent(&to).and_then(|_| guards::move_file(&from, &to)) {
            Ok(()) => {
                report.moved += 1;
                Status::Done
            }
            Err(err) => {
                report.skipped.push((item.from.clone(), format!("{err:#}")));
                for dir in entry.created_dirs.iter().rev() {
                    // Only removes empty folders.
                    let _ = fs::remove_dir(sandbox.root().join(dir));
                }
                Status::Failed
            }
        };
        journal.append(&entry)?;
    }
    Ok(report)
}

fn create_parent(to: &Path) -> Result<()> {
    match to.parent() {
        Some(parent) => fs::create_dir_all(parent).context("could not create the folder"),
        None => Ok(()),
    }
}

/// Lists the parent folders of `to` that don't exist yet, outermost first.
fn missing_folders(to: &Path, sandbox: &Sandbox) -> Vec<PathBuf> {
    let mut missing: Vec<PathBuf> = to
        .ancestors()
        .skip(1)
        .filter(|dir| !dir.as_os_str().is_empty() && !sandbox.root().join(dir).exists())
        .map(Path::to_path_buf)
        .collect();
    missing.reverse();
    missing
}
