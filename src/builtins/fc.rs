//! The `fc` built-in (POSIX.1-2017 XCU fc): list, edit and re-execute
//! commands from the history list.
//!
//! `fc` runs from the interactive shell, so the newest history entry is the
//! line containing `fc` itself; `-1` names the entry before it. That entry
//! is replaced by the command that `fc` re-executes.

use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::os::unix::process::ExitStatusExt;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::history::{self, History};
use crate::{exec, parser};

/// Editor used when neither `-e` nor FCEDIT is given.
const DEFAULT_EDITOR: &str = "ed";

/// Deepest nesting of `fc` re-executing commands that run `fc` (as dash).
const MAX_DEPTH: usize = 50;

/// Current nesting of commands run by `fc`.
static DEPTH: AtomicUsize = AtomicUsize::new(0);

#[derive(Debug, Default, PartialEq, Eq)]
struct Options {
    list: bool,
    no_numbers: bool,
    reverse: bool,
    reexec: bool,
    editor: Option<String>,
    operands: Vec<String>,
}

/// Result of editing commands.
enum Edited {
    /// The editor succeeded; run this.
    Command(String),
    /// The editor failed with this status; run nothing.
    Failed(i32),
}

/// Runs `fc` with `args`.
pub fn fc(args: &[String], last_status: i32) -> i32 {
    match run(args, last_status) {
        Ok(status) => status,
        Err(msg) => {
            eprintln!("oxsh: fc: {msg}");
            2
        }
    }
}

fn run(args: &[String], last_status: i32) -> Result<i32, String> {
    let opts = parse_options(args)?;
    let history = history::snapshot().ok_or("history not active")?;
    if opts.list {
        return list(&history, &opts);
    }
    let command = if opts.reexec {
        reexec_command(&history, &opts.operands)?
    } else {
        match edit(&history, &opts)? {
            Edited::Command(command) => command,
            Edited::Failed(status) => {
                // Nothing is run, so the `fc` command is not kept either.
                history::remove_newest();
                return Ok(status);
            }
        }
    };
    if DEPTH.load(Ordering::Relaxed) >= MAX_DEPTH {
        return Err("called recursively too many times".to_string());
    }
    DEPTH.fetch_add(1, Ordering::Relaxed);
    let status = execute(&command, last_status);
    DEPTH.fetch_sub(1, Ordering::Relaxed);
    Ok(status)
}

fn parse_options(args: &[String]) -> Result<Options, String> {
    let mut opts = Options::default();
    let mut i = 0;
    while let Some(arg) = args.get(i) {
        let Some(flags) = arg.strip_prefix('-') else {
            break;
        };
        // A negative number is an operand, not an option.
        if flags.is_empty() || flags.starts_with(|c: char| c.is_ascii_digit()) {
            break;
        }
        i += 1;
        if flags == "-" {
            break;
        }
        for (pos, c) in flags.char_indices() {
            match c {
                'l' => opts.list = true,
                'n' => opts.no_numbers = true,
                'r' => opts.reverse = true,
                's' => opts.reexec = true,
                'e' => {
                    let rest = &flags[pos + 1..];
                    let editor = if rest.is_empty() {
                        let editor = args.get(i).ok_or("-e: option requires an argument")?;
                        i += 1;
                        editor.clone()
                    } else {
                        rest.to_string()
                    };
                    opts.editor = Some(editor);
                    break;
                }
                _ => return Err(format!("-{c}: invalid option")),
            }
        }
    }
    opts.operands = args[i..].to_vec();
    if opts.operands.len() > 2 {
        return Err("too many arguments".to_string());
    }
    Ok(opts)
}

/// Resolves a `first` / `last` operand to a command number, which may lie
/// outside the list. A string names the most recent previous command that
/// begins with it.
fn resolve(history: &History, spec: &str) -> Result<i64, String> {
    let current = history.newest() as i64;
    if let Ok(n) = spec.parse::<i64>() {
        return Ok(if n < 0 { current + n } else { n });
    }
    (history.oldest()..history.newest())
        .rev()
        .find(|&n| history.get(n).is_some_and(|c| c.starts_with(spec)))
        .map(|n| n as i64)
        .ok_or_else(|| format!("{spec}: no command found"))
}

/// Command numbers from `first` to `last`, clamped to the previous
/// commands, in reverse order if `first` is newer than `last` or `reverse`.
fn range(history: &History, first: &str, last: &str, reverse: bool) -> Result<Vec<usize>, String> {
    let (first, last) = (resolve(history, first)?, resolve(history, last)?);
    let oldest = history.oldest() as i64;
    let newest = history.newest() as i64 - 1;
    if newest < oldest {
        return Ok(Vec::new());
    }
    let clamp = |n: i64| n.clamp(oldest, newest) as usize;
    let mut numbers: Vec<usize> = (clamp(first.min(last))..=clamp(first.max(last))).collect();
    if reverse || first > last {
        numbers.reverse();
    }
    Ok(numbers)
}

/// `fc -l`: writes the selected commands to standard output.
fn list(history: &History, opts: &Options) -> Result<i32, String> {
    let first = opts.operands.first().map_or("-16", String::as_str);
    let last = opts.operands.get(1).map_or("-1", String::as_str);
    let mut out = String::new();
    for n in range(history, first, last, opts.reverse)? {
        let Some(command) = history.get(n) else {
            continue;
        };
        for (i, line) in command.split('\n').enumerate() {
            if i == 0 && !opts.no_numbers {
                out.push_str(&n.to_string());
            }
            out.push('\t');
            out.push_str(line);
            out.push('\n');
        }
    }
    let mut stdout = std::io::stdout().lock();
    stdout
        .write_all(out.as_bytes())
        .and_then(|()| stdout.flush())
        .map_err(|e| format!("write error: {e}"))?;
    Ok(0)
}

/// `fc -s [old=new] [first]`: the command to re-execute.
fn reexec_command(history: &History, operands: &[String]) -> Result<String, String> {
    let mut operands = operands;
    let mut substitution = None;
    if let Some((first, rest)) = operands.split_first()
        && let Some(pair) = first.split_once('=')
    {
        substitution = Some(pair);
        operands = rest;
    }
    if operands.len() > 1 {
        return Err("too many arguments".to_string());
    }
    let spec = operands.first().map_or("-1", String::as_str);
    let command = usize::try_from(resolve(history, spec)?)
        .ok()
        .filter(|&n| n < history.newest())
        .and_then(|n| history.get(n))
        .ok_or_else(|| format!("{spec}: no command found"))?;
    Ok(match substitution {
        Some((old, new)) if !old.is_empty() => command.replacen(old, new, 1),
        _ => command.to_string(),
    })
}

/// `fc [-r] [-e editor] [first [last]]`: lets the user edit the selected
/// commands in a temporary file.
fn edit(history: &History, opts: &Options) -> Result<Edited, String> {
    let first = opts.operands.first().map_or("-1", String::as_str);
    let last = opts.operands.get(1).map_or(first, String::as_str);
    let numbers = range(history, first, last, opts.reverse)?;
    if numbers.is_empty() {
        return Err("no command found".to_string());
    }
    let mut text = String::new();
    for command in numbers.into_iter().filter_map(|n| history.get(n)) {
        text.push_str(command);
        text.push('\n');
    }
    let editor = opts
        .editor
        .clone()
        .or_else(|| std::env::var("FCEDIT").ok().filter(|e| !e.is_empty()))
        .unwrap_or_else(|| DEFAULT_EDITOR.to_string());
    let path = temp_path();
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&path)
        .and_then(|mut f| f.write_all(text.as_bytes()))
        .map_err(|e| format!("{}: {e}", path.display()))?;
    let _ = std::io::stdout().flush();
    let result = match Command::new(&editor).arg(&path).status() {
        Err(e) => Err(format!("{editor}: {e}")),
        Ok(status) if !status.success() => Ok(Edited::Failed(
            status
                .code()
                .unwrap_or_else(|| 128 + status.signal().unwrap_or(0)),
        )),
        Ok(_) => std::fs::read_to_string(&path)
            .map(|text| Edited::Command(text.trim_end_matches('\n').to_string()))
            .map_err(|e| format!("{}: {e}", path.display())),
    };
    let _ = std::fs::remove_file(&path);
    result
}

/// A path for a new temporary file to edit commands in.
fn temp_path() -> PathBuf {
    static COUNT: AtomicUsize = AtomicUsize::new(0);
    let n = COUNT.fetch_add(1, Ordering::Relaxed);
    std::env::temp_dir().join(format!("oxsh-fc-{}-{n}", std::process::id()))
}

/// Echoes `command` to standard error, enters it into the history in place
/// of the `fc` command and runs it.
fn execute(command: &str, last_status: i32) -> i32 {
    eprintln!("{command}");
    history::replace_newest(command);
    match parser::parse(command) {
        Ok(list) => exec::run_list_from(&list, last_status),
        Err(e) => {
            eprintln!("oxsh: {e}");
            2
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    fn history(commands: &[&str]) -> History {
        let mut h = History::new(100, None);
        for c in commands {
            h.add(c);
        }
        h
    }

    #[test]
    fn issue_85_parse_options() {
        let o = parse_options(&args(&["-lnr", "-5", "x"])).expect("options");
        assert!(o.list && o.no_numbers && o.reverse && !o.reexec);
        assert_eq!(o.operands, args(&["-5", "x"]));
        let o = parse_options(&args(&["-evi", "1"])).expect("options");
        assert_eq!(o.editor.as_deref(), Some("vi"));
        let o = parse_options(&args(&["-e", "vi", "--", "-x"])).expect("options");
        assert_eq!(
            (o.editor.as_deref(), o.operands),
            (Some("vi"), args(&["-x"]))
        );
        assert!(parse_options(&args(&["-e"])).is_err());
        assert!(parse_options(&args(&["-x"])).is_err());
        assert!(parse_options(&args(&["1", "2", "3"])).is_err());
    }

    #[test]
    fn issue_85_resolve_and_range() {
        let h = history(&["echo a", "ls", "echo b", "fc"]);
        assert_eq!(resolve(&h, "-1"), Ok(3));
        assert_eq!(resolve(&h, "2"), Ok(2));
        assert_eq!(resolve(&h, "ec"), Ok(3));
        assert_eq!(resolve(&h, "fc"), Err("fc: no command found".to_string()));
        assert_eq!(range(&h, "-16", "-1", false), Ok(vec![1, 2, 3]));
        assert_eq!(range(&h, "3", "1", false), Ok(vec![3, 2, 1]));
        assert_eq!(range(&h, "0", "99", true), Ok(vec![3, 2, 1]));
        assert_eq!(range(&history(&["fc"]), "-1", "-1", false), Ok(vec![]));
    }

    #[test]
    fn issue_85_reexec_substitutes_first_occurrence() {
        let h = history(&["echo aa", "fc -s"]);
        assert_eq!(reexec_command(&h, &args(&[])), Ok("echo aa".to_string()));
        assert_eq!(
            reexec_command(&h, &args(&["a=b", "1"])),
            Ok("echo ba".to_string())
        );
        assert!(reexec_command(&h, &args(&["2"])).is_err());
    }
}
