//! Integration tests for issue #41: the subshell grouping `( list )`
//! (XCU 2.9.4 Grouping Commands, XCU 2.12 Shell Execution Environment).

use std::path::PathBuf;
use std::process::{Command, Output};

fn oxsh(script: &str, dir: &PathBuf) -> Output {
    Command::new(env!("CARGO_BIN_EXE_oxsh"))
        .arg("-c")
        .arg(script)
        .current_dir(dir)
        .output()
        .expect("failed to run oxsh")
}

/// Runs `script` in a fresh empty directory and checks its output.
fn check(name: &str, script: &str, expected_stdout: &str, expected_status: i32) {
    let dir = std::env::temp_dir().join(format!("oxsh-issue-41-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create temp dir");
    let o = oxsh(script, &dir);
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(
        String::from_utf8_lossy(&o.stdout),
        expected_stdout,
        "{script}"
    );
    assert_eq!(String::from_utf8_lossy(&o.stderr), "", "{script}");
    assert_eq!(o.status.code(), Some(expected_status), "{script}");
}

#[test]
fn issue_41_subshell_runs_list() {
    check("list", "(echo a; echo b)", "a\nb\n", 0);
    check("newlines", "(\necho nl\n)", "nl\n", 0);
    check("nested", "((echo n))", "n\n", 0);
    check(
        "compound",
        "(if true; then echo y; fi; case a in a) echo c;; esac)",
        "y\nc\n",
        0,
    );
}

#[test]
fn issue_41_subshell_exit_status() {
    check("status-last", "(true; false)", "", 1);
    check("status-seen", "(false); echo $?", "1\n", 0);
    check("and-or", "(true) && echo ok", "ok\n", 0);
    check("negated", "! (false)", "", 0);
}

#[test]
fn issue_41_subshell_sees_last_status() {
    check("dollar-q", "false; (echo $?)", "1\n", 0);
}

#[test]
fn issue_41_subshell_in_pipeline() {
    check("pipe", "(echo a) | (cat; echo b)", "a\nb\n", 0);
    check("pipe-in", "echo x | (cat)", "x\n", 0);
}

/// Option changes made in the subshell do not affect the parent, and the
/// subshell starts with the parent's options.
#[test]
fn issue_41_subshell_options_isolated() {
    check("set-f-inner", "touch f; (set -f); echo *", "f\n", 0);
    check("set-f-outer", "touch f; set -f; (echo *)", "*\n", 0);
    check("set-f-pipe", "touch f; set -f; (echo *) | cat", "*\n", 0);
}

/// Carrying `noglob` into the child must not reset `$?` before the user's
/// first command runs.
#[test]
fn issue_41_subshell_noglob_keeps_last_status() {
    check("noglob-q", "set -f; false; (echo $?)", "1\n", 0);
    check("noglob-q-pipe", "set -f; false; (echo $?) | cat", "1\n", 0);
    check(
        "noglob-case-pipe",
        "set -f; false; case $? in 1) echo one;; esac | cat",
        "one\n",
        0,
    );
}

/// Acceptance criterion: `cd` in a subshell does not change the parent's
/// directory. Needs the `cd` built-in (#63).
#[test]
#[ignore = "needs the cd built-in (#63)"]
fn issue_41_subshell_cd_isolated() {
    let dir = std::env::temp_dir().join(format!("oxsh-issue-41-cd-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("create temp dir");
    let o = oxsh("(cd /; pwd); pwd", &dir);
    let pwd = std::fs::canonicalize(&dir).expect("canonicalize");
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(
        String::from_utf8_lossy(&o.stdout),
        format!("/\n{}\n", pwd.display())
    );
    assert_eq!(o.status.code(), Some(0));
}

/// Acceptance criterion: variable changes in a subshell do not affect the
/// parent. Needs shell variables and assignment (#22).
#[test]
#[ignore = "needs shell variables and assignment (#22)"]
fn issue_41_subshell_variables_isolated() {
    check("vars", "x=1; (x=2; echo $x); echo $x", "2\n1\n", 0);
}
