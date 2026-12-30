//! Read-eval loop over standard input (POSIX.1-2017 XCU sh: STDIN).
//!
//! Input is read one byte at a time so that commands which read standard
//! input themselves see everything after the current line.

use std::fs::File;
use std::io::{self, Read, Write};
use std::os::fd::AsFd;

use crate::vars::Variables;
use crate::{exec, parser, signal};

/// The default primary prompt (PS1) until shell variables are available.
const PROMPT: &str = "$ ";

/// Reads and executes commands from standard input until end of file.
///
/// When `interactive` is set, a prompt is written to standard error before
/// each line and a newline is written at end of file. Returns the exit status
/// of the last command executed.
pub fn run(interactive: bool) -> i32 {
    let mut input = match stdin_unbuffered() {
        Ok(f) => f,
        Err(e) => {
            eprintln!("oxsh: stdin: {e}");
            return 2;
        }
    };
    if interactive && let Err(e) = signal::init_interactive() {
        eprintln!("oxsh: signals: {e}");
    }
    let mut status = 0;
    let mut vars = Variables::from_env();
    loop {
        if interactive {
            prompt(PROMPT);
        }
        let line = match read_command(&mut input) {
            Ok(Some(line)) => line,
            Ok(None) => break,
            // Ctrl-C at the prompt discards the partial line (XCU sh
            // ASYNCHRONOUS EVENTS: SIGINT does not terminate the shell).
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {
                prompt("\n");
                continue;
            }
            Err(e) => {
                eprintln!("oxsh: stdin: {e}");
                return 2;
            }
        };
        if line.trim().is_empty() {
            continue;
        }
        match parser::parse(&line) {
            Ok(list) => status = exec::run_list(&list, &mut vars),
            Err(e) => {
                eprintln!("oxsh: {e}");
                status = 2;
                if !interactive {
                    return status;
                }
            }
        }
    }
    if interactive {
        prompt("\n");
    }
    status
}

/// Duplicates fd 0 so it can be read without std's internal buffering.
fn stdin_unbuffered() -> io::Result<File> {
    Ok(File::from(io::stdin().as_fd().try_clone_to_owned()?))
}

fn prompt(s: &str) {
    let mut err = io::stderr();
    // A failed prompt write is not fatal; the shell keeps reading input.
    let _ = err.write_all(s.as_bytes());
    let _ = err.flush();
}

/// Reads the next command line, keeping SIGINT state consistent with it.
fn read_command(input: &mut impl Read) -> io::Result<Option<String>> {
    // A SIGINT that interrupted the previous command is already handled.
    signal::take_interrupt();
    let line = read_line(input)?;
    if line.is_some() {
        // A SIGINT that arrived after the flag was cleared but before `read`
        // blocked did not interrupt the read, so the line was typed after
        // it. Clear the flag so the line runs instead of being cut short
        // with status 130.
        signal::take_interrupt();
    }
    Ok(line)
}

/// Reads one line including its newline. Returns `None` at end of file
/// with no pending input; a final line without a newline is returned as is.
fn read_line(input: &mut impl Read) -> io::Result<Option<String>> {
    let mut buf = Vec::new();
    let mut byte = [0u8; 1];
    loop {
        match input.read(&mut byte) {
            Ok(0) => break,
            Ok(_) => {
                buf.push(byte[0]);
                if byte[0] == b'\n' {
                    break;
                }
            }
            // Only an interrupt from SIGINT abandons the line.
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {
                if signal::take_interrupt() {
                    return Err(e);
                }
            }
            Err(e) => return Err(e),
        }
    }
    if buf.is_empty() {
        return Ok(None);
    }
    Ok(Some(String::from_utf8_lossy(&buf).into_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn issue_1_read_line_splits_on_newline() {
        let mut input: &[u8] = b"echo a\n\necho b";
        assert_eq!(read_line(&mut input).unwrap().as_deref(), Some("echo a\n"));
        assert_eq!(read_line(&mut input).unwrap().as_deref(), Some("\n"));
        assert_eq!(read_line(&mut input).unwrap().as_deref(), Some("echo b"));
        assert_eq!(read_line(&mut input).unwrap(), None);
    }

    /// Delivers its bytes, but first records a SIGINT as if it arrived just
    /// before `read` blocked (so the read itself was not interrupted).
    struct LateSigint<'a>(&'a [u8], bool);

    impl Read for LateSigint<'_> {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            if !self.1 {
                self.1 = true;
                signal::set_interrupted_for_test();
            }
            self.0.read(buf)
        }
    }

    #[test]
    fn issue_81_sigint_before_read_does_not_cut_short_next_line() {
        let mut input = LateSigint(b"echo a\n", false);
        let line = read_command(&mut input).unwrap();
        assert_eq!(line.as_deref(), Some("echo a\n"));
        assert!(!signal::interrupted(), "the line would end with status 130");
    }
}
