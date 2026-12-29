//! Integration tests for issue #10: exit status and `$?` (XCU 2.8.2).

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::{Command, Output};

fn oxsh(script: &str) -> Output {
    Command::new(env!("CARGO_BIN_EXE_oxsh"))
        .arg("-c")
        .arg(script)
        .output()
        .expect("failed to run oxsh")
}

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("oxsh-test-{}-{}", name, std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

fn stdout(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).into_owned()
}

#[test]
fn issue_10_false_then_status_is_1() {
    let out = oxsh("false; echo $?");
    assert_eq!(stdout(&out), "1\n");
    assert_eq!(out.status.code(), Some(0));
}

#[test]
fn issue_10_true_then_status_is_0() {
    let out = oxsh("true; echo $?");
    assert_eq!(stdout(&out), "0\n");
}

#[test]
fn issue_10_initial_status_is_0() {
    let out = oxsh("echo $?");
    assert_eq!(stdout(&out), "0\n");
}

#[test]
fn issue_10_not_found_status_is_127() {
    let out = oxsh("nosuchcmd_issue10; echo $?$?x");
    assert_eq!(stdout(&out), "127127x\n");
    assert_eq!(out.status.code(), Some(0));
}

#[test]
fn issue_10_signal_status_is_128_plus_n() {
    let dir = temp_dir("signal");
    let script = dir.join("killself");
    fs::write(&script, "#!/bin/sh\nkill -TERM $$\n").expect("write script");
    fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).expect("chmod");
    let out = oxsh(&format!("{}; echo $?", script.display()));
    assert_eq!(stdout(&out), "143\n");
    let out = oxsh(&script.display().to_string());
    assert_eq!(out.status.code(), Some(143));
    let _ = fs::remove_dir_all(&dir);
}
