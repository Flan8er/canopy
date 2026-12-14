//! Values git takes and prints: identifiers, names and times.

use std::fmt;

/// Text that doesn't parse as the value it was meant to be.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseValueError {
    pub kind: &'static str,
    pub input: String,
}

impl ParseValueError {
    pub fn new(kind: &'static str, input: impl Into<String>) -> Self {
        Self {
            kind,
            input: input.into(),
        }
    }
}

impl fmt::Display for ParseValueError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "not a valid {}: {:?}", self.kind, self.input)
    }
}

impl std::error::Error for ParseValueError {}

// ---------------------------------------------------------------------------------------------
// Names and identifiers

newtype! {
    /// A commit's full object ID: 40 hex digits (SHA-1) or 64 (SHA-256).
    CommitId: is_object_id;
    /// A branch name without `refs/heads/`, e.g. `main` or `feature/login`.
    BranchName: is_branch_name;
    /// A remote's name, e.g. `origin`.
    RemoteName: is_simple_name;
    /// A full ref name, e.g. `refs/heads/main` or `refs/remotes/origin/main`.
    RefName: is_ref_name;
    /// Any revision git accepts: a commit ID, a branch, `HEAD~2`, `origin/main`.
    Revision: is_revision;
    /// A path inside a repository, relative to its top folder, with `/` separators.
    FilePath: is_file_path;
    /// A tag name without `refs/tags/`, e.g. `v1.2.0`.
    TagName: is_branch_name;
}

impl From<TagName> for Revision {
    fn from(name: TagName) -> Self {
        Revision::new(name.as_str())
    }
}

impl CommitId {
    /// The first 7 digits, as git shows commits by default.
    pub fn short(&self) -> &str {
        &self.as_str()[..self.as_str().len().min(7)]
    }
}

impl From<CommitId> for Revision {
    fn from(id: CommitId) -> Self {
        Revision::new(id.as_str())
    }
}

impl From<BranchName> for Revision {
    fn from(name: BranchName) -> Self {
        Revision::new(name.as_str())
    }
}

fn is_object_id(s: &str) -> bool {
    (s.len() == 40 || s.len() == 64) && s.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Git's rules for a ref name (`git check-ref-format`), simplified: nothing git would refuse
/// passes, a few odd names git allows don't.
fn is_ref_name(s: &str) -> bool {
    !s.is_empty()
        && !s.starts_with('-')
        && !s.starts_with('/')
        && !s.ends_with('/')
        && !s.ends_with('.')
        && !s.ends_with(".lock")
        && !s.contains("..")
        && !s.contains("//")
        && !s.contains("@{")
        && s != "@"
        && !s
            .split('/')
            .any(|part| part.starts_with('.') || part.is_empty())
        && s.chars()
            .all(|c| !c.is_control() && !" ~^:?*[\\".contains(c))
}

fn is_branch_name(s: &str) -> bool {
    is_ref_name(s) && s != "HEAD" && !s.starts_with("refs/")
}

fn is_simple_name(s: &str) -> bool {
    is_ref_name(s) && !s.contains('/')
}

fn is_revision(s: &str) -> bool {
    !s.is_empty() && !s.starts_with('-') && !s.chars().any(char::is_control)
}

fn is_file_path(s: &str) -> bool {
    !s.is_empty() && !s.starts_with('/') && !s.contains('\0')
}

// ---------------------------------------------------------------------------------------------
// Time

/// A moment, as git records it: whole seconds since 1970-01-01 UTC.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(transparent)
)]
pub struct Timestamp(pub i64);

impl Timestamp {
    pub fn seconds(self) -> i64 {
        self.0
    }

    /// Seconds from `self` to `later` (negative if `later` is earlier).
    pub fn seconds_until(self, later: Timestamp) -> i64 {
        later.0 - self.0
    }
}

impl std::str::FromStr for Timestamp {
    type Err = ParseValueError;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        s.trim()
            .parse()
            .map(Timestamp)
            .map_err(|_| ParseValueError::new("Timestamp", s))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn branch_names_follow_git() {
        for ok in ["main", "feature/login", "fix-12", "release/2026.12", "a.b"] {
            assert!(ok.parse::<BranchName>().is_ok(), "{ok} should be accepted");
        }
        for bad in [
            "",
            "-x",
            "HEAD",
            "a..b",
            "a b",
            "a~1",
            "a^",
            "a:b",
            "a?",
            "a*",
            "a[",
            "a\\b",
            "x.lock",
            "x.",
            "/x",
            "x/",
            "a//b",
            ".hidden",
            "a/.b",
            "@",
            "a@{1}",
            "refs/heads/x",
        ] {
            assert!(
                bad.parse::<BranchName>().is_err(),
                "{bad:?} should be refused"
            );
        }
    }

    #[test]
    fn commit_ids_are_full_hex() {
        assert!(
            "0123456789abcdef0123456789abcdef01234567"
                .parse::<CommitId>()
                .is_ok()
        );
        assert!("0123456".parse::<CommitId>().is_err());
        assert_eq!(
            CommitId::new("0123456789abcdef0123456789abcdef01234567").short(),
            "0123456"
        );
    }
}
