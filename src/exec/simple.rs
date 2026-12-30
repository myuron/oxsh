//! Simple commands: command search and execution (XCU 2.9.1, 2.9.1.1).

use std::ffi::{OsStr, OsString};
use std::fmt;
use std::io;
use std::os::fd::{AsFd, BorrowedFd, OwnedFd};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::PathBuf;
use std::process::{Child, Command, ExitStatus, Stdio};

use super::redirect::Redirections;
use crate::builtins;
use crate::expand::glob::{expand_pathname, set_noglob};
use crate::expand::{expand_parameters, expand_word_status};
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
        // XCU 2.9.1: the status is that of the last command substitution.
        let mut status = 0;
        for assignment in &cmd.assignments {
            let (value, s) = expand_word_status(&assignment.value, last_status, vars, None);
            status = s.unwrap_or(status);
            vars.set(&assignment.name, value);
        }
        return Ok(status);
    }
    if let Some(status) = set_option_stub(cmd)? {
        return Ok(status);
    }
    if let Some(status) = run_builtin(cmd, last_status, vars)? {
        return Ok(status);
    }
    match spawn_simple(cmd, last_status, vars, &StdIo::default())? {
        Spawned::Child(child) => wait_child(child),
        Spawned::Done(status) => Ok(status),
    }
}

/// Minimal stand-in for the `set` special built-in (#53) that only toggles
/// `noglob` with `set -f` / `set +f`, so that pathname expansion (#34) can
/// be switched off. Returns `None` if `cmd` is not a `set` command.
fn set_option_stub(cmd: &SimpleCommand) -> Result<Option<i32>, ExecError> {
    let Some((name, args)) = cmd.words.split_first() else {
        return Ok(None);
    };
    if name != "set" || !cmd.assignments.is_empty() || !cmd.redirects.is_empty() {
        return Ok(None);
    }
    if args.is_empty() || args.iter().any(|a| a != "-f" && a != "+f") {
        return Err(ExecError::Unsupported("set"));
    }
    for arg in args {
        set_noglob(arg == "-f");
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

/// A simple command that was started, or the status it completed with
/// because the expansion left no command name.
pub enum Spawned {
    Child(Child),
    Done(i32),
}

/// Starts a simple command with the given standard input/output without
/// waiting for it. Returns [`Spawned::Done`] when there is no command word;
/// its assignments then have no lasting effect.
pub fn spawn_simple(
    cmd: &SimpleCommand,
    last_status: i32,
    vars: &Variables,
    stdio: &StdIo,
) -> Result<Spawned, ExecError> {
    let stdin = stdio.stdin.as_ref().map(AsFd::as_fd);
    let mut subst_status = None;
    let words: Vec<String> = cmd
        .words
        .iter()
        // Command substitution precedes pathname expansion (XCU 2.6).
        .flat_map(|w| {
            let (word, s) = expand_word_status(w, last_status, vars, stdin);
            subst_status = s.or(subst_status);
            expand_pathname(&word)
        })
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
    let subst_status = redirections.subst_status().or(subst_status);
    // The guard restores the shell's descriptors when the command ends.
    let _redirected = redirections.apply()?;
    let Some((name, args)) = words.split_first() else {
        // XCU 2.9.1: the status is that of the last command substitution,
        // and the assignments are expanded after the redirections.
        let status = assignment_subst_status(cmd, last_status, vars, stdin)
            .or(subst_status)
            .unwrap_or(0);
        return Ok(Spawned::Done(status));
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
            .map(Spawned::Child)
            .map_err(|err| exec_error(name, err, 126));
    }
    // Like dash, a candidate that exists but cannot be executed does not
    // stop the search; if nothing runs the status is still 127.
    let mut last_err = None;
    for candidate in search_candidates(&path, name) {
        match cmd.spawn(candidate.as_os_str()) {
            Ok(child) => return Ok(Spawned::Child(child)),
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

/// Expands the assignments of a command without a command name, each seeing
/// the ones before it, and returns the status of the last command
/// substitution among them. The values are discarded.
fn assignment_subst_status(
    cmd: &SimpleCommand,
    last_status: i32,
    vars: &Variables,
    stdin: Option<BorrowedFd<'_>>,
) -> Option<i32> {
    let mut scratch = vars.clone();
    let mut status = None;
    for assignment in &cmd.assignments {
        let (value, s) = expand_word_status(&assignment.value, last_status, &scratch, stdin);
        status = s.or(status);
        scratch.set(&assignment.name, value);
    }
    status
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
