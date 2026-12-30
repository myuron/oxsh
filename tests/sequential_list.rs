//! Integration tests for issue #14: sequential lists with `;` and newlines
//! (XCU 2.9.3).

use std::process::{Command, Output};

fn oxsh(script: &str) -> Output {
    Command::new(env!("CARGO_BIN_EXE_oxsh"))
        .arg("-c")
        .arg(script)
        .current_dir(std::env::temp_dir())
        .output()
        .expect("failed to run oxsh")
}

fn check(script: &str, expected_stdout: &str, expected_status: i32) {
    let o = oxsh(script);
    assert_eq!(
        String::from_utf8_lossy(&o.stdout),
        expected_stdout,
        "{script}"
    );
    assert_eq!(String::from_utf8_lossy(&o.stderr), "", "{script}");
    assert_eq!(o.status.code(), Some(expected_status), "{script}");
}

#[test]
fn issue_14_semicolon_runs_in_order() {
    check("echo a; echo b", "a\nb\n", 0);
}

#[test]
fn issue_14_newline_runs_in_order() {
    check("echo a\necho b", "a\nb\n", 0);
}

#[test]
fn issue_14_mixed_separators() {
    check("echo a;\necho b; echo c\n", "a\nb\nc\n", 0);
}

#[test]
fn issue_14_trailing_semicolon() {
    check("echo a;", "a\n", 0);
}

#[test]
fn issue_14_status_is_last_command() {
    check("false; true", "", 0);
    check("true; false", "", 1);
}

#[test]
fn issue_14_failure_does_not_stop_list() {
    check("false; echo $?", "1\n", 0);
}

#[test]
fn issue_14_leading_semicolon_is_syntax_error() {
    let o = oxsh("; echo a");
    assert_eq!(String::from_utf8_lossy(&o.stdout), "");
    assert!(!o.stderr.is_empty());
    assert_eq!(o.status.code(), Some(2));
}
