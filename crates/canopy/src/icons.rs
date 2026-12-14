//! Phosphor icons (MIT, `assets/icons/LICENSE`), compiled into the app. Each icon is a variant;
//! a missing file fails the build, and only the icons named here are shipped.

use std::borrow::Cow;

use gpui::prelude::*;
use gpui::{AssetSource, Result, SharedString, Svg, px, svg};

macro_rules! icons {
    ($( $variant:ident = $file:literal ),* $(,)?) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum Icon { $($variant),* }

        impl Icon {
            pub const ALL: &'static [Icon] = &[$(Icon::$variant),*];

            /// Its asset path, e.g. `icons/git-branch.svg`.
            pub fn path(self) -> &'static str {
                match self { $(Icon::$variant => concat!("icons/", $file, ".svg")),* }
            }

            fn bytes(self) -> &'static [u8] {
                match self { $(Icon::$variant => include_bytes!(concat!("../assets/icons/", $file, ".svg"))),* }
            }
        }
    };
}

icons! {
    Back = "arrow-left",
    Behind = "arrow-down",
    Branch = "git-branch",
    CaretDown = "caret-down",
    CaretRight = "caret-right",
    Check = "check",
    Clean = "check-circle",
    Close = "x",
    Commit = "git-commit",
    Diff = "git-diff",
    Diverged = "arrows-down-up",
    Fetch = "cloud-arrow-down",
    File = "file",
    FileAdded = "file-plus",
    FileDeleted = "file-minus",
    FileModified = "pencil-simple",
    FileRenamed = "arrows-left-right",
    FileUntracked = "file-dashed",
    Filter = "funnel",
    Folder = "folder",
    Settings = "gear-six",
    FolderOpen = "folder-open",
    Grid = "squares-four",
    HalfDone = "x-circle",
    History = "clock-counter-clockwise",
    Local = "hard-drives",
    Merge = "git-merge",
    Minus = "minus",
    NoRemote = "cloud-slash",
    Plus = "plus",
    PullRequest = "git-pull-request",
    Reading = "circle-dashed",
    Refresh = "arrow-clockwise",
    Search = "magnifying-glass",
    Stash = "stack",
    Terminal = "terminal-window",
    Time = "clock",
    Unpushed = "arrow-up",
    UpstreamGone = "link-break",
    Warning = "warning",
    Worktrees = "tree-structure",
    Hidden = "eye-slash",
    Shown = "eye",
    Trash = "trash",
    Tag = "tag",
    Editor = "code",
    Clone = "download-simple",
    Undo = "arrow-counter-clockwise",
    Clear = "broom",
    Copy = "copy",
    Activity = "list-bullets",
    NewRepo = "folder-plus",
    Remote = "link",
    GitHub = "github-logo",
    CaretUp = "caret-up",
    Cancel = "stop-circle",
}

/// The app's assets: the icons. (The fonts are loaded separately, in `theme`.)
pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        Ok(Icon::ALL
            .iter()
            .find(|i| i.path() == path)
            .map(|i| Cow::Borrowed(i.bytes())))
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        Ok(Icon::ALL
            .iter()
            .map(|i| i.path())
            .filter(|p| p.starts_with(path))
            .map(SharedString::from)
            .collect())
    }
}

/// An icon at text size. Its colour follows `text_color`.
pub fn icon(icon: Icon) -> Svg {
    svg().path(icon.path()).size(px(16.)).flex_shrink_0()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An icon doesn't take its parent's text colour (GPUI draws it with its own), so one left
    /// without `.text_color(…)` is invisible. Every `icon(…)` in the app sets one in the same
    /// expression (within the next couple of lines).
    #[test]
    fn every_icon_is_given_a_colour() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut offenders = Vec::new();
        for entry in std::fs::read_dir(&dir)
            .unwrap()
            .chain(std::fs::read_dir(dir.join("fleet")).unwrap())
        {
            let path = entry.unwrap().path();
            if path.extension().is_none_or(|e| e != "rs") || path.ends_with("icons.rs") {
                continue;
            }
            let text = std::fs::read_to_string(&path).unwrap();
            let lines: Vec<&str> = text.lines().collect();
            for (i, line) in lines.iter().enumerate() {
                if line.contains("icon(Icon::")
                    || line.contains("icon(present::")
                    || line.contains("icon(icon_kind)")
                    || line.contains("icon(change_icon)")
                {
                    // The whole method chain: this line and every following line that
                    // continues it (`.size(…)`, `.text_color(…)`), however rustfmt breaks it.
                    let chain = lines[i + 1..]
                        .iter()
                        .take_while(|l| l.trim_start().starts_with('.'));
                    let window = std::iter::once(*line)
                        .chain(chain.copied())
                        .collect::<Vec<_>>()
                        .join(" ");
                    if !window.contains("text_color") {
                        offenders.push(format!(
                            "{}:{}: {}",
                            path.file_name().unwrap().to_string_lossy(),
                            i + 1,
                            line.trim()
                        ));
                    }
                }
            }
        }
        assert!(
            offenders.is_empty(),
            "icons without a colour (invisible):\n{}",
            offenders.join("\n")
        );
    }

    #[test]
    fn every_icon_loads_and_is_an_svg() {
        for icon in Icon::ALL {
            let bytes = Assets.load(icon.path()).unwrap().unwrap();
            assert!(bytes.starts_with(b"<svg"), "{icon:?}");
        }
    }
}
