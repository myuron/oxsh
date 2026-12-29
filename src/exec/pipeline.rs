//! Pipelines: `command1 | command2 | ...` (XCU 2.9.2).
//!
//! Every command is started before any is waited for, with the standard
//! output of each connected to the standard input of the next. The exit
//! status of the pipeline is that of the last command.

use std::io;
use std::os::fd::OwnedFd;
use std::process::Child;

use super::simple::{ExecError, StdIo, describe, spawn_simple, wait_child};
use crate::parser::ast::Command;
use crate::vars::Variables;

/// A pipeline member that was started, or the status it ended with if it
/// could not be started.
enum Member {
    Running(Child),
    Done(i32),
}

/// Runs a multi-command pipeline and returns the status of its last command.
///
/// `last_status` is the value of `$?` while expanding the words. Each
/// member runs in its own environment, so assignments do not change `vars`.
pub fn run_pipeline(commands: &[Command], last_status: i32, vars: &Variables) -> i32 {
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
        let member = match spawn_member(cmd, last_status, vars, &stdio) {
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
    vars: &Variables,
    stdio: &StdIo,
) -> Result<Option<Child>, ExecError> {
    match cmd {
        Command::Simple(simple) => spawn_simple(simple, last_status, vars, stdio),
        Command::Compound(..) => Err(ExecError::Unsupported("compound commands")),
        Command::FunctionDef(_) => Err(ExecError::Unsupported("function definitions")),
    }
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
