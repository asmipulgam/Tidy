use std::collections::BTreeMap;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use anyhow::{Context, Result, bail};
use chrono::{DateTime, Local};
use walkdir::{DirEntry, WalkDir};

/// One file found in the target folder.
#[derive(Debug, Clone)]
pub struct FileInfo {
    /// Path relative to the scanned folder.
    pub path: PathBuf,
    pub size: u64,
    pub extension: String,
    pub modified: SystemTime,
}

/// Files that all have exactly the same content.
#[derive(Debug)]
pub struct DuplicateGroup {
    pub hash: String,
    pub files: Vec<PathBuf>,
}

/// Runs `tidy scan`: prints every file, then the duplicate groups.
pub fn run(folder: &Path) -> Result<()> {
    let files = list_files(folder)?;

    println!("{:>10}  {:<16}  {:<6}  NAME", "SIZE", "MODIFIED", "TYPE");
    for file in &files {
        let modified: DateTime<Local> = file.modified.into();
        println!(
            "{:>10}  {:<16}  {:<6}  {}",
            format_size(file.size),
            modified.format("%Y-%m-%d %H:%M"),
            file.extension,
            file.path.display()
        );
    }

    let groups = find_duplicates(folder, &files);
    println!("\n{} files, {} duplicate groups", files.len(), groups.len());
    for (i, group) in groups.iter().enumerate() {
        println!("\nGroup {} (blake3 {})", i + 1, &group.hash[..12]);
        for path in &group.files {
            println!("  {}", path.display());
        }
    }
    Ok(())
}

/// Lists every file under `root`, sorted by path.
pub fn list_files(root: &Path) -> Result<Vec<FileInfo>> {
    if !root.is_dir() {
        bail!(
            "{} is not a folder. Check the path and try again.",
            root.display()
        );
    }

    let mut files = Vec::new();
    let walker = WalkDir::new(root).into_iter().filter_entry(should_visit);

    for entry in walker {
        // One unreadable file should not stop the whole scan.
        let entry = match entry {
            Ok(entry) => entry,
            Err(err) => {
                eprintln!("Skipped: {err}");
                continue;
            }
        };
        // Links are not followed, so this also skips symbolic links.
        if !entry.file_type().is_file() {
            continue;
        }
        match file_info(root, &entry) {
            Ok(info) => files.push(info),
            Err(err) => eprintln!("Skipped: {err:#}"),
        }
    }

    files.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(files)
}

/// Decides whether to look at a file or enter a folder.
fn should_visit(entry: &DirEntry) -> bool {
    // Depth 0 is the folder the user chose, so always enter it.
    if entry.depth() == 0 {
        return true;
    }
    let name = entry.file_name().to_string_lossy();
    // The dot check also covers `.tidy/`.
    let hidden = name.starts_with('.');
    let duplicates_folder = entry.depth() == 1 && name == "_duplicates";
    !hidden && !duplicates_folder
}

fn file_info(root: &Path, entry: &DirEntry) -> Result<FileInfo> {
    let path = entry.path();
    let metadata = entry
        .metadata()
        .with_context(|| format!("could not read {}", path.display()))?;

    Ok(FileInfo {
        path: path.strip_prefix(root)?.to_path_buf(),
        size: metadata.len(),
        extension: path
            .extension()
            .map(|ext| ext.to_string_lossy().to_lowercase())
            .unwrap_or_default(),
        modified: metadata.modified()?,
    })
}

/// Groups files with identical content: first by size, then by hash.
pub fn find_duplicates(root: &Path, files: &[FileInfo]) -> Vec<DuplicateGroup> {
    let mut by_size: BTreeMap<u64, Vec<&FileInfo>> = BTreeMap::new();
    for file in files {
        // Empty files are all identical, so calling them duplicates is not useful.
        if file.size > 0 {
            by_size.entry(file.size).or_default().push(file);
        }
    }

    let mut by_hash: BTreeMap<String, Vec<PathBuf>> = BTreeMap::new();
    for same_size in by_size.values() {
        // A file with a unique size cannot have a duplicate.
        if same_size.len() < 2 {
            continue;
        }
        for file in same_size {
            match hash_file(&root.join(&file.path)) {
                Ok(hash) => by_hash.entry(hash).or_default().push(file.path.clone()),
                Err(err) => eprintln!("Skipped: {err:#}"),
            }
        }
    }

    let mut groups: Vec<DuplicateGroup> = by_hash
        .into_iter()
        .filter(|(_, files)| files.len() > 1)
        .map(|(hash, files)| DuplicateGroup { hash, files })
        .collect();
    groups.sort_by(|a, b| a.files.cmp(&b.files));
    groups
}

/// Returns the blake3 hash of a file, without loading it all into memory.
pub fn hash_file(path: &Path) -> Result<String> {
    let file = File::open(path).with_context(|| format!("could not open {}", path.display()))?;
    let mut hasher = blake3::Hasher::new();
    hasher
        .update_reader(file)
        .with_context(|| format!("could not read {}", path.display()))?;
    Ok(hasher.finalize().to_hex().to_string())
}

pub fn format_size(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    let size = bytes as f64;
    if size < KB {
        format!("{bytes} B")
    } else if size < KB * KB {
        format!("{:.1} KB", size / KB)
    } else if size < KB * KB * KB {
        format!("{:.1} MB", size / (KB * KB))
    } else {
        format!("{:.1} GB", size / (KB * KB * KB))
    }
}
