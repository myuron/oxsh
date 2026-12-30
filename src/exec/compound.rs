//! Compound commands (POSIX.1-2017 XCU 2.9.4).

use crate::expand::expand_parameters;
use crate::expand::pattern;
use crate::parser::ast::{CaseItem, CompoundCommand, List, Redirect};
use crate::vars::Variables;

use super::pipeline::spawn_shell;
use super::simple::{StdIo, wait_child};
use super::source::list_source;
use super::{not_supported, run_list_from};
use crate::signal;

/// Runs a compound command and returns its exit status.
pub fn run_compound(
    cmd: &CompoundCommand,
    redirects: &[Redirect],
    last_status: i32,
    vars: &mut Variables,
) -> i32 {
    if !redirects.is_empty() {
        return not_supported("redirections");
    }
    match cmd {
        CompoundCommand::If {
            cond,
            then,
            elifs,
            else_part,
        } => run_if(cond, then, elifs, else_part.as_ref(), last_status, vars),
        CompoundCommand::BraceGroup(_) => not_supported("brace groups"),
        CompoundCommand::Subshell(list) => run_subshell(list, last_status, vars),
        CompoundCommand::For { .. } => not_supported("for loops"),
        CompoundCommand::Case { word, items } => run_case(word, items, last_status, vars),
        CompoundCommand::While { cond, body } => run_loop(cond, body, true, last_status, vars),
        CompoundCommand::Until { cond, body } => run_loop(cond, body, false, last_status, vars),
    }
}

/// XCU 2.9.4 "Grouping Commands": `( list )` runs `list` in a subshell
/// environment (XCU 2.12), here a child copy of the shell, so changes it
/// makes to the shell environment do not affect this shell. The status is
/// that of `list`.
fn run_subshell(list: &List, last_status: i32, vars: &Variables) -> i32 {
    let result = list_source(list)
        .and_then(|source| spawn_shell(&source, last_status, vars, &StdIo::default()))
        .and_then(wait_child);
    match result {
        Ok(status) => status,
        Err(e) => {
            eprintln!("oxsh: {e}");
            e.status()
        }
    }
}

/// XCU 2.9.4 "The if Conditional Construct": the first condition with a
/// zero status selects its `then` list; otherwise the `else` list runs. The
/// status is that of the list run, or 0 if none ran.
fn run_if(
    cond: &List,
    then: &List,
    elifs: &[(List, List)],
    else_part: Option<&List>,
    last_status: i32,
    vars: &mut Variables,
) -> i32 {
    let mut status = last_status;
    for (cond, body) in std::iter::once((cond, then)).chain(elifs.iter().map(|(c, b)| (c, b))) {
        status = run_list_from(cond, status, vars);
        if status == 0 {
            return run_list_from(body, status, vars);
        }
    }
    match else_part {
        Some(body) => run_list_from(body, status, vars),
        None => 0,
    }
}

/// XCU 2.9.4 "The case Conditional Construct": the word is expanded and
/// matched against each pattern in order (XCU 2.13, where quoted characters
/// match only themselves); the list of the first matching item runs. The
/// status is that of the list run, or 0 if no pattern matched or the list
/// is empty.
fn run_case(word: &str, items: &[CaseItem], last_status: i32, vars: &mut Variables) -> i32 {
    let subject: Vec<char> = pattern::parse_word(&expand_parameters(word, last_status, vars))
        .iter()
        .map(|p| p.ch)
        .collect();
    let matched = items.iter().find(|item| {
        item.patterns.iter().any(|pat| {
            let pat = pattern::parse_word(&expand_parameters(pat, last_status, vars));
            pattern::matches(&pat, &subject)
        })
    });
    match matched {
        Some(item) if !item.body.is_empty() => run_list_from(&item.body, last_status, vars),
        _ => 0,
    }
}

/// XCU 2.9.4 "The while Loop" / "The until Loop": runs `body` while the
/// status of `cond` is zero (`while`) or non-zero (`until`). The status is
/// that of the last `body` run, or 0 if it never ran.
fn run_loop(
    cond: &List,
    body: &List,
    run_while_zero: bool,
    last_status: i32,
    vars: &mut Variables,
) -> i32 {
    let mut status = last_status;
    let mut body_status = 0;
    loop {
        // Ctrl-C in an interactive shell ends the loop (see `crate::signal`).
        if signal::interrupted() {
            return signal::INTERRUPT_STATUS;
        }
        status = run_list_from(cond, status, vars);
        if (status == 0) != run_while_zero {
            return body_status;
        }
        body_status = run_list_from(body, status, vars);
        status = body_status;
    }
}
