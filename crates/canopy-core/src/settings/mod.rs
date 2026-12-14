//! Canopy's settings, on two levels: the fleet, and each repository (docs/model.md §4).
//!
//! A setting on both levels is one property (RULES.md HIER-3): the same name at each level, the
//! fleet governs (a repository can only narrow it), and one function gives its value for a
//! repository. Every such setting is declared in [`INHERITED`]; a test fails on one that isn't.

use std::collections::BTreeMap;
use std::path::PathBuf;

use git_cli::prelude::BranchName;
use serde::{Deserialize, Serialize};

use crate::fleet::RepoKey;

/// All of Canopy's settings, saved as `config.json` in its settings folder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// The folder Canopy looks for repositories in.
    pub root: PathBuf,
    /// How many folders deep below the root to look. At least 1.
    pub depth: u8,
    /// Folder names never looked inside (build output, dependencies).
    pub skip: Vec<String>,
    /// Repositories to leave out of the fleet view, by path below the root (`archive/*`).
    pub hidden: Vec<String>,
    /// Fetch every repository in the background.
    pub auto_fetch: bool,
    /// How often, when `auto_fetch` is on. At least 1.
    pub fetch_every_minutes: u32,
    /// Branches never force-pushed or deleted without a second confirmation (`main`, `release/*`).
    pub protected_branches: Vec<String>,
    /// The command that opens a folder in your editor (`zed`, `code`, `subl`), run with the
    /// folder after it.
    pub editor: String,
    /// The terminal app to open a folder in: an app name on macOS (`Terminal`, `iTerm`), a command
    /// on Linux (`x-terminal-emulator`, `gnome-terminal`), `wt` or `cmd` on Windows.
    pub terminal: String,
    /// Days the activity log and the undo journal are kept. 0: only today's.
    pub activity_days: u32,
    /// Each repository's own settings, by its path below the root.
    pub repos: BTreeMap<RepoKey, RepoSettings>,
}

/// The terminal each platform has out of the box.
pub const DEFAULT_TERMINAL: &str = if cfg!(target_os = "macos") {
    "Terminal"
} else if cfg!(windows) {
    "wt"
} else {
    "x-terminal-emulator"
};

/// One repository's settings. Each narrows the fleet's setting of the same name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct RepoSettings {
    /// Leave it out of the fleet view.
    pub hidden: bool,
    /// Turn off background fetching for this one. It can't turn it on when the fleet's is off.
    pub auto_fetch: bool,
    /// More protected branches, on top of the fleet's.
    pub protected_branches: Vec<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            root: PathBuf::new(),
            depth: 4,
            skip: [
                "node_modules",
                "target",
                "dist",
                "build",
                "vendor",
                "Pods",
                "DerivedData",
            ]
            .map(String::from)
            .to_vec(),
            hidden: Vec::new(),
            auto_fetch: false,
            fetch_every_minutes: 15,
            protected_branches: ["main", "master", "release/*"].map(String::from).to_vec(),
            editor: if cfg!(windows) { "code" } else { "zed" }.to_owned(),
            terminal: DEFAULT_TERMINAL.to_owned(),
            activity_days: 30,
            repos: BTreeMap::new(),
        }
    }
}

impl Default for RepoSettings {
    fn default() -> Self {
        RepoSettings {
            hidden: false,
            auto_fetch: true,
            protected_branches: Vec::new(),
        }
    }
}

impl Settings {
    fn repo(&self, key: &RepoKey) -> RepoSettings {
        self.repos.get(key).cloned().unwrap_or_default()
    }
}

/// A setting that exists on both levels.
#[derive(Debug, Clone, Copy)]
pub struct Inherited {
    /// Its name, the same at both levels.
    pub name: &'static str,
    /// How the two levels combine, in words (for docs and tooltips).
    pub combine: &'static str,
}

/// Every setting on both levels. `tests::every_shared_setting_is_declared` fails on one missing.
pub const INHERITED: &[Inherited] = &[
    Inherited {
        name: "hidden",
        combine: "hidden if the fleet's patterns match it, or the repository says so",
    },
    Inherited {
        name: "auto_fetch",
        combine: "on only if both the fleet's and the repository's are on",
    },
    Inherited {
        name: "protected_branches",
        combine: "protected if either level names it",
    },
];

/// Whether a repository is left out of the fleet view.
pub fn is_hidden(settings: &Settings, key: &RepoKey) -> bool {
    settings
        .hidden
        .iter()
        .any(|p| matches_pattern(p, key.as_str()))
        || settings.repo(key).hidden
}

/// Whether a repository is fetched in the background.
pub fn auto_fetch(settings: &Settings, key: &RepoKey) -> bool {
    settings.auto_fetch && settings.repo(key).auto_fetch
}

/// Whether a branch in a repository is protected.
pub fn is_protected(settings: &Settings, key: &RepoKey, branch: &BranchName) -> bool {
    let repo = settings.repo(key);
    settings
        .protected_branches
        .iter()
        .chain(&repo.protected_branches)
        .any(|p| matches_pattern(p, branch.as_str()))
}

/// `*` matches any run of characters (including `/`); everything else matches itself.
pub fn matches_pattern(pattern: &str, text: &str) -> bool {
    match pattern.split_once('*') {
        None => pattern == text,
        Some((head, rest)) => {
            let Some(after) = text.strip_prefix(head) else {
                return false;
            };
            (0..=after.len())
                .filter(|&i| after.is_char_boundary(i))
                .any(|i| matches_pattern(rest, &after[i..]))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys(value: serde_json::Value) -> Vec<String> {
        value.as_object().unwrap().keys().cloned().collect()
    }

    #[test]
    fn every_shared_setting_is_declared() {
        let fleet = keys(serde_json::to_value(Settings::default()).unwrap());
        let repo = keys(serde_json::to_value(RepoSettings::default()).unwrap());
        let mut shared: Vec<_> = fleet.into_iter().filter(|k| repo.contains(k)).collect();
        let mut declared: Vec<_> = INHERITED.iter().map(|i| i.name.to_owned()).collect();
        shared.sort();
        declared.sort();
        assert_eq!(
            shared, declared,
            "a setting on both levels must be declared in INHERITED, with one function for its value"
        );
    }

    #[test]
    fn the_fleet_governs_every_shared_setting() {
        let key = RepoKey::new("work/app");
        let branch = BranchName::new("main");
        for fleet_on in [false, true] {
            for repo_on in [false, true] {
                let mut s = Settings {
                    auto_fetch: fleet_on,
                    hidden: if fleet_on {
                        vec!["work/*".into()]
                    } else {
                        vec![]
                    },
                    protected_branches: if fleet_on {
                        vec!["main".into()]
                    } else {
                        vec![]
                    },
                    ..Settings::default()
                };
                s.repos.insert(
                    key.clone(),
                    RepoSettings {
                        hidden: repo_on,
                        auto_fetch: repo_on,
                        protected_branches: if repo_on { vec!["main".into()] } else { vec![] },
                    },
                );
                // Hiding and protecting: either level turns it on, and the repository can't turn off the fleet's.
                assert_eq!(is_hidden(&s, &key), fleet_on || repo_on);
                assert_eq!(is_protected(&s, &key, &branch), fleet_on || repo_on);
                // Fetching: the fleet's off is final; the repository can only turn its own off.
                assert_eq!(auto_fetch(&s, &key), fleet_on && repo_on);
            }
        }
    }

    #[test]
    fn patterns() {
        assert!(matches_pattern("main", "main"));
        assert!(!matches_pattern("main", "main2"));
        assert!(matches_pattern("release/*", "release/1.0"));
        assert!(matches_pattern("archive/*", "archive/old/thing"));
        assert!(matches_pattern("*-wip", "login-wip"));
        assert!(!matches_pattern("release/*", "releases/1.0"));
    }

    #[test]
    fn missing_fields_take_their_defaults() {
        let s: Settings = serde_json::from_str(r#"{"root": "/x"}"#).unwrap();
        assert_eq!(s.depth, 4);
        assert!(s.protected_branches.contains(&"main".to_owned()));
    }
}
