//! Command execution (POSIX.1-2017 XCU 2.9).
//!
//! Constructs that are not implemented yet report an error.

mod compound;
mod pipeline;
mod redirect;
mod simple;
mod source;

use std::process::Child;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};

use crate::parser::ast::{AndOr, AndOrOp, Command, List, ListItem, Pipeline};
use crate::vars::Variables;

pub use simple::{
    ExecError, Mode, Outcome, REPORT_ERROR_FLAG, execute_simple, spawn_error_reporter,
};

/// Executes a list and returns the exit status of the last command run.
///
/// Each item sees the status of the previous one as `$?` (XCU 2.5.2); the
/// first sees 0. Assignments update `vars` (XCU 2.9.1).
pub fn run_list(list: &List, vars: &mut Variables) -> i32 {
    run_list_from(list, 0, vars)
}

/// Internal option that makes the shell run
/// `<status> <bg_pid> <options> <script> [name=value...]` as a subshell whose first
/// command sees `<status>` as `$?` and `<bg_pid>` (empty if unset) as `$!`,
/// whose `set` options are the letters in
/// `<options>` (only `f`), and which also has the unexported variables
/// given as `name=value` operands (XCU 2.12). Used to run compound commands
/// in a child copy of the shell.
pub const SUBSHELL_OPTION: &str = "--oxsh-subshell";

/// Executes a list whose first item sees `last_status` as `$?`.
pub fn run_list_from(list: &List, last_status: i32, vars: &mut Variables) -> i32 {
    let mut status = last_status;
    for item in list {
        reap();
        status = run_item(item, status, vars);
    }
    status
}

fn run_item(item: &ListItem, last_status: i32, vars: &mut Variables) -> i32 {
    if item.is_async {
        return run_async(&item.and_or, last_status, vars);
    }
    run_and_or(&item.and_or, last_status, vars)
}

/// Whether the shell is interactive (affects background stdin).
static INTERACTIVE: AtomicBool = AtomicBool::new(false);

/// Background processes not yet reaped.
static JOBS: Mutex<Vec<Child>> = Mutex::new(Vec::new());

/// Marks the shell as interactive or not.
pub fn set_interactive(interactive: bool) {
    INTERACTIVE.store(interactive, Ordering::Relaxed);
}

fn jobs() -> MutexGuard<'static, Vec<Child>> {
    JOBS.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Collects background processes that have already finished.
fn reap() {
    jobs().retain_mut(|child| !matches!(child.try_wait(), Ok(Some(_)) | Err(_)));
}

/// Records a started background process as `$!`. The exit status of an
/// asynchronous list is zero.
fn started(child: Child, vars: &mut Variables) -> i32 {
    vars.set_last_bg_pid(child.id());
    jobs().push(child);
    0
}

/// Runs an asynchronous list (XCU 2.9.3.1). Only a single simple command
/// is supported so far.
fn run_async(and_or: &AndOr, last_status: i32, vars: &mut Variables) -> i32 {
    let pipeline = &and_or.first;
    let unsupported = if !and_or.rest.is_empty() {
        Some("asynchronous AND-OR lists")
    } else if pipeline.negated || pipeline.commands.len() > 1 {
        Some("asynchronous pipelines")
    } else {
        None
    };
    if let Some(what) = unsupported {
        return not_supported(what);
    }
    let Some(Command::Simple(cmd)) = pipeline.commands.first() else {
        return not_supported("asynchronous compound commands");
    };
    // XCU 2.9.3.1: without job control, an asynchronous list's standard
    // input is /dev/null. Job control (set -m) is not implemented, so
    // interactive shells leave it alone, as dash does.
    let null_stdin = !INTERACTIVE.load(Ordering::Relaxed);
    match execute_simple(cmd, last_status, vars, Mode::Background { null_stdin }) {
        Ok(Outcome::Exited(status)) => status,
        Ok(Outcome::Started(child)) => started(child, vars),
        // An asynchronous list runs in a subshell, so a command that cannot
        // be started still fails in a child with its own PID.
        Err(e) => match spawn_error_reporter(&e, null_stdin) {
            Ok(child) => started(child, vars),
            Err(_) => {
                eprintln!("oxsh: {e}");
                0
            }
        },
    }
}

/// Runs an AND-OR list left to right (XCU 2.9.3): each `&&` / `||` operand
/// runs only if the status so far is zero / non-zero, and a skipped operand
/// leaves the status unchanged.
fn run_and_or(and_or: &AndOr, last_status: i32, vars: &mut Variables) -> i32 {
    let mut status = run_pipeline(&and_or.first, last_status, vars);
    for (op, pipeline) in &and_or.rest {
        let run = match op {
            AndOrOp::And => status == 0,
            AndOrOp::Or => status != 0,
        };
        if run {
            status = run_pipeline(pipeline, status, vars);
        }
    }
    status
}

fn run_pipeline(pipeline: &Pipeline, last_status: i32, vars: &mut Variables) -> i32 {
    let status = run_commands(&pipeline.commands, last_status, vars);
    // XCU 2.9.2: `!` yields the logical NOT of the pipeline's exit status.
    if pipeline.negated {
        i32::from(status == 0)
    } else {
        status
    }
}

fn run_commands(commands: &[Command], last_status: i32, vars: &mut Variables) -> i32 {
    if commands.len() > 1 {
        return pipeline::run_pipeline(commands, last_status, vars);
    }
    match commands.first() {
        Some(Command::Simple(cmd)) => {
            match execute_simple(cmd, last_status, vars, Mode::Foreground) {
                Ok(Outcome::Exited(status)) => status,
                Ok(Outcome::Started(child)) => started(child, vars),
                Err(e) => {
                    eprintln!("oxsh: {e}");
                    e.status()
                }
            }
        }
        Some(Command::Compound(cmd, redirects)) => {
            compound::run_compound(cmd, redirects, last_status, vars)
        }
        Some(Command::FunctionDef(_)) => not_supported("function definitions"),
        None => 0,
    }
}

fn not_supported(what: &str) -> i32 {
    eprintln!("oxsh: {what}: not supported yet");
    2
}
