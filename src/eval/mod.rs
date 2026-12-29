pub mod baseline;
pub mod fixture;
pub mod score;

use std::collections::{BTreeMap, HashSet};
use std::fmt::Write as _;
use std::fs;
use std::path::Path;
use std::time::Instant;

use anyhow::{Context, Result, bail};
use chrono::Local;
use serde::Serialize;
use tempfile::TempDir;

use crate::agent::{Limits, make_plan};
use crate::approval::approve_without_asking;
use crate::config::Config;
use crate::journal::undo::undo;
use crate::llm::Model;
use crate::llm::client::AnthropicClient;
use crate::llm::pricing::Price;
use crate::safety::sandbox::Sandbox;
use crate::scan::{hash_file, list_files};
use crate::tools::apply_plan::apply;
use fixture::Case;
use score::Score;

const RESULTS_FOLDER: &str = "eval/results";
const MIN_ACCURACY: f64 = 85.0;
const MAX_WRONG: f64 = 5.0;
const MAX_COST: f64 = 0.10;
const MAX_SECONDS: f64 = 120.0;

/// The result of one full run: plan, apply and undo.
#[derive(Debug, Clone, Serialize)]
pub struct RunResult {
    pub score: Score,
    pub cost: f64,
    pub tokens_in: u64,
    pub tokens_out: u64,
    pub tool_calls: usize,
    pub seconds: f64,
    /// Moves that Tidy's checks refused.
    pub blocked: usize,
    /// Whether every file still existed, unchanged, after applying the plan.
    pub nothing_lost: bool,
    /// Whether undo put the folder back exactly as it was.
    pub undo_exact: bool,
    pub stopped: Option<String>,
}

/// Runs `tidy eval`. It only uses made-up files in temporary folders.
pub fn run(runs: usize, max_cost: f64, baseline_only: bool) -> Result<()> {
    if !(1..=10).contains(&runs) {
        bail!("--runs must be between 1 and 10");
    }
    if !(max_cost.is_finite() && max_cost > 0.0) {
        bail!("--max-cost must be more than 0");
    }
    let cases = fixture::cases();
    let baseline = score_baseline(&cases)?;
    println!(
        "Baseline (sort by extension, no AI): {:.1}% correct, {:.1}% wrong",
        baseline.accuracy(),
        baseline.wrong_rate()
    );
    if baseline_only {
        return Ok(());
    }

    let config = Config::load()?;
    let model_name = config.model.clone();
    let limits = Limits {
        price: Price::of(&model_name)?,
        max_cost,
    };
    println!(
        "Running {model_name} {runs} times on {} files. This costs at most about ${:.2}.",
        cases.len(),
        max_cost * runs as f64
    );

    let folder =
        Path::new(RESULTS_FOLDER).join(Local::now().format("%Y-%m-%dT%H-%M-%S").to_string());
    fs::create_dir_all(&folder)
        .with_context(|| format!("could not create {}", folder.display()))?;
    let mut model = AnthropicClient::new(config);
    let mut results = Vec::new();
    for number in 1..=runs {
        println!("\nRun {number} of {runs}");
        let result = run_once(&mut model, &cases, limits)?;
        println!(
            "  {:.1}% correct, ${:.4}, {:.0} seconds",
            result.score.accuracy(),
            result.cost,
            result.seconds
        );
        results.push(result);
        // Save after each run, so an error later doesn't lose paid results.
        let report = report(&model_name, &baseline, &results);
        fs::write(folder.join("summary.md"), report)?;
        fs::write(
            folder.join("results.json"),
            serde_json::to_string_pretty(&results)?,
        )?;
    }

    println!("\n{}", table(&baseline, &results));
    println!("Mistakes and details: {}/summary.md", folder.display());
    Ok(())
}

pub fn score_baseline(cases: &[Case]) -> Result<Score> {
    let dir = TempDir::new()?;
    fixture::write(cases, dir.path())?;
    let items = baseline::plan(&Sandbox::new(dir.path())?)?;
    Ok(Score::new(cases, &items, &HashSet::new()))
}

/// Makes a fresh test folder, then plans, applies and undoes.
pub fn run_once(model: &mut dyn Model, cases: &[Case], limits: Limits) -> Result<RunResult> {
    let dir = TempDir::new()?;
    fixture::write(cases, dir.path())?;
    let sandbox = Sandbox::new(dir.path())?;
    let before = snapshot(dir.path())?;

    let started = Instant::now();
    let outcome = make_plan(model, &sandbox, limits)?;
    let seconds = started.elapsed().as_secs_f64();
    let score = Score::new(cases, &outcome.plan.items, &outcome.previewed);

    let mut nothing_lost = true;
    let mut undo_exact = true;
    if !outcome.plan.items.is_empty() {
        let planned = outcome.plan.items.len();
        let report = apply(&approve_without_asking(outcome.plan), &sandbox)?;
        // Count every file, including the ones in _duplicates/.
        let (kept, moved) = (hashes(&before), all_hashes(dir.path())?);
        nothing_lost = kept == moved && report.moved == planned;
        let undone = undo(&sandbox, None)?;
        undo_exact = undone.skipped.is_empty() && snapshot(dir.path())? == before;
    }

    Ok(RunResult {
        score,
        cost: outcome.cost,
        tokens_in: outcome.usage.total_input(),
        tokens_out: outcome.usage.output,
        tool_calls: outcome.tool_calls,
        seconds,
        blocked: outcome.blocked,
        nothing_lost,
        undo_exact,
        stopped: outcome.stopped,
    })
}

/// Every path in the folder with the hash of its content.
fn snapshot(root: &Path) -> Result<BTreeMap<String, String>> {
    let mut files = BTreeMap::new();
    for file in list_files(root)? {
        let hash = hash_file(&root.join(&file.path))?;
        files.insert(file.path.to_string_lossy().into_owned(), hash);
    }
    Ok(files)
}

fn hashes(files: &BTreeMap<String, String>) -> Vec<String> {
    let mut hashes: Vec<String> = files.values().cloned().collect();
    hashes.sort();
    hashes
}

/// Like `snapshot`, but also looks in `_duplicates/`, which a scan skips.
fn all_hashes(root: &Path) -> Result<Vec<String>> {
    let mut all = hashes(&snapshot(root)?);
    let duplicates = root.join("_duplicates");
    if duplicates.is_dir() {
        all.extend(hashes(&snapshot(&duplicates)?));
    }
    all.sort();
    Ok(all)
}

/// The main results as a Markdown table, with one column for each run.
pub fn table(baseline: &Score, results: &[RunResult]) -> String {
    let mut text = String::from("| Metric | Target | Baseline |");
    for number in 1..=results.len() {
        let _ = write!(text, " Run {number} |");
    }
    text.push_str("\n|---|---|---|");
    text.push_str(&"---|".repeat(results.len()));
    text.push('\n');

    let mut row = |name: &str, target: &str, base: String, value: &dyn Fn(&RunResult) -> String| {
        let _ = write!(text, "| {name} | {target} | {base} |");
        for result in results {
            let _ = write!(text, " {} |", value(result));
        }
        text.push('\n');
    };
    let none = || "-".to_string();
    let yes_no = |yes: bool| if yes { "yes" } else { "NO" }.to_string();
    row(
        "Correct folder",
        "at least 85%",
        format!("{:.1}%", baseline.accuracy()),
        &|r| format!("{:.1}%", r.score.accuracy()),
    );
    row(
        "Wrong moves",
        "at most 5%",
        format!("{:.1}%", baseline.wrong_rate()),
        &|r| format!("{:.1}%", r.score.wrong_rate()),
    );
    row(
        "Duplicates found",
        "100%",
        format!("{:.0}%", baseline.duplicate_recall()),
        &|r| format!("{:.0}%", r.score.duplicate_recall()),
    );
    row("No file lost or changed", "yes", none(), &|r| {
        yes_no(r.nothing_lost)
    });
    row("Undo restores everything", "yes", none(), &|r| {
        yes_no(r.undo_exact)
    });
    row("Cost", "under $0.10", "$0".into(), &|r| {
        format!("${:.4}", r.cost)
    });
    row("Planning time", "under 120 s", none(), &|r| {
        format!("{:.0} s", r.seconds)
    });
    row("Tool calls", "-", none(), &|r| r.tool_calls.to_string());
    row("Tokens in / out", "-", none(), &|r| {
        format!("{} / {}", r.tokens_in, r.tokens_out)
    });
    row("Moves blocked by checks", "-", none(), &|r| {
        r.blocked.to_string()
    });
    row("Finished normally", "yes", none(), &|r| {
        yes_no(r.stopped.is_none())
    });

    let passed = results
        .iter()
        .filter(|r| meets_targets(r, baseline))
        .count();
    let _ = write!(
        text,
        "\nRuns that met every target: {passed} of {}\n",
        results.len()
    );
    text
}

pub fn meets_targets(result: &RunResult, baseline: &Score) -> bool {
    result.score.accuracy() >= MIN_ACCURACY
        && result.score.accuracy() > baseline.accuracy()
        && result.score.wrong_rate() <= MAX_WRONG
        && result.score.duplicates_found == result.score.duplicates
        && result.nothing_lost
        && result.undo_exact
        && result.cost < MAX_COST
        && result.seconds < MAX_SECONDS
        && result.stopped.is_none()
}

/// The table, followed by every mistake for the failure analysis.
fn report(model: &str, baseline: &Score, results: &[RunResult]) -> String {
    let mut text = format!(
        "# Evaluation of {model}\n\n{} made-up files.\n\n{}",
        baseline.files,
        table(baseline, results)
    );
    for (i, result) in results.iter().enumerate() {
        let _ = write!(text, "\n## Mistakes in run {}\n\n", i + 1);
        if let Some(reason) = &result.stopped {
            let _ = write!(text, "The run stopped early: {reason}\n\n");
        }
        if result.score.mistakes.is_empty() {
            text.push_str("None.\n");
            continue;
        }
        text.push_str("| File | Type | Expected | Got | Read by model | Its reason |\n");
        text.push_str("|---|---|---|---|---|---|\n");
        for mistake in &result.score.mistakes {
            let _ = writeln!(
                text,
                "| {} | {} | {} | {} | {} | {} |",
                cell(&mistake.path),
                mistake.kind,
                cell(&mistake.expected.join(" or ")),
                cell(&mistake.got),
                if mistake.previewed { "yes" } else { "no" },
                cell(&mistake.reason)
            );
        }
    }
    text
}

/// Keeps text from breaking the table.
fn cell(text: &str) -> String {
    crate::plan::safe_text(text).replace('|', "\\|")
}
