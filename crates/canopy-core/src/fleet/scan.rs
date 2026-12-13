//! Finding repositories below the root. The shell walks the folders; this decides, for each
//! folder, whether it's a repository, a folder to look inside, or one to skip.

use std::fmt;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::settings::Settings;

/// A repository's path below the root, with `/` separators: `archive/meteorite`. The fleet's
/// key for a repository, and its name in the fleet view.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct RepoKey(String);

impl RepoKey {
    pub fn new(key: impl Into<String>) -> Self {
        RepoKey(key.into())
    }

    /// The key for `path`, a folder below `root`. `None` if it isn't below it. The root itself is `.`.
    pub fn below(root: &Path, path: &Path) -> Option<RepoKey> {
        let relative = path.strip_prefix(root).ok()?;
        let parts: Vec<String> = relative
            .components()
            .map(|c| c.as_os_str().to_string_lossy().into_owned())
            .collect();
        Some(RepoKey(if parts.is_empty() {
            ".".to_owned()
        } else {
            parts.join("/")
        }))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The last part: `meteorite` for `archive/meteorite`.
    pub fn name(&self) -> &str {
        self.0.rsplit('/').next().unwrap_or(&self.0)
    }

    /// Everything before the name: `archive` for `archive/meteorite`. Empty at the top level.
    pub fn group(&self) -> &str {
        self.0.rsplit_once('/').map_or("", |(group, _)| group)
    }
}

impl fmt::Display for RepoKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// What to do with one folder during the scan.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScanStep {
    /// It holds `.git` (a folder, or a file for worktrees and submodules): a repository. Its
    /// contents aren't scanned further.
    Repo,
    /// Look inside.
    Descend,
    /// Leave it alone.
    Skip,
}

/// Decides one folder: `name` is the folder's own name, `depth` how far below the root it is (1
/// for the root's own folders).
pub fn scan_step(name: &str, has_git: bool, depth: u8, settings: &Settings) -> ScanStep {
    if depth > settings.depth.max(1)
        || name.starts_with('.')
        || settings.skip.iter().any(|s| s == name)
    {
        ScanStep::Skip
    } else if has_git {
        ScanStep::Repo
    } else {
        ScanStep::Descend
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_paths_below_the_root() {
        let key = RepoKey::below(Path::new("/dev"), Path::new("/dev/archive/meteorite")).unwrap();
        assert_eq!(key.as_str(), "archive/meteorite");
        assert_eq!(key.name(), "meteorite");
        assert_eq!(key.group(), "archive");
        assert_eq!(
            RepoKey::below(Path::new("/dev"), Path::new("/dev"))
                .unwrap()
                .as_str(),
            "."
        );
        assert_eq!(
            RepoKey::below(Path::new("/dev"), Path::new("/elsewhere")),
            None
        );
    }

    #[test]
    fn skips_hidden_skipped_and_too_deep_folders() {
        let s = Settings {
            depth: 2,
            ..Settings::default()
        };
        assert_eq!(scan_step("app", true, 1, &s), ScanStep::Repo);
        assert_eq!(scan_step("archive", false, 1, &s), ScanStep::Descend);
        assert_eq!(scan_step("node_modules", true, 1, &s), ScanStep::Skip);
        assert_eq!(scan_step(".cache", false, 1, &s), ScanStep::Skip);
        assert_eq!(scan_step("deep", true, 3, &s), ScanStep::Skip);
    }
}
