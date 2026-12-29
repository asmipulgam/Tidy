use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use unicode_normalization::UnicodeNormalization;

use crate::plan::safe_text;
use crate::safety::sandbox::Sandbox;
use crate::safety::sanitize::clean;

pub const RULES_FILE: &str = "TIDY.md";
const MAX_CHARS: usize = 8_000;
const PROTECT: &str = "never move files in ";

/// The user's own rules, from `TIDY.md` in the folder being organized.
#[derive(Debug, Default)]
pub struct Rules {
    /// The rules as written. The model reads these.
    pub text: String,
    /// Folders from "Never move files in X/". Tidy's code enforces these.
    pub protected: Vec<PathBuf>,
}

impl Rules {
    /// Loads the rules. No file means no rules.
    pub fn load(sandbox: &Sandbox) -> Result<Self> {
        let path = sandbox.resolve(Path::new(RULES_FILE))?;
        if !path.exists() {
            return Ok(Self::default());
        }
        let text = fs::read_to_string(&path).context("could not read TIDY.md")?;
        let text = clean(&text).trim().to_string();
        if text.chars().count() > MAX_CHARS {
            bail!("TIDY.md is too long. Keep it under {MAX_CHARS} characters");
        }

        let mut protected = Vec::new();
        for line in text.lines() {
            if let Some(folder) = protected_folder(line) {
                sandbox
                    .resolve(&folder)
                    .with_context(|| format!("TIDY.md has a bad folder in: {}", safe_text(line)))?;
                protected.push(folder);
            } else if looks_like_protection(line) {
                // Don't guess: the user thinks this folder is protected.
                bail!(
                    "TIDY.md has a rule Tidy can't enforce: {}\n\
                     Write one line for each folder, like: - Never move files in Projects/",
                    safe_text(line)
                );
            }
        }
        Ok(Self { text, protected })
    }

    /// Whether a path is inside a protected folder.
    pub fn protects(&self, path: &Path) -> bool {
        let path = plain(path);
        self.protected
            .iter()
            .any(|folder| path.starts_with(plain(folder)))
    }

    /// Refuses moves out of, into or inside a protected folder.
    pub fn check(&self, path: &Path) -> Result<()> {
        if self.protects(path) {
            bail!("TIDY.md protects this folder");
        }
        Ok(())
    }

    /// Shows the rules, so a TIDY.md the user didn't write gets noticed.
    pub fn print(&self, sandbox: &Sandbox) {
        if self.text.is_empty() {
            return;
        }
        println!("Rules from {RULES_FILE}:");
        for line in self.text.lines().filter(|line| !line.trim().is_empty()) {
            println!("  {}", safe_text(line));
        }
        for folder in &self.protected {
            if !sandbox.root().join(folder).is_dir() {
                println!("  Note: there is no folder {}", folder.display());
            }
        }
    }
}

/// Reads "- Never move files in Projects/" as `Projects`.
fn protected_folder(line: &str) -> Option<PathBuf> {
    let line = without_bullet(line);
    let start = line.get(..PROTECT.len())?;
    if !start.eq_ignore_ascii_case(PROTECT) {
        return None;
    }
    let folder = line[PROTECT.len()..]
        .trim()
        .trim_end_matches('.')
        .trim_matches(['`', '"', '\''])
        .trim_end_matches('/');
    // A slash followed by a space means more than one folder, or extra words.
    let one_folder = !folder.is_empty() && !folder.contains("/ ") && !folder.contains(',');
    one_folder.then(|| folder.into())
}

/// Lines such as "Don't touch Projects/", which name a folder in other words.
fn looks_like_protection(line: &str) -> bool {
    let line = without_bullet(line).to_lowercase().replace('’', "'");
    let forbids = ["never ", "don't ", "do not ", "leave "]
        .iter()
        .any(|word| line.starts_with(word));
    let fixed_wording = line.starts_with(PROTECT);
    fixed_wording || (forbids && line.contains('/') && !line.contains(" to "))
}

fn without_bullet(line: &str) -> &str {
    line.trim().trim_start_matches(['-', '*', '+']).trim_start()
}

/// macOS and Windows ignore upper and lower case in names.
fn plain(path: &Path) -> PathBuf {
    let text: String = path.to_string_lossy().nfkc().collect();
    text.to_lowercase().into()
}
