//! Integration tests for issue #81: signal handling of the interactive shell.

use std::io::{Read, Write};
use std::os::unix::process::CommandExt;
use std::process::{Child, ChildStdin, Command, Output, Stdio};
use std::thread::sleep;
use std::time::{Duration, Instant};

/// Starts `oxsh -i` in its own process group, like a terminal's foreground
/// job, and waits for the first prompt so its signal handlers are installed.
fn start_interactive() -> (Child, ChildStdin) {
    let mut child = Command::new(env!("CARGO_BIN_EXE_oxsh"))
        .arg("-i")
        .process_group(0)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("failed to run oxsh");
    let mut prompt = [0u8; 2];
    child
        .stderr
        .as_mut()
        .expect("stderr")
        .read_exact(&mut prompt)
        .expect("read prompt");
    assert_eq!(&prompt, b"$ ");
    let stdin = child.stdin.take().expect("stdin");
    (child, stdin)
}

fn send(stdin: &mut ChildStdin, line: &str) {
    stdin.write_all(line.as_bytes()).expect("write stdin");
    stdin.flush().expect("flush stdin");
}

/// Sends `sig` to the process group led by `child` (as Ctrl-C would).
fn kill_group(child: &Child, sig: libc::c_int) {
    let pgid = child.id() as libc::pid_t;
    // SAFETY: plain kill(2) on the test's own child process group.
    assert_eq!(unsafe { libc::kill(-pgid, sig) }, 0);
}

fn finish(child: Child, stdin: ChildStdin) -> Output {
    drop(stdin);
    child.wait_with_output().expect("wait oxsh")
}

fn s(b: &[u8]) -> String {
    String::from_utf8_lossy(b).into_owned()
}

/// Waits until the shell has written `started\n` to stdout, so that the
/// command after it is running when the test sends a signal.
fn wait_started(child: &mut Child) {
    let mut buf = [0u8; 8];
    child
        .stdout
        .as_mut()
        .expect("stdout")
        .read_exact(&mut buf)
        .expect("read stdout");
    assert_eq!(&buf, b"started\n");
    // Give `echo` time to return and the next command time to start.
    sleep(Duration::from_millis(100));
}

#[test]
fn issue_81_sigint_interrupts_only_running_command() {
    let (mut child, mut stdin) = start_interactive();
    let start = Instant::now();
    send(&mut stdin, "echo started; sleep 10\n");
    wait_started(&mut child);
    kill_group(&child, libc::SIGINT);
    send(&mut stdin, "echo alive\n");
    let o = finish(child, stdin);
    assert!(
        start.elapsed() < Duration::from_secs(5),
        "sleep was not interrupted"
    );
    assert_eq!(s(&o.stdout), "alive\n");
    assert_eq!(o.status.code(), Some(0));
}

#[test]
fn issue_81_sigint_abandons_rest_of_list() {
    let (mut child, mut stdin) = start_interactive();
    send(&mut stdin, "echo started; sleep 3; echo after\n");
    wait_started(&mut child);
    kill_group(&child, libc::SIGINT);
    let o = finish(child, stdin);
    assert_eq!(s(&o.stdout), "");
    // The interrupted command line is the last one, so its status 130 is
    // the shell's exit status at end of input.
    assert_eq!(o.status.code(), Some(130));
}

#[test]
fn issue_81_sigint_breaks_out_of_loop() {
    let (mut child, mut stdin) = start_interactive();
    let start = Instant::now();
    send(
        &mut stdin,
        "echo started; while true; do sleep 1; done; echo loopend\n",
    );
    wait_started(&mut child);
    kill_group(&child, libc::SIGINT);
    send(&mut stdin, "echo alive\n");
    let o = finish(child, stdin);
    assert!(
        start.elapsed() < Duration::from_secs(5),
        "loop was not interrupted"
    );
    assert_eq!(s(&o.stdout), "alive\n");
    assert_eq!(o.status.code(), Some(0));
}

#[test]
fn issue_81_non_interactive_list_continues_after_child_sigint() {
    let script = std::env::temp_dir().join(format!("oxsh-issue-81-{}.sh", std::process::id()));
    std::fs::write(&script, "kill -INT $$\n").expect("write script");
    let o = Command::new(env!("CARGO_BIN_EXE_oxsh"))
        .args(["-c", &format!("sh {}; echo after $?", script.display())])
        .output()
        .expect("failed to run oxsh");
    let _ = std::fs::remove_file(&script);
    assert_eq!(s(&o.stdout), "after 130\n");
    assert_eq!(o.status.code(), Some(0));
}

#[test]
fn issue_81_shell_survives_sigint_sigquit_sigterm_at_prompt() {
    let (child, mut stdin) = start_interactive();
    for sig in [libc::SIGQUIT, libc::SIGTERM] {
        kill_group(&child, sig);
        sleep(Duration::from_millis(100));
    }
    send(&mut stdin, "echo one\n");
    sleep(Duration::from_millis(200));
    kill_group(&child, libc::SIGINT);
    sleep(Duration::from_millis(200));
    send(&mut stdin, "echo two\n");
    let o = finish(child, stdin);
    assert_eq!(s(&o.stdout), "one\ntwo\n");
    // Ctrl-C at the prompt starts a new line and a new prompt.
    assert_eq!(s(&o.stderr), "$ \n$ $ \n");
    assert_eq!(o.status.code(), Some(0));
}

#[test]
fn issue_81_sigint_at_prompt_discards_partial_line() {
    let (child, mut stdin) = start_interactive();
    send(&mut stdin, "echo partial");
    sleep(Duration::from_millis(200));
    kill_group(&child, libc::SIGINT);
    sleep(Duration::from_millis(200));
    send(&mut stdin, "echo whole\n");
    let o = finish(child, stdin);
    assert_eq!(s(&o.stdout), "whole\n");
    assert_eq!(o.status.code(), Some(0));
}

#[test]
fn issue_81_children_get_default_signal_actions() {
    let (child, mut stdin) = start_interactive();
    send(&mut stdin, "grep Sig /proc/self/status\n");
    let o = finish(child, stdin);
    let out = s(&o.stdout);
    for name in ["SigIgn:", "SigCgt:"] {
        let line = out
            .lines()
            .find(|l| l.starts_with(name))
            .unwrap_or_else(|| panic!("{name} missing in {out:?}"));
        let mask = u64::from_str_radix(line[name.len()..].trim(), 16).expect("hex mask");
        for sig in [libc::SIGINT, libc::SIGQUIT, libc::SIGTERM] {
            assert_eq!(mask & (1 << (sig - 1)), 0, "{name} has signal {sig}");
        }
    }
    assert_eq!(o.status.code(), Some(0));
}
