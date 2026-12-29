use std::collections::HashMap;
use std::env;
use std::fmt;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};

/// Cheap, and accurate enough in the evaluation.
pub const DEFAULT_MODEL: &str = "claude-haiku-5-5";

/// A secret that never shows up when printed or logged.
#[derive(Clone)]
pub struct ApiKey(String);

impl ApiKey {
    /// Refuses text that can't be a key, such as a pasted sentence.
    pub fn new(text: &str) -> Result<Self> {
        let key = text.trim();
        let valid = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_');
        if key.is_empty() || !key.chars().all(valid) {
            bail!("LLM_API_KEY is not a valid API key. Copy it again");
        }
        Ok(Self(key.into()))
    }

    /// Only the API client should call this.
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for ApiKey {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("[hidden]")
    }
}

#[derive(Debug, Clone)]
pub struct Config {
    pub api_key: ApiKey,
    pub model: String,
}

impl Config {
    /// Reads settings from environment variables, then from the file made by
    /// `tidy setup`, then from `.env` in the current folder.
    ///
    /// `.env` comes last, so one that was downloaded can't replace the user's key.
    pub fn load() -> Result<Self> {
        let saved = read_file(&user_file()?)?;
        let local = read_file(Path::new(".env"))?;
        Self::from_lookup(|name| {
            env::var(name)
                .ok()
                .or_else(|| saved.get(name).cloned())
                .or_else(|| local.get(name).cloned())
        })
    }

    /// Builds the settings from any source. Tests use this directly.
    pub fn from_lookup(lookup: impl Fn(&str) -> Option<String>) -> Result<Self> {
        let get = |name: &str| lookup(name).filter(|value| !value.trim().is_empty());
        let key = get("LLM_API_KEY")
            .context("LLM_API_KEY is missing. Run `tidy setup` to add your API key")?;
        let model = get("LLM_MODEL").unwrap_or_else(|| DEFAULT_MODEL.into());
        Ok(Self {
            api_key: ApiKey::new(&key)?,
            model: model.trim().into(),
        })
    }
}

/// Where `tidy setup` saves the settings.
pub fn user_file() -> Result<PathBuf> {
    let home = env::home_dir().context("could not find your home folder")?;
    Ok(home.join(".config").join("tidy").join(".env"))
}

/// Reads NAME=value lines. A missing file is the same as an empty one.
pub fn read_file(path: &Path) -> Result<HashMap<String, String>> {
    let mut values = HashMap::new();
    if !path.exists() {
        return Ok(values);
    }
    // The error is not shown, because it could contain part of the key.
    let Ok(lines) = dotenvy::from_path_iter(path) else {
        bail!("could not read {}", path.display());
    };
    for line in lines {
        let Ok((name, value)) = line else {
            bail!("{} has a line that is not NAME=value", path.display());
        };
        values.insert(name, value);
    }
    Ok(values)
}
