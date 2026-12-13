//! Where Canopy's settings are kept: `config.json` in the system's settings folder
//! (`~/Library/Application Support/canopy` on macOS, `~/.config/canopy` on Linux).

use std::path::PathBuf;

use canopy_core::prelude::Settings;

fn path() -> Option<PathBuf> {
    Some(dirs::config_dir()?.join("canopy").join("config.json"))
}

/// The saved settings, or the defaults (with `~/Developer` as the root) when there are none.
/// An unreadable file is reported and the defaults are used; it isn't overwritten.
pub fn load() -> Settings {
    let defaults = || Settings {
        root: dirs::home_dir().unwrap_or_default().join("Developer"),
        ..Settings::default()
    };
    let Some(path) = path() else {
        return defaults();
    };
    match std::fs::read_to_string(&path) {
        Ok(text) => serde_json::from_str(&text).unwrap_or_else(|e| {
            eprintln!("ignoring {}: {e}", path.display());
            defaults()
        }),
        Err(_) => defaults(),
    }
}
