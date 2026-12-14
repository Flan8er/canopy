//! Opening a repository somewhere else: the editor and terminal from Settings, the file manager, or
//! the remote's web page. Each platform opens things its own way; this is the one place that knows.

use std::path::{Path, PathBuf};
use std::process::Command;

/// Folders where command-line tools are often installed but that an app started from the Dock or
/// Finder doesn't have on its PATH.
fn extra_dirs() -> Vec<PathBuf> {
    let mut dirs = vec![
        PathBuf::from("/usr/local/bin"),
        PathBuf::from("/opt/homebrew/bin"),
        PathBuf::from("/snap/bin"),
    ];
    if let Some(home) = dirs::home_dir() {
        dirs.extend([".local/bin", "bin", ".cargo/bin"].map(|d| home.join(d)));
    }
    dirs
}

/// The program `name` names: a path as given, or found on PATH or in the usual places.
fn find(name: &str) -> Option<PathBuf> {
    let given = Path::new(name);
    if given.components().count() > 1 {
        return given.exists().then(|| given.to_path_buf());
    }
    let path = std::env::var_os("PATH").unwrap_or_default();
    std::env::split_paths(&path)
        .chain(extra_dirs())
        .flat_map(|dir| {
            let plain = dir.join(name);
            let windows = ["exe", "cmd", "bat"].map(|ext| dir.join(name).with_extension(ext));
            std::iter::once(plain).chain(windows)
        })
        .find(|p| p.is_file())
}

/// Opens `folder` in the editor command from Settings (`zed`, `code`…). On macOS, an editor that
/// isn't a command on PATH is opened as an app of that name.
pub fn in_editor(editor: &str, folder: &Path) -> Result<(), String> {
    let editor = editor.trim();
    if editor.is_empty() {
        return Err("No editor is set in Settings.".into());
    }
    let mut words = editor.split_whitespace();
    let program = words.next().unwrap_or_default();
    let args: Vec<&str> = words.collect();
    if let Some(found) = find(program) {
        return Command::new(found)
            .args(args)
            .arg(folder)
            .spawn()
            .map(|_| ())
            .map_err(|e| format!("Couldn't start {editor}: {e}"));
    }
    if cfg!(target_os = "macos") {
        return Command::new("open")
            .args(["-a", editor])
            .arg(folder)
            .status()
            .map_err(|e| e.to_string())
            .and_then(|s| {
                s.success()
                    .then_some(())
                    .ok_or_else(|| format!("No command or app called {editor} was found."))
            });
    }
    Err(format!(
        "No command called {program} was found. Change it in Settings."
    ))
}

/// Opens a terminal in `folder`, with the terminal from Settings.
pub fn in_terminal(terminal: &str, folder: &Path) -> Result<(), String> {
    let terminal = terminal.trim();
    let result = if cfg!(target_os = "macos") {
        Command::new("open")
            .args(["-a", terminal])
            .arg(folder)
            .status()
            .map(|s| s.success())
    } else if cfg!(windows) && terminal.eq_ignore_ascii_case("wt") {
        Command::new("wt")
            .arg("-d")
            .arg(folder)
            .spawn()
            .map(|_| true)
    } else if cfg!(windows) {
        Command::new("cmd")
            .args(["/C", "start", "", terminal])
            .current_dir(folder)
            .spawn()
            .map(|_| true)
    } else {
        let program = find(terminal).unwrap_or_else(|| PathBuf::from(terminal));
        Command::new(program)
            .current_dir(folder)
            .spawn()
            .map(|_| true)
    };
    match result {
        Ok(true) => Ok(()),
        Ok(false) => Err(format!("Couldn't open {terminal}. Change it in Settings.")),
        Err(e) => Err(format!("Couldn't start {terminal}: {e}")),
    }
}

/// The web page for a remote's URL: `git@github.com:me/repo.git` and
/// `https://github.com/me/repo.git` both give `https://github.com/me/repo`. `None` for a folder or
/// a URL with no web page (`file://`).
pub fn web_url(remote: &str) -> Option<String> {
    let remote = remote.trim();
    let (host, path) = if let Some(rest) = remote
        .strip_prefix("https://")
        .or_else(|| remote.strip_prefix("http://"))
    {
        let rest = rest.split_once('@').map_or(rest, |(_, r)| r);
        rest.split_once('/')?
    } else if let Some(rest) = remote.strip_prefix("ssh://") {
        let rest = rest.split_once('@').map_or(rest, |(_, r)| r);
        let (host, path) = rest.split_once('/')?;
        (host.split(':').next()?, path)
    } else if !remote.starts_with('/') && !remote.starts_with('.') && remote.contains(':') {
        // scp-like: user@host:path
        let (left, path) = remote.split_once(':')?;
        (left.split_once('@').map_or(left, |(_, h)| h), path)
    } else {
        return None;
    };
    let path = path.trim_end_matches('/');
    let path = path.strip_suffix(".git").unwrap_or(path);
    (!host.is_empty() && !path.is_empty()).then(|| format!("https://{host}/{path}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remotes_become_web_pages() {
        let want = Some("https://github.com/me/canopy".to_owned());
        assert_eq!(web_url("git@github.com:me/canopy.git"), want);
        assert_eq!(web_url("https://github.com/me/canopy.git"), want);
        assert_eq!(web_url("https://token@github.com/me/canopy"), want);
        assert_eq!(web_url("ssh://git@github.com:22/me/canopy.git"), want);
        assert_eq!(web_url("/Users/me/Developer/canopy"), None);
        assert_eq!(web_url("../canopy"), None);
    }
}
