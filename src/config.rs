use std::collections::HashMap;
use std::env;
use std::fmt;
use std::path::Path;

use anyhow::{Context, Result, bail};

/// A secret that never shows up when printed or logged.
#[derive(Clone)]
pub struct ApiKey(String);

impl ApiKey {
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
    /// Reads settings from environment variables first, then from `.env`.
    pub fn load() -> Result<Self> {
        let mut file = HashMap::new();
        if Path::new(".env").exists() {
            // The error is not shown, because it could contain part of the key.
            let Ok(lines) = dotenvy::from_path_iter(".env") else {
                bail!("could not read .env");
            };
            for line in lines {
                let Ok((name, value)) = line else {
                    bail!(".env has a line that is not in NAME=value form");
                };
                file.insert(name, value);
            }
        }
        Self::from_lookup(|name| env::var(name).ok().or_else(|| file.get(name).cloned()))
    }

    /// Builds the settings from any source. Tests use this directly.
    pub fn from_lookup(lookup: impl Fn(&str) -> Option<String>) -> Result<Self> {
        let get = |name: &str| {
            lookup(name)
                .map(|value| value.trim().to_string())
                .filter(|value| !value.is_empty())
                .with_context(|| format!("{name} is missing. Add it to your .env file"))
        };
        Ok(Self {
            api_key: ApiKey(get("LLM_API_KEY")?),
            model: get("LLM_MODEL")?,
        })
    }
}
