//! Command execution (POSIX.1-2017 XCU 2.9).
//!
//! Constructs that are not implemented yet report an error.

mod compound;
mod pipeline;
mod redirect;
mod simple;
mod source;

use crate::parser::ast::{AndOr, AndOrOp, Command, List, ListItem, Pipeline};
use crate::signal;
use crate::vars::Variables;

pub use simple::{ExecError, execute_simple};

/// Executes a list and returns the exit status of the last command run.
///
/// Each item sees the status of the previous one as `$?` (XCU 2.5.2); the
/// first sees 0. Assignments update `vars` (XCU 2.9.1).
pub fn run_list(list: &List, vars: &mut Variables) -> i32 {
    run_list_from(list, 0, vars)
}

/// Internal option that makes the shell run
/// `<status> <options> <script> [name=value...]` as a subshell whose first
/// command sees `<status>` as `$?`, whose `set` options are the letters in
/// `<options>` (only `f`), and which also has the unexported variables
/// given as `name=value` operands (XCU 2.12). Used to run compound commands
/// in a child copy of the shell.
pub const SUBSHELL_OPTION: &str = "--oxsh-subshell";

/// Executes a list whose first item sees `last_status` as `$?`.
pub fn run_list_from(list: &List, last_status: i32, vars: &mut Variables) -> i32 {
    let mut status = last_status;
    for item in list {
        if signal::interrupted() {
            return signal::INTERRUPT_STATUS;
        }
        status = run_item(item, status, vars);
    }
    status
}

fn run_item(item: &ListItem, last_status: i32, vars: &mut Variables) -> i32 {
    if item.is_async {
        return not_supported("asynchronous lists");
    }
    run_and_or(&item.and_or, last_status, vars)
}

/// Runs an AND-OR list left to right (XCU 2.9.3): each `&&` / `||` operand
/// runs only if the status so far is zero / non-zero, and a skipped operand
/// leaves the status unchanged.
fn run_and_or(and_or: &AndOr, last_status: i32, vars: &mut Variables) -> i32 {
    let mut status = run_pipeline(&and_or.first, last_status, vars);
    for (op, pipeline) in &and_or.rest {
        if signal::interrupted() {
            return signal::INTERRUPT_STATUS;
        }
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

/// Runs a pipeline's commands. If SIGINT arrived while they ran (interactive
/// shell only), the status is that of an interrupted command.
fn run_commands(commands: &[Command], last_status: i32, vars: &mut Variables) -> i32 {
    let status = run_commands_inner(commands, last_status, vars);
    if signal::interrupted() {
        signal::INTERRUPT_STATUS
    } else {
        status
    }
}

fn run_commands_inner(commands: &[Command], last_status: i32, vars: &mut Variables) -> i32 {
    if commands.len() > 1 {
        return pipeline::run_pipeline(commands, last_status, vars);
    }
    match commands.first() {
        Some(Command::Simple(cmd)) => match execute_simple(cmd, last_status, vars) {
            Ok(status) => status,
            Err(e) => {
                eprintln!("oxsh: {e}");
                e.status()
            }
        },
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
