//! Command execution (POSIX.1-2017 XCU 2.9).
//!
//! Only simple commands that name external utilities are supported so far;
//! other constructs report an error until their issues are implemented.

mod pipeline;
mod simple;

use crate::parser::ast::{AndOr, AndOrOp, Command, List, ListItem, Pipeline};
use crate::vars::Variables;

pub use simple::{ExecError, execute_simple};

/// Executes a list and returns the exit status of the last command run.
///
/// Each item sees the status of the previous one as `$?` (XCU 2.5.2); the
/// first sees 0. Assignments update `vars` (XCU 2.9.1).
pub fn run_list(list: &List, vars: &mut Variables) -> i32 {
    let mut status = 0;
    for item in list {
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
        Some(Command::Simple(cmd)) => match execute_simple(cmd, last_status, vars) {
            Ok(status) => status,
            Err(e) => {
                eprintln!("oxsh: {e}");
                e.status()
            }
        },
        Some(Command::Compound(..)) => not_supported("compound commands"),
        Some(Command::FunctionDef(_)) => not_supported("function definitions"),
        None => 0,
    }
}

fn not_supported(what: &str) -> i32 {
    eprintln!("oxsh: {what}: not supported yet");
    2
}
