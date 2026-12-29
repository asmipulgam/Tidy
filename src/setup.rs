use std::fs;
use std::io::{self, Write};
use std::path::Path;

use anyhow::{Context, Result, bail};
use tempfile::NamedTempFile;

use crate::config::{ApiKey, Config, user_file};
use crate::llm::client::AnthropicClient;
use crate::llm::pricing::Price;

/// Runs `tidy setup`: ask for the user's own API key, check it and save it.
pub fn run(model: &str) -> Result<()> {
    Price::of(model)?;
    let path = user_file()?;
    if path.exists() {
        print!("{} already exists. Replace it? [y/N] ", path.display());
        io::stdout().flush()?;
        let mut answer = String::new();
        io::stdin().read_line(&mut answer)?;
        if !matches!(answer.trim().to_lowercase().as_str(), "y" | "yes") {
            println!("Nothing was changed.");
            return Ok(());
        }
    }

    println!("Create an API key at https://platform.claude.com/keys/api-keys");
    println!("Your account pays for what Tidy uses.");
    let key = rpassword::prompt_password("Paste your key (it stays hidden): ")
        .context("could not read the key. Run this in a terminal")?;
    let config = Config {
        api_key: ApiKey::new(&key)?,
        model: model.into(),
    };

    println!("Checking the key (this is free)...");
    AnthropicClient::new(config.clone()).check()?;
    save(&config, &path)?;
    println!("Saved to {}. Try: tidy plan <folder>", path.display());
    Ok(())
}

/// Saves the settings in a file that only this user can read.
pub fn save(config: &Config, path: &Path) -> Result<()> {
    let Some(folder) = path.parent() else {
        bail!("{} is not a valid place for settings", path.display());
    };
    fs::create_dir_all(folder).with_context(|| format!("could not create {}", folder.display()))?;
    // A temporary file is private from the start on macOS and Linux. Moving it
    // into place means there is never a half-written settings file.
    let mut file = NamedTempFile::new_in(folder)?;
    writeln!(file, "LLM_API_KEY={}", config.api_key.expose())?;
    writeln!(file, "LLM_MODEL={}", config.model)?;
    file.persist(path)
        .with_context(|| format!("could not write {}", path.display()))?;
    Ok(())
}
