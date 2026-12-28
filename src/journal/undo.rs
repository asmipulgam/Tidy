use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};

use super::{Entry, Journal, Status, read_latest};
use crate::plan::safe_path;
use crate::safety::guards;
use crate::safety::sandbox::Sandbox;

pub struct UndoReport {
    pub run_id: String,
    pub restored: usize,
    pub skipped: Vec<(PathBuf, String)>,
}

/// Runs `tidy undo`.
pub fn run(folder: &Path, run_id: Option<&str>) -> Result<()> {
    let sandbox = Sandbox::new(folder)?;
    let report = undo(&sandbox, run_id)?;
    println!(
        "Undid run {}: {} files restored",
        report.run_id, report.restored
    );
    if !report.skipped.is_empty() {
        for (path, reason) in &report.skipped {
            println!("  Not restored: {} ({reason})", safe_path(path));
        }
        bail!("{} files could not be restored", report.skipped.len());
    }
    Ok(())
}

/// Reverses the chosen run, or the last run that is not undone yet.
pub fn undo(sandbox: &Sandbox, run_id: Option<&str>) -> Result<UndoReport> {
    let entries = read_latest(sandbox)?;
    let active = |e: &&Entry| matches!(e.status, Status::Pending | Status::Done);

    let run_id = match run_id {
        Some(id) => id.to_string(),
        None => match entries.iter().rev().find(active) {
            Some(entry) => entry.run_id.clone(),
            None => bail!("nothing to undo in this folder"),
        },
    };
    let run: Vec<&Entry> = entries.iter().filter(|e| e.run_id == run_id).collect();
    if !run.iter().any(active) {
        bail!("run {run_id} does not exist or is already undone");
    }

    let mut journal = Journal::open(sandbox)?;
    let mut report = UndoReport {
        run_id,
        restored: 0,
        skipped: Vec::new(),
    };

    // Newest move first.
    for entry in run.iter().rev().filter(|e| active(e)) {
        match restore(entry, sandbox) {
            Ok(moved) => {
                journal.append(&Entry {
                    status: Status::Undone,
                    ..(*entry).clone()
                })?;
                report.restored += usize::from(moved);
            }
            Err(err) => report.skipped.push((entry.to.clone(), format!("{err:#}"))),
        }
    }

    // Remove folders this run created, deepest first.
    let mut dirs: Vec<&PathBuf> = run.iter().flat_map(|e| &e.created_dirs).collect();
    dirs.sort_by_key(|dir| std::cmp::Reverse(dir.components().count()));
    for dir in dirs {
        if let Ok(full) = sandbox.resolve(dir) {
            // remove_dir only works on empty folders, so files are never lost.
            let _ = fs::remove_dir(full);
        }
    }
    Ok(report)
}

/// Moves one file back. Returns false if it had never been moved.
fn restore(entry: &Entry, sandbox: &Sandbox) -> Result<bool> {
    let from = sandbox.resolve(&entry.from)?;
    let to = sandbox.resolve(&entry.to)?;
    guards::check_name(&entry.from)?;
    guards::check_name(&entry.to)?;

    // Tidy crashed after writing the journal but before moving the file.
    if entry.status == Status::Pending && from.exists() {
        return Ok(false);
    }

    guards::check_source(&to, &entry.hash)?;
    guards::check_target_free(&from).context("the original location is taken")?;
    if let Some(parent) = from.parent() {
        fs::create_dir_all(parent)?;
    }
    guards::move_file(&to, &from)?;
    Ok(true)
}
