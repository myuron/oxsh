//! Compound commands (POSIX.1-2017 XCU 2.9.4).

use crate::parser::ast::{CompoundCommand, List, Redirect};

use super::{not_supported, run_list_from};

/// Runs a compound command and returns its exit status.
pub fn run_compound(cmd: &CompoundCommand, redirects: &[Redirect], last_status: i32) -> i32 {
    if !redirects.is_empty() {
        return not_supported("redirections");
    }
    match cmd {
        CompoundCommand::If {
            cond,
            then,
            elifs,
            else_part,
        } => run_if(cond, then, elifs, else_part.as_ref(), last_status),
        CompoundCommand::BraceGroup(_) => not_supported("brace groups"),
        CompoundCommand::Subshell(_) => not_supported("subshells"),
        CompoundCommand::For { .. } => not_supported("for loops"),
        CompoundCommand::Case { .. } => not_supported("case"),
        CompoundCommand::While { cond, body } => run_loop(cond, body, true, last_status),
        CompoundCommand::Until { cond, body } => run_loop(cond, body, false, last_status),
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
) -> i32 {
    let mut status = last_status;
    for (cond, body) in std::iter::once((cond, then)).chain(elifs.iter().map(|(c, b)| (c, b))) {
        status = run_list_from(cond, status);
        if status == 0 {
            return run_list_from(body, status);
        }
    }
    match else_part {
        Some(body) => run_list_from(body, status),
        None => 0,
    }
}

/// XCU 2.9.4 "The while Loop" / "The until Loop": runs `body` while the
/// status of `cond` is zero (`while`) or non-zero (`until`). The status is
/// that of the last `body` run, or 0 if it never ran.
fn run_loop(cond: &List, body: &List, run_while_zero: bool, last_status: i32) -> i32 {
    let mut status = last_status;
    let mut body_status = 0;
    loop {
        status = run_list_from(cond, status);
        if (status == 0) != run_while_zero {
            return body_status;
        }
        body_status = run_list_from(body, status);
        status = body_status;
    }
}
