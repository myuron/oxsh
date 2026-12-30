//! Simple commands: command search and execution (XCU 2.9.1, 2.9.1.1).

use std::ffi::{OsStr, OsString};
use std::fmt;
use std::fs::File;
use std::io;
use std::os::fd::OwnedFd;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::PathBuf;
use std::process::{Child, Command, ExitStatus, Stdio};

use super::redirect::Redirections;
use crate::builtins;
use crate::expand::expand_parameters;
use crate::expand::glob::{expand_pathname, set_noglob};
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
/// `last_status` is the value of `$?` while expanding the words. In the
/// foreground, a command without a command word applies its assignments
/// to `vars` (XCU 2.9.1); in the background it runs in a subshell
/// environment (XCU 2.9.3.1), so they have no lasting effect.
pub fn execute_simple(
    cmd: &SimpleCommand,
    last_status: i32,
    vars: &mut Variables,
    mode: Mode,
) -> Result<Outcome, ExecError> {
    match mode {
        Mode::Foreground => {
            if cmd.words.is_empty() && cmd.redirects.is_empty() {
                for assignment in &cmd.assignments {
                    let value = expand_parameters(&assignment.value, last_status, vars);
                    vars.set(&assignment.name, value);
                }
                return Ok(Outcome::Exited(0));
            }
            if let Some(status) = set_option_stub(cmd, true)? {
                return Ok(Outcome::Exited(status));
            }
            if let Some(status) = run_builtin(cmd, last_status, vars)? {
                return Ok(Outcome::Exited(status));
            }
            match spawn_simple(cmd, last_status, vars, &StdIo::default())? {
                Some(child) => wait_child(child).map(Outcome::Exited),
                None => Ok(Outcome::Exited(0)),
            }
        }
        Mode::Background { null_stdin } => {
            // `set` runs in a subshell environment (XCU 2.9.3.1), so the
            // option change does not reach the shell.
            if let Some(status) = set_option_stub(cmd, false)? {
                return Ok(Outcome::Exited(status));
            }
            let stdio = StdIo {
                stdin: if null_stdin {
                    Some(dev_null().map_err(|err| exec_error("/dev/null", err, 2))?)
                } else {
                    None
                },
                stdout: None,
            };
            Ok(match spawn_simple(cmd, last_status, vars, &stdio)? {
                Some(child) => Outcome::Started(child),
                None => Outcome::Exited(0),
            })
        }
    }
}

/// Opens `/dev/null` for reading.
fn dev_null() -> io::Result<OwnedFd> {
    File::open("/dev/null").map(OwnedFd::from)
}

/// Standard input/output for a command; `None` inherits the shell's.
#[derive(Debug, Default)]
pub struct StdIo {
    pub stdin: Option<OwnedFd>,
    pub stdout: Option<OwnedFd>,
}

impl StdIo {
    /// Applies the descriptors to `command`, duplicating them so that each
    /// spawn attempt (PATH search, script fallback) gets its own copy.
    pub(super) fn apply(&self, command: &mut Command) -> io::Result<()> {
        if let Some(fd) = &self.stdin {
            command.stdin(Stdio::from(fd.try_clone()?));
        }
        if let Some(fd) = &self.stdout {
            command.stdout(Stdio::from(fd.try_clone()?));
        }
        Ok(())
    }
}

/// Minimal stand-in for the `set` special built-in (#53) that only toggles
/// `noglob` with `set -f` / `set +f`, so that pathname expansion (#34) can
/// be switched off. Returns `None` if `cmd` is not a `set` command. The
/// option is changed only if `apply` is true.
fn set_option_stub(cmd: &SimpleCommand, apply: bool) -> Result<Option<i32>, ExecError> {
    let Some((name, args)) = cmd.words.split_first() else {
        return Ok(None);
    };
    if name != "set" || !cmd.assignments.is_empty() || !cmd.redirects.is_empty() {
        return Ok(None);
    }
    if args.is_empty() || args.iter().any(|a| a != "-f" && a != "+f") {
        return Err(ExecError::Unsupported("set"));
    }
    if apply {
        for arg in args {
            set_noglob(arg == "-f");
        }
    }
    Ok(Some(0))
}

/// Runs `cmd` as a built-in (in the shell process) if its name is one.
/// Returns `None` if it is not a built-in.
fn run_builtin(
    cmd: &SimpleCommand,
    last_status: i32,
    vars: &Variables,
) -> Result<Option<i32>, ExecError> {
    let Some(builtin) = cmd.words.first().and_then(|name| builtins::find(name)) else {
        return Ok(None);
    };
    if !cmd.assignments.is_empty() {
        return Err(ExecError::Unsupported("variable assignments"));
    }
    if !cmd.redirects.is_empty() {
        return Err(ExecError::Unsupported("redirections"));
    }
    let args: Vec<String> = cmd.words[1..]
        .iter()
        .flat_map(|w| expand_pathname(&expand_parameters(w, last_status, vars)))
        .map(|w| builtins::remove_quotes(&w))
        .collect();
    Ok(Some(builtin(&args)))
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
    let words: Vec<String> = cmd
        .words
        .iter()
        .flat_map(|w| expand_pathname(&expand_parameters(w, last_status, vars)))
        .collect();
    // XCU 2.9.1: redirections are performed after the words are expanded.
    // XCU 2.9.2: they also take precedence over the pipeline's connections,
    // so a pipe end is not given for a descriptor the command redirects.
    let redirections = Redirections::open(&cmd.redirects, last_status, vars)?;
    let stdio = StdIo {
        stdin: unless_redirected(&stdio.stdin, 0, &redirections)?,
        stdout: unless_redirected(&stdio.stdout, 1, &redirections)?,
    };
    let stdio = &stdio;
    // The guard restores the shell's descriptors when the command ends.
    let _redirected = redirections.apply()?;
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

/// A copy of the pipe end `fd` for descriptor `target`, or `None` when the
/// command redirects `target` itself.
fn unless_redirected(
    fd: &Option<OwnedFd>,
    target: i32,
    redirections: &Redirections,
) -> Result<Option<OwnedFd>, ExecError> {
    match fd {
        Some(fd) if !redirections.redirects(target) => {
            // A plain try_clone() may land on a redirection target and be
            // closed by apply(); keep the copy above every target instead.
            redirections
                .dup_above(fd)
                .map(Some)
                .map_err(|err| ExecError::BadFd {
                    fd: target.into(),
                    err,
                })
        }
        _ => Ok(None),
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
