//! Integration tests for issue #12: pipeline negation `!` (XCU 2.9.2).

use std::process::{Command, Output};

fn oxsh(script: &str) -> Output {
    Command::new(env!("CARGO_BIN_EXE_oxsh"))
        .arg("-c")
        .arg(script)
        .current_dir(std::env::temp_dir())
        .output()
        .expect("failed to run oxsh")
}

fn check(script: &str, expected_stdout: &str) {
    let out = oxsh(script);
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        expected_stdout,
        "{script}"
    );
    assert_eq!(String::from_utf8_lossy(&out.stderr), "", "{script}");
    assert_eq!(out.status.code(), Some(0), "{script}");
}

#[test]
fn issue_12_negate_true() {
    check("! true; echo $?", "1\n");
}

#[test]
fn issue_12_negate_false() {
    check("! false; echo $?", "0\n");
}

#[test]
fn issue_12_negate_nonzero_status() {
    // `ls` exits with 2 for a missing operand; the negation must yield 0.
    let out = oxsh("! ls /nonexistent_oxsh_12; echo $?");
    assert_eq!(String::from_utf8_lossy(&out.stdout), "0\n");
    assert_eq!(out.status.code(), Some(0));
}

#[test]
fn issue_12_negate_multi_command_pipeline() {
    check("! true | false; echo $?", "0\n");
    check("! false | true; echo $?", "1\n");
}

#[test]
fn issue_12_negation_is_final_exit_status() {
    let out = oxsh("! true");
    assert_eq!(out.status.code(), Some(1));
    let out = oxsh("! false");
    assert_eq!(out.status.code(), Some(0));
}
