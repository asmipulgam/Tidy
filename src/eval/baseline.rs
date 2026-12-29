use anyhow::Result;

use crate::agent::set_duplicates_aside;
use crate::plan::{Plan, PlanItem};
use crate::safety::sandbox::Sandbox;
use crate::scan::{find_duplicates, list_files};

/// Sorts by extension only, without AI. Tidy must do better than this.
///
/// It finds exact duplicates the same way Tidy does, to keep the comparison fair.
pub fn plan(sandbox: &Sandbox) -> Result<Vec<PlanItem>> {
    let mut files = list_files(sandbox.root())?;
    let groups = find_duplicates(sandbox.root(), &files);
    let mut plan = Plan::new(sandbox);
    set_duplicates_aside(&mut plan, &mut files, &groups, sandbox);

    for file in &files {
        // Files in a subfolder were already put somewhere.
        let Some(folder) =
            folder_for(&file.extension).filter(|_| file.path.components().count() == 1)
        else {
            continue;
        };
        let name = file.path.to_string_lossy();
        plan.add_move(sandbox, &name, &format!("{folder}/{name}"), "by extension")?;
    }
    Ok(plan.items)
}

fn folder_for(extension: &str) -> Option<&'static str> {
    Some(match extension {
        "pdf" | "txt" | "doc" | "docx" | "pptx" | "md" => "Documents",
        "png" | "jpg" | "jpeg" | "heic" | "gif" => "Images",
        "dmg" | "exe" | "pkg" | "msi" => "Installers",
        "mp3" | "mp4" | "mov" | "wav" | "m4a" => "Media",
        "zip" | "gz" | "rar" | "7z" => "Archives",
        _ => return None,
    })
}
