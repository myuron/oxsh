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

pub use simple::{ExecError, execute_simple};

/// Executes a list and returns the exit status of the last command run.
///
/// Each item sees the status of the previous one as `$?` (XCU 2.5.2); the
/// first sees 0.
pub fn run_list(list: &List) -> i32 {
    run_list_from(list, 0)
}

/// Internal option that makes the shell run `<status> <options> <script>` as a
/// subshell whose first command sees `<status>` as `$?` and whose `set`
/// options are the letters in `<options>` (only `f`). Used to run
/// compound commands as pipeline members.
pub const SUBSHELL_OPTION: &str = "--oxsh-subshell";

/// Executes a list whose first item sees `last_status` as `$?`.
pub fn run_list_from(list: &List, last_status: i32) -> i32 {
    let mut status = last_status;
    for item in list {
        if signal::interrupted() {
            return signal::INTERRUPT_STATUS;
        }
        status = run_item(item, status);
    }
    status
}

fn run_item(item: &ListItem, last_status: i32) -> i32 {
    if item.is_async {
        return not_supported("asynchronous lists");
    }
    run_and_or(&item.and_or, last_status)
}

/// Runs an AND-OR list left to right (XCU 2.9.3): each `&&` / `||` operand
/// runs only if the status so far is zero / non-zero, and a skipped operand
/// leaves the status unchanged.
fn run_and_or(and_or: &AndOr, last_status: i32) -> i32 {
    let mut status = run_pipeline(&and_or.first, last_status);
    for (op, pipeline) in &and_or.rest {
        if signal::interrupted() {
            return signal::INTERRUPT_STATUS;
        }
        let run = match op {
            AndOrOp::And => status == 0,
            AndOrOp::Or => status != 0,
        };
        if run {
            status = run_pipeline(pipeline, status);
        }
    }
    status
}

fn run_pipeline(pipeline: &Pipeline, last_status: i32) -> i32 {
    let status = run_commands(&pipeline.commands, last_status);
    // XCU 2.9.2: `!` yields the logical NOT of the pipeline's exit status.
    if pipeline.negated {
        i32::from(status == 0)
    } else {
        status
    }
}

/// Runs a pipeline's commands. If SIGINT arrived while they ran (interactive
/// shell only), the status is that of an interrupted command.
fn run_commands(commands: &[Command], last_status: i32) -> i32 {
    let status = run_commands_inner(commands, last_status);
    if signal::interrupted() {
        signal::INTERRUPT_STATUS
    } else {
        status
    }
}

fn run_commands_inner(commands: &[Command], last_status: i32) -> i32 {
    if commands.len() > 1 {
        return pipeline::run_pipeline(commands, last_status);
    }
    match commands.first() {
        Some(Command::Simple(cmd)) => match execute_simple(cmd, last_status) {
            Ok(status) => status,
            Err(e) => {
                eprintln!("oxsh: {e}");
                e.status()
            }
        },
        Some(Command::Compound(cmd, redirects)) => {
            compound::run_compound(cmd, redirects, last_status)
        }
        Some(Command::FunctionDef(_)) => not_supported("function definitions"),
        None => 0,
    }
}

fn not_supported(what: &str) -> i32 {
    eprintln!("oxsh: {what}: not supported yet");
    2
}
