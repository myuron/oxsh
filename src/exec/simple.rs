//! Simple commands: command search and execution (XCU 2.9.1, 2.9.1.1).

use std::ffi::{OsStr, OsString};
use std::fmt;
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::PathBuf;
use std::process::{Command, ExitStatus};

use super::redirect::Redirections;
use crate::expand::expand_exit_status;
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
    /// A redirection target could not be opened (status 2).
    Open { path: String, err: io::Error },
    /// A file could not be moved onto the given descriptor (status 2).
    BadFd { fd: i64, err: io::Error },
    /// The command uses a feature that is not implemented yet.
    Unsupported(&'static str),
}

impl ExecError {
    /// Exit status the shell reports for this error.
    pub fn status(&self) -> i32 {
        match self {
            ExecError::NotFound(_) => 127,
            ExecError::Exec { status, .. } => *status,
            ExecError::Open { .. } | ExecError::BadFd { .. } | ExecError::Unsupported(_) => 2,
        }
    }
}

impl fmt::Display for ExecError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ExecError::NotFound(name) => write!(f, "{name}: not found"),
            ExecError::Exec { name, err, .. } => write!(f, "{name}: {}", describe(err)),
            ExecError::Open { path, err } => write!(f, "cannot open {path}: {}", describe(err)),
            ExecError::BadFd { fd, err } => write!(f, "{fd}: {}", describe(err)),
            ExecError::Unsupported(what) => write!(f, "{what}: not supported yet"),
        }
    }
}

impl std::error::Error for ExecError {}

/// Executes a simple command and returns its exit status.
///
/// `last_status` is the value of `$?` while expanding the words.
pub fn execute_simple(cmd: &SimpleCommand, last_status: i32) -> Result<i32, ExecError> {
    if !cmd.assignments.is_empty() {
        return Err(ExecError::Unsupported("variable assignments"));
    }
    let words: Vec<String> = cmd
        .words
        .iter()
        .map(|w| expand_exit_status(w, last_status))
        .collect();
    // XCU 2.9.1: redirections are performed after the words are expanded.
    // The guard restores the shell's descriptors when the command ends.
    let _redirected = Redirections::open(&cmd.redirects, last_status)?.apply()?;
    let Some((name, args)) = words.split_first() else {
        return Ok(0);
    };
    if name.contains('/') {
        return spawn(name, OsStr::new(name), args).map_err(|err| exec_error(name, err, 126));
    }
    let path = std::env::var_os("PATH").unwrap_or_else(|| OsString::from(DEFAULT_PATH));
    // Like dash, a candidate that exists but cannot be executed does not
    // stop the search; if nothing runs the status is still 127.
    let mut last_err = None;
    for candidate in search_candidates(&path, name) {
        match spawn(name, candidate.as_os_str(), args) {
            Ok(status) => return Ok(status),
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

fn spawn(name: &str, program: &OsStr, args: &[String]) -> io::Result<i32> {
    match Command::new(program).arg0(name).args(args).status() {
        Ok(status) => Ok(exit_code(status)),
        // XCU 2.9.1.1: a file that execve rejects with ENOEXEC is run as a
        // shell script, as if by a new shell invoked with the file as its
        // operand.
        Err(err) if err.raw_os_error() == Some(ENOEXEC) => run_as_script(program, args),
        Err(err) => Err(err),
    }
}

/// Runs `program` as a script by invoking this shell as `<self> program args...`.
fn run_as_script(program: &OsStr, args: &[String]) -> io::Result<i32> {
    let shell = std::env::current_exe()?;
    let status = Command::new(shell).arg(program).args(args).status()?;
    Ok(exit_code(status))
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
