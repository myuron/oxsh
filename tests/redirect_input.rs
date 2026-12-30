//! Integration tests for issue #16: input redirection `[n]<word` (XCU 2.7.1).

use std::fs;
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
    fs::write(dir.join("f"), "hello\nworld\n").expect("write file");
    fs::write(dir.join("g"), "other\n").expect("write file");
    dir
}

fn stdout(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).into_owned()
}

fn stderr(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}

#[test]
fn issue_16_cat_reads_file_from_stdin() {
    let dir = temp_dir("redir-in-cat");
    for script in ["cat < f", "cat <f", "cat 0<f"] {
        let o = oxsh(script, &dir);
        assert_eq!(stdout(&o), "hello\nworld\n", "{script}");
        assert_eq!(stderr(&o), "", "{script}");
        assert_eq!(o.status.code(), Some(0), "{script}");
    }
}

#[test]
fn issue_16_explicit_fd_number() {
    let dir = temp_dir("redir-in-fd");
    let o = oxsh("cat 3< f /dev/fd/3", &dir);
    assert_eq!(stdout(&o), "hello\nworld\n");
    assert_eq!(o.status.code(), Some(0));
    // Sources must not clobber each other's targets.
    let o = oxsh("cat 4<f 3<g /dev/fd/4 /dev/fd/3", &dir);
    assert_eq!(stdout(&o), "hello\nworld\nother\n");
    assert_eq!(o.status.code(), Some(0));
}

#[test]
fn issue_16_later_redirect_wins() {
    let dir = temp_dir("redir-in-order");
    let o = oxsh("cat <f <g", &dir);
    assert_eq!(stdout(&o), "other\n");
    assert_eq!(o.status.code(), Some(0));
}

#[test]
fn issue_16_missing_file_fails_with_status_2() {
    let dir = temp_dir("redir-in-missing");
    let o = oxsh("cat < nofile", &dir);
    assert_eq!(stdout(&o), "");
    assert_eq!(
        stderr(&o),
        "oxsh: cannot open nofile: No such file or directory\n"
    );
    assert_eq!(o.status.code(), Some(2));
}

#[test]
fn issue_16_redirect_only_command() {
    let dir = temp_dir("redir-in-only");
    let o = oxsh("<f", &dir);
    assert_eq!((stdout(&o), o.status.code()), (String::new(), Some(0)));
    let o = oxsh("< nofile", &dir);
    assert_eq!(o.status.code(), Some(2));
    assert!(stderr(&o).contains("cannot open nofile"));
}

#[test]
fn issue_16_redirect_in_pipeline_first_command() {
    let dir = temp_dir("redir-in-pipe-first");
    let o = oxsh("cat < f | wc -l", &dir);
    assert_eq!(stdout(&o).trim(), "2");
    assert_eq!(stderr(&o), "");
    assert_eq!(o.status.code(), Some(0));
}

#[test]
fn issue_16_redirect_overrides_pipe_input() {
    // XCU 2.9.2: the pipe is assigned before the command's own redirections.
    let dir = temp_dir("redir-in-pipe-override");
    for (script, want) in [
        ("echo x | cat < g", "other\n"),
        ("echo x | cat < f | wc -l", "2"),
    ] {
        let o = oxsh(script, &dir);
        assert_eq!(stdout(&o).trim(), want.trim(), "{script}");
        assert_eq!(stderr(&o), "", "{script}");
        assert_eq!(o.status.code(), Some(0), "{script}");
    }
}

#[test]
fn issue_16_redirect_error_in_pipeline_member() {
    let dir = temp_dir("redir-in-pipe-error");
    let o = oxsh("cat < nosuch | echo ok", &dir);
    assert_eq!(stdout(&o), "ok\n");
    assert!(stderr(&o).contains("nosuch"), "{}", stderr(&o));
    assert_eq!(o.status.code(), Some(0));
}

#[test]
fn issue_16_restore_keeps_cloexec() {
    // The shell reads this script through its own close-on-exec copy of
    // stdin (fd 3). Redirecting fd 3 for one command must not leave that
    // descriptor inheritable afterwards.
    use std::io::Write;
    use std::process::Stdio;
    let dir = temp_dir("redir-in-cloexec");
    let mut child = Command::new(env!("CARGO_BIN_EXE_oxsh"))
        .current_dir(&dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("failed to run oxsh");
    child
        .stdin
        .take()
        .expect("stdin")
        .write_all(b"ls /proc/self/fd\ntrue 3<f\nls /proc/self/fd\n")
        .expect("write script");
    let o = child.wait_with_output().expect("wait oxsh");
    let out = stdout(&o);
    // Each listing starts with "0"; the second must equal the first.
    let lines: Vec<&str> = out.lines().collect();
    let second = lines.iter().rposition(|l| *l == "0").unwrap_or(0);
    assert!(second > 0, "expected two listings: {out:?}");
    assert_eq!(lines[..second], lines[second..], "fd list changed: {out:?}");
    assert_eq!(stderr(&o), "");
    assert_eq!(o.status.code(), Some(0));
}

#[test]
fn issue_16_redirect_in_pipeline_keeps_pipe() {
    // XCU 2.9.2: a pipe end must survive redirections of other descriptors,
    // whichever free number the shell's copy of it happened to get.
    let dir = temp_dir("redir-in-pipe-fd");
    for n in 3..=9 {
        for (script, want) in [
            (format!("echo x | cat {n}<f"), "x\n"),
            (format!("echo x | cat {n}<f | cat"), "x\n"),
            (format!("echo hi {n}</dev/null | cat"), "hi\n"),
        ] {
            let o = oxsh(&script, &dir);
            assert_eq!(stdout(&o), want, "{script}");
            assert_eq!(stderr(&o), "", "{script}");
            assert_eq!(o.status.code(), Some(0), "{script}");
        }
    }
}
