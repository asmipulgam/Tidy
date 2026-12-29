pub mod context;

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::Instant;

use anyhow::{Result, bail};

use crate::config::Config;
use crate::llm::Model;
use crate::llm::client::AnthropicClient;
use crate::llm::pricing::Price;
use crate::llm::types::{Request, ToolCall, Usage, tool_results, user_message};
use crate::memory::Rules;
use crate::plan::validate::{CheckedPlan, validate};
use crate::plan::{Plan, print_items, safe_path, safe_text};
use crate::safety::guards::{self, MAX_MOVES};
use crate::safety::sandbox::Sandbox;
use crate::scan::{DuplicateGroup, FileInfo, find_duplicates, list_files};
use crate::tools::Workspace;
use crate::tools::schemas::model_tools;

/// The most calls to the model in one run.
pub const MAX_STEPS: usize = 30;
/// Stop when this many replies in a row contain only broken tool calls.
const MAX_BAD_REPLIES: usize = 3;

/// What limits one run.
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    pub price: Price,
    /// In dollars.
    pub max_cost: f64,
}

/// What one run produced.
#[derive(Debug)]
pub struct Outcome {
    pub plan: CheckedPlan,
    /// Files without a move, for the user to look at.
    pub needs_review: Vec<PathBuf>,
    pub tool_calls: usize,
    pub usage: Usage,
    pub cost: f64,
    /// Files the model read a preview of.
    pub previewed: HashSet<PathBuf>,
    /// How many proposed moves were refused.
    pub blocked: usize,
    /// Why the run ended early, if it did.
    pub stopped: Option<String>,
}

/// Runs `tidy plan`: make a plan, show it and save it. No file is moved.
pub fn run(folder: &Path, max_cost: f64) -> Result<()> {
    if !(max_cost.is_finite() && max_cost > 0.0) {
        bail!("--max-cost must be more than 0");
    }
    let sandbox = Sandbox::new(folder)?;
    let config = Config::load()?;
    let limits = Limits {
        price: Price::of(&config.model)?,
        max_cost,
    };
    Rules::load(&sandbox)?.print(&sandbox);
    println!(
        "File names, sizes, dates and short previews are sent to {}.",
        config.model
    );

    let started = Instant::now();
    let outcome = make_plan(&mut AnthropicClient::new(config), &sandbox, limits)?;

    println!();
    print_items(&outcome.plan.items);
    for (item, reason) in &outcome.plan.rejected {
        println!("  Left out {}: {reason}", safe_path(&item.from));
    }
    if !outcome.needs_review.is_empty() {
        println!("\nNeeds review (these files stay where they are):");
        for path in &outcome.needs_review {
            println!("  {}", safe_path(path));
        }
    }
    println!(
        "\n{} moves, {} to review. {} tool calls, {} tokens in, {} out, ${:.4}, {:.0?}",
        outcome.plan.items.len(),
        outcome.needs_review.len(),
        outcome.tool_calls,
        outcome.usage.total_input(),
        outcome.usage.output,
        outcome.cost,
        started.elapsed()
    );
    if let Some(reason) = &outcome.stopped {
        println!("The plan is not complete: {}", safe_text(reason));
    }

    // Also save an empty plan, so an old one can't be applied by mistake.
    Plan {
        run_id: outcome.plan.run_id,
        root: sandbox.root().to_path_buf(),
        items: outcome.plan.items,
    }
    .save(&sandbox)?;
    println!("Nothing has moved yet. Review and approve with: tidy apply <folder>");
    Ok(())
}

/// The agent loop: ask the model, run its tools, send the results, repeat.
pub fn make_plan(model: &mut dyn Model, sandbox: &Sandbox, limits: Limits) -> Result<Outcome> {
    let mut files = list_files(sandbox.root())?;
    let rules = Rules::load(sandbox)?;
    // The model never sees protected folders, not even the names in them.
    files.retain(|file| guards::check_name(&file.path).is_ok() && !rules.protects(&file.path));
    let groups = find_duplicates(sandbox.root(), &files);
    println!(
        "Scanned {} files, found {} duplicate groups",
        files.len(),
        groups.len()
    );

    let mut plan = Plan::new(sandbox);
    set_duplicates_aside(&mut plan, &mut files, &groups, sandbox);

    let instructions = context::instructions(&rules);
    let mut history = vec![user_message(&context::folder_summary(
        &files,
        plan.items.len(),
    ))];
    let mut work = Workspace::new(sandbox, files, plan, rules);
    let mut usage = Usage::default();
    let (mut cost, mut last_cost) = (0.0, 0.0);
    let (mut tool_calls, mut bad_replies) = (0, 0);
    let mut reminded = false;
    let mut stopped = None;

    // With no files left to sort, there is nothing to ask the model.
    let steps = if work.files.is_empty() { 0 } else { MAX_STEPS };
    for step in 1..=steps {
        // The next call will probably cost as much as the last one.
        if cost + last_cost > limits.max_cost {
            stopped = Some(format!("it reached the ${} cost limit", limits.max_cost));
            break;
        }

        let request = Request {
            instructions: instructions.clone(),
            history: history.clone(),
            tools: model_tools(),
        };
        let reply = match model.call(&request) {
            Ok(reply) => reply,
            // Keep the work that is already done and paid for.
            Err(err) if step > 1 => {
                stopped = Some(format!("{err:#}"));
                break;
            }
            Err(err) => return Err(err),
        };
        usage += reply.usage;
        last_cost = limits.price.cost(&reply.usage);
        cost += last_cost;
        history.extend(reply.items);

        if reply.tool_calls.is_empty() {
            let undecided = work.undecided();
            if reminded || undecided.is_empty() {
                break;
            }
            reminded = true;
            history.push(user_message(&context::reminder(&undecided)));
            continue;
        }

        println!("  Step {step}: {}", summary(&reply.tool_calls));
        let mut results = Vec::new();
        let mut failed = 0;
        for call in &reply.tool_calls {
            let output = work.run(call).unwrap_or_else(|err| {
                failed += 1;
                format!("Error: {err:#}")
            });
            results.push((call.call_id.clone(), output));
        }
        tool_calls += results.len();
        bad_replies = if failed == results.len() {
            bad_replies + 1
        } else {
            0
        };
        history.push(tool_results(&results));

        if bad_replies == MAX_BAD_REPLIES {
            stopped = Some("the model kept making tool calls that don't work".into());
            break;
        }
        if step == MAX_STEPS {
            stopped = Some(format!("it reached the limit of {MAX_STEPS} steps"));
        }
    }

    let undecided: Vec<PathBuf> = work.undecided().iter().map(|p| p.to_path_buf()).collect();
    let (previewed, blocked) = (std::mem::take(&mut work.previewed), work.blocked);
    // Check everything again, now that the plan is complete.
    let plan = validate(work.plan, sandbox)?;
    // A file in a subfolder was already put somewhere, so it isn't urgent.
    let needs_review = undecided
        .into_iter()
        .filter(|path| path.components().count() == 1)
        .collect();
    Ok(Outcome {
        blocked: blocked + plan.rejected.len(),
        previewed,
        plan,
        needs_review,
        tool_calls,
        usage,
        cost,
        stopped,
    })
}

/// Plans to move all but one file of each group to `_duplicates/`. This needs
/// no AI, because the files are exactly the same.
pub fn set_duplicates_aside(
    plan: &mut Plan,
    files: &mut Vec<FileInfo>,
    groups: &[DuplicateGroup],
    sandbox: &Sandbox,
) {
    let mut set_aside = HashSet::new();
    for group in groups {
        // Keep the one with the simplest path: photo.jpg, not photo (1).jpg.
        let simplest = |path: &&PathBuf| {
            let length = path.as_os_str().len();
            (path.components().count(), length, path.to_path_buf())
        };
        let Some(original) = group.files.iter().min_by_key(simplest) else {
            continue;
        };
        for copy in group.files.iter().filter(|path| *path != original) {
            if plan.items.len() == MAX_MOVES {
                return;
            }
            let (from, original) = (copy.to_string_lossy(), original.to_string_lossy());
            match plan.add_duplicate(sandbox, &from, &original) {
                Ok(()) => {
                    set_aside.insert(copy.clone());
                }
                Err(err) => eprintln!("Skipped {}: {err:#}", safe_path(copy)),
            }
        }
    }
    files.retain(|file| !set_aside.contains(&file.path));
}

/// For example "read_snippet x12, propose_move x1".
fn summary(calls: &[ToolCall]) -> String {
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    for call in calls {
        *counts.entry(&call.name).or_default() += 1;
    }
    let parts: Vec<String> = counts
        .iter()
        .map(|(name, count)| format!("{} x{count}", safe_text(name)))
        .collect();
    parts.join(", ")
}
