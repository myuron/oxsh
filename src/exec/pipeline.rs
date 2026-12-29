//! Pipelines: `command1 | command2 | ...` (XCU 2.9.2).
//!
//! Every command is started before any is waited for, with the standard
//! output of each connected to the standard input of the next. The exit
//! status of the pipeline is that of the last command.
//!
//! A compound command or built-in in a pipeline runs in a subshell environment
//! (XCU 2.12): a child copy of this shell is started on its source text.

use std::io;
use std::os::fd::OwnedFd;
use std::process::Child;

use super::SUBSHELL_OPTION;
use super::simple::{ExecError, StdIo, describe, names_builtin, spawn_simple, wait_child};
use super::source::{compound_source, simple_source};
use crate::expand::glob::noglob;
use crate::parser::ast::Command;

/// A pipeline member that was started, or the status it ended with if it
/// could not be started.
enum Member {
    Running(Child),
    Done(i32),
}

/// Runs a multi-command pipeline and returns the status of its last command.
///
/// `last_status` is the value of `$?` while expanding the words.
pub fn run_pipeline(commands: &[Command], last_status: i32) -> i32 {
    let mut members = Vec::with_capacity(commands.len());
    let mut stdin: Option<OwnedFd> = None;
    for (i, cmd) in commands.iter().enumerate() {
        let (stdout, next_stdin) = if i + 1 < commands.len() {
            match io::pipe() {
                Ok((reader, writer)) => (Some(OwnedFd::from(writer)), Some(OwnedFd::from(reader))),
                Err(err) => {
                    eprintln!("oxsh: pipe: {}", describe(&err));
                    // Our copies of the pipe ends are dropped here, so the
                    // commands already started see EOF and can finish.
                    drop(stdin);
                    wait_all(members);
                    return 2;
                }
            }
        } else {
            (None, None)
        };
        let stdio = StdIo {
            stdin: stdin.take(),
            stdout,
        };
        let member = match spawn_member(cmd, last_status, &stdio) {
            Ok(Some(child)) => Member::Running(child),
            Ok(None) => Member::Done(0),
            Err(e) => {
                eprintln!("oxsh: {e}");
                Member::Done(e.status())
            }
        };
        // Close the shell's copies so readers see EOF when writers exit.
        drop(stdio);
        members.push(member);
        stdin = next_stdin;
    }
    wait_all(members)
}

fn spawn_member(
    cmd: &Command,
    last_status: i32,
    stdio: &StdIo,
) -> Result<Option<Child>, ExecError> {
    match cmd {
        // A built-in cannot run in this process while the other members run
        // concurrently, so it runs in a child copy of the shell (XCU 2.12).
        Command::Simple(simple) if names_builtin(simple, last_status)? => {
            spawn_shell(&simple_source(simple)?, last_status, stdio).map(Some)
        }
        Command::Simple(simple) => spawn_simple(simple, last_status, stdio),
        Command::Compound(compound, redirects) => {
            if !redirects.is_empty() {
                return Err(ExecError::Unsupported("redirections"));
            }
            spawn_shell(&compound_source(compound)?, last_status, stdio).map(Some)
        }
        Command::FunctionDef(_) => Err(ExecError::Unsupported("function definitions")),
    }
}

/// Starts `<self> --oxsh-subshell <$?> <options> <source>`: a child copy of the shell
/// that runs `source` in a subshell environment (XCU 2.12).
pub(super) fn spawn_shell(
    source: &str,
    last_status: i32,
    stdio: &StdIo,
) -> Result<Child, ExecError> {
    // The child starts with default options; carry over the ones that are
    // set (XCU 2.12: the subshell environment is a copy of this one). They
    // are passed as a separate operand so that `$?` is not reset by running
    // a `set` command before `source`.
    let options = if noglob() { "f" } else { "" };
    let spawn = || -> io::Result<Child> {
        let mut command = std::process::Command::new(std::env::current_exe()?);
        command
            .arg(SUBSHELL_OPTION)
            .arg(last_status.to_string())
            .arg(options)
            .arg(source);
        stdio.apply(&mut command)?;
        command.spawn()
    };
    spawn().map_err(|err| ExecError::Exec {
        name: "subshell".to_string(),
        err,
        status: 2,
    })
}

/// Waits for every member and returns the status of the last one.
fn wait_all(members: Vec<Member>) -> i32 {
    let mut status = 0;
    for member in members {
        status = match member {
            Member::Running(child) => match wait_child(child) {
                Ok(code) => code,
                Err(e) => {
                    eprintln!("oxsh: {e}");
                    e.status()
                }
            },
            Member::Done(code) => code,
        };
    }
    status
}
