//! Where Canopy's settings are kept: `config.json` in the system's settings folder
//! (`~/Library/Application Support/canopy` on macOS, `~/.config/canopy` on Linux). The Settings
//! page saves it; edits made to it by hand are picked up while the app runs (RULES.md OWN-7).

use std::path::PathBuf;

use canopy_core::prelude::Settings;

pub fn path() -> Option<PathBuf> {
    Some(dirs::config_dir()?.join("canopy").join("config.json"))
}

/// The defaults, with `~/Developer` as the root.
pub fn defaults() -> Settings {
    Settings {
        root: dirs::home_dir().unwrap_or_default().join("Developer"),
        ..Settings::default()
    }
}

/// The saved settings. `Ok(None)` when there's no file yet; `Err` when it can't be read as
/// settings (the reason, for the user).
pub fn load() -> Result<Option<Settings>, String> {
    let Some(path) = path() else { return Ok(None) };
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("couldn't read {}: {e}", path.display())),
    };
    serde_json::from_str(&text)
        .map(Some)
        .map_err(|e| format!("{} isn't valid settings: {e}", path.display()))
}

/// Saves the settings.
pub fn save(settings: &Settings) -> Result<(), String> {
    let path = path().ok_or("no settings folder on this system")?;
    let text = serde_json::to_string_pretty(settings).map_err(|e| e.to_string())?;
    std::fs::create_dir_all(path.parent().unwrap_or(&path))
        .and_then(|_| std::fs::write(&path, text + "\n"))
        .map_err(|e| format!("couldn't save {}: {e}", path.display()))
}
