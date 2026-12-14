//! `git diff`: changes as a patch, parsed into files, hunks and lines. Each file keeps its header
//! and each hunk its exact text, so one hunk can be staged or unstaged by applying just it
//! ([`FileDiff::patch_for`] and `ApplyPatch`).

use crate::output::{OutputError, Query};
use crate::types::FilePath;

git_args! {
    /// `git diff`: unstaged changes (the working tree against the index), or with `cached`, staged
    /// ones (the index against HEAD). Renames show as a deletion and an addition, so every hunk
    /// applies on its own.
    pub struct Diff: read ["diff", "--no-color", "--no-ext-diff", "--no-renames", "--patch"] {
        /// Staged changes instead of unstaged ones.
        pub cached: bool = "--cached",
        /// Lines of context around each change (git's default is 3).
        pub context: Option<u32> = "--unified",
        /// Only these paths.
        pub paths: Vec<FilePath> = pathspec,
    }
}

/// One file's changes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileDiff {
    pub path: FilePath,
    /// The patch header, exactly: from `diff --git` to the `+++` line.
    pub header: String,
    pub hunks: Vec<Hunk>,
    /// A binary file: git says only that it differs.
    pub binary: bool,
    /// A combined diff (`diff --cc`), which git shows for a file with merge conflicts: each line
    /// against both sides. Shown, but never applied: [`FileDiff::patch_for`] gives nothing.
    pub combined: bool,
}

/// One run of changes in a file, with its context.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hunk {
    pub old_start: u32,
    pub old_count: u32,
    pub new_start: u32,
    pub new_count: u32,
    /// What git prints after the second `@@`: often the enclosing function.
    pub section: String,
    pub lines: Vec<DiffLine>,
    /// The hunk exactly as git printed it, `@@` line included.
    pub raw: String,
}

/// One line of a hunk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiffLine {
    pub kind: LineKind,
    pub text: String,
    /// Its number in the old file (context and removed lines).
    pub old: Option<u32>,
    /// Its number in the new file (context and added lines).
    pub new: Option<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineKind {
    Context,
    Added,
    Removed,
    /// `\ No newline at end of file`, about the line before it.
    NoNewline,
}

impl FileDiff {
    /// A patch of just one hunk, ready for `git apply`. `None` for a combined diff, which git can't
    /// apply a piece of.
    pub fn patch_for(&self, hunk: usize) -> Option<String> {
        if self.combined {
            return None;
        }
        self.hunks
            .get(hunk)
            .map(|h| format!("{}{}", self.header, h.raw))
    }

    /// Lines added and removed, across every hunk.
    pub fn counts(&self) -> (u32, u32) {
        let lines = self.hunks.iter().flat_map(|h| &h.lines);
        let added = lines.clone().filter(|l| l.kind == LineKind::Added).count() as u32;
        let removed = lines.filter(|l| l.kind == LineKind::Removed).count() as u32;
        (added, removed)
    }
}

impl Query for Diff {
    type Output = Vec<FileDiff>;

    fn parse(stdout: &str) -> Result<Vec<FileDiff>, OutputError> {
        let mut files: Vec<FileDiff> = Vec::new();
        // Lines with their newline, so headers and hunks keep their exact text.
        for line in stdout.split_inclusive('\n') {
            let bare = line.trim_end_matches('\n');
            if bare.starts_with("diff --git ") {
                files.push(FileDiff {
                    path: path_from_diff_git(bare),
                    header: line.to_owned(),
                    hunks: Vec::new(),
                    binary: false,
                    combined: false,
                });
                continue;
            }
            if let Some(path) = bare
                .strip_prefix("diff --cc ")
                .or_else(|| bare.strip_prefix("diff --combined "))
            {
                files.push(FileDiff {
                    path: FilePath::new(unquote(path)),
                    header: line.to_owned(),
                    hunks: Vec::new(),
                    binary: false,
                    combined: true,
                });
                continue;
            }
            if bare.starts_with("* Unmerged path ") {
                continue; // `diff --cached` on a conflicted file: nothing staged to show
            }
            let file = files
                .last_mut()
                .ok_or_else(|| OutputError::new("diff", bare))?;
            if let Some(header) = bare.strip_prefix("@@@ ") {
                file.hunks.push(parse_combined_header(header)?);
                file.hunks.last_mut().unwrap().raw.push_str(line);
                continue;
            }
            if let Some(header) = bare.strip_prefix("@@ ") {
                file.hunks.push(parse_hunk_header(header)?);
                file.hunks.last_mut().unwrap().raw.push_str(line);
                continue;
            }
            match file.hunks.last_mut() {
                None => {
                    // Still in the header.
                    if let Some(path) = bare.strip_prefix("+++ b/") {
                        file.path = FilePath::new(unquote(path));
                    } else if let (Some(path), true) =
                        (bare.strip_prefix("--- a/"), !file.header.contains("\n+++ "))
                    {
                        file.path = FilePath::new(unquote(path)); // for a deleted file, the only name
                    }
                    if bare.starts_with("Binary files ") || bare == "GIT binary patch" {
                        file.binary = true;
                    }
                    file.header.push_str(line);
                }
                Some(hunk) if file.combined => {
                    // Two columns, one per side: added if either adds, removed if either removes.
                    hunk.raw.push_str(line);
                    let (marks, text) = bare.split_at(bare.len().min(2));
                    let kind = if bare.starts_with('\\') {
                        LineKind::NoNewline
                    } else if marks.contains('+') {
                        LineKind::Added
                    } else if marks.contains('-') {
                        LineKind::Removed
                    } else {
                        LineKind::Context
                    };
                    let (old, new) = next_numbers(hunk, kind);
                    hunk.lines.push(DiffLine {
                        kind,
                        text: if kind == LineKind::NoNewline {
                            bare.to_owned()
                        } else {
                            text.to_owned()
                        },
                        old,
                        new,
                    });
                }
                Some(hunk) => {
                    hunk.raw.push_str(line);
                    let (kind, text) = match bare.chars().next() {
                        Some('+') => (LineKind::Added, &bare[1..]),
                        Some('-') => (LineKind::Removed, &bare[1..]),
                        Some('\\') => (LineKind::NoNewline, bare),
                        Some(' ') => (LineKind::Context, &bare[1..]),
                        None => (LineKind::Context, ""), // an empty context line some tools strip
                        Some(_) => return Err(OutputError::new("diff line", bare)),
                    };
                    let (old, new) = next_numbers(hunk, kind);
                    hunk.lines.push(DiffLine {
                        kind,
                        text: text.to_owned(),
                        old,
                        new,
                    });
                }
            }
        }
        Ok(files)
    }
}

/// The numbers the next line of `kind` takes, counting from the hunk's start.
fn next_numbers(hunk: &Hunk, kind: LineKind) -> (Option<u32>, Option<u32>) {
    let old = hunk.old_start
        + hunk
            .lines
            .iter()
            .filter(|l| matches!(l.kind, LineKind::Context | LineKind::Removed))
            .count() as u32;
    let new = hunk.new_start
        + hunk
            .lines
            .iter()
            .filter(|l| matches!(l.kind, LineKind::Context | LineKind::Added))
            .count() as u32;
    match kind {
        LineKind::Context => (Some(old), Some(new)),
        LineKind::Removed => (Some(old), None),
        LineKind::Added => (None, Some(new)),
        LineKind::NoNewline => (None, None),
    }
}

/// `-a,b +c,d @@ section` (a count of 1 may be left out).
fn parse_hunk_header(header: &str) -> Result<Hunk, OutputError> {
    let bad = || OutputError::new("hunk header", header);
    let (ranges, section) = header.split_once(" @@").ok_or_else(bad)?;
    let (old, new) = ranges.split_once(' ').ok_or_else(bad)?;
    let range = |r: &str| -> Option<(u32, u32)> {
        let (start, count) = r.split_once(',').unwrap_or((r, "1"));
        Some((start.parse().ok()?, count.parse().ok()?))
    };
    let (old_start, old_count) = old.strip_prefix('-').and_then(range).ok_or_else(bad)?;
    let (new_start, new_count) = new.strip_prefix('+').and_then(range).ok_or_else(bad)?;
    Ok(Hunk {
        old_start,
        old_count,
        new_start,
        new_count,
        section: section.trim().to_owned(),
        lines: Vec::new(),
        raw: String::new(),
    })
}

/// `-a,b -c,d +e,f @@@ section`: a combined hunk. The first side's range stands for "old".
fn parse_combined_header(header: &str) -> Result<Hunk, OutputError> {
    let bad = || OutputError::new("combined hunk header", header);
    let (ranges, section) = header.split_once(" @@@").ok_or_else(bad)?;
    let parts: Vec<&str> = ranges.split(' ').collect();
    let (first, last) = (
        parts.first().ok_or_else(bad)?,
        parts.last().ok_or_else(bad)?,
    );
    let mut hunk = parse_hunk_header(&format!("{first} {last} @@{section}"))?;
    hunk.raw.clear();
    Ok(hunk)
}

/// The path from `diff --git a/x b/x`, used until a `---`/`+++` line gives it exactly.
fn path_from_diff_git(line: &str) -> FilePath {
    let rest = line.trim_start_matches("diff --git ");
    let b = rest.rfind(" b/").map_or(rest, |i| &rest[i + 3..]);
    FilePath::new(unquote(b))
}

/// Git's C-style quoting, for names with unusual characters: `"a\"b"` → `a"b`. Trailing tabs, which
/// some versions add after names with spaces, are dropped.
fn unquote(path: &str) -> String {
    let path = path.trim_end_matches('\t');
    let Some(inner) = path.strip_prefix('"').and_then(|p| p.strip_suffix('"')) else {
        return path.to_owned();
    };
    let mut out = String::new();
    let mut chars = inner.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some(other) => out.push(other),
                None => {}
            }
        } else {
            out.push(c);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const TWO_HUNKS: &str = "diff --git a/a.txt b/a.txt
index 1111111..2222222 100644
--- a/a.txt
+++ b/a.txt
@@ -1,3 +1,3 @@ fn main
 one
-two
+TWO
 three
@@ -10,2 +10,3 @@
 ten
+ten and a half
 eleven
\\ No newline at end of file
";

    #[test]
    fn reads_files_hunks_and_line_numbers() {
        let files = Diff::parse(TWO_HUNKS).unwrap();
        assert_eq!(files.len(), 1);
        let f = &files[0];
        assert_eq!(f.path, FilePath::new("a.txt"));
        assert_eq!(f.hunks.len(), 2);
        assert_eq!(f.hunks[0].section, "fn main");
        assert_eq!(
            f.hunks[0].lines[1],
            DiffLine {
                kind: LineKind::Removed,
                text: "two".into(),
                old: Some(2),
                new: None
            }
        );
        assert_eq!(
            f.hunks[0].lines[2],
            DiffLine {
                kind: LineKind::Added,
                text: "TWO".into(),
                old: None,
                new: Some(2)
            }
        );
        assert_eq!(f.hunks[1].lines[1].new, Some(11));
        assert_eq!(f.hunks[1].lines[3].kind, LineKind::NoNewline);
        assert_eq!(f.counts(), (2, 1));
    }

    #[test]
    fn a_hunk_patch_is_the_header_and_that_hunk_exactly() {
        let f = &Diff::parse(TWO_HUNKS).unwrap()[0];
        let patch = f.patch_for(1).unwrap();
        assert!(patch.starts_with("diff --git a/a.txt b/a.txt\nindex"));
        assert!(patch.contains("+++ b/a.txt\n@@ -10,2 +10,3 @@\n"));
        assert!(!patch.contains("TWO"));
        assert!(patch.ends_with("\\ No newline at end of file\n"));
        assert_eq!(f.patch_for(2), None);
    }

    #[test]
    fn reads_new_deleted_and_binary_files() {
        let out = "diff --git a/new.txt b/new.txt\nnew file mode 100644\nindex 0000000..1111111\n--- /dev/null\n+++ b/new.txt\n@@ -0,0 +1 @@\n+hello\n\
                   diff --git a/gone.txt b/gone.txt\ndeleted file mode 100644\nindex 1111111..0000000\n--- a/gone.txt\n+++ /dev/null\n@@ -1 +0,0 @@\n-bye\n\
                   diff --git a/img.png b/img.png\nindex 1111111..2222222 100644\nBinary files a/img.png and b/img.png differ\n";
        let files = Diff::parse(out).unwrap();
        assert_eq!(
            files.iter().map(|f| f.path.as_str()).collect::<Vec<_>>(),
            ["new.txt", "gone.txt", "img.png"]
        );
        assert_eq!(
            (files[0].hunks[0].new_start, files[0].hunks[0].new_count),
            (1, 1)
        );
        assert!(files[2].binary && files[2].hunks.is_empty());
    }

    #[test]
    fn reads_a_combined_diff_and_refuses_to_patch_it() {
        let out = "diff --cc a.txt\nindex 1111111,2222222..0000000\n--- a/a.txt\n+++ b/a.txt\n@@@ -1,1 -1,1 +1,5 @@@\n++<<<<<<< HEAD\n +main\n++=======\n+ side\n++>>>>>>> side\n";
        let files = Diff::parse(out).unwrap();
        assert!(files[0].combined);
        assert_eq!(files[0].path, FilePath::new("a.txt"));
        assert_eq!(files[0].hunks[0].lines.len(), 5);
        assert!(
            files[0].hunks[0]
                .lines
                .iter()
                .all(|l| l.kind == LineKind::Added)
        );
        assert_eq!(files[0].patch_for(0), None);
    }

    #[test]
    fn skips_unmerged_path_notes() {
        assert!(Diff::parse("* Unmerged path a.txt\n").unwrap().is_empty());
    }

    #[test]
    fn unquotes_unusual_names() {
        assert_eq!(unquote("\"a\\\"b\""), "a\"b");
        assert_eq!(unquote("d e.txt\t"), "d e.txt");
    }
}
