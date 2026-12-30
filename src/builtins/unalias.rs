//! The `unalias` built-in (XCU `unalias`).

use super::alias;

/// `unalias -a` removes every alias; `unalias name...` removes the named
/// ones, failing for any that is not defined. Any other option is an error
/// (exit status 2).
pub fn run(args: &[String]) -> i32 {
    let names = match args.first().map(String::as_str) {
        Some("-a") => {
            alias::clear();
            return 0;
        }
        Some("--") => &args[1..],
        Some(arg) if arg.len() > 1 && arg.starts_with('-') => {
            eprintln!("oxsh: unalias: {arg}: invalid option");
            return 2;
        }
        _ => args,
    };
    let mut status = 0;
    for name in names {
        if !alias::remove(name) {
            eprintln!("oxsh: unalias: {name} not found");
            status = 1;
        }
    }
    status
}
