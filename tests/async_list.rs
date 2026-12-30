//! Integration tests for issue #15: asynchronous lists (XCU 2.9.3.1).

use std::io::Write;
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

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
fn issue_15_async_returns_immediately() {
    let start = Instant::now();
    let status = Command::new(env!("CARGO_BIN_EXE_oxsh"))
        .arg("-c")
        .arg("sleep 3 &")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .expect("failed to run oxsh");
    assert!(status.success());
    assert!(start.elapsed() < Duration::from_secs(2));
}

#[test]
fn issue_15_async_status_is_zero() {
    let out = oxsh("false & echo $?");
    assert_eq!(stdout(&out), "0\n");
    assert!(out.stderr.is_empty());
    assert_eq!(out.status.code(), Some(0));
}

#[test]
fn issue_15_bang_is_pid_of_last_background() {
    let out = oxsh("sleep 1 & cat /proc/$!/comm");
    assert_eq!(stdout(&out), "sleep\n");
    assert_eq!(out.status.code(), Some(0));
}

#[test]
fn issue_15_bang_is_a_positive_integer() {
    let out = oxsh("true & echo $!");
    let text = stdout(&out);
    let pid: u32 = text.trim().parse().expect("pid");
    assert!(pid > 0);
}

#[test]
fn issue_15_bang_unset_expands_to_empty() {
    let out = oxsh("echo a$!b");
    assert_eq!(stdout(&out), "ab\n");
}

#[test]
fn issue_15_bang_updates_to_latest() {
    let out = oxsh("true & echo $!; true & echo $!");
    let pids: Vec<&str> = std::str::from_utf8(&out.stdout)
        .expect("utf8")
        .lines()
        .collect();
    assert_eq!(pids.len(), 2);
    assert_ne!(pids[0], pids[1]);
}

#[test]
fn issue_15_noninteractive_background_stdin_is_dev_null() {
    let mut child = Command::new(env!("CARGO_BIN_EXE_oxsh"))
        .arg("-c")
        .arg("cat &")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("failed to run oxsh");
    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(b"hello\n").expect("write stdin");
    }
    let out = child.wait_with_output().expect("wait");
    assert_eq!(stdout(&out), "");
    assert_eq!(out.status.code(), Some(0));
}

#[test]
fn issue_15_background_stdin_from_repl_is_dev_null() {
    let mut child = Command::new(env!("CARGO_BIN_EXE_oxsh"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("failed to run oxsh");
    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(b"cat &\necho $!\nhello\n")
            .expect("write stdin");
    }
    let out = child.wait_with_output().expect("wait");
    let text = stdout(&out);
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), 1, "stdout: {text:?}");
    assert!(lines[0].parse::<u32>().is_ok(), "stdout: {text:?}");
}

#[test]
fn issue_15_async_not_found_sets_bang_and_zero_status() {
    let out = oxsh("nonexistent_cmd_xyz & echo $!; echo $?");
    let text = stdout(&out);
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), 2, "stdout: {text:?}");
    assert!(lines[0].parse::<u32>().is_ok(), "$! = {:?}", lines[0]);
    assert_eq!(lines[1], "0");
    assert!(String::from_utf8_lossy(&out.stderr).contains("nonexistent_cmd_xyz: not found"));
    assert_eq!(out.status.code(), Some(0));
}

#[test]
fn issue_15_async_not_found_updates_bang() {
    let out = oxsh("true & echo $!; nonexistent_cmd_xyz & echo $!");
    let text = stdout(&out);
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), 2, "stdout: {text:?}");
    assert!(lines[1].parse::<u32>().is_ok(), "$! = {:?}", lines[1]);
    assert_ne!(lines[0], lines[1]);
}

#[test]
fn issue_15_bang_visible_in_subshell() {
    let out = oxsh("sleep 0 & echo $!; (echo $!); (echo $!) | cat");
    let text = stdout(&out);
    let pids: Vec<&str> = text.lines().collect();
    assert_eq!(pids.len(), 3, "{text:?}");
    assert!(!pids[0].is_empty());
    assert_eq!(pids[1], pids[0]);
    assert_eq!(pids[2], pids[0]);
    assert!(out.stderr.is_empty());
    assert_eq!(out.status.code(), Some(0));
}

#[test]
fn issue_15_background_set_does_not_change_shell_options() {
    let out = oxsh("set -f & echo $?; echo /e*");
    assert_eq!(stdout(&out), "0\n/etc\n");
    assert!(out.stderr.is_empty());
    assert_eq!(out.status.code(), Some(0));
}
