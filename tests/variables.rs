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

/// Absolute path of `echo`, so a script can print `$?` after changing PATH.
fn echo_path() -> String {
    std::env::var("PATH")
        .unwrap_or_default()
        .split(':')
        .map(|dir| std::path::Path::new(dir).join("echo"))
        .find(|p| p.is_file())
        .expect("echo not found in PATH")
        .display()
        .to_string()
}

#[test]
fn issue_22_prefix_path_used_for_search() {
    let out = oxsh("PATH=/nonexistent ls; echo $?");
    assert_eq!(stdout(&out), "127\n");
    assert!(!out.stderr.is_empty());
}

#[test]
fn issue_22_prefix_path_finds_command() {
    let dir = std::env::temp_dir().join(format!("oxsh-issue22-prefix-path-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("bin")).unwrap();
    let script = dir.join("bin/zzcmd");
    std::fs::write(&script, "#!/bin/sh\necho zz\n").unwrap();
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    let out = oxsh(&format!("PATH={}/bin:$PATH zzcmd; echo $?", dir.display()));
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(
        stdout(&out),
        "zz\n0\n",
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(out.stderr.is_empty());
}

#[test]
fn issue_22_prefix_path_in_pipeline() {
    let out = oxsh("PATH=/nonexistent ls | cat; echo $?");
    assert_eq!(stdout(&out), "0\n");
    assert!(!out.stderr.is_empty());
    let out = oxsh("echo x | PATH=/nonexistent cat; echo $?");
    assert_eq!(stdout(&out), "127\n");
}

#[test]
fn issue_22_path_assignment_then_status() {
    let out = oxsh(&format!("PATH=/nonexistent; ls; {} $?", echo_path()));
    assert_eq!(stdout(&out), "127\n");
    assert!(!out.stderr.is_empty());
}

#[test]
fn issue_22_subshell_sees_unexported_variables() {
    let out = oxsh("a=1; (echo $a; a=2; echo $a); echo $a");
    assert_eq!(stdout(&out), "1\n2\n1\n");
    assert!(out.stderr.is_empty());
    assert_eq!(out.status.code(), Some(0));
}

#[test]
fn issue_22_compound_pipeline_member_sees_unexported_variables() {
    let out = oxsh("a=1; if true; then echo $a; fi | cat");
    assert_eq!(stdout(&out), "1\n");
}

#[test]
fn issue_22_subshell_keeps_variables_unexported() {
    let out = oxsh("a=1; (printenv a); echo $?");
    assert_eq!(stdout(&out), "1\n");
}

#[test]
fn issue_22_subshell_sees_updated_exported_variable() {
    let out = Command::new(env!("CARGO_BIN_EXE_oxsh"))
        .arg("-c")
        .arg("OXSH_T=new; (printenv OXSH_T)")
        .env("OXSH_T", "old")
        .output()
        .expect("failed to run oxsh");
    assert_eq!(stdout(&out), "new\n");
}
