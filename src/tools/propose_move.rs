use std::path::Path;

use anyhow::{Result, bail};
use serde::Deserialize;

use super::Workspace;
use crate::plan::DUPLICATES_FOLDER;
use crate::plan::validate::{check_item, key};
use crate::safety::guards;

/// After this many rejections, a file stays where it is.
const MAX_REJECTIONS: u32 = 2;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProposeArgs {
    moves: Vec<Proposal>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Proposal {
    from: String,
    to: String,
    reason: String,
}

impl Workspace<'_> {
    /// Checks each move on its own, so one bad move doesn't block the rest.
    pub(super) fn propose_moves(&mut self, args: ProposeArgs) -> Result<String> {
        if args.moves.is_empty() {
            bail!("the list of moves is empty");
        }
        let total = args.moves.len();
        let mut rejected = Vec::new();
        for proposal in &args.moves {
            if let Err(err) = self.propose(proposal) {
                rejected.push(format!("Rejected {:?}: {err:#}", proposal.from));
            }
        }

        self.blocked += rejected.len();
        let mut answer = format!("Accepted {} of {total}.", total - rejected.len());
        for line in rejected {
            answer.push('\n');
            answer.push_str(&line);
        }
        Ok(answer)
    }

    fn propose(&mut self, proposal: &Proposal) -> Result<()> {
        // Use the name on disk, which the model may have written differently.
        let from = self.find(&proposal.from)?.path.clone();
        if self.rejections.get(&from) >= Some(&MAX_REJECTIONS) {
            bail!("rejected too often. Leave this file where it is");
        }
        let result = self.check_and_add(&from, proposal);
        if result.is_err() {
            *self.rejections.entry(from).or_default() += 1;
        }
        result
    }

    fn check_and_add(&mut self, from: &Path, proposal: &Proposal) -> Result<()> {
        let to = Path::new(&proposal.to);
        let items = &self.plan.items;
        if items.iter().any(|item| item.from == from) {
            bail!("this file is already in the plan");
        }
        if from == to {
            self.kept.insert(from.to_path_buf());
            return Ok(());
        }

        guards::check_move_count(items.len() + 1)?;
        if to.starts_with(DUPLICATES_FOLDER) {
            bail!("only Tidy moves files to {DUPLICATES_FOLDER}/");
        }
        let extension = |path: &Path| path.extension().map(|e| e.to_ascii_lowercase());
        if extension(from) != extension(to) {
            bail!("the file extension must stay the same");
        }
        if items.iter().any(|item| key(&item.to) == key(to)) {
            bail!("another file is going to the same target");
        }

        self.plan.add_move(
            self.sandbox,
            &from.to_string_lossy(),
            &proposal.to,
            &proposal.reason,
        )?;
        // Take it out again if it breaks a safety rule.
        if let Err(err) = check_item(
            &self.plan.items[self.plan.items.len() - 1],
            self.sandbox,
            &self.rules,
        ) {
            self.plan.items.pop();
            return Err(err);
        }
        self.kept.remove(from);
        Ok(())
    }
}
