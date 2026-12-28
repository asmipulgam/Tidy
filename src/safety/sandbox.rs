use std::fs;
use std::path::{Component, Path, PathBuf};

use anyhow::{Context, Result, bail};

/// The one folder Tidy may touch.
pub struct Sandbox {
    root: PathBuf,
}

impl Sandbox {
    pub fn new(folder: &Path) -> Result<Self> {
        let root = folder.canonicalize().with_context(|| {
            format!(
                "could not open {}. Check the path and try again",
                folder.display()
            )
        })?;
        if !root.is_dir() {
            bail!("{} is not a folder", folder.display());
        }
        Ok(Self { root })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Turns a relative path into a full path, or refuses it.
    pub fn resolve(&self, relative: &Path) -> Result<PathBuf> {
        if relative.as_os_str().is_empty() {
            bail!("empty path");
        }

        let mut full = self.root.clone();
        for part in relative.components() {
            // Only plain names are allowed: no `..`, `/` or `C:\`.
            let Component::Normal(name) = part else {
                bail!("outside folder: {}", relative.display());
            };
            full.push(name);
            // A link could lead outside the folder, so refuse all links.
            if fs::symlink_metadata(&full).is_ok_and(|m| m.file_type().is_symlink()) {
                bail!("path goes through a link: {}", relative.display());
            }
        }
        Ok(full)
    }

    /// Returns the `.tidy` folder, creating it if needed.
    pub fn state_dir(&self) -> Result<PathBuf> {
        let dir = self.resolve(Path::new(".tidy"))?;
        fs::create_dir_all(&dir).with_context(|| format!("could not create {}", dir.display()))?;
        Ok(dir)
    }
}
