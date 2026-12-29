use std::collections::HashSet;
use std::path::{Path, PathBuf};

use anyhow::{Result, bail};

use super::{Action, DUPLICATES_FOLDER, Plan, PlanItem};
use crate::memory::Rules;
use crate::safety::guards;
use crate::safety::sandbox::Sandbox;

/// A plan split into items that are safe and items that are not.
#[derive(Debug)]
pub struct CheckedPlan {
    pub run_id: String,
    pub items: Vec<PlanItem>,
    pub rejected: Vec<(PlanItem, String)>,
}

/// Checks every item in the plan. Changes nothing on disk.
pub fn validate(plan: Plan, sandbox: &Sandbox) -> Result<CheckedPlan> {
    guards::check_move_count(plan.items.len())?;
    let rules = Rules::load(sandbox)?;

    let set_aside: HashSet<PathBuf> = plan
        .items
        .iter()
        .filter(|item| item.action == Action::Duplicate)
        .map(|item| item.from.clone())
        .collect();

    let mut sources = HashSet::new();
    let mut targets = HashSet::new();
    let mut checked = CheckedPlan {
        run_id: plan.run_id,
        items: Vec::new(),
        rejected: Vec::new(),
    };

    for item in plan.items {
        let result = check_item(&item, sandbox, &rules)
            .and_then(|_| check_duplicate(&item, &set_aside, sandbox))
            .and_then(|_| {
                if sources.contains(&key(&item.from)) {
                    bail!("this file is already in the plan");
                }
                if targets.contains(&key(&item.to)) {
                    bail!("another file is going to the same target");
                }
                Ok(())
            });
        match result {
            Ok(()) => {
                sources.insert(key(&item.from));
                targets.insert(key(&item.to));
                checked.items.push(item);
            }
            Err(err) => checked.rejected.push((item, format!("{err:#}"))),
        }
    }
    Ok(checked)
}

/// Safety checks for one item. Returns the full source and target paths.
pub fn check_item(item: &PlanItem, sandbox: &Sandbox, rules: &Rules) -> Result<(PathBuf, PathBuf)> {
    let from = sandbox.resolve(&item.from)?;
    let to = sandbox.resolve(&item.to)?;
    rules.check(&item.from)?;
    rules.check(&item.to)?;
    guards::check_name(&item.from)?;
    guards::check_name(&item.to)?;
    guards::check_source(&from, &item.hash)?;
    guards::check_parents(sandbox.root(), &item.to)?;
    guards::check_target_free(&to)?;
    Ok((from, to))
}

/// Checks that a "duplicate" really is one, and that one copy stays.
fn check_duplicate(item: &PlanItem, set_aside: &HashSet<PathBuf>, sandbox: &Sandbox) -> Result<()> {
    if item.action != Action::Duplicate {
        return Ok(());
    }
    if !item.to.starts_with(DUPLICATES_FOLDER) {
        bail!("duplicates must go to {DUPLICATES_FOLDER}/");
    }
    let Some(original) = &item.duplicate_of else {
        bail!("duplicate_of is missing");
    };
    if set_aside.contains(original) {
        bail!("the original is also marked as a duplicate");
    }
    if guards::check_source(&sandbox.resolve(original)?, &item.hash).is_err() {
        bail!("not an exact copy of {}", original.display());
    }
    Ok(())
}

/// macOS and Windows treat `A.txt` and `a.txt` as the same file.
pub fn key(path: &Path) -> String {
    path.to_string_lossy().to_lowercase()
}
