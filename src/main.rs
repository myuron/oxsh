use std::process::ExitCode;

use oxsh::{exec, parser};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    // Minimal `-c script` handling until the shell entry point (#1) lands.
    let Some(script) = args.get(1).filter(|a| *a == "-c").and(args.get(2)) else {
        eprintln!("oxsh: usage: oxsh -c script");
        return ExitCode::from(2);
    };
    let status = match parser::parse(script) {
        Ok(list) => exec::run_list(&list),
        Err(e) => {
            eprintln!("oxsh: {e}");
            2
        }
    };
    ExitCode::from((status & 0xff) as u8)
}
