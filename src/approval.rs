use std::collections::BTreeSet;
use std::io::{self, BufRead, Write};

use anyhow::{Context, Result, bail};

use crate::plan::validate::CheckedPlan;
use crate::plan::{PlanItem, print_items};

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

/// Asks the user. Anything except `y`, `yes`, `e` or `edit` means no.
pub fn ask(plan: CheckedPlan) -> Result<Option<ApprovedPlan>> {
    ask_from(plan, &mut io::stdin().lock())
}

/// Reads the answers from any source, so tests can type them.
pub fn ask_from(mut plan: CheckedPlan, input: &mut impl BufRead) -> Result<Option<ApprovedPlan>> {
    while !plan.items.is_empty() {
        let question = format!("\nApply {} moves? [y/N/e(dit)] ", plan.items.len());
        match read_answer(&question, input)?.to_lowercase().as_str() {
            "y" | "yes" => return Ok(Some(approve_without_asking(plan))),
            "e" | "edit" => remove_items(&mut plan.items, input)?,
            _ => return Ok(None),
        }
    }
    println!("No moves are left.");
    Ok(None)
}

/// Used by `--yes`, for scripted runs on test folders.
pub fn approve_without_asking(plan: CheckedPlan) -> ApprovedPlan {
    ApprovedPlan {
        run_id: plan.run_id,
        items: plan.items,
    }
}

/// Lets the user reject single moves by number.
fn remove_items(items: &mut Vec<PlanItem>, input: &mut impl BufRead) -> Result<()> {
    let answer = read_answer("Numbers to reject, for example 2 5-7: ", input)?;
    match parse_numbers(&answer, items.len()) {
        Ok(rejected) => {
            let mut number = 0;
            items.retain(|_| {
                number += 1;
                !rejected.contains(&number)
            });
            println!("Rejected {}. The numbers are new:", rejected.len());
            print_items(items);
        }
        Err(err) => println!("Nothing was rejected: {err:#}"),
    }
    Ok(())
}

/// Reads numbers and ranges such as "2 5-7" or "2, 5-7".
fn parse_numbers(text: &str, max: usize) -> Result<BTreeSet<usize>> {
    let mut numbers = BTreeSet::new();
    for part in text.split([' ', ',']).filter(|part| !part.is_empty()) {
        let (first, last) = part.split_once('-').unwrap_or((part, part));
        let read = |number: &str| -> Result<usize> {
            number
                .parse()
                .with_context(|| format!("{part:?} is not a number or range"))
        };
        let (first, last) = (read(first)?, read(last)?);
        if first < 1 || last > max || first > last {
            bail!("{part:?} is not between 1 and {max}");
        }
        numbers.extend(first..=last);
    }
    Ok(numbers)
}

fn read_answer(question: &str, input: &mut impl BufRead) -> Result<String> {
    print!("{question}");
    io::stdout().flush()?;
    let mut answer = String::new();
    input.read_line(&mut answer)?;
    Ok(answer.trim().to_string())
}
