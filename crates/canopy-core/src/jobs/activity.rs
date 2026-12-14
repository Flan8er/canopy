//! The activity log: one entry per git command a job ran, kept on disk for a set number of days
//! (`Settings::activity_days`) and cleared by hand. Only what's needed to keep it small is decided
//! here: how much output an entry keeps, and when a day's entries expire.

use git_cli::prelude::Timestamp;
use serde::{Deserialize, Serialize};

use super::JobId;
use crate::fleet::RepoKey;

/// The most of a command's output an entry keeps: the start and the end, with the middle cut.
pub const OUTPUT_LIMIT: usize = 16 * 1024;

/// How a command ended (its exit).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Exit {
    Succeeded,
    Failed(String),
    Cancelled,
}

/// One command Canopy ran.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActivityEntry {
    pub at: Timestamp,
    pub repo: RepoKey,
    pub job: JobId,
    /// What the job was for, in words: "Push main".
    pub title: String,
    /// The command as it could be typed: `git push origin main`.
    pub command: String,
    pub exit: Exit,
    /// What it printed (stdout, then stderr), cut to `OUTPUT_LIMIT`.
    pub output: String,
    pub millis: u64,
}

/// Keeps the start and the end of `text` within `limit` bytes, with a note where the middle was cut.
pub fn cap_output(text: &str, limit: usize) -> String {
    if text.len() <= limit {
        return text.to_owned();
    }
    let half = limit / 2;
    let mut start = half;
    while !text.is_char_boundary(start) {
        start -= 1;
    }
    let mut end = text.len() - half;
    while !text.is_char_boundary(end) {
        end += 1;
    }
    let cut = text.len() - start - (text.len() - end);
    format!(
        "{}\n… {cut} bytes not kept …\n{}",
        &text[..start],
        &text[end..]
    )
}

/// Whether a day's log (the UTC day that starts at `day_start`) is older than `keep_days` days at
/// `now`. With `keep_days` 0, nothing is kept past the day it was written.
pub fn day_expired(day_start: Timestamp, now: Timestamp, keep_days: u32) -> bool {
    const DAY: i64 = 24 * 60 * 60;
    let day_end = day_start.0 + DAY;
    now.0 - day_end >= i64::from(keep_days) * DAY
}
