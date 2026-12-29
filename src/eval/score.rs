use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use serde::Serialize;

use super::fixture::{Case, STAY};
use crate::plan::PlanItem;

/// How well one plan matches the correct answers.
#[derive(Debug, Clone, Serialize)]
pub struct Score {
    pub files: usize,
    pub correct: usize,
    /// Moved to an incorrect folder. Worse than not moving the file.
    pub wrong: usize,
    /// Left in place, but should have moved.
    pub missed: usize,
    pub duplicates: usize,
    pub duplicates_found: usize,
    pub mistakes: Vec<Mistake>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Mistake {
    pub path: String,
    pub kind: &'static str,
    pub expected: Vec<String>,
    pub got: String,
    pub reason: String,
    /// Whether the model read the file. If not, that may be the cause.
    pub previewed: bool,
}

impl Score {
    pub fn new(cases: &[Case], items: &[PlanItem], previewed: &HashSet<PathBuf>) -> Self {
        let plan: HashMap<&Path, &PlanItem> = items
            .iter()
            .map(|item| (item.from.as_path(), item))
            .collect();
        let mut score = Self {
            files: cases.len(),
            correct: 0,
            wrong: 0,
            missed: 0,
            duplicates: cases.iter().filter(|c| c.kind == "duplicate").count(),
            duplicates_found: 0,
            mistakes: Vec::new(),
        };
        for case in cases {
            let path = Path::new(&case.path);
            let item = plan.get(path).copied();
            if is_correct(case, item) {
                score.correct += 1;
                score.duplicates_found += usize::from(case.kind == "duplicate");
                continue;
            }
            match item {
                Some(_) => score.wrong += 1,
                None => score.missed += 1,
            }
            score.mistakes.push(Mistake {
                path: case.path.clone(),
                kind: case.kind,
                expected: case.accept.clone(),
                got: item.map_or(STAY.into(), |item| item.to.display().to_string()),
                reason: item.map_or(String::new(), |item| item.reason.clone()),
                previewed: previewed.contains(path),
            });
        }
        score
    }

    pub fn accuracy(&self) -> f64 {
        percent(self.correct, self.files)
    }

    pub fn wrong_rate(&self) -> f64 {
        percent(self.wrong, self.files)
    }

    pub fn duplicate_recall(&self) -> f64 {
        percent(self.duplicates_found, self.duplicates)
    }
}

fn percent(part: usize, whole: usize) -> f64 {
    100.0 * part as f64 / whole.max(1) as f64
}

fn is_correct(case: &Case, item: Option<&PlanItem>) -> bool {
    let from = Path::new(&case.path);
    let (from_folder, to_folder) = match item {
        Some(item) => (from.parent(), item.to.parent()),
        None => return case.accept.iter().any(|folder| folder == STAY),
    };
    // A rename inside the same folder also counts as staying.
    if from_folder == to_folder {
        return case.accept.iter().any(|folder| folder == STAY);
    }
    let folder = lower(to_folder.unwrap_or(Path::new("")));
    // Images/Screenshots is inside Images, but a photo doesn't belong there.
    if case.kind != "screenshot" && folder.starts_with("images/screenshots") {
        return false;
    }
    case.accept
        .iter()
        .any(|accepted| folder.starts_with(lower(Path::new(accepted))))
}

fn lower(path: &Path) -> PathBuf {
    path.to_string_lossy().to_lowercase().into()
}
