//! Integration tests for issue #8: external command execution and PATH search.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn oxsh(script: &str, dir: &Path) -> Output {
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

fn write_script(path: &Path, body: &str, mode: u32) {
    fs::write(path, body).expect("write script");
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).expect("chmod");
}

fn stdout(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).into_owned()
}

fn stderr(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}

#[test]
fn issue_8_path_command_runs_with_args() {
    let dir = temp_dir("path");
    fs::write(dir.join("file1"), "").unwrap();
    let o = oxsh("ls -l", &dir);
    assert_eq!(o.status.code(), Some(0), "stderr: {}", stderr(&o));
    assert!(stdout(&o).contains("file1"), "stdout: {}", stdout(&o));
    let o = oxsh("ls -d /", &dir);
    assert_eq!(stdout(&o), "/\n");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn issue_8_exit_status_of_external_command() {
    let dir = temp_dir("status");
    assert_eq!(oxsh("true", &dir).status.code(), Some(0));
    assert_eq!(oxsh("false", &dir).status.code(), Some(1));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn issue_8_name_with_slash_is_executed_directly() {
    let dir = temp_dir("slash");
    write_script(
        &dir.join("hello"),
        "#!/bin/sh\necho hello \"$0\" \"$1\"\nexit 3\n",
        0o755,
    );
    let o = oxsh("./hello world", &dir);
    assert_eq!(stdout(&o), "hello ./hello world\n");
    assert_eq!(o.status.code(), Some(3));
    let abs = format!("{}/hello x", dir.display());
    let o = oxsh(&abs, &dir);
    assert_eq!(o.status.code(), Some(3));
    // A name with a slash is not looked up in PATH.
    let o = oxsh("sub/ls", &dir);
    assert_eq!(o.status.code(), Some(127));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn issue_8_path_search_uses_path_variable() {
    let dir = temp_dir("pathvar");
    fs::create_dir_all(dir.join("bin")).unwrap();
    write_script(
        &dir.join("bin/mycmd"),
        "#!/bin/sh\necho mine \"$0\"\n",
        0o755,
    );
    let o = Command::new(env!("CARGO_BIN_EXE_oxsh"))
        .args(["-c", "mycmd"])
        .current_dir(&dir)
        .env("PATH", format!("/nonexistent:{}/bin", dir.display()))
        .output()
        .unwrap();
    assert_eq!(o.status.code(), Some(0), "stderr: {}", stderr(&o));
    assert!(stdout(&o).starts_with("mine "), "stdout: {}", stdout(&o));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn issue_8_command_not_found_is_127() {
    let dir = temp_dir("notfound");
    let o = oxsh("oxsh_no_such_command_xyz", &dir);
    assert_eq!(o.status.code(), Some(127));
    assert_eq!(stdout(&o), "");
    assert_eq!(stderr(&o), "oxsh: oxsh_no_such_command_xyz: not found\n");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn issue_8_not_executable_is_126() {
    let dir = temp_dir("noexec");
    write_script(&dir.join("plain"), "echo no\n", 0o644);
    let o = oxsh("./plain", &dir);
    assert_eq!(o.status.code(), Some(126));
    assert_eq!(stderr(&o), "oxsh: ./plain: Permission denied\n");
    let o = oxsh("/", &dir);
    assert_eq!(o.status.code(), Some(126));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn issue_8_enoexec_file_runs_as_script() {
    let dir = temp_dir("enoexec");
    write_script(&dir.join("s"), "echo hi from script\n", 0o755);
    let o = oxsh("./s", &dir);
    assert_eq!(stdout(&o), "hi from script\n");
    assert_eq!(stderr(&o), "");
    assert_eq!(o.status.code(), Some(0));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn issue_8_enoexec_file_found_via_path_runs_as_script() {
    let dir = temp_dir("enoexec-path");
    write_script(&dir.join("s"), "echo hi from script\n", 0o755);
    let path = format!(".:{}", std::env::var("PATH").unwrap_or_default());
    let o = Command::new(env!("CARGO_BIN_EXE_oxsh"))
        .arg("-c")
        .arg("s")
        .env("PATH", path)
        .current_dir(&dir)
        .output()
        .expect("failed to run oxsh");
    assert_eq!(stdout(&o), "hi from script\n");
    assert_eq!(stderr(&o), "");
    assert_eq!(o.status.code(), Some(0));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn issue_8_enoexec_empty_file_exits_0() {
    let dir = temp_dir("enoexec-empty");
    write_script(&dir.join("f"), "", 0o755);
    let o = oxsh("./f", &dir);
    assert_eq!(stdout(&o), "");
    assert_eq!(stderr(&o), "");
    assert_eq!(o.status.code(), Some(0));
    let _ = fs::remove_dir_all(&dir);
}
