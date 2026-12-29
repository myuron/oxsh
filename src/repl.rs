//! Read-eval loop over standard input (POSIX.1-2017 XCU sh: STDIN).
//!
//! Input is read one byte at a time so that commands which read standard
//! input themselves see everything after the current line.

use std::fs::File;
use std::io::{self, Read, Write};
use std::os::fd::AsFd;

use crate::{exec, history, parser};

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
    if interactive {
        history::init();
    }
    let mut status = 0;
    loop {
        if interactive {
            prompt(PROMPT);
        }
        let line = match read_line(&mut input) {
            Ok(Some(line)) => line,
            Ok(None) => break,
            Err(e) => {
                eprintln!("oxsh: stdin: {e}");
                return 2;
            }
        };
        if line.trim().is_empty() {
            continue;
        }
        // The line is in the history while it runs, so that `fc` sees it
        // as the current command (and may replace it).
        history::add(&line);
        match parser::parse(&line) {
            Ok(list) => status = exec::run_list(&list),
            Err(e) => {
                eprintln!("oxsh: {e}");
                status = 2;
                if !interactive {
                    return status;
                }
            }
        }
        history::save();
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
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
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
}
