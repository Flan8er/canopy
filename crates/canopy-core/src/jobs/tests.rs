use git_cli::prelude::Timestamp;

use super::*;

/// Every row of the job table in docs/model.md, with a three-step job.
#[test]
fn every_row_of_the_job_table() {
    use JobEffect::*;
    use JobEvent::*;
    use JobState::*;
    let failed = || Failed {
        step: 1,
        reason: "no".into(),
    };
    let rows: Vec<(JobState, JobEvent, JobState, Option<JobEffect>)> = vec![
        (Queued, Start, Running { step: 0 }, Some(RunStep(0))),
        (Queued, Cancel, Cancelled, Some(Finished)),
        (Queued, StepSucceeded, Queued, None),
        (Queued, StepFailed("x".into()), Queued, None),
        (Queued, StepStopped, Queued, None),
        (
            Running { step: 0 },
            StepSucceeded,
            Running { step: 1 },
            Some(RunStep(1)),
        ),
        (
            Running { step: 2 },
            StepSucceeded,
            Succeeded,
            Some(Finished),
        ),
        (
            Running { step: 1 },
            StepFailed("no".into()),
            failed(),
            Some(Finished),
        ),
        (
            Running { step: 1 },
            Cancel,
            Stopping { step: 1 },
            Some(StopProcess),
        ),
        (Running { step: 1 }, StepStopped, Cancelled, Some(Finished)),
        (Running { step: 1 }, Start, Running { step: 1 }, None),
        (Stopping { step: 1 }, StepStopped, Cancelled, Some(Finished)),
        (
            Stopping { step: 1 },
            StepSucceeded,
            Cancelled,
            Some(Finished),
        ),
        (
            Stopping { step: 1 },
            StepFailed("no".into()),
            failed(),
            Some(Finished),
        ),
        (Stopping { step: 1 }, Cancel, Stopping { step: 1 }, None),
        (Stopping { step: 1 }, Start, Stopping { step: 1 }, None),
        (Succeeded, Cancel, Succeeded, None),
        (Cancelled, Start, Cancelled, None),
        (failed(), StepSucceeded, failed(), None),
    ];
    for (from, event, to, effect) in rows {
        assert_eq!(
            from.clone().on(event.clone(), 3),
            (to, effect),
            "{from:?} on {event:?}"
        );
    }
    assert_eq!(
        Queued.on(Start, 0),
        (Succeeded, Some(Finished)),
        "a job with no steps"
    );
}

struct J(RepoKey, JobState);
impl Queued for J {
    fn repo(&self) -> &RepoKey {
        &self.0
    }
    fn state(&self) -> &JobState {
        &self.1
    }
}

#[test]
fn one_job_at_a_time_per_repository() {
    let (a, b) = (RepoKey::new("a"), RepoKey::new("b"));
    let jobs = [
        J(a.clone(), JobState::Running { step: 0 }),
        J(a.clone(), JobState::Queued),
        J(b.clone(), JobState::Succeeded),
        J(b.clone(), JobState::Queued),
        J(b.clone(), JobState::Queued),
    ];
    assert!(next_to_start(&jobs, &a).is_none(), "a is busy");
    let next = next_to_start(&jobs, &b).unwrap();
    assert!(std::ptr::eq(next, &jobs[3]), "the oldest queued job of b");
}

#[test]
fn output_keeps_its_start_and_end() {
    let text = format!("{}{}{}", "a".repeat(100), "é".repeat(100), "z".repeat(100));
    let kept = cap_output(&text, 60);
    assert!(kept.starts_with(&"a".repeat(30)) && kept.ends_with(&"z".repeat(30)));
    assert!(kept.contains("bytes not kept"));
    assert_eq!(cap_output("short", 60), "short");
}

#[test]
fn days_expire_after_the_setting() {
    const DAY: i64 = 86_400;
    let day = Timestamp(10 * DAY);
    assert!(
        !day_expired(day, Timestamp(10 * DAY + 5), 0),
        "today is kept"
    );
    assert!(day_expired(day, Timestamp(11 * DAY), 0));
    assert!(!day_expired(day, Timestamp(40 * DAY), 30));
    assert!(day_expired(day, Timestamp(41 * DAY), 30));
}

#[test]
fn the_journal_keeps_recent_entries_per_repository() {
    use crate::offers::Restore;
    use git_cli::prelude::{CommitId, RemoteName};
    let entry = |repo: &str, at: i64| JournalEntry {
        id: format!("{repo}{at}"),
        repo: RepoKey::new(repo),
        at: Timestamp(at),
        done: String::new(),
        restore: Restore::AddRemote {
            name: RemoteName::new("o"),
            url: "u".into(),
        },
        head_after: Some(CommitId::new("a".repeat(40))),
    };
    let mut entries: Vec<JournalEntry> = (0..25).map(|i| entry("a", 1000 + i)).collect();
    entries.push(entry("b", 0));
    let keep = keep_in_journal(&entries, Timestamp(2000), 30);
    assert_eq!(keep[..5], [false; 5], "only the newest 20 of a");
    assert!(keep[5..25].iter().all(|k| *k));
    assert!(keep[25]);
    let keep = keep_in_journal(&entries, Timestamp(40 * 86_400), 30);
    assert!(keep.iter().all(|k| !k), "all older than 30 days");
}
