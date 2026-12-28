use std::fs;
use std::path::{Path, PathBuf};

use tempfile::TempDir;
use tidy::scan::{find_duplicates, list_files};

/// Creates a file inside the test folder, along with any parent folders.
fn write(root: &Path, name: &str, content: &str) {
    let path = root.join(name);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, content).unwrap();
}

fn names(root: &Path) -> Vec<PathBuf> {
    let files = list_files(root).unwrap();
    files.into_iter().map(|file| file.path).collect()
}

#[test]
fn lists_files_in_subfolders() {
    let dir = TempDir::new().unwrap();
    write(dir.path(), "Notes.TXT", "hello");
    write(dir.path(), "school/essay.pdf", "essay");

    let files = list_files(dir.path()).unwrap();

    assert_eq!(files.len(), 2);
    assert_eq!(files[0].path, Path::new("Notes.TXT"));
    assert_eq!(files[0].size, 5);
    assert_eq!(files[0].extension, "txt");
    assert_eq!(files[1].path, Path::new("school").join("essay.pdf"));
}

#[test]
fn skips_hidden_tidy_and_duplicates_folders() {
    let dir = TempDir::new().unwrap();
    write(dir.path(), "keep.txt", "a");
    write(dir.path(), ".hidden.txt", "b");
    write(dir.path(), ".ssh/id_rsa", "c");
    write(dir.path(), ".tidy/plan.json", "d");
    write(dir.path(), "_duplicates/old.txt", "e");

    assert_eq!(names(dir.path()), [PathBuf::from("keep.txt")]);
}

#[cfg(unix)]
#[test]
fn skips_symbolic_links() {
    let outside = TempDir::new().unwrap();
    write(outside.path(), "secret.txt", "secret");
    let dir = TempDir::new().unwrap();
    write(dir.path(), "keep.txt", "a");
    std::os::unix::fs::symlink(outside.path(), dir.path().join("folder_link")).unwrap();
    std::os::unix::fs::symlink(
        outside.path().join("secret.txt"),
        dir.path().join("file_link.txt"),
    )
    .unwrap();

    assert_eq!(names(dir.path()), [PathBuf::from("keep.txt")]);
}

#[test]
fn groups_only_exact_duplicates() {
    let dir = TempDir::new().unwrap();
    write(dir.path(), "a.txt", "same");
    write(dir.path(), "b.txt", "same");
    write(dir.path(), "c.txt", "diff"); // same size, different content
    write(dir.path(), "empty1.txt", "");
    write(dir.path(), "empty2.txt", "");

    let files = list_files(dir.path()).unwrap();
    let groups = find_duplicates(dir.path(), &files);

    assert_eq!(groups.len(), 1);
    assert_eq!(
        groups[0].files,
        [PathBuf::from("a.txt"), PathBuf::from("b.txt")]
    );
}

#[test]
fn missing_folder_is_an_error() {
    let dir = TempDir::new().unwrap();
    let error = list_files(&dir.path().join("nope")).unwrap_err();
    assert!(error.to_string().contains("is not a folder"));
}

#[test]
fn scans_1000_files_in_under_5_seconds() {
    let dir = TempDir::new().unwrap();
    for i in 0..1000 {
        write(dir.path(), &format!("file{i}.txt"), &format!("text {i}"));
    }

    let start = std::time::Instant::now();
    let files = list_files(dir.path()).unwrap();
    find_duplicates(dir.path(), &files);

    assert_eq!(files.len(), 1000);
    assert!(start.elapsed().as_secs() < 5);
}
