//! Integration tests for issue #36: the if conditional construct (XCU 2.9.4).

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
fn issue_36_if_selects_branch() {
    let script = |c1: &str, c2: &str| {
        format!("if {c1}; then echo a; elif {c2}; then echo b; else echo c; fi")
    };
    check(&script("true", "true"), "a\n", 0);
    check(&script("false", "true"), "b\n", 0);
    check(&script("false", "false"), "c\n", 0);
}

#[test]
fn issue_36_if_exit_status() {
    check("if false; then echo a; fi; echo $?", "0\n", 0);
    check("if false; then :; elif false; then :; fi", "", 0);
    check("if true; then false; fi", "", 1);
    check("if false; then :; else false; fi", "", 1);
}

#[test]
fn issue_36_if_dollar_question() {
    check("if false; then :; else echo $?; fi", "1\n", 0);
    check("if false; then :; elif true; then echo $?; fi", "0\n", 0);
}

#[test]
fn issue_36_if_newlines_and_nesting() {
    check("if\ntrue\nthen\necho x\nfi", "x\n", 0);
    check(
        "if true; then if false; then echo a; else echo nested; fi; fi",
        "nested\n",
        0,
    );
    check("if true && false; then echo a; else echo b; fi", "b\n", 0);
}

#[test]
fn issue_36_if_in_pipeline() {
    check("if true; then echo a; fi | cat", "a\n", 0);
    check("echo x | if true; then cat; fi", "x\n", 0);
    check(
        "echo a | if true; then cat; false; fi; echo $?",
        "a\n1\n",
        0,
    );
    check(
        "if true; then if false; then :; else echo n; fi; fi | cat; echo $?",
        "n\n0\n",
        0,
    );
}

#[test]
fn issue_36_if_in_pipeline_sees_dollar_question() {
    check("false; if echo $?; then true; fi | cat", "1\n", 0);
    check(
        "false; echo y | if true; then echo $?; cat; fi",
        "0\ny\n",
        0,
    );
}

#[test]
fn issue_36_elif_status_of_failed_command() {
    let o = oxsh("if false; then echo a; elif ls /nonexistent; then echo b; else echo $?; fi");
    assert_eq!(String::from_utf8_lossy(&o.stdout), "2\n");
    assert!(!o.stderr.is_empty());
    assert_eq!(o.status.code(), Some(0));
}
