//! Simple commands: command search and execution (XCU 2.9.1, 2.9.1.1).

use std::ffi::{OsStr, OsString};
use std::fmt;
use std::io;
use std::os::fd::OwnedFd;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::PathBuf;
use std::process::{Child, Command, ExitStatus, Stdio};

use crate::expand::expand_parameters;
use crate::parser::ast::SimpleCommand;
use crate::vars::Variables;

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

/// Standard input/output for a command; `None` inherits the shell's.
#[derive(Debug, Default)]
pub struct StdIo {
    pub stdin: Option<OwnedFd>,
    pub stdout: Option<OwnedFd>,
}

impl StdIo {
    /// Applies the descriptors to `command`, duplicating them so that each
    /// spawn attempt (PATH search, script fallback) gets its own copy.
    fn apply(&self, command: &mut Command) -> io::Result<()> {
        if let Some(fd) = &self.stdin {
            command.stdin(Stdio::from(fd.try_clone()?));
        }
        if let Some(fd) = &self.stdout {
            command.stdout(Stdio::from(fd.try_clone()?));
        }
        Ok(())
    }
}

/// Executes a simple command and returns its exit status.
///
/// `last_status` is the value of `$?` while expanding the words. Without a
/// command word the assignments are applied to `vars` (XCU 2.9.1).
pub fn execute_simple(
    cmd: &SimpleCommand,
    last_status: i32,
    vars: &mut Variables,
) -> Result<i32, ExecError> {
    if cmd.words.is_empty() && cmd.redirects.is_empty() {
        for assignment in &cmd.assignments {
            let value = expand_parameters(&assignment.value, last_status, vars);
            vars.set(&assignment.name, value);
        }
        return Ok(0);
    }
    match spawn_simple(cmd, last_status, vars, &StdIo::default())? {
        Some(child) => wait_child(child),
        None => Ok(0),
    }
}

/// Waits for `child` and returns its exit status.
pub fn wait_child(mut child: Child) -> Result<i32, ExecError> {
    child
        .wait()
        .map(exit_code)
        .map_err(|err| exec_error("wait", err, 1))
}

/// Starts a simple command with the given standard input/output without
/// waiting for it. Returns `None` when there is no command word; its
/// assignments then have no lasting effect.
pub fn spawn_simple(
    cmd: &SimpleCommand,
    last_status: i32,
    vars: &Variables,
    stdio: &StdIo,
) -> Result<Option<Child>, ExecError> {
    if !cmd.redirects.is_empty() {
        return Err(ExecError::Unsupported("redirections"));
    }
    let words: Vec<String> = cmd
        .words
        .iter()
        .map(|w| expand_parameters(w, last_status, vars))
        .collect();
    let Some((name, args)) = words.split_first() else {
        return Ok(None);
    };
    // XCU 2.9.1: assignments are expanded after the words, in order, and
    // exported to the command only.
    let env = command_environment(cmd, last_status, vars);
    // XCU 2.9.1 (XRAT C.2.9.1: `PATH="/fred/bin:$PATH" ls`): the search
    // uses a prefix assignment to PATH, otherwise the shell variable.
    let path = if cmd.assignments.iter().any(|a| a.name == "PATH") {
        env.iter()
            .find(|(k, _)| k == "PATH")
            .map(|(_, v)| v.as_str())
    } else {
        vars.get("PATH")
    }
    .map_or_else(|| OsString::from(DEFAULT_PATH), OsString::from);
    let cmd = Spawn {
        name,
        args,
        env: &env,
        stdio,
    };
    if name.contains('/') {
        return cmd
            .spawn(OsStr::new(name))
            .map(Some)
            .map_err(|err| exec_error(name, err, 126));
    }
    // Like dash, a candidate that exists but cannot be executed does not
    // stop the search; if nothing runs the status is still 127.
    let mut last_err = None;
    for candidate in search_candidates(&path, name) {
        match cmd.spawn(candidate.as_os_str()) {
            Ok(child) => return Ok(Some(child)),
            Err(err) if is_missing(&err) => {}
            Err(err) => last_err = Some(err),
        }
    }
    match last_err {
        Some(err) => Err(exec_error(name, err, 127)),
        None => Err(ExecError::NotFound(name.clone())),
    }
}

/// The environment for `cmd`: the exported variables plus its prefix
/// assignments. Each assignment sees the ones before it.
fn command_environment(
    cmd: &SimpleCommand,
    last_status: i32,
    vars: &Variables,
) -> Vec<(String, String)> {
    if cmd.assignments.is_empty() {
        return vars.environment(&[]);
    }
    let mut scratch = vars.clone();
    let mut overrides = Vec::with_capacity(cmd.assignments.len());
    for assignment in &cmd.assignments {
        let value = expand_parameters(&assignment.value, last_status, &scratch);
        scratch.set(&assignment.name, value.clone());
        overrides.push((assignment.name.clone(), value));
    }
    vars.environment(&overrides)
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

/// Everything needed to start one command apart from the program path.
struct Spawn<'a> {
    name: &'a str,
    args: &'a [String],
    env: &'a [(String, String)],
    stdio: &'a StdIo,
}

impl Spawn<'_> {
    fn spawn(&self, program: &OsStr) -> io::Result<Child> {
        let mut command = Command::new(program);
        command.arg0(self.name).args(self.args);
        self.configure(&mut command)?;
        match command.spawn() {
            Ok(child) => Ok(child),
            // XCU 2.9.1.1: a file that execve rejects with ENOEXEC is run as
            // a shell script, as if by a new shell invoked with the file as
            // its operand.
            Err(err) if err.raw_os_error() == Some(ENOEXEC) => self.run_as_script(program),
            Err(err) => Err(err),
        }
    }

    /// Runs `program` as a script by invoking this shell as
    /// `<self> program args...`.
    fn run_as_script(&self, program: &OsStr) -> io::Result<Child> {
        let mut command = Command::new(std::env::current_exe()?);
        command.arg(program).args(self.args);
        self.configure(&mut command)?;
        command.spawn()
    }

    fn configure(&self, command: &mut Command) -> io::Result<()> {
        command
            .env_clear()
            .envs(self.env.iter().map(|(k, v)| (k, v)));
        self.stdio.apply(command)
    }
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
pub(super) fn describe(err: &io::Error) -> String {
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
