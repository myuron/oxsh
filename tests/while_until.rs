//! Integration tests for issue #37: the while and until loops (XCU 2.9.4).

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

/// Runs `script` in a fresh empty directory, so loops can use files as state.
fn check(name: &str, script: &str, expected_stdout: &str, expected_status: i32) {
    let dir = std::env::temp_dir().join(format!("oxsh-issue-37-{name}-{}", std::process::id()));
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
fn issue_37_while_runs_until_cond_fails() {
    check(
        "while",
        "while test ! -f b; do if test -f a; then touch b; else touch a; fi; echo x; done",
        "x\nx\n",
        0,
    );
    check(
        "while-none",
        "while false; do echo x; done; echo $?",
        "0\n",
        0,
    );
    check(
        "while-status",
        "while test ! -f f; do touch f; false; done",
        "",
        1,
    );
    check(
        "while-newlines",
        "while test ! -f f\ndo\n  echo y\n  touch f\ndone",
        "y\n",
        0,
    );
}

#[test]
fn issue_37_until_runs_until_cond_succeeds() {
    check(
        "until",
        "until test -f b; do if test -f a; then touch b; else touch a; fi; echo x; done",
        "x\nx\n",
        0,
    );
    check(
        "until-none",
        "until true; do echo x; done; echo $?",
        "0\n",
        0,
    );
    check(
        "until-status",
        "until test -f f; do touch f; false; done; echo $?",
        "1\n",
        0,
    );
}

#[test]
fn issue_37_loop_cond_sees_previous_status() {
    check(
        "cond-status",
        "false; while echo $?; false; do :; done",
        "1\n",
        0,
    );
    check(
        "cond-body-status",
        "until test -f f; do touch f; false || false; done; echo $?",
        "1\n",
        0,
    );
}

#[test]
fn issue_37_loops_in_pipelines() {
    check(
        "pipe-while",
        "touch a; while test -e a; do echo x; rm a; done | cat",
        "x\n",
        0,
    );
    check(
        "pipe-until",
        "echo in | until true; do :; done; echo $?",
        "0\n",
        0,
    );
    check(
        "pipe-while-none",
        "while false; do :; done | cat; echo $?",
        "0\n",
        0,
    );
}

#[test]
fn issue_37_loop_without_iterations_resets_status() {
    check("reset", "false; while false; do :; done; echo $?", "0\n", 0);
}
