//! Walking the root folder for repositories. Each folder is decided by `canopy_core::scan_step`.

use std::path::{Path, PathBuf};

use canopy_core::prelude::*;

/// Every repository below `root`, sorted by key.
pub fn scan(settings: &Settings, root: &Path) -> Vec<(RepoKey, PathBuf)> {
    let mut found = Vec::new();
    if root.join(".git").exists() {
        found.push((RepoKey::new("."), root.to_path_buf()));
    } else {
        walk(root, root, 1, settings, &mut found);
    }
    found.sort();
    found
}

fn walk(
    root: &Path,
    dir: &Path,
    depth: u8,
    settings: &Settings,
    found: &mut Vec<(RepoKey, PathBuf)>,
) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        // Real folders only: a symlink could lead back up, or out of the root.
        if !entry.file_type().is_ok_and(|t| t.is_dir()) {
            continue;
        }
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        match scan_step(&name, path.join(".git").exists(), depth, settings) {
            ScanStep::Repo => found.extend(RepoKey::below(root, &path).map(|key| (key, path))),
            ScanStep::Descend => walk(root, &path, depth + 1, settings, found),
            ScanStep::Skip => {}
        }
    }
}
