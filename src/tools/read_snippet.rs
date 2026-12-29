use std::fs::File;
use std::io::Read;
use std::panic;
use std::path::{Path, PathBuf};
use std::sync::{Once, mpsc};
use std::thread;
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use pdf_extract::{Document, PlainTextOutput, output_doc_page};
use serde::Deserialize;

use super::Workspace;
use crate::safety::sanitize::wrap_untrusted;

/// The most characters of one file that are ever sent to the model.
const MAX_CHARS: usize = 2_000;
const MAX_PDF_SIZE: u64 = 20 * 1024 * 1024;
const MAX_PDF_PAGES: u32 = 3;
const PDF_TIMEOUT: Duration = Duration::from_secs(5);
const PDF_THREAD: &str = "pdf-reader";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SnippetArgs {
    path: String,
    max_chars: Option<usize>,
}

impl Workspace<'_> {
    pub(super) fn read_snippet(&mut self, args: SnippetArgs) -> Result<String> {
        let file = self.find(&args.path)?.clone();
        let limit = args.max_chars.unwrap_or(MAX_CHARS).clamp(1, MAX_CHARS);
        if self.preview_left < limit {
            bail!("the preview limit for this run is used up. Classify by name instead");
        }

        let full = self.sandbox.resolve(&file.path)?;
        let text = if file.extension == "pdf" {
            read_pdf(&full, file.size)
        } else {
            read_text(&full, limit)
        }
        .context("no preview, so classify by name")?;

        // Join runs of spaces and empty lines, which cost tokens and say nothing.
        let lines: Vec<String> = text
            .lines()
            .map(|line| line.split_whitespace().collect::<Vec<_>>().join(" "))
            .filter(|line| !line.is_empty())
            .collect();
        let snippet: String = lines.join("\n").chars().take(limit).collect();
        if snippet.is_empty() {
            bail!("the file has no readable text, so classify by name");
        }
        self.preview_left -= snippet.chars().count();
        self.previewed.insert(file.path);
        Ok(wrap_untrusted("file content", &snippet))
    }
}

fn read_text(path: &Path, limit: usize) -> Result<String> {
    // A character takes up to 4 bytes.
    let mut bytes = Vec::new();
    File::open(path)?
        .take(limit as u64 * 4)
        .read_to_end(&mut bytes)?;
    if bytes.contains(&0) {
        bail!("not a text file");
    }
    let text = String::from_utf8_lossy(&bytes);
    // The last character may be cut in half.
    let text = text.trim_end_matches(char::REPLACEMENT_CHARACTER);
    let damaged = text.matches(char::REPLACEMENT_CHARACTER).count();
    if damaged * 10 > text.chars().count() {
        bail!("not a text file");
    }
    Ok(text.to_string())
}

/// Reads the first pages of a PDF.
///
/// A damaged PDF can crash the PDF library or keep it busy forever, so it runs
/// in its own thread and Tidy stops waiting after a few seconds.
fn read_pdf(path: &Path, size: u64) -> Result<String> {
    if size > MAX_PDF_SIZE {
        bail!("the PDF is too large");
    }
    hide_pdf_crashes();

    let path: PathBuf = path.to_path_buf();
    let (sender, receiver) = mpsc::channel();
    thread::Builder::new()
        .name(PDF_THREAD.into())
        .spawn(move || {
            // Sending fails only if Tidy already stopped waiting.
            let _ = sender.send(extract(&path));
        })?;
    receiver
        .recv_timeout(PDF_TIMEOUT)
        .map_err(|_| anyhow!("the PDF could not be read"))?
}

fn extract(path: &Path) -> Result<String> {
    let document = Document::load(path)?;
    let mut text = String::new();
    for page in 1..=MAX_PDF_PAGES.min(document.get_pages().len() as u32) {
        output_doc_page(&document, &mut PlainTextOutput::new(&mut text), page)?;
        if text.len() > MAX_CHARS * 2 {
            break;
        }
    }
    Ok(text)
}

/// Stops crash reports from the PDF thread from filling the screen.
fn hide_pdf_crashes() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let normal = panic::take_hook();
        panic::set_hook(Box::new(move |info| {
            if thread::current().name() != Some(PDF_THREAD) {
                normal(info);
            }
        }));
    });
}
