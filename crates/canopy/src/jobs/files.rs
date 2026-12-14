//! Where the activity log and the undo journal are kept: Canopy's data folder
//! (`~/Library/Application Support/canopy` on macOS, `~/.local/share/canopy` on Linux). The log is
//! one file per UTC day, `activity/YYYY-MM-DD.jsonl`, so expiring it is deleting whole files; the
//! journal is one small file, `journal.json`.

use std::fs;
use std::io::Write;
use std::path::PathBuf;

use canopy_core::prelude::*;
use git_cli::prelude::Timestamp;

/// The most log entries read back at start: the newest.
const LOAD_AT_MOST: usize = 500;

const DAY: i64 = 86_400;

fn dir() -> Option<PathBuf> {
    Some(dirs::data_dir()?.join("canopy"))
}

fn activity_dir() -> Option<PathBuf> {
    Some(dir()?.join("activity"))
}

fn journal_path() -> Option<PathBuf> {
    Some(dir()?.join("journal.json"))
}

/// `YYYY-MM-DD` for a moment, in UTC (Howard Hinnant's days-to-civil).
pub fn day_name(at: Timestamp) -> String {
    let z = at.0.div_euclid(DAY) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}

/// The moment a `YYYY-MM-DD` day starts, in UTC.
fn day_start(name: &str) -> Option<Timestamp> {
    let mut parts = name.split('-').map(|p| p.parse::<i64>().ok());
    let (y, m, d) = (parts.next()??, parts.next()??, parts.next()??);
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = if m > 2 { m - 3 } else { m + 9 };
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    Some(Timestamp((era * 146_097 + doe - 719_468) * DAY))
}

/// Adds one entry to its day's file.
pub fn append(entry: &ActivityEntry) -> Result<(), String> {
    let dir = activity_dir().ok_or("no data folder")?;
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let line = serde_json::to_string(entry).map_err(|e| e.to_string())?;
    let mut file = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(dir.join(format!("{}.jsonl", day_name(entry.at))))
        .map_err(|e| e.to_string())?;
    writeln!(file, "{line}").map_err(|e| e.to_string())
}

/// Deletes the days older than `keep_days`, then reads back the newest entries, oldest first.
pub fn load(now: Timestamp, keep_days: u32) -> Vec<ActivityEntry> {
    let Some(dir) = activity_dir() else {
        return Vec::new();
    };
    let mut days: Vec<(String, PathBuf)> = fs::read_dir(&dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let name = e
                .file_name()
                .to_string_lossy()
                .strip_suffix(".jsonl")?
                .to_owned();
            day_start(&name)?;
            Some((name, e.path()))
        })
        .collect();
    days.sort();
    days.retain(|(name, path)| {
        let expired = day_start(name).is_some_and(|start| day_expired(start, now, keep_days));
        if expired {
            let _ = fs::remove_file(path);
        }
        !expired
    });
    let mut entries = Vec::new();
    for (_, path) in days.iter().rev() {
        let text = fs::read_to_string(path).unwrap_or_default();
        let mut day: Vec<ActivityEntry> = text
            .lines()
            .filter_map(|l| serde_json::from_str(l).ok())
            .collect();
        day.reverse();
        entries.extend(day);
        if entries.len() >= LOAD_AT_MOST {
            break;
        }
    }
    entries.truncate(LOAD_AT_MOST);
    entries.reverse();
    entries
}

/// Deletes every day of the log.
pub fn clear() -> Result<(), String> {
    match activity_dir() {
        Some(dir) if dir.exists() => fs::remove_dir_all(dir).map_err(|e| e.to_string()),
        _ => Ok(()),
    }
}

pub fn load_journal() -> Vec<JournalEntry> {
    journal_path()
        .and_then(|p| fs::read_to_string(p).ok())
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

pub fn save_journal(entries: &[JournalEntry]) -> Result<(), String> {
    let path = journal_path().ok_or("no data folder")?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let text = serde_json::to_string_pretty(entries).map_err(|e| e.to_string())?;
    let partial = path.with_extension("json.partial");
    fs::write(&partial, text).map_err(|e| e.to_string())?;
    fs::rename(partial, path).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn days_name_and_parse_back() {
        assert_eq!(day_name(Timestamp(0)), "1970-01-01");
        assert_eq!(day_name(Timestamp(1_765_584_000)), "2025-12-13");
        for days in [0i64, 59, 60, 365, 10_957, 20_435, 20_800] {
            let at = Timestamp(days * DAY + 3_600);
            assert_eq!(
                day_start(&day_name(at)),
                Some(Timestamp(days * DAY)),
                "day {days}"
            );
        }
    }
}
