//! File events below the root, as a queue of changed paths. The store drains it on its tick and
//! turns each into a `ReadingEvent::Changed` for the repository it's in.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};

use notify::{RecommendedWatcher, RecursiveMode, Watcher};

pub struct Watch {
    _watcher: RecommendedWatcher,
    pub changed: Receiver<PathBuf>,
}

/// Watches everything below `root`. `None` if the system refuses (the reading then only changes
/// on Refresh).
pub fn watch(root: &Path) -> Option<Watch> {
    let (send, changed) = channel();
    let mut watcher = notify::recommended_watcher(move |result: notify::Result<notify::Event>| {
        if let Ok(event) = result {
            for path in event.paths {
                let _ = send.send(path);
            }
        }
    })
    .map_err(|e| eprintln!("can't watch for changes: {e}"))
    .ok()?;
    watcher
        .watch(root, RecursiveMode::Recursive)
        .map_err(|e| eprintln!("can't watch {}: {e}", root.display()))
        .ok()?;
    Some(Watch {
        _watcher: watcher,
        changed,
    })
}
