//! Writes a small plan by hand, so `tidy apply` can be tried without AI.
//! Run with: cargo run --example sample_plan -- ~/tidy-test

use std::path::Path;

use anyhow::{Context, Result};
use tidy::plan::Plan;
use tidy::safety::sandbox::Sandbox;

fn main() -> Result<()> {
    let folder = std::env::args().nth(1).context("give a folder path")?;
    let sandbox = Sandbox::new(Path::new(&folder))?;

    let mut plan = Plan::new(&sandbox);
    plan.add_move(
        &sandbox,
        "notes.txt",
        "Documents/Notes/my_notes.txt",
        "personal notes",
    )?;
    plan.add_duplicate(&sandbox, "photo (1).jpg", "photo.jpg")?;
    plan.add_duplicate(&sandbox, "school/copy.jpg", "photo.jpg")?;
    plan.save(&sandbox)?;

    println!("Saved a plan with {} moves", plan.items.len());
    Ok(())
}
