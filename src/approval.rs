use std::io::{self, Write};

use anyhow::Result;

use crate::plan::PlanItem;
use crate::plan::validate::CheckedPlan;

/// A plan the user said yes to.
///
/// The fields are private, so only this file can create one. That means
/// `apply_plan` can't be called without going through approval.
pub struct ApprovedPlan {
    run_id: String,
    items: Vec<PlanItem>,
}

impl ApprovedPlan {
    pub fn run_id(&self) -> &str {
        &self.run_id
    }

    pub fn items(&self) -> &[PlanItem] {
        &self.items
    }
}

/// Asks the user. Anything except `y` or `yes` means no.
pub fn ask(plan: CheckedPlan) -> Result<Option<ApprovedPlan>> {
    print!("\nApply {} moves? [y/N] ", plan.items.len());
    io::stdout().flush()?;

    let mut answer = String::new();
    io::stdin().read_line(&mut answer)?;
    match answer.trim().to_lowercase().as_str() {
        "y" | "yes" => Ok(Some(approve_without_asking(plan))),
        _ => Ok(None),
    }
}

/// Used by `--yes`, for scripted runs on test folders.
pub fn approve_without_asking(plan: CheckedPlan) -> ApprovedPlan {
    ApprovedPlan {
        run_id: plan.run_id,
        items: plan.items,
    }
}
