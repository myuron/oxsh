//! Command execution (POSIX.1-2017 XCU 2.9).
//!
//! Only simple commands that name external utilities are supported so far;
//! other constructs report an error until their issues are implemented.

mod pipeline;
mod simple;

use std::process::Child;

use crate::expand::SpecialParams;
use crate::parser::ast::{Command, List, ListItem};

pub use simple::{
    ExecError, Mode, Outcome, REPORT_ERROR_FLAG, execute_simple, spawn_error_reporter,
};

/// Execution state that persists across lists run by the same shell.
#[derive(Debug, Default)]
pub struct Shell {
    /// `$?` and `$!`.
    params: SpecialParams,
    /// Whether the shell is interactive (affects background stdin).
    interactive: bool,
    /// Background processes not yet reaped.
    jobs: Vec<Child>,
}

impl Shell {
    pub fn new(interactive: bool) -> Self {
        Shell {
            interactive,
            ..Shell::default()
        }
    }

    /// Exit status of the most recent pipeline (`$?`).
    pub fn last_status(&self) -> i32 {
        self.params.status
    }

    /// Executes a list and returns the exit status of the last command run.
    ///
    /// Each item sees the status of the previous one as `$?` (XCU 2.5.2).
    pub fn run_list(&mut self, list: &List) -> i32 {
        for item in list {
            self.reap();
            self.params.status = self.run_item(item);
        }
        self.params.status
    }

    /// Collects background processes that have already finished.
    fn reap(&mut self) {
        self.jobs
            .retain_mut(|child| !matches!(child.try_wait(), Ok(Some(_)) | Err(_)));
    }

    /// Records a started background process. The exit status of an
    /// asynchronous list is zero.
    fn started(&mut self, child: Child) -> i32 {
        self.params.last_bg_pid = Some(child.id());
        self.jobs.push(child);
        0
    }

    fn run_item(&mut self, item: &ListItem) -> i32 {
        let and_or = &item.and_or;
        let pipeline = &and_or.first;
        let unsupported = if !and_or.rest.is_empty() {
            Some("AND-OR lists")
        } else if pipeline.negated {
            Some("pipeline negation")
        } else if item.is_async && pipeline.commands.len() > 1 {
            Some("asynchronous pipelines")
        } else {
            None
        };
        if let Some(what) = unsupported {
            return not_supported(what);
        }
        if pipeline.commands.len() > 1 {
            return pipeline::run_pipeline(&pipeline.commands, &self.params);
        }
        // XCU 2.9.3.1: without job control, an asynchronous list's standard
        // input is /dev/null. Job control (set -m) is not implemented, so
        // interactive shells leave it alone, as dash does.
        let mode = if item.is_async {
            Mode::Background {
                null_stdin: !self.interactive,
            }
        } else {
            Mode::Foreground
        };
        match pipeline.commands.first() {
            Some(Command::Simple(cmd)) => match execute_simple(cmd, &self.params, mode) {
                Ok(Outcome::Exited(status)) => status,
                Ok(Outcome::Started(child)) => self.started(child),
                // An asynchronous list runs in a subshell, so a command that
                // cannot be started still fails in a child with its own PID.
                Err(e) => match mode {
                    Mode::Background { null_stdin } => match spawn_error_reporter(&e, null_stdin) {
                        Ok(child) => self.started(child),
                        Err(_) => {
                            eprintln!("oxsh: {e}");
                            0
                        }
                    },
                    Mode::Foreground => {
                        eprintln!("oxsh: {e}");
                        e.status()
                    }
                },
            },
            Some(Command::Compound(..)) => not_supported("compound commands"),
            Some(Command::FunctionDef(_)) => not_supported("function definitions"),
            None => 0,
        }
    }
}

/// Executes a list in a fresh non-interactive shell state.
pub fn run_list(list: &List) -> i32 {
    Shell::new(false).run_list(list)
}

fn not_supported(what: &str) -> i32 {
    eprintln!("oxsh: {what}: not supported yet");
    2
}
