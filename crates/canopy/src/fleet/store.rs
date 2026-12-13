//! The fleet's store: every repository and its reading. The shell around the reading machine
//! (RULES.md SM-5): it runs each `ReadingEffect` and turns scans, file events, timers and finished
//! reads into `ReadingEvent`s. Every decision is `Reading::on`'s.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use canopy_core::prelude::*;
use git_cli::prelude::*;
use gpui::{Context, Task};

use super::scan::scan;
use super::watch::{Watch, watch};
use crate::clock;

/// How long file events must stop before a changed repository is read again.
const QUIET: Duration = Duration::from_millis(400);
/// How often the store looks at file events and quiet repositories.
const TICK: Duration = Duration::from_millis(150);

pub struct Fleet {
    pub settings: Settings,
    pub repos: BTreeMap<RepoKey, RepoEntry>,
    pub scanning: bool,
    git: Git,
    watch: Option<Watch>,
    _ticker: Option<Task<()>>,
}

pub struct RepoEntry {
    pub path: PathBuf,
    pub reading: Reading,
    pub fetch: FetchState,
    /// When the last file event arrived, while waiting for quiet.
    changed_at: Option<Instant>,
}

/// A fetch Canopy is running for a repository.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum FetchState {
    #[default]
    Idle,
    Running,
    Failed(String),
}

impl Fleet {
    pub fn new(settings: Settings) -> Self {
        Fleet {
            settings,
            repos: BTreeMap::new(),
            scanning: false,
            git: Git::new(),
            watch: None,
            _ticker: None,
        }
    }

    /// Starts watching, scanning and ticking.
    pub fn boot(&mut self, cx: &mut Context<Self>) {
        self.watch = watch(&self.settings.root);
        self.rescan(cx);
        self._ticker = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(TICK).await;
                if this.update(cx, |fleet, cx| fleet.tick(cx)).is_err() {
                    break;
                }
            }
        }));
    }

    /// Walks the root again: new repositories are read, vanished ones are marked gone.
    pub fn rescan(&mut self, cx: &mut Context<Self>) {
        if self.scanning {
            return;
        }
        self.scanning = true;
        cx.notify();
        let settings = self.settings.clone();
        cx.spawn(async move |this, cx| {
            let found = cx
                .background_executor()
                .spawn(async move { scan(&settings, &settings.root) })
                .await;
            this.update(cx, |fleet, cx| fleet.apply_scan(found, cx))
                .ok();
        })
        .detach();
    }

    fn apply_scan(&mut self, found: Vec<(RepoKey, PathBuf)>, cx: &mut Context<Self>) {
        self.scanning = false;
        let vanished: Vec<RepoKey> = self
            .repos
            .keys()
            .filter(|k| !found.iter().any(|(f, _)| f == *k))
            .cloned()
            .collect();
        for key in vanished {
            self.send(&key, ReadingEvent::Vanished, cx);
        }
        for (key, path) in found {
            self.repos.entry(key.clone()).or_insert_with(|| RepoEntry {
                path,
                reading: Reading::Unread,
                fetch: FetchState::Idle,
                changed_at: None,
            });
            self.send(&key, ReadingEvent::Found, cx);
        }
        cx.notify();
    }

    /// Moves one repository's reading, and runs what the move asks for.
    pub fn send(&mut self, key: &RepoKey, event: ReadingEvent, cx: &mut Context<Self>) {
        let Some(entry) = self.repos.get_mut(key) else {
            return;
        };
        let (next, effect) = std::mem::take(&mut entry.reading).on(event);
        entry.reading = next;
        match effect {
            Some(ReadingEffect::Read) => self.read(key.clone(), cx),
            Some(ReadingEffect::AwaitQuiet) | None => {}
        }
        cx.notify();
    }

    fn read(&mut self, key: RepoKey, cx: &mut Context<Self>) {
        let Some(path) = self.repos.get(&key).map(|e| e.path.clone()) else {
            return;
        };
        let git = self.git.clone();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    read_repo(&git, &path)
                        .map(|facts| {
                            std::sync::Arc::new(Snapshot {
                                facts,
                                read_at: clock::now(),
                            })
                        })
                        .map_err(|e| e.reason())
                })
                .await;
            this.update(cx, |fleet, cx| {
                fleet.send(&key, ReadingEvent::Arrived(result), cx)
            })
            .ok();
        })
        .detach();
    }

    /// Turns file events into `Changed`, and quiet repositories into `Quiet`.
    fn tick(&mut self, cx: &mut Context<Self>) {
        let mut changed: Vec<RepoKey> = Vec::new();
        if let Some(watch) = &self.watch {
            while let Ok(path) = watch.changed.try_recv() {
                if path.components().any(|c| {
                    self.settings
                        .skip
                        .iter()
                        .any(|s| c.as_os_str() == s.as_str())
                }) {
                    continue; // build output and dependencies: never what git shows
                }
                let owner = self
                    .repos
                    .iter()
                    .filter(|(_, e)| path.starts_with(&e.path))
                    .max_by_key(|(_, e)| e.path.as_os_str().len())
                    .map(|(k, _)| k.clone());
                changed.extend(owner);
            }
        }
        changed.dedup();
        let now = Instant::now();
        for key in changed {
            if let Some(entry) = self.repos.get_mut(&key) {
                entry.changed_at = Some(now);
            }
            self.send(&key, ReadingEvent::Changed, cx);
        }
        let quiet: Vec<RepoKey> = self
            .repos
            .iter()
            .filter(|(_, e)| {
                e.changed_at
                    .is_some_and(|at| now.duration_since(at) >= QUIET)
            })
            .map(|(k, _)| k.clone())
            .collect();
        for key in quiet {
            if let Some(entry) = self.repos.get_mut(&key) {
                entry.changed_at = None;
            }
            self.send(&key, ReadingEvent::Quiet, cx);
        }
    }

    pub fn refresh(&mut self, key: &RepoKey, cx: &mut Context<Self>) {
        self.send(key, ReadingEvent::Refresh, cx);
    }

    /// Fetches every remote of one repository (pruning gone branches), then reads it again.
    pub fn fetch(&mut self, key: &RepoKey, cx: &mut Context<Self>) {
        let Some(entry) = self.repos.get_mut(key) else {
            return;
        };
        if entry.fetch == FetchState::Running {
            return;
        }
        entry.fetch = FetchState::Running;
        let path = entry.path.clone();
        let git = self.git.clone();
        let key = key.clone();
        cx.notify();
        cx.spawn(async move |this, cx| {
            let fetch: Command = Fetch {
                all: true,
                prune: true,
                remote: None,
            }
            .into();
            let result = cx
                .background_executor()
                .spawn(async move { git.run(&path, &fetch) })
                .await;
            this.update(cx, |fleet, cx| {
                if let Some(entry) = fleet.repos.get_mut(&key) {
                    entry.fetch = match result {
                        Ok(_) => FetchState::Idle,
                        Err(e) => FetchState::Failed(e.reason()),
                    };
                }
                fleet.refresh(&key, cx);
            })
            .ok();
        })
        .detach();
    }

    /// The repositories the fleet view shows: not hidden, not gone.
    pub fn visible(&self) -> impl Iterator<Item = (&RepoKey, &RepoEntry)> {
        self.repos
            .iter()
            .filter(|(k, e)| e.reading != Reading::Gone && !is_hidden(&self.settings, k))
    }
}
