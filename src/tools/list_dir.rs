use std::path::Path;

use anyhow::{Result, bail};
use chrono::{DateTime, Local};
use serde::Deserialize;
use serde_json::json;

use super::Workspace;
use crate::safety::sanitize::wrap_untrusted;
use crate::scan::{FileInfo, format_size};

const DEFAULT_LIMIT: usize = 100;
const MAX_LIMIT: usize = 200;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ListArgs {
    path: String,
    limit: Option<usize>,
    offset: Option<usize>,
}

impl Workspace<'_> {
    pub(super) fn list_dir(&self, args: ListArgs) -> Result<String> {
        let everything = matches!(args.path.trim_end_matches('/'), "." | "");
        let inside: Vec<&FileInfo> = self
            .files
            .iter()
            .filter(|f| everything || f.path.starts_with(Path::new(&args.path)))
            .collect();
        if inside.is_empty() {
            bail!("no files in {:?}", args.path);
        }

        let offset = args.offset.unwrap_or(0).min(inside.len());
        let limit = args.limit.unwrap_or(DEFAULT_LIMIT).clamp(1, MAX_LIMIT);
        let end = (offset + limit).min(inside.len());
        Ok(format!(
            "Files {offset} to {end} of {}. Truncated: {}\n{}",
            inside.len(),
            end < inside.len(),
            describe(&inside[offset..end])
        ))
    }
}

/// Puts a path in quotes, so a strange name can't look like several lines.
pub fn quoted(path: &Path) -> String {
    json!(path.to_string_lossy()).to_string()
}

/// One line per file: name, size and date. Names are untrusted too.
pub fn describe(files: &[&FileInfo]) -> String {
    let lines: Vec<String> = files
        .iter()
        .map(|file| {
            let modified: DateTime<Local> = file.modified.into();
            format!(
                "{} | {} | {}",
                quoted(&file.path),
                format_size(file.size),
                modified.format("%Y-%m-%d")
            )
        })
        .collect();
    wrap_untrusted("file list", &lines.join("\n"))
}
