use std::io::IsTerminal;
use std::process::ExitCode;

use oxsh::vars::Variables;
use oxsh::{exec, expand, parser, repl};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(String::as_str) == Some(exec::REPORT_ERROR_FLAG) {
        return report_error(&args[2..]);
    }
    // Minimal option handling: `-c script`, `script_file`, `-i`, or no
    // operands (read commands from standard input). The file form is needed
    // to run files that execve rejects with ENOEXEC (XCU 2.9.1.1).
    let script = match args.get(1).map(String::as_str) {
        None => {
            let interactive = std::io::stdin().is_terminal() && std::io::stderr().is_terminal();
            return exit(repl::run(interactive));
        }
        Some("-i") if args.len() == 2 => return exit(repl::run(true)),
        Some(exec::SUBSHELL_OPTION) => return exit(run_subshell(&args[2..])),
        Some("-c") => match args.get(2) {
            Some(script) => script.clone(),
            None => return usage(),
        },
        Some(file) if !file.starts_with('-') => match std::fs::read_to_string(file) {
            Ok(script) => script,
            Err(e) => {
                eprintln!("oxsh: {file}: {e}");
                return ExitCode::from(127);
            }
        },
        _ => return usage(),
    };
    let mut vars = Variables::from_env();
    let status = match parser::parse(&script) {
        Ok(list) => exec::run_list(&list, &mut vars),
        Err(e) => {
            eprintln!("oxsh: {e}");
            2
        }
    };
    exit(status)
}

/// Runs the `<status> <options> <script> [name=value...]` operands of
/// [`exec::SUBSHELL_OPTION`].
fn run_subshell(args: &[String]) -> i32 {
    let [status, options, script, assignments @ ..] = args else {
        eprintln!("oxsh: {}: bad arguments", exec::SUBSHELL_OPTION);
        return 2;
    };
    let last_status = status.parse().unwrap_or(0);
    expand::glob::set_noglob(options.contains('f'));
    let mut vars = Variables::from_env();
    for assignment in assignments {
        let Some((name, value)) = assignment.split_once('=') else {
            eprintln!("oxsh: {}: bad arguments", exec::SUBSHELL_OPTION);
            return 2;
        };
        vars.set(name, value.to_string());
    }
    match parser::parse(script) {
        Ok(list) => exec::run_list_from(&list, last_status, &mut vars),
        Err(e) => {
            eprintln!("oxsh: {e}");
            2
        }
    }
}

fn exit(status: i32) -> ExitCode {
    ExitCode::from((status & 0xff) as u8)
}

/// Internal mode used by asynchronous lists whose command could not be
/// started: prints `message` to stderr and exits with `status`, so the
/// failure happens in a child process with its own PID (XCU 2.9.3.1).
fn report_error(rest: &[String]) -> ExitCode {
    let (Some(status), Some(message)) = (rest.first(), rest.get(1)) else {
        return usage();
    };
    eprintln!("oxsh: {message}");
    exit(status.parse().unwrap_or(1))
}

fn usage() -> ExitCode {
    eprintln!("oxsh: usage: oxsh [-i] | oxsh -c script | oxsh script_file");
    ExitCode::from(2)
}
