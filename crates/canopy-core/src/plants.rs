//! Planted bugs (RULES.md SIM-9): realistic mistakes kept in the code, switched off. With the
//! `plants` feature, the simulation turns each on in turn and must catch it. Without the feature,
//! [`planted`] is `false` and the compiler removes every planted branch.

/// A realistic bug, each of a kind the rules exist to prevent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Plant {
    /// `Counts::of` forgets untracked files (OWN-3: a count that disagrees with git).
    UntrackedNotCounted,
    /// `branch_sync` swaps ahead and behind.
    AheadBehindSwapped,
    /// `operation` ignores a bisect in progress.
    BisectIgnored,
    /// A gone upstream reads as up to date.
    GoneLooksUpToDate,
    /// The Changes tab lists a file changed on both sides only as staged.
    BothSidesListedOnce,
    /// Pull (fast-forward only) is offered on a diverged branch, where it can't work.
    PullOfferedWhenDiverged,
    /// Undoing a hard reset moves the branch back but forgets to put the saved changes back.
    UndoSkipsSavedChanges,
    /// Force push is offered on a protected branch.
    ForcePushOnProtected,
    /// Discarding leaves untracked files behind (the stash skips them).
    DiscardLeavesUntracked,
    /// The job queue starts a repository's next job while one is still running there.
    QueueStartsTwo,
}

impl Plant {
    pub const ALL: [Plant; 10] = [
        Plant::UntrackedNotCounted,
        Plant::AheadBehindSwapped,
        Plant::BisectIgnored,
        Plant::GoneLooksUpToDate,
        Plant::BothSidesListedOnce,
        Plant::PullOfferedWhenDiverged,
        Plant::UndoSkipsSavedChanges,
        Plant::ForcePushOnProtected,
        Plant::DiscardLeavesUntracked,
        Plant::QueueStartsTwo,
    ];
}

#[cfg(feature = "plants")]
thread_local! {
    static ACTIVE: std::cell::Cell<Option<Plant>> = const { std::cell::Cell::new(None) };
}

/// Whether `plant` is switched on, on this thread.
#[cfg(feature = "plants")]
pub fn planted(plant: Plant) -> bool {
    ACTIVE.with(|a| a.get() == Some(plant))
}

#[cfg(not(feature = "plants"))]
#[inline(always)]
pub const fn planted(_: Plant) -> bool {
    false
}

/// Runs `f` with `plant` switched on, on this thread.
#[cfg(feature = "plants")]
pub fn with_plant<T>(plant: Plant, f: impl FnOnce() -> T) -> T {
    ACTIVE.with(|a| a.set(Some(plant)));
    let result = f();
    ACTIVE.with(|a| a.set(None));
    result
}
