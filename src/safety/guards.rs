use std::fs;
use std::io::ErrorKind;
use std::path::Path;

use anyhow::{Context, Result, bail};

use crate::scan::hash_file;

/// The most files one run may move.
pub const MAX_MOVES: usize = 500;

/// Files that Tidy must leave where they are.
const PROTECTED_FILES: [&str; 3] = ["tidy.md", "desktop.ini", "thumbs.db"];

pub fn check_move_count(count: usize) -> Result<()> {
    if count > MAX_MOVES {
        bail!("the plan has {count} moves, but the limit is {MAX_MOVES}");
    }
    Ok(())
}

/// Refuses hidden files and folders, and protected files.
pub fn check_name(relative: &Path) -> Result<()> {
    for part in relative.components() {
        let name = part.as_os_str().to_string_lossy().to_lowercase();
        if name.starts_with('.') {
            bail!("hidden files and folders are off limits");
        }
        if PROTECTED_FILES.contains(&name.as_str()) {
            bail!("{name} is a protected file");
        }
    }
    Ok(())
}

/// Checks that the source is a normal file that has not changed.
pub fn check_source(full: &Path, expected_hash: &str) -> Result<()> {
    let metadata = fs::symlink_metadata(full).context("file not found")?;
    if !metadata.is_file() {
        bail!("not a regular file");
    }
    if hash_file(full)? != expected_hash {
        bail!("file changed since it was recorded");
    }
    Ok(())
}

/// Checks that nothing exists at the target, so nothing is overwritten.
pub fn check_target_free(full: &Path) -> Result<()> {
    match fs::symlink_metadata(full) {
        Ok(_) => bail!("target exists"),
        Err(err) if err.kind() == ErrorKind::NotFound => Ok(()),
        Err(err) => Err(err).context("could not check the target"),
    }
}

/// Checks that every parent of the target is a folder, or doesn't exist yet.
pub fn check_parents(root: &Path, to: &Path) -> Result<()> {
    for parent in to.ancestors().skip(1) {
        let full = root.join(parent);
        if full.exists() && !full.is_dir() {
            bail!("{} is a file, not a folder", parent.display());
        }
    }
    Ok(())
}

/// Moves a file, and fails instead of overwriting.
///
/// `std::fs::rename` can silently replace an existing file, so never use it here.
pub fn move_file(from: &Path, to: &Path) -> Result<()> {
    check_target_free(to)?;
    renamore::rename_exclusive(from, to).context("could not move the file")
}
