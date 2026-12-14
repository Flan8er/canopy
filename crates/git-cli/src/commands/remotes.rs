//! `git remote -v`: the repository's remotes and where they point.

use crate::output::{OutputError, Query};
use crate::types::RemoteName;

git_args! {
    /// `git remote -v`: every remote, with its fetch and push URLs.
    pub struct RemoteList: read ["remote", "-v"] {}
}

/// One remote.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Remote {
    pub name: RemoteName,
    /// Where it's fetched from: a URL, or a folder for a local clone.
    pub url: String,
}

impl Query for RemoteList {
    type Output = Vec<Remote>;

    /// Lines are `name<TAB>url (fetch)` and `name<TAB>url (push)`; one remote per name, with its
    /// fetch URL.
    fn parse(stdout: &str) -> Result<Vec<Remote>, OutputError> {
        let mut remotes: Vec<Remote> = Vec::new();
        for line in stdout.lines().filter(|l| !l.is_empty()) {
            let (name, rest) = line
                .split_once('\t')
                .ok_or_else(|| OutputError::new("remote -v", line))?;
            let url = rest
                .strip_suffix(" (fetch)")
                .or_else(|| rest.strip_suffix(" (push)"))
                .unwrap_or(rest);
            if !remotes.iter().any(|r| r.name.as_str() == name) {
                remotes.push(Remote {
                    name: RemoteName::new(name),
                    url: url.to_owned(),
                });
            }
        }
        Ok(remotes)
    }
}

/// The fields read for each remote-tracking branch and tag, NUL-separated, one per line.
const REF_FORMAT: &str = "--format=%(refname)%00%(objectname)%00%(*objectname)";

git_args! {
    /// `git for-each-ref refs/remotes`: every remote-tracking branch, as of the last fetch.
    pub struct RemoteBranchList: read ["for-each-ref", REF_FORMAT, "refs/remotes"] {}
}

/// A branch on a remote, as of the last fetch: `origin/feature`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteBranch {
    pub remote: RemoteName,
    /// Its name on the remote, e.g. `feature/login`.
    pub name: crate::types::BranchName,
    pub commit: crate::types::CommitId,
}

impl Query for RemoteBranchList {
    type Output = Vec<RemoteBranch>;

    fn parse(stdout: &str) -> Result<Vec<RemoteBranch>, OutputError> {
        let mut found = Vec::new();
        for line in stdout.lines().filter(|l| !l.is_empty()) {
            let fields: Vec<&str> = line.split('\0').collect();
            let refname = fields[0]
                .strip_prefix("refs/remotes/")
                .ok_or_else(|| OutputError::new("for-each-ref refs/remotes", line))?;
            let (remote, name) = refname
                .split_once('/')
                .ok_or_else(|| OutputError::new("for-each-ref refs/remotes", line))?;
            if name == "HEAD" {
                continue; // origin/HEAD: an alias for the remote's default branch
            }
            found.push(RemoteBranch {
                remote: RemoteName::new(remote),
                name: crate::types::BranchName::new(name),
                commit: crate::types::CommitId::new(*fields.get(1).unwrap_or(&"")),
            });
        }
        Ok(found)
    }
}

/// For tags, also the first line of an annotated tag's own message.
const TAG_FORMAT: &str =
    "--format=%(refname)%00%(objectname)%00%(*objectname)%00%(contents:subject)";

git_args! {
    /// `git for-each-ref refs/tags`: every tag.
    pub struct TagList: read ["for-each-ref", TAG_FORMAT, "refs/tags"] {}
}

/// A tag, and the commit it marks (through an annotated tag's object to its commit).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tag {
    pub name: crate::types::TagName,
    pub commit: crate::types::CommitId,
    /// An annotated tag's message (its first line). `None` for a lightweight tag.
    pub message: Option<String>,
}

impl Query for TagList {
    type Output = Vec<Tag>;

    fn parse(stdout: &str) -> Result<Vec<Tag>, OutputError> {
        let mut found = Vec::new();
        for line in stdout.lines().filter(|l| !l.is_empty()) {
            let fields: Vec<&str> = line.split('\0').collect();
            let name = fields[0]
                .strip_prefix("refs/tags/")
                .ok_or_else(|| OutputError::new("for-each-ref refs/tags", line))?;
            let peeled = fields.get(2).copied().unwrap_or("");
            found.push(Tag {
                name: crate::types::TagName::new(name),
                commit: crate::types::CommitId::new(if peeled.is_empty() {
                    *fields.get(1).unwrap_or(&"")
                } else {
                    peeled
                }),
                message: (!peeled.is_empty())
                    .then(|| fields.get(3).copied().unwrap_or("").to_owned()),
            });
        }
        Ok(found)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_one_remote_per_name() {
        let out = "origin\tgit@github.com:me/canopy.git (fetch)\norigin\tgit@github.com:me/canopy.git (push)\nlocal\t/tmp/repo (fetch)\nlocal\t/tmp/repo (push)\n";
        let remotes = RemoteList::parse(out).unwrap();
        assert_eq!(remotes.len(), 2);
        assert_eq!(remotes[0].url, "git@github.com:me/canopy.git");
        assert_eq!(remotes[1].name.as_str(), "local");
    }

    #[test]
    fn remote_branches_skip_head_and_tags_peel() {
        let a = "a".repeat(40);
        let b = "b".repeat(40);
        let out =
            format!("refs/remotes/origin/HEAD\0{a}\0\nrefs/remotes/origin/feature/x\0{a}\0\n");
        let found = RemoteBranchList::parse(&out).unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].name.as_str(), "feature/x");
        let tags = TagList::parse(&format!(
            "refs/tags/v1\0{a}\0{b}\0First\nrefs/tags/v2\0{a}\0\0\n"
        ))
        .unwrap();
        assert_eq!(
            (tags[0].commit.as_str(), tags[0].message.as_deref()),
            (b.as_str(), Some("First"))
        );
        assert_eq!(
            (tags[1].commit.as_str(), tags[1].message.as_deref()),
            (a.as_str(), None)
        );
    }
}
