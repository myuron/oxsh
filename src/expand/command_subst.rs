//! Command substitution (XCU 2.6.3): run a command in a subshell and
//! substitute its standard output, minus trailing newlines.

use std::io::{self, Read, Write};
use std::os::fd::{AsRawFd, BorrowedFd};

use crate::vars::Variables;
use crate::{exec, parser};

/// Runs `script` in a subshell environment whose `$?` is `last_status` and
/// whose variables are a copy of `vars` (XCU 2.12), and
/// returns its standard output with trailing newlines removed. `stdin`, when
/// given, becomes the subshell's standard input (the pipe feeding the
/// pipeline stage being expanded); otherwise the shell's is inherited. Errors are
/// reported on stderr and yield an empty result.
pub fn substitute(
    script: &str,
    last_status: i32,
    vars: &Variables,
    stdin: Option<BorrowedFd<'_>>,
) -> String {
    match capture(script, last_status, vars, stdin) {
        Ok(mut out) => {
            while out.last() == Some(&b'\n') {
                out.pop();
            }
            String::from_utf8_lossy(&out).into_owned()
        }
        Err(e) => {
            eprintln!("oxsh: command substitution: {e}");
            String::new()
        }
    }
}

/// Backquoted form: removes the backslash before `$`, `` ` `` and `\`
/// (XCU 2.6.3) to obtain the command text.
pub fn unescape_backquoted(inner: &str) -> String {
    let mut out = String::with_capacity(inner.len());
    let mut chars = inner.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\\' && matches!(chars.peek(), Some('$' | '`' | '\\')) {
            if let Some(next) = chars.next() {
                out.push(next);
            }
            continue;
        }
        out.push(c);
    }
    out
}

fn capture(
    script: &str,
    last_status: i32,
    vars: &Variables,
    stdin: Option<BorrowedFd<'_>>,
) -> io::Result<Vec<u8>> {
    let (mut reader, writer) = io::pipe()?;
    // Anything still buffered would otherwise be written twice.
    io::stdout().flush()?;
    // SAFETY: the shell is single-threaded, so the child may keep running
    // ordinary Rust code after fork.
    let pid = unsafe { libc::fork() };
    if pid < 0 {
        return Err(io::Error::last_os_error());
    }
    if pid == 0 {
        drop(reader);
        // SAFETY: dup2 on descriptors owned by this process.
        let mut ok = unsafe { libc::dup2(writer.as_raw_fd(), libc::STDOUT_FILENO) } >= 0;
        if let Some(fd) = stdin {
            // SAFETY: dup2 on descriptors owned by this process.
            ok &= unsafe { libc::dup2(fd.as_raw_fd(), libc::STDIN_FILENO) } >= 0;
        }
        drop(writer);
        let status = if ok {
            run(script, last_status, vars)
        } else {
            1
        };
        let _ = io::stdout().flush();
        // SAFETY: terminates the forked child without running the parent's
        // exit handlers.
        unsafe { libc::_exit(status & 0xff) }
    }
    drop(writer);
    let mut out = Vec::new();
    let read = reader.read_to_end(&mut out);
    wait(pid)?;
    read.map(|_| out)
}

fn run(script: &str, last_status: i32, vars: &Variables) -> i32 {
    match parser::parse(script) {
        Ok(list) => exec::run_list_from(&list, last_status, &mut vars.clone()),
        Err(e) => {
            eprintln!("oxsh: {e}");
            2
        }
    }
}

fn wait(pid: libc::pid_t) -> io::Result<()> {
    loop {
        let mut status = 0;
        // SAFETY: waits for the child forked above; `status` is a valid
        // out-pointer.
        if unsafe { libc::waitpid(pid, &mut status, 0) } >= 0 {
            return Ok(());
        }
        let err = io::Error::last_os_error();
        if err.kind() != io::ErrorKind::Interrupted {
            return Err(err);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn issue_31_unescape_backquoted() {
        assert_eq!(unescape_backquoted("echo \\`echo hi\\`"), "echo `echo hi`");
        assert_eq!(unescape_backquoted("a\\$b\\\\c\\d"), "a$b\\c\\d");
    }
}
