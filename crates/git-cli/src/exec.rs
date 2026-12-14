//! Running git: the [`Runner`] seam, the real [`Git`], and [`GitError`].

use std::fmt;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use crate::command::{Access, Command};
use crate::output::{OutputError, Query};

/// What a command printed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Output {
    pub stdout: String,
    pub stderr: String,
}

/// Every way running git can fail.
#[derive(Debug)]
pub enum GitError {
    /// The git binary couldn't be started. Nothing ran.
    Spawn { program: PathBuf, source: io::Error },
    /// Git ran and exited non-zero.
    Failed {
        argv: Vec<String>,
        code: Option<i32>,
        stdout: String,
        stderr: String,
    },
    /// Another git process holds the repository's lock (`index.lock` and the like). Nothing changed;
    /// trying again later may work.
    Locked { argv: Vec<String>, stderr: String },
    /// Git didn't finish in time and was stopped.
    TimedOut { argv: Vec<String>, after: Duration },
    /// Someone asked for it to stop, and it was.
    Stopped { argv: Vec<String> },
    /// Git's output wasn't in the shape its parser expects.
    Output(OutputError),
}

impl GitError {
    /// The last line git wrote to stderr, which is usually the reason.
    pub fn reason(&self) -> String {
        match self {
            GitError::Failed { stderr, stdout, .. } => last_line(stderr)
                .or_else(|| last_line(stdout))
                .unwrap_or("git failed")
                .to_owned(),
            GitError::Locked { stderr, .. } => last_line(stderr)
                .unwrap_or("the repository is locked")
                .to_owned(),
            other => other.to_string(),
        }
    }
}

fn last_line(text: &str) -> Option<&str> {
    text.lines().map(str::trim).rfind(|l| !l.is_empty())
}

impl fmt::Display for GitError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            GitError::Spawn { program, source } => {
                write!(f, "couldn't start {}: {source}", program.display())
            }
            GitError::Failed { argv, code, .. } => {
                write!(f, "`git {}` failed", argv.join(" "))?;
                if let Some(code) = code {
                    write!(f, " (exit {code})")?;
                }
                write!(f, ": {}", self.reason())
            }
            GitError::Locked { argv, .. } => write!(
                f,
                "`git {}` found the repository locked by another git process",
                argv.join(" ")
            ),
            GitError::TimedOut { argv, after } => write!(
                f,
                "`git {}` didn't finish within {}s",
                argv.join(" "),
                after.as_secs()
            ),
            GitError::Stopped { argv } => write!(f, "`git {}` was cancelled", argv.join(" ")),
            GitError::Output(e) => e.fmt(f),
        }
    }
}

impl std::error::Error for GitError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            GitError::Spawn { source, .. } => Some(source),
            GitError::Output(e) => Some(e),
            _ => None,
        }
    }
}

impl From<OutputError> for GitError {
    fn from(e: OutputError) -> Self {
        GitError::Output(e)
    }
}

/// Asks a running command to stop. Clones share the request.
#[derive(Debug, Clone, Default)]
pub struct Stop(Arc<AtomicBool>);

impl Stop {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn stop(&self) {
        self.0.store(true, Ordering::SeqCst);
    }
    pub fn is_stopped(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
}

/// Runs git commands in a repository. The app uses [`Git`]; tests can use anything else.
pub trait Runner: Send + Sync {
    /// Runs a command, as [`Runner::run_with_input`], stopping it if `stop` is asked. A runner that
    /// can't stop a command lets it finish.
    fn run_stoppable(
        &self,
        repo: &Path,
        command: &Command,
        input: Option<&str>,
        stop: &Stop,
    ) -> Result<Output, GitError> {
        if stop.is_stopped() {
            return Err(GitError::Stopped {
                argv: command.argv(),
            });
        }
        self.run_with_input(repo, command, input)
    }

    /// Runs a command, giving it `input` on stdin (a patch, a commit message) when there is one.
    fn run_with_input(
        &self,
        repo: &Path,
        command: &Command,
        input: Option<&str>,
    ) -> Result<Output, GitError>;

    fn run(&self, repo: &Path, command: &Command) -> Result<Output, GitError> {
        self.run_with_input(repo, command, None)
    }

    /// Runs a query and parses its output.
    fn read<R: Query>(&self, repo: &Path, command: R) -> Result<R::Output, GitError>
    where
        Self: Sized,
    {
        let output = self.run(repo, &command.into())?;
        Ok(R::parse(&output.stdout)?)
    }
}

/// The git binary.
#[derive(Debug, Clone)]
pub struct Git {
    program: PathBuf,
    timeout: Option<Duration>,
    env: Vec<(String, String)>,
}

impl Default for Git {
    fn default() -> Self {
        Self::new()
    }
}

impl Git {
    /// `git` from `PATH`, with a 60 s limit per command.
    pub fn new() -> Self {
        Self {
            program: PathBuf::from("git"),
            timeout: Some(Duration::from_secs(60)),
            env: Vec::new(),
        }
    }

    pub fn program(mut self, program: impl Into<PathBuf>) -> Self {
        self.program = program.into();
        self
    }

    /// The longest a command may run before it's stopped. `None`: no limit.
    pub fn timeout(mut self, timeout: Option<Duration>) -> Self {
        self.timeout = timeout;
        self
    }

    /// An environment variable for every command (the simulation pins dates and config this way).
    pub fn env(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.env.push((key.into(), value.into()));
        self
    }

    /// Everything after the program name: global options, then the command's own words.
    ///
    /// Reads take no optional locks (`--no-optional-locks`), so Canopy reading a repository never
    /// gets in the way of git in a terminal. Output is never coloured or paged.
    pub fn full_argv(&self, repo: &Path, command: &Command) -> Vec<String> {
        let mut argv = vec!["-C".to_owned(), repo.display().to_string()];
        if command.access() == Access::Read {
            argv.push("--no-optional-locks".to_owned());
        }
        argv.extend(
            [
                "-c",
                "color.ui=false",
                "-c",
                "core.pager=cat",
                "-c",
                "core.quotePath=false",
            ]
            .map(String::from),
        );
        argv.extend(command.argv());
        argv
    }

    fn spawn(&self, argv: &[String], with_input: bool) -> Result<Child, GitError> {
        std::process::Command::new(&self.program)
            .args(argv)
            .env("LC_ALL", "C")
            .env("GIT_TERMINAL_PROMPT", "0") // never wait for a password on a terminal nobody sees
            // Never open an editor nobody can see: continuing a rebase or a revert keeps git's message.
            .env("GIT_EDITOR", "true")
            .env("GIT_SEQUENCE_EDITOR", "true")
            .env("GIT_MERGE_AUTOEDIT", "no")
            .envs(self.env.iter().map(|(k, v)| (k, v)))
            .stdin(if with_input {
                Stdio::piped()
            } else {
                Stdio::null()
            })
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|source| GitError::Spawn {
                program: self.program.clone(),
                source,
            })
    }
}

impl Runner for Git {
    fn run_with_input(
        &self,
        repo: &Path,
        command: &Command,
        input: Option<&str>,
    ) -> Result<Output, GitError> {
        self.run_stoppable(repo, command, input, &Stop::new())
    }

    fn run_stoppable(
        &self,
        repo: &Path,
        command: &Command,
        input: Option<&str>,
        stop: &Stop,
    ) -> Result<Output, GitError> {
        let argv = self.full_argv(repo, command);
        let mut child = self.spawn(&argv, input.is_some())?;
        if let (Some(text), Some(mut stdin)) = (input, child.stdin.take()) {
            // On its own thread, so a large input can't block on a full pipe; closing it ends input.
            let text = text.to_owned();
            std::thread::spawn(move || {
                use std::io::Write;
                let _ = stdin.write_all(text.as_bytes());
            });
        }
        let stdout = drain(child.stdout.take());
        let stderr = drain(child.stderr.take());

        let started = Instant::now();
        let status = loop {
            if let Some(status) = child.try_wait().map_err(|source| GitError::Spawn {
                program: self.program.clone(),
                source,
            })? {
                break status;
            }
            if stop.is_stopped() {
                let _ = child.kill();
                let _ = child.wait();
                return Err(GitError::Stopped {
                    argv: command.argv(),
                });
            }
            if self.timeout.is_some_and(|limit| started.elapsed() > limit) {
                let _ = child.kill();
                let _ = child.wait();
                return Err(GitError::TimedOut {
                    argv: command.argv(),
                    after: started.elapsed(),
                });
            }
            std::thread::sleep(Duration::from_millis(2));
        };

        let output = Output {
            stdout: stdout.join().unwrap_or_default(),
            stderr: stderr.join().unwrap_or_default(),
        };
        if status.success() {
            Ok(output)
        } else if is_lock_error(&output.stderr) {
            Err(GitError::Locked {
                argv: command.argv(),
                stderr: output.stderr,
            })
        } else {
            Err(GitError::Failed {
                argv: command.argv(),
                code: status.code(),
                stdout: output.stdout,
                stderr: output.stderr,
            })
        }
    }
}

/// Reads a pipe to the end on its own thread, so a full pipe can't stall the child.
fn drain(pipe: Option<impl Read + Send + 'static>) -> std::thread::JoinHandle<String> {
    std::thread::spawn(move || {
        let mut bytes = Vec::new();
        if let Some(mut pipe) = pipe {
            let _ = pipe.read_to_end(&mut bytes);
        }
        String::from_utf8_lossy(&bytes).into_owned()
    })
}

/// Git's message when another process holds a lock file.
fn is_lock_error(stderr: &str) -> bool {
    stderr.contains(".lock': File exists") || stderr.contains("index.lock")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::{Fetch, Status};

    #[test]
    fn reads_skip_optional_locks_and_writes_dont() {
        let git = Git::new();
        let read = git.full_argv(Path::new("/r"), &Status::default().into());
        let write = git.full_argv(Path::new("/r"), &Fetch::default().into());
        assert!(read.contains(&"--no-optional-locks".to_owned()));
        assert!(!write.contains(&"--no-optional-locks".to_owned()));
        assert_eq!(&read[..2], ["-C", "/r"]);
    }

    #[test]
    fn a_missing_binary_is_a_spawn_error() {
        let git = Git::new().program("/nonexistent/git");
        assert!(matches!(
            git.run(Path::new("."), &Status::default().into()),
            Err(GitError::Spawn { .. })
        ));
    }

    #[test]
    fn finds_the_reason_in_stderr() {
        let e = GitError::Failed {
            argv: vec![],
            code: Some(128),
            stdout: String::new(),
            stderr: "hint: x\nfatal: not a git repository\n".into(),
        };
        assert_eq!(e.reason(), "fatal: not a git repository");
    }
}
