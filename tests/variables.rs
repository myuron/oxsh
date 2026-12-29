//! Integration tests for issue #22: shell variables and assignments
//! (XCU 2.5, 2.9.1). Expected values were checked against dash.

use std::process::{Command, Output};

fn oxsh(script: &str) -> Output {
    Command::new(env!("CARGO_BIN_EXE_oxsh"))
        .arg("-c")
        .arg(script)
        .output()
        .expect("failed to run oxsh")
}

fn stdout(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).into_owned()
}

#[test]
fn issue_22_assignment_then_expand() {
    let out = oxsh("A=1; echo $A");
    assert_eq!(stdout(&out), "1\n");
    assert!(out.stderr.is_empty());
    assert_eq!(out.status.code(), Some(0));
}

#[test]
fn issue_22_multiple_assignments() {
    let out = oxsh("A=1 B=2; echo $A$B");
    assert_eq!(stdout(&out), "12\n");
}

#[test]
fn issue_22_assignment_only_status_is_zero() {
    let out = oxsh("false; A=1; echo $?");
    assert_eq!(stdout(&out), "0\n");
}

#[test]
fn issue_22_prefix_assignment_only_in_command_env() {
    let out = oxsh("A=1 printenv A; echo [$A]");
    assert_eq!(stdout(&out), "1\n[]\n");
    assert_eq!(out.status.code(), Some(0));
}

#[test]
fn issue_22_prefix_assignment_in_pipeline() {
    let out = oxsh("A=1 printenv A | cat");
    assert_eq!(stdout(&out), "1\n");
}

#[test]
fn issue_22_prefix_assignments_see_earlier_ones() {
    let out = oxsh("A=1 B=$A printenv B");
    assert_eq!(stdout(&out), "1\n");
}

#[test]
fn issue_22_words_expand_before_prefix_assignment() {
    let out = oxsh("A=2; A=3 echo $A");
    assert_eq!(stdout(&out), "2\n");
}

#[test]
fn issue_22_unexported_variable_not_in_env() {
    let out = oxsh("A=1; printenv A");
    assert_eq!(stdout(&out), "");
    assert_eq!(out.status.code(), Some(1));
}

#[test]
fn issue_22_inherited_variable_stays_exported() {
    let out = oxsh("HOME=/y; printenv HOME");
    assert_eq!(stdout(&out), "/y\n");
}

#[test]
fn issue_22_assignment_in_pipeline_does_not_persist() {
    let out = oxsh("A=1 | cat; echo [$A]");
    assert_eq!(stdout(&out), "[]\n");
}

#[test]
fn issue_22_prefix_with_missing_command_does_not_persist() {
    let out = oxsh("A=1 nosuchcmd; echo $? [$A]");
    assert_eq!(stdout(&out), "127 []\n");
    assert!(!out.stderr.is_empty());
}

#[test]
fn issue_22_path_variable_used_for_search() {
    let out = oxsh("PATH=/nonexistent; ls");
    assert_eq!(out.status.code(), Some(127));
}
