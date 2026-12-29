//! Integration tests for issue #13: AND-OR lists (XCU 2.9.3).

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
fn issue_13_and_runs_on_success() {
    check("true && echo ok", "ok\n", 0);
}

#[test]
fn issue_13_or_runs_on_failure() {
    check("false || echo ng", "ng\n", 0);
}

#[test]
fn issue_13_skipped_command_keeps_status() {
    check("false && echo a; echo $?", "1\n", 0);
    check("true || false; echo $?", "0\n", 0);
    check("false || false; echo $?", "1\n", 0);
    check("false && echo a", "", 1);
}

#[test]
fn issue_13_left_associative() {
    check("false && echo a || echo b", "b\n", 0);
    check("true || echo a && echo b", "b\n", 0);
    check("echo x && false && echo y; echo $?", "x\n1\n", 0);
    check("! true && echo a || echo b", "b\n", 0);
}

#[test]
fn issue_13_status_visible_to_next_pipeline() {
    check("false || echo $?", "1\n", 0);
}

#[test]
fn issue_13_newline_after_operator() {
    check("true &&\necho nl", "nl\n", 0);
}
