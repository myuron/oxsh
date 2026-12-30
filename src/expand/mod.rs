//! Word expansion (XCU 2.6).
//!
//! Only `$?`, `$!` and the unbraced form `$name` are expanded so far; the rest of
//! parameter expansion arrives with #26 and quote removal with #35.
//! Pathname expansion (#34) is in [`glob`].

pub mod glob;
pub mod pattern;

use crate::vars::Variables;

/// Replaces each unquoted or double-quoted `$?` in `word` with `status`
/// and each `$!` with the last background PID, or nothing when none
/// (XCU 2.5.2), and each `$name` with the value of the variable `name`, or
/// nothing when it is unset (XCU 2.6.2). Text inside single quotes and
/// backslash-escaped `$` are left untouched.
pub fn expand_parameters(word: &str, status: i32, vars: &Variables) -> String {
    let mut out = String::with_capacity(word.len());
    let mut chars = word.chars().peekable();
    let mut in_single = false;
    let mut in_double = false;
    while let Some(c) = chars.next() {
        match c {
            '\'' if !in_double => in_single = !in_single,
            '"' if !in_single => in_double = !in_double,
            '\\' if !in_single => {
                out.push(c);
                if let Some(next) = chars.next() {
                    out.push(next);
                }
                continue;
            }
            '$' if !in_single && chars.peek() == Some(&'?') => {
                chars.next();
                out.push_str(&status.to_string());
                continue;
            }
            '$' if !in_single && chars.peek() == Some(&'!') => {
                chars.next();
                if let Some(pid) = vars.last_bg_pid() {
                    out.push_str(&pid.to_string());
                }
                continue;
            }
            '$' if !in_single && chars.peek().is_some_and(|&n| is_name_start(n)) => {
                let mut name = String::new();
                while let Some(&n) = chars.peek() {
                    if !is_name_char(n) {
                        break;
                    }
                    name.push(n);
                    chars.next();
                }
                out.push_str(vars.get(&name).unwrap_or(""));
                continue;
            }
            _ => {}
        }
        out.push(c);
    }
    out
}

fn is_name_start(c: char) -> bool {
    c == '_' || c.is_ascii_alphabetic()
}

fn is_name_char(c: char) -> bool {
    c == '_' || c.is_ascii_alphanumeric()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn expand_exit_status(word: &str, status: i32) -> String {
        expand_parameters(word, status, &Variables::new())
    }

    #[test]
    fn issue_10_expands_dollar_question() {
        assert_eq!(expand_exit_status("$?", 1), "1");
        assert_eq!(expand_exit_status("a$?$?b", 127), "a127127b");
        assert_eq!(expand_exit_status("\"$?\"", 3), "\"3\"");
    }

    #[test]
    fn issue_10_leaves_quoted_and_escaped_alone() {
        assert_eq!(expand_exit_status("'$?'", 1), "'$?'");
        assert_eq!(expand_exit_status("\\$?", 1), "\\$?");
        assert_eq!(expand_exit_status("\"'\"$?", 2), "\"'\"2");
    }

    #[test]
    fn issue_15_expands_dollar_bang() {
        let mut set = Variables::new();
        set.set_last_bg_pid(42);
        assert_eq!(expand_parameters("$!", 0, &set), "42");
        assert_eq!(expand_parameters("a$!b", 0, &Variables::new()), "ab");
        assert_eq!(expand_parameters("'$!'", 0, &set), "'$!'");
        assert_eq!(expand_parameters("\\$!", 0, &set), "\\$!");
        assert_eq!(expand_parameters("\"$!\"", 0, &set), "\"42\"");
    }

    #[test]
    fn issue_22_expands_variables() {
        let mut vars = Variables::new();
        vars.set("A", "1".into());
        vars.set("A_b2", "x".into());
        assert_eq!(expand_parameters("$A", 0, &vars), "1");
        assert_eq!(expand_parameters("[$A]\"$A\"", 0, &vars), "[1]\"1\"");
        assert_eq!(expand_parameters("$A_b2-$A", 0, &vars), "x-1");
        assert_eq!(expand_parameters("$unset.", 0, &vars), ".");
        assert_eq!(expand_parameters("'$A'\\$A$", 0, &vars), "'$A'\\$A$");
        assert_eq!(expand_parameters("$1$", 0, &vars), "$1$");
    }
}
