//! The fleet's store: every repository and its reading. The shell around the reading machine
//! (RULES.md SM-5): it runs each `ReadingEffect` and turns scans, file events, timers and finished
//! reads into `ReadingEvent`s. Every decision is `Reading::on`'s.
//!
//! It also keeps the settings: saved when the Settings page changes them, re-read when the file is
//! edited by hand, and acted on (the root, scanning, background fetching). Fetches run as jobs
//! (`crate::jobs`); when any job ends, its repository is read again.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use canopy_core::prelude::*;
use git_cli::prelude::*;
use gpui::{Context, Entity, Task};

use super::scan::scan;
use super::watch::{Watch, watch};
use crate::clock;
use crate::jobs::{JobFinished, JobRequest, Jobs};
use crate::settings_file;

/// How long file events must stop before a changed repository is read again.
const QUIET: Duration = Duration::from_millis(400);
/// How often the store looks at file events and quiet repositories.
const TICK: Duration = Duration::from_millis(150);
/// At most this many background fetches at once.
const FETCHES_AT_ONCE: usize = 3;

pub struct Fleet {
    pub settings: Settings,
    /// The root for this run only (`--root`), instead of the saved one. Never saved.
    pub root_override: Option<PathBuf>,
    /// Why the settings file couldn't be used, if it couldn't (the last good settings stay).
    pub settings_error: Option<String>,
    pub repos: BTreeMap<RepoKey, RepoEntry>,
    pub scanning: bool,
    pub jobs: Entity<Jobs>,
    git: Git,
    watch: Option<Watch>,
    config_watch: Option<Watch>,
    _ticker: Option<Task<()>>,
}

pub struct RepoEntry {
    pub path: PathBuf,
    pub reading: Reading,
    /// Why the last fetch failed, until one works.
    pub fetch_error: Option<String>,
    /// When the last file event arrived, while waiting for quiet.
    changed_at: Option<Instant>,
    /// When Canopy last started a fetch here (by hand or in the background).
    fetched_at: Option<Instant>,
}

impl Fleet {
    pub fn new(
        settings: Settings,
        root_override: Option<PathBuf>,
        settings_error: Option<String>,
        jobs: Entity<Jobs>,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.subscribe(&jobs, |fleet, _, done: &JobFinished, cx| {
            fleet.job_finished(done, cx)
        })
        .detach();
        Fleet {
            settings,
            root_override,
            settings_error,
            repos: BTreeMap::new(),
            scanning: false,
            jobs,
            git: Git::new(),
            watch: None,
            config_watch: None,
            _ticker: None,
        }
    }

    /// The folder being looked at: `--root` for this run, or the saved one.
    pub fn root(&self) -> &Path {
        self.root_override.as_deref().unwrap_or(&self.settings.root)
    }

    /// Starts watching, scanning and ticking.
    pub fn boot(&mut self, cx: &mut Context<Self>) {
        self.watch = watch(self.root());
        self.config_watch = settings_file::path()
            .and_then(|p| p.parent().map(Path::to_path_buf))
            .and_then(|dir| {
                let _ = std::fs::create_dir_all(&dir);
                watch(&dir)
            });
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
        let root = self.root().to_path_buf();
        cx.spawn(async move |this, cx| {
            let found = cx
                .background_executor()
                .spawn(async move { scan(&settings, &root) })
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
                fetch_error: None,
                changed_at: None,
                fetched_at: None,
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

        let config_changed = self
            .config_watch
            .as_ref()
            .is_some_and(|w| w.changed.try_iter().count() > 0);
        if config_changed {
            self.reload_settings(cx);
        }
        self.fetch_in_background(cx);
    }

    /// Settings from the Settings page: used at once, and saved.
    pub fn change_settings(&mut self, new: Settings, cx: &mut Context<Self>) {
        if new == self.settings {
            return;
        }
        self.settings_error = settings_file::save(&new).err();
        self.use_settings(new, cx);
    }

    /// The settings file changed on disk (by hand, or by our own save): use it if it's valid and
    /// different; if it's invalid, say why and keep the last good settings.
    fn reload_settings(&mut self, cx: &mut Context<Self>) {
        match settings_file::load() {
            Ok(Some(loaded)) => {
                self.settings_error = None;
                self.use_settings(loaded, cx);
            }
            Ok(None) => {}
            Err(reason) => {
                self.settings_error = Some(reason);
                cx.notify();
            }
        }
    }

    fn use_settings(&mut self, new: Settings, cx: &mut Context<Self>) {
        if new == self.settings {
            return;
        }
        let rescan = new.root != self.settings.root
            || new.depth != self.settings.depth
            || new.skip != self.settings.skip;
        let rewatch = new.root != self.settings.root && self.root_override.is_none();
        self.settings = new;
        if rewatch {
            // A new root: start over.
            self.repos.clear();
            self.watch = watch(self.root());
        }
        if rescan {
            self.rescan(cx);
        }
        cx.notify();
    }

    /// A job ended: read its repository again. A clone or a new repository is looked for.
    fn job_finished(&mut self, done: &JobFinished, cx: &mut Context<Self>) {
        match &done.offer {
            Some(Offer::CloneRepo { .. } | Offer::InitRepo { .. }) => self.rescan(cx),
            Some(Offer::Fetch) => {
                if let Some(entry) = self.repos.get_mut(&done.repo) {
                    entry.fetch_error = done.result.as_ref().err().cloned();
                }
                self.refresh(&done.repo, cx);
            }
            _ => self.refresh(&done.repo, cx),
        }
    }

    /// Whether a fetch is running or waiting for this repository.
    pub fn fetching(&self, key: &RepoKey, cx: &gpui::App) -> bool {
        self.jobs
            .read(cx)
            .has(key, |r| r.offer == Some(Offer::Fetch))
    }

    /// Background fetching (`auto_fetch`): a repository with a remote is fetched once its last
    /// fetch is older than the interval, a few at a time.
    fn fetch_in_background(&mut self, cx: &mut Context<Self>) {
        if !self.settings.auto_fetch {
            return;
        }
        let every = Duration::from_secs(u64::from(self.settings.fetch_every_minutes.max(1)) * 60);
        let running = self.repos.keys().filter(|k| self.fetching(k, cx)).count();
        let now = clock::now();
        let due: Vec<RepoKey> = self
            .repos
            .iter()
            .filter(|(key, entry)| {
                let Some(facts) = entry.reading.snapshot().map(|s| &s.facts) else {
                    return false;
                };
                auto_fetch(&self.settings, key)
                    && !facts.remotes.is_empty()
                    && !self.fetching(key, cx)
                    && entry.fetched_at.is_none_or(|at| at.elapsed() >= every)
                    && facts
                        .last_fetch
                        .is_none_or(|at| at.seconds_until(now) >= every.as_secs() as i64)
            })
            .map(|(k, _)| k.clone())
            .take(FETCHES_AT_ONCE.saturating_sub(running))
            .collect();
        for key in due {
            self.fetch(&key, true, cx);
        }
    }

    pub fn refresh(&mut self, key: &RepoKey, cx: &mut Context<Self>) {
        self.send(key, ReadingEvent::Refresh, cx);
    }

    /// Fetches every remote of one repository (pruning gone branches), as a job; it's read again
    /// when the job ends. `background`: started by Canopy, not the user.
    pub fn fetch(&mut self, key: &RepoKey, background: bool, cx: &mut Context<Self>) {
        if self.fetching(key, cx) {
            return;
        }
        let Some(entry) = self.repos.get_mut(key) else {
            return;
        };
        entry.fetched_at = Some(Instant::now());
        let offer = Offer::Fetch;
        let request = JobRequest {
            repo: key.clone(),
            path: entry.path.clone(),
            title: format!("Fetch {key}"),
            done: "Fetched".into(),
            steps: offer.steps(""),
            offer: Some(offer),
            before: Before::default(),
            background,
        };
        self.jobs.update(cx, |jobs, cx| jobs.submit(request, cx));
        cx.notify();
    }

    /// The repositories hidden from the fleet view (by a pattern or their own switch), not gone.
    pub fn hidden(&self) -> impl Iterator<Item = (&RepoKey, &RepoEntry)> {
        self.repos
            .iter()
            .filter(|(k, e)| e.reading != Reading::Gone && is_hidden(&self.settings, k))
    }

    /// The repositories the fleet view shows: not hidden, not gone.
    pub fn visible(&self) -> impl Iterator<Item = (&RepoKey, &RepoEntry)> {
        self.repos
            .iter()
            .filter(|(k, e)| e.reading != Reading::Gone && !is_hidden(&self.settings, k))
    }
}
