//! `git for-each-ref refs/heads`: every local branch, its upstream, and how it stands against it.

use crate::output::{OutputError, Query};
use crate::types::{BranchName, CommitId, RefName, Timestamp};

/// The fields read for each branch, NUL-separated, one branch per line (a subject has no
/// newline). `BranchList::parse` reads them in this order.
const FORMAT: &str = "--format=%(refname)%00%(objectname)%00%(upstream)%00%(upstream:track,nobracket)%00%(committerdate:unix)%00%(HEAD)%00%(subject)";

git_args! {
    /// `git for-each-ref refs/heads`: every local branch.
    pub struct BranchList: read ["for-each-ref", FORMAT, "refs/heads"] {}
}

/// One local branch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BranchRef {
    pub name: BranchName,
    /// The commit it points at.
    pub commit: CommitId,
    pub upstream: Option<Upstream>,
    /// When its newest commit was made.
    pub committed: Timestamp,
    /// The first line of its newest commit's message.
    pub subject: String,
    /// Whether HEAD is on it.
    pub is_head: bool,
}

/// The branch a local branch tracks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Upstream {
    /// e.g. `refs/remotes/origin/main`.
    pub name: RefName,
    pub track: Track,
}

/// How a branch stands against its upstream, as git counts it from the last fetch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Track {
    Counts {
        ahead: u32,
        behind: u32,
    },
    /// The upstream no longer exists (deleted on the remote, then pruned).
    Gone,
}

impl Query for BranchList {
    type Output = Vec<BranchRef>;

    fn parse(stdout: &str) -> Result<Vec<BranchRef>, OutputError> {
        stdout
            .lines()
            .filter(|l| !l.is_empty())
            .map(parse_line)
            .collect()
    }
}

fn parse_line(line: &str) -> Result<BranchRef, OutputError> {
    let fields: Vec<&str> = line.splitn(7, '\0').collect();
    let [refname, commit, upstream, track, committed, head, subject] = fields[..] else {
        return Err(OutputError::new("branch", line));
    };
    let name = refname
        .strip_prefix("refs/heads/")
        .ok_or_else(|| OutputError::new("branch name", refname))?;
    Ok(BranchRef {
        name: BranchName::new(name),
        commit: CommitId::new(commit),
        upstream: (!upstream.is_empty())
            .then(|| {
                parse_track(track).map(|track| Upstream {
                    name: RefName::new(upstream),
                    track,
                })
            })
            .transpose()?,
        committed: committed
            .parse()
            .map_err(|_| OutputError::new("commit time", line))?,
        subject: subject.to_owned(),
        is_head: head == "*",
    })
}

/// `""`, `"ahead 2"`, `"behind 1"`, `"ahead 2, behind 1"` or `"gone"`.
fn parse_track(track: &str) -> Result<Track, OutputError> {
    if track == "gone" {
        return Ok(Track::Gone);
    }
    let (mut ahead, mut behind) = (0, 0);
    for part in track.split(", ").filter(|p| !p.is_empty()) {
        let (word, n) = part
            .split_once(' ')
            .ok_or_else(|| OutputError::new("upstream track", track))?;
        let n: u32 = n
            .parse()
            .map_err(|_| OutputError::new("upstream track", track))?;
        match word {
            "ahead" => ahead = n,
            "behind" => behind = n,
            _ => return Err(OutputError::new("upstream track", track)),
        }
    }
    Ok(Track::Counts { ahead, behind })
}

#[cfg(test)]
mod tests {
    use super::*;

    const OID: &str = "0123456789abcdef0123456789abcdef01234567";

    #[test]
    fn reads_branches_with_and_without_upstreams() {
        let out = format!(
            "refs/heads/main\0{OID}\0refs/remotes/origin/main\0ahead 2, behind 1\01700000000\0*\0Fix the thing\n\
             refs/heads/old\0{OID}\0refs/remotes/origin/old\0gone\01700000001\0 \0Old work\n\
             refs/heads/local\0{OID}\0\0\01700000002\0 \0Subject with \0 nothing odd\n"
        );
        let branches = BranchList::parse(&out).unwrap();
        assert_eq!(branches.len(), 3);
        assert_eq!(
            branches[0].upstream.as_ref().unwrap().track,
            Track::Counts {
                ahead: 2,
                behind: 1
            }
        );
        assert!(branches[0].is_head);
        assert_eq!(branches[1].upstream.as_ref().unwrap().track, Track::Gone);
        assert_eq!(branches[2].upstream, None);
        assert_eq!(branches[2].subject, "Subject with \0 nothing odd");
    }

    #[test]
    fn reads_every_form_of_track() {
        assert_eq!(
            parse_track("").unwrap(),
            Track::Counts {
                ahead: 0,
                behind: 0
            }
        );
        assert_eq!(
            parse_track("ahead 3").unwrap(),
            Track::Counts {
                ahead: 3,
                behind: 0
            }
        );
        assert_eq!(
            parse_track("behind 4").unwrap(),
            Track::Counts {
                ahead: 0,
                behind: 4
            }
        );
        assert!(parse_track("sideways 1").is_err());
    }
}
