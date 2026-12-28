pub mod undo;

use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::PathBuf;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use crate::safety::sandbox::Sandbox;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    /// Written before the move. The move may or may not have happened.
    Pending,
    Done,
    Failed,
    Undone,
}

/// One line in `.tidy/journal.jsonl`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Entry {
    pub run_id: String,
    pub seq: usize,
    pub from: PathBuf,
    pub to: PathBuf,
    pub hash: String,
    /// Folders Tidy had to create for this move, outermost first.
    #[serde(default)]
    pub created_dirs: Vec<PathBuf>,
    pub status: Status,
}

/// The append-only log. Lines are added, never changed.
pub struct Journal {
    file: File,
}

impl Journal {
    pub fn open(sandbox: &Sandbox) -> Result<Self> {
        let path = journal_path(sandbox)?;
        let cut_off = fs::read(&path).is_ok_and(|b| b.last().is_some_and(|&c| c != b'\n'));
        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
            .with_context(|| format!("could not open {}", path.display()))?;
        if cut_off {
            // A crash cut off the last line, so start on a fresh one.
            file.write_all(b"\n")?;
        }
        Ok(Self { file })
    }

    pub fn append(&mut self, entry: &Entry) -> Result<()> {
        let mut line = serde_json::to_string(entry)?;
        line.push('\n');
        self.file
            .write_all(line.as_bytes())
            .context("could not write to the journal")?;
        if entry.status == Status::Pending {
            // Make sure the record is on disk before the file moves.
            self.file
                .sync_data()
                .context("could not save the journal")?;
        }
        Ok(())
    }
}

/// Reads the journal and returns the latest entry for each move, in order.
pub fn read_latest(sandbox: &Sandbox) -> Result<Vec<Entry>> {
    let path = journal_path(sandbox)?;
    if !path.exists() {
        return Ok(Vec::new());
    }
    let bytes = fs::read(&path).with_context(|| format!("could not read {}", path.display()))?;

    let mut latest: Vec<Entry> = Vec::new();
    for (i, line) in String::from_utf8_lossy(&bytes).lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let entry: Entry = match serde_json::from_str(line) {
            Ok(entry) => entry,
            Err(_) => {
                eprintln!("Warning: journal line {} is damaged, ignoring it", i + 1);
                continue;
            }
        };
        let same = |e: &&mut Entry| e.run_id == entry.run_id && e.seq == entry.seq;
        match latest.iter_mut().rev().find(same) {
            Some(old) => *old = entry,
            None => latest.push(entry),
        }
    }
    Ok(latest)
}

fn journal_path(sandbox: &Sandbox) -> Result<PathBuf> {
    sandbox.state_dir()?;
    sandbox.resolve(&PathBuf::from(".tidy").join("journal.jsonl"))
}
