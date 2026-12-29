pub mod validate;

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use chrono::Local;
use serde::{Deserialize, Serialize};

use crate::safety::sandbox::Sandbox;
use crate::safety::sanitize::is_invisible;
use crate::scan::hash_file;

pub const DUPLICATES_FOLDER: &str = "_duplicates";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Action {
    Move,
    Duplicate,
}

/// One proposed move. All paths are relative to the plan's root.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlanItem {
    pub action: Action,
    pub from: PathBuf,
    pub to: PathBuf,
    /// Hash at planning time, used to notice files that changed later.
    pub hash: String,
    #[serde(default)]
    pub reason: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duplicate_of: Option<PathBuf>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Plan {
    pub run_id: String,
    pub root: PathBuf,
    pub items: Vec<PlanItem>,
}

impl Plan {
    pub fn new(sandbox: &Sandbox) -> Self {
        Self {
            run_id: Local::now().format("%Y-%m-%dT%H-%M-%S").to_string(),
            root: sandbox.root().to_path_buf(),
            items: Vec::new(),
        }
    }

    /// Adds a move or rename to the plan. Nothing moves yet.
    pub fn add_move(
        &mut self,
        sandbox: &Sandbox,
        from: &str,
        to: &str,
        reason: &str,
    ) -> Result<()> {
        self.items.push(PlanItem {
            action: Action::Move,
            from: from.into(),
            to: to.into(),
            hash: hash_file(&sandbox.resolve(Path::new(from))?)?,
            reason: reason.to_string(),
            duplicate_of: None,
        });
        Ok(())
    }

    /// Adds a duplicate, which will go to `_duplicates/`.
    pub fn add_duplicate(&mut self, sandbox: &Sandbox, from: &str, original: &str) -> Result<()> {
        self.items.push(PlanItem {
            action: Action::Duplicate,
            from: from.into(),
            to: Path::new(DUPLICATES_FOLDER).join(from),
            hash: hash_file(&sandbox.resolve(Path::new(from))?)?,
            reason: format!("same as {original}"),
            duplicate_of: Some(original.into()),
        });
        Ok(())
    }

    /// Saves the plan to `.tidy/plan.json`.
    pub fn save(&self, sandbox: &Sandbox) -> Result<()> {
        let path = sandbox.state_dir()?.join("plan.json");
        fs::write(&path, serde_json::to_string_pretty(self)?)
            .with_context(|| format!("could not write {}", path.display()))
    }

    /// Loads the plan from `.tidy/plan.json`.
    pub fn load(sandbox: &Sandbox) -> Result<Self> {
        let path = sandbox.state_dir()?.join("plan.json");
        let text = fs::read_to_string(&path)
            .with_context(|| format!("no plan at {}. Run `tidy plan` first", path.display()))?;
        let plan: Plan = serde_json::from_str(&text)
            .with_context(|| format!("{} is not a valid plan", path.display()))?;
        if plan.root != sandbox.root() {
            bail!("this plan was made for {}", plan.root.display());
        }
        Ok(plan)
    }
}

/// Prints each move as a number, old path → new path, and the reason.
pub fn print_items(items: &[PlanItem]) {
    for (i, item) in items.iter().enumerate() {
        let (from, to) = (safe_path(&item.from), safe_path(&item.to));
        println!("{:>4}. {from} → {to}  ({})", i + 1, safe_text(&item.reason));
    }
}

pub fn safe_path(path: &Path) -> String {
    safe_text(&path.to_string_lossy())
}

/// Replaces control and invisible characters, so a file name can't fake terminal output.
pub fn safe_text(text: &str) -> String {
    text.chars()
        .map(|c| {
            if c.is_control() || is_invisible(c) {
                '?'
            } else {
                c
            }
        })
        .collect()
}
