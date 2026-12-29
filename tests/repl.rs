//! Integration tests for issue #1: the read-eval loop over standard input.

use std::io::Write;
use std::process::{Command, Output, Stdio};

fn oxsh_stdin(args: &[&str], input: &str) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_oxsh"))
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("failed to run oxsh");
    child
        .stdin
        .take()
        .expect("stdin")
        .write_all(input.as_bytes())
        .expect("write stdin");
    child.wait_with_output().expect("wait oxsh")
}

fn s(b: &[u8]) -> String {
    String::from_utf8_lossy(b).into_owned()
}

#[test]
fn issue_1_interactive_prompt_and_reads_line() {
    let o = oxsh_stdin(&["-i"], "echo hi\n");
    assert_eq!(s(&o.stdout), "hi\n");
    assert_eq!(s(&o.stderr), "$ $ \n");
    assert_eq!(o.status.code(), Some(0));
}

#[test]
fn issue_1_eof_exits_with_last_status() {
    let o = oxsh_stdin(&["-i"], "false\n");
    assert_eq!(s(&o.stderr), "$ $ \n");
    assert_eq!(o.status.code(), Some(1));
    let o = oxsh_stdin(&["-i"], "");
    assert_eq!(s(&o.stderr), "$ \n");
    assert_eq!(o.status.code(), Some(0));
}

#[test]
fn issue_1_empty_lines_do_nothing() {
    let o = oxsh_stdin(&["-i"], "echo a\n\n   \necho b\n");
    assert_eq!(s(&o.stdout), "a\nb\n");
    assert_eq!(s(&o.stderr), "$ $ $ $ $ \n");
    assert_eq!(o.status.code(), Some(0));
}

#[test]
fn issue_1_noninteractive_stdin_has_no_prompt() {
    let o = oxsh_stdin(&[], "echo a\n\nfalse");
    assert_eq!(s(&o.stdout), "a\n");
    assert_eq!(s(&o.stderr), "");
    assert_eq!(o.status.code(), Some(1));
}
