//! Integration tests for issue #11: pipelines (XCU 2.9.2).

use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};

fn oxsh(script: &str) -> Output {
    oxsh_in(script, &std::env::temp_dir())
}

fn oxsh_in(script: &str, dir: &PathBuf) -> Output {
    Command::new(env!("CARGO_BIN_EXE_oxsh"))
        .arg("-c")
        .arg(script)
        .current_dir(dir)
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

fn stderr(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}

#[test]
fn issue_11_ls_grep_wc() {
    let dir = temp_dir("issue11-ls");
    for name in ["foo1", "bar", "foo2", "baz"] {
        fs::write(dir.join(name), "").expect("create file");
    }
    let out = oxsh_in("ls | grep foo | wc -l", &dir);
    let _ = fs::remove_dir_all(&dir);
    assert_eq!(stdout(&out).trim(), "2");
    assert_eq!(stderr(&out), "");
    assert_eq!(out.status.code(), Some(0));
}

#[test]
fn issue_11_three_stage_pipeline_passes_data() {
    let out = oxsh("echo hi | cat | cat");
    assert_eq!(stdout(&out), "hi\n");
    assert_eq!(out.status.code(), Some(0));
}

#[test]
fn issue_11_pipeline_exit_status_is_last_command() {
    let out = oxsh("true | false; echo $?");
    assert_eq!(stdout(&out), "1\n");
    let out = oxsh("false | true; echo $?");
    assert_eq!(stdout(&out), "0\n");
    let out = oxsh("ls /nonexistent_oxsh_11 | true");
    assert_eq!(out.status.code(), Some(0));
    let out = oxsh("true | ls /nonexistent_oxsh_11");
    assert_eq!(out.status.code(), Some(2));
}

#[test]
fn issue_11_pipeline_last_not_found_is_127() {
    let out = oxsh("echo a | nosuchcmd_oxsh; echo $?");
    assert_eq!(stdout(&out), "127\n");
    assert!(stderr(&out).contains("nosuchcmd_oxsh: not found"));
}

#[test]
fn issue_11_pipeline_first_not_found_does_not_block() {
    let out = oxsh("nosuchcmd_oxsh | echo b; echo $?");
    assert_eq!(stdout(&out), "b\n0\n");
    assert!(stderr(&out).contains("nosuchcmd_oxsh: not found"));
}

#[test]
fn issue_11_pipeline_reader_exit_terminates_writer() {
    let out = oxsh("yes | head -n 1; echo $?");
    assert_eq!(stdout(&out), "y\n0\n");
}
