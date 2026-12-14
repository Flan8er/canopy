//! Staging and committing: `git add`, `git restore --staged`, `git rm --cached`, `git apply` and
//! `git commit`.

use crate::types::FilePath;

git_args! {
    /// `git add`: stage these paths (a deleted path stages its deletion), or with `all`, everything.
    pub struct Stage: write ["add"] {
        pub all: bool = "--all",
        pub paths: Vec<FilePath> = pathspec,
    }
}

git_args! {
    /// `git restore --staged`: unstage these paths, keeping the working tree as it is. Needs a
    /// first commit; before one, use `UnstageNew`.
    pub struct Unstage: write ["restore", "--staged"] {
        pub paths: Vec<FilePath> = pathspec,
    }
}

git_args! {
    /// `git rm --cached`: unstage paths in a repository with no commits yet (nothing to restore from).
    pub struct UnstageNew: write ["rm", "--cached", "-r", "-q"] {
        pub paths: Vec<FilePath> = pathspec,
    }
}

git_args! {
    /// `git apply`: apply a patch given on stdin. With `cached`, to the index only (staging part of
    /// a file); with `reverse`, backwards (unstaging part of one).
    pub struct ApplyPatch: write ["apply", "--whitespace=nowarn"] {
        pub cached: bool = "--cached",
        pub reverse: bool = "--reverse",
    }
}

git_args! {
    /// `git commit`: commit what's staged, with the message given on stdin. Hooks run as usual.
    pub struct Commit: write ["commit", "--file=-"] {}
}
