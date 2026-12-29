pub mod apply_plan;
pub mod list_dir;
pub mod propose_move;
pub mod read_snippet;
pub mod schemas;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use anyhow::{Result, bail};
use serde::Deserialize;
use unicode_normalization::UnicodeNormalization;

use crate::llm::types::ToolCall;
use crate::memory::Rules;
use crate::plan::Plan;
use crate::safety::sandbox::Sandbox;
use crate::scan::{FileInfo, hash_file};

/// The most preview text sent in one run, to limit cost and prompt length.
const PREVIEW_BUDGET: usize = 160_000;

/// What the model's tools work on. They can read files and add to the plan,
/// but nothing here can change the disk.
pub struct Workspace<'a> {
    pub sandbox: &'a Sandbox,
    /// The files the model may see. Copies of other files are left out.
    pub files: Vec<FileInfo>,
    pub plan: Plan,
    pub rules: Rules,
    /// Files the model decided to leave where they are.
    pub kept: HashSet<PathBuf>,
    /// Files the model has read a preview of.
    pub previewed: HashSet<PathBuf>,
    /// How many proposed moves were refused.
    pub blocked: usize,
    /// How often a move was rejected, for each file.
    rejections: HashMap<PathBuf, u32>,
    preview_left: usize,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct HashArgs {
    path: String,
}

impl<'a> Workspace<'a> {
    pub fn new(sandbox: &'a Sandbox, files: Vec<FileInfo>, plan: Plan, rules: Rules) -> Self {
        Self {
            sandbox,
            files,
            plan,
            rules,
            kept: HashSet::new(),
            previewed: HashSet::new(),
            blocked: 0,
            rejections: HashMap::new(),
            preview_left: PREVIEW_BUDGET,
        }
    }

    /// Runs one tool. Errors go back to the model, so it can try again.
    pub fn run(&mut self, call: &ToolCall) -> Result<String> {
        match call.name.as_str() {
            "list_dir" => self.list_dir(call.parse()?),
            "read_snippet" => self.read_snippet(call.parse()?),
            "hash_file" => {
                let args: HashArgs = call.parse()?;
                let file = self.find(&args.path)?;
                let hash = hash_file(&self.sandbox.resolve(&file.path)?)?;
                Ok(format!("blake3 {hash}, {} bytes", file.size))
            }
            "propose_move" => self.propose_moves(call.parse()?),
            // This also covers apply_plan, which only the user can start.
            name => bail!("there is no tool called {name:?}"),
        }
    }

    /// Files that are not in the plan and were not deliberately kept.
    pub fn undecided(&self) -> Vec<&Path> {
        let planned: HashSet<&Path> = self.plan.items.iter().map(|i| i.from.as_path()).collect();
        self.files
            .iter()
            .map(|file| file.path.as_path())
            .filter(|path| !planned.contains(path) && !self.kept.contains(*path))
            .collect()
    }

    /// Finds a scanned file. Anything else, such as a hidden file, is refused.
    fn find(&self, path: &str) -> Result<&FileInfo> {
        if let Some(file) = self.files.iter().find(|f| f.path == Path::new(path)) {
            return Ok(file);
        }
        // The model may write a special space or accent in another way. For
        // example, macOS screenshot names have an unusual space before "PM".
        let wanted = plain(path);
        let mut same = self
            .files
            .iter()
            .filter(|f| plain(&f.path.to_string_lossy()) == wanted);
        if let (Some(file), None) = (same.next(), same.next()) {
            return Ok(file);
        }
        match self.closest(&wanted) {
            Some(name) => bail!("file not found: {path}; did you mean {name}?"),
            None => bail!("file not found: {path}"),
        }
    }

    fn closest(&self, wanted: &str) -> Option<String> {
        self.files
            .iter()
            .map(|f| f.path.to_string_lossy().into_owned())
            .map(|name| (distance(&plain(&name), wanted), name))
            .min()
            .filter(|(distance, _)| *distance <= 3)
            .map(|(_, name)| name)
    }
}

fn plain(text: &str) -> String {
    text.nfkc().collect()
}

/// How many letters must be added, removed or changed to turn `a` into `b`.
fn distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.chars().enumerate() {
        let mut diagonal = row[0];
        row[0] = i + 1;
        for (j, y) in b.iter().enumerate() {
            let changed = diagonal + usize::from(x != *y);
            diagonal = row[j + 1];
            row[j + 1] = changed.min(row[j] + 1).min(row[j + 1] + 1);
        }
    }
    row[b.len()]
}
