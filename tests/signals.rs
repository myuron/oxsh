//! Integration tests for issue #81: signal handling of the interactive shell.
//!
//! Instead of fixed sleeps, the tests wait for what the shell writes (the
//! prompt on stderr, `started` on stdout) and for the shell to block in
//! `read` (see [`wait_reading`]).

use std::io::{Read, Write};
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Command, Output, Stdio};
use std::thread::sleep;
use std::time::{Duration, Instant};

/// Starts `oxsh -i` in its own process group, like a terminal's foreground
/// job, and waits until it is reading its first line, so its signal
/// handlers are installed.
fn start_interactive() -> (Child, ChildStdin) {
    let mut child = Command::new(env!("CARGO_BIN_EXE_oxsh"))
        .arg("-i")
        .process_group(0)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("failed to run oxsh");
    expect_stderr(&mut child, "$ ");
    wait_reading(&child, 0);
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

fn read_exactly(r: &mut impl Read, want: &str) {
    let mut buf = vec![0u8; want.len()];
    r.read_exact(&mut buf).expect("read output");
    assert_eq!(s(&buf), want);
}

fn expect_stdout(child: &mut Child, want: &str) {
    read_exactly(child.stdout.as_mut().expect("stdout"), want);
}

fn expect_stderr(child: &mut Child, want: &str) {
    read_exactly(child.stderr.as_mut().expect("stderr"), want);
}

/// Waits until the shell has written `started\n` to stdout, so that the
/// command line containing it is running when the test sends a signal.
fn wait_started(child: &mut Child) {
    expect_stdout(child, "started\n");
}

/// Number of bytes the process has read so far (`rchar` in /proc/PID/io).
fn rchar(child: &Child) -> u64 {
    let io = std::fs::read_to_string(format!("/proc/{}/io", child.id())).expect("read /proc io");
    io.lines()
        .find_map(|l| l.strip_prefix("rchar:"))
        .and_then(|v| v.trim().parse().ok())
        .expect("rchar in /proc io")
}

/// Whether the process is sleeping (`S` in /proc/PID/stat).
fn sleeping(child: &Child) -> bool {
    let stat = std::fs::read_to_string(format!("/proc/{}/stat", child.id())).expect("read stat");
    // The state follows the parenthesised command name.
    stat.rsplit_once(") ")
        .is_some_and(|(_, rest)| rest.starts_with('S'))
}

/// Waits until the shell has read at least `min_rchar` bytes and is blocked
/// again. Call it after the prompt was seen, when the shell's only blocking
/// call is the `read` of the command line.
fn wait_reading(child: &Child, min_rchar: u64) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !(rchar(child) >= min_rchar && sleeping(child)) {
        assert!(Instant::now() < deadline, "shell did not block in read");
        sleep(Duration::from_millis(1));
    }
}

/// Writes `body` to a script file unique to this test process and `name`,
/// under Cargo's temporary directory for integration tests.
fn script(name: &str, body: &str) -> PathBuf {
    let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("issue-81-{}-{name}.sh", std::process::id()));
    std::fs::write(&path, body).expect("write script");
    path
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

/// Without job control the shell is in the foreground process group and
/// receives SIGINT itself, so it abandons the line even if the child
/// catches SIGINT and exits 0. dash -i does the same when it has no
/// terminal, and with a terminal under `set +m`. (With job control, `set -m`,
/// dash runs the child in its own process group and decides from the
/// child's status instead; job control is issue #78.)
#[test]
fn issue_81_sigint_abandons_line_even_if_child_traps_it() {
    // The child waits in `wait`, which a trapped SIGINT interrupts at once;
    // a SIGINT that comes before `wait` runs the trap before it.
    let child_script = script(
        "trap-exit-0",
        "trap 'kill $!; exit 0' INT\nsleep 3 >/dev/null 2>&1 &\necho started\nwait\n",
    );
    let (mut child, mut stdin) = start_interactive();
    send(
        &mut stdin,
        &format!("sh {}; echo next\n", child_script.display()),
    );
    wait_started(&mut child);
    kill_group(&child, libc::SIGINT);
    send(&mut stdin, "echo after\n");
    let o = finish(child, stdin);
    let _ = std::fs::remove_file(&child_script);
    assert_eq!(s(&o.stdout), "after\n");
    assert_eq!(o.status.code(), Some(0));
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
    // The child `sh` reads its script from the shell's standard input.
    let mut child = Command::new(env!("CARGO_BIN_EXE_oxsh"))
        .args(["-c", "sh; echo after $?"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("failed to run oxsh");
    let mut stdin = child.stdin.take().expect("stdin");
    send(&mut stdin, "kill -INT $$\n");
    let o = finish(child, stdin);
    assert_eq!(s(&o.stdout), "after 130\n");
    assert_eq!(o.status.code(), Some(0));
}

#[test]
fn issue_81_shell_survives_sigint_sigquit_sigterm_at_prompt() {
    let (mut child, mut stdin) = start_interactive();
    for sig in [libc::SIGQUIT, libc::SIGTERM] {
        kill_group(&child, sig);
    }
    send(&mut stdin, "echo one\n");
    expect_stdout(&mut child, "one\n");
    expect_stderr(&mut child, "$ ");
    wait_reading(&child, 0);
    kill_group(&child, libc::SIGINT);
    // Ctrl-C at the prompt starts a new line and a new prompt.
    expect_stderr(&mut child, "\n$ ");
    send(&mut stdin, "echo two\n");
    let o = finish(child, stdin);
    assert_eq!(s(&o.stdout), "two\n");
    assert_eq!(s(&o.stderr), "$ \n");
    assert_eq!(o.status.code(), Some(0));
}

#[test]
fn issue_81_sigint_at_prompt_discards_partial_line() {
    let (mut child, mut stdin) = start_interactive();
    let before = rchar(&child);
    send(&mut stdin, "echo partial");
    wait_reading(&child, before + "echo partial".len() as u64);
    kill_group(&child, libc::SIGINT);
    expect_stderr(&mut child, "\n$ ");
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
