//! Simple commands: command search and execution (XCU 2.9.1, 2.9.1.1).

use std::ffi::{OsStr, OsString};
use std::fmt;
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::PathBuf;
use std::process::{Child, Command, ExitStatus, Stdio};

use crate::expand::{SpecialParams, expand_special};
use crate::parser::ast::SimpleCommand;

/// Search path used when `PATH` is unset.
const DEFAULT_PATH: &str = "/usr/local/bin:/usr/bin:/bin";

/// Why a command could not be run.
#[derive(Debug)]
pub enum ExecError {
    /// No executable was found (status 127).
    NotFound(String),
    /// The command was found but could not be executed.
    Exec {
        name: String,
        err: io::Error,
        status: i32,
    },
    /// The command uses a feature that is not implemented yet.
    Unsupported(&'static str),
}

impl ExecError {
    /// Exit status the shell reports for this error.
    pub fn status(&self) -> i32 {
        match self {
            ExecError::NotFound(_) => 127,
            ExecError::Exec { status, .. } => *status,
            ExecError::Unsupported(_) => 2,
        }
    }
}

impl fmt::Display for ExecError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ExecError::NotFound(name) => write!(f, "{name}: not found"),
            ExecError::Exec { name, err, .. } => write!(f, "{name}: {}", describe(err)),
            ExecError::Unsupported(what) => write!(f, "{what}: not supported yet"),
        }
    }
}

impl std::error::Error for ExecError {}

/// How a simple command is run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Wait for the command to finish.
    Foreground,
    /// Start the command and return without waiting (XCU 2.9.3.1).
    /// `null_stdin` redirects its standard input from `/dev/null`, as
    /// required when job control is disabled.
    Background { null_stdin: bool },
}

/// Result of running a simple command.
#[derive(Debug)]
pub enum Outcome {
    /// The command finished with this exit status.
    Exited(i32),
    /// The command was started in the background.
    Started(Child),
}

/// Executes a simple command in the given mode.
///
/// `params` supplies `$?` and `$!` while expanding the words.
pub fn execute_simple(
    cmd: &SimpleCommand,
    params: &SpecialParams,
    mode: Mode,
) -> Result<Outcome, ExecError> {
    if !cmd.assignments.is_empty() {
        return Err(ExecError::Unsupported("variable assignments"));
    }
    if !cmd.redirects.is_empty() {
        return Err(ExecError::Unsupported("redirections"));
    }
    let words: Vec<String> = cmd
        .words
        .iter()
        .map(|w| expand_special(w, params))
        .collect();
    let Some((name, args)) = words.split_first() else {
        return Ok(Outcome::Exited(0));
    };
    let spawn = |program: &OsStr| spawn(name, program, args, mode);
    if name.contains('/') {
        return spawn(OsStr::new(name)).map_err(|err| exec_error(name, err, 126));
    }
    let path = std::env::var_os("PATH").unwrap_or_else(|| OsString::from(DEFAULT_PATH));
    // Like dash, a candidate that exists but cannot be executed does not
    // stop the search; if nothing runs the status is still 127.
    let mut last_err = None;
    for candidate in search_candidates(&path, name) {
        match spawn(candidate.as_os_str()) {
            Ok(outcome) => return Ok(outcome),
            Err(err) if is_missing(&err) => {}
            Err(err) => last_err = Some(err),
        }
    }
    match last_err {
        Some(err) => Err(exec_error(name, err, 127)),
        None => Err(ExecError::NotFound(name.clone())),
    }
}

/// Yields `dir/name` for each `PATH` entry; an empty entry means `.`.
fn search_candidates<'a>(path: &'a OsStr, name: &'a str) -> impl Iterator<Item = PathBuf> + 'a {
    path.as_bytes().split(|&b| b == b':').map(move |dir| {
        let dir = if dir.is_empty() { b"." as &[u8] } else { dir };
        PathBuf::from(OsStr::from_bytes(dir)).join(name)
    })
}

/// `ENOEXEC` ("Exec format error"); 8 on Linux, the BSDs and macOS.
const ENOEXEC: i32 = 8;

fn spawn(name: &str, program: &OsStr, args: &[String], mode: Mode) -> io::Result<Outcome> {
    let mut cmd = Command::new(program);
    cmd.arg0(name).args(args);
    match launch(&mut cmd, mode) {
        // XCU 2.9.1.1: a file that execve rejects with ENOEXEC is run as a
        // shell script, as if by a new shell invoked with the file as its
        // operand.
        Err(err) if err.raw_os_error() == Some(ENOEXEC) => run_as_script(program, args, mode),
        result => result,
    }
}

/// Runs `program` as a script by invoking this shell as `<self> program args...`.
fn run_as_script(program: &OsStr, args: &[String], mode: Mode) -> io::Result<Outcome> {
    let shell = std::env::current_exe()?;
    launch(Command::new(shell).arg(program).args(args), mode)
}

fn launch(cmd: &mut Command, mode: Mode) -> io::Result<Outcome> {
    match mode {
        Mode::Foreground => Ok(Outcome::Exited(exit_code(cmd.status()?))),
        Mode::Background { null_stdin } => {
            if null_stdin {
                cmd.stdin(Stdio::null());
            }
            Ok(Outcome::Started(cmd.spawn()?))
        }
    }
}

/// Hidden first argument that makes oxsh print an error and exit; see
/// [`spawn_error_reporter`].
pub const REPORT_ERROR_FLAG: &str = "--oxsh-report-error";

/// Starts a child process (this shell in [`REPORT_ERROR_FLAG`] mode) that
/// prints `err` to stderr and exits with its status, so an asynchronous
/// list whose command cannot be started still has a PID for `$!`
/// (XCU 2.9.3.1).
pub fn spawn_error_reporter(err: &ExecError, null_stdin: bool) -> io::Result<Child> {
    let mut cmd = Command::new(std::env::current_exe()?);
    cmd.arg(REPORT_ERROR_FLAG)
        .arg(err.status().to_string())
        .arg(err.to_string());
    if null_stdin {
        cmd.stdin(Stdio::null());
    }
    cmd.spawn()
}

/// Converts a wait status into a shell exit status (128 + signal number).
fn exit_code(status: ExitStatus) -> i32 {
    match (status.code(), status.signal()) {
        (Some(code), _) => code,
        (None, Some(sig)) => 128 + sig,
        (None, None) => 1,
    }
}

fn is_missing(err: &io::Error) -> bool {
    matches!(
        err.kind(),
        io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
    )
}

fn exec_error(name: &str, err: io::Error, found_status: i32) -> ExecError {
    if is_missing(&err) {
        ExecError::NotFound(name.to_string())
    } else {
        ExecError::Exec {
            name: name.to_string(),
            err,
            status: found_status,
        }
    }
}

/// `strerror`-style text without Rust's " (os error N)" suffix.
fn describe(err: &io::Error) -> String {
    let text = err.to_string();
    match text.find(" (os error ") {
        Some(i) => text[..i].to_string(),
        None => text,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn issue_8_search_candidates_empty_entry_is_cwd() {
        let got: Vec<_> = search_candidates(OsStr::new("/a::/b"), "x").collect();
        assert_eq!(
            got,
            vec![
                PathBuf::from("/a/x"),
                PathBuf::from("./x"),
                PathBuf::from("/b/x")
            ]
        );
    }

    #[test]
    fn issue_8_describe_strips_os_error_suffix() {
        let err = io::Error::from_raw_os_error(13);
        assert_eq!(describe(&err), "Permission denied");
    }
}
