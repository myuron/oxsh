use std::process::ExitCode;

use oxsh::{exec, parser};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    // Minimal `-c script` and `script_file` handling until the shell entry
    // point (#1) lands. The file form is needed to run files that execve
    // rejects with ENOEXEC (XCU 2.9.1.1).
    let script = match args.get(1).map(String::as_str) {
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
    let status = match parser::parse(&script) {
        Ok(list) => exec::run_list(&list),
        Err(e) => {
            eprintln!("oxsh: {e}");
            2
        }
    };
    ExitCode::from((status & 0xff) as u8)
}

fn usage() -> ExitCode {
    eprintln!("oxsh: usage: oxsh -c script | oxsh script_file");
    ExitCode::from(2)
}
