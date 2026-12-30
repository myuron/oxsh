//! Word expansion (XCU 2.6).
//!
//! Only `$?`, the unbraced form `$name` and command substitution are
//! expanded so far; the rest of parameter expansion arrives with #26, field
//! splitting with #33 and quote removal with #35. Pathname expansion (#34)
//! is in [`glob`].

pub mod glob;
pub mod pattern;

mod command_subst;

use std::os::fd::BorrowedFd;

use crate::lexer::{scan_backquote, scan_dollar_paren};
use crate::vars::Variables;

/// Replaces each unquoted or double-quoted `$?` in `word` with `status`
/// (XCU 2.5.2), each `$name` with the value of the variable `name`, or
/// nothing when it is unset (XCU 2.6.2), and each `$(...)` and `` `...` ``
/// with the output of the command run in a subshell that sees `status` and
/// `vars` (XCU 2.6.3). Text inside single quotes and backslash-escaped
/// characters are left untouched. `$((` is left for arithmetic expansion
/// (#32).
pub fn expand_parameters(word: &str, status: i32, vars: &Variables) -> String {
    expand_word_with_stdin(word, status, vars, None)
}

/// Like [`expand_parameters`], but command substitutions read `stdin`
/// instead of the shell's standard input. Used for pipeline stages, whose
/// words are expanded once the stage's input pipe exists (XCU 2.9.2).
pub fn expand_word_with_stdin(
    word: &str,
    status: i32,
    vars: &Variables,
    stdin: Option<BorrowedFd<'_>>,
) -> String {
    expand_word_status(word, status, vars, stdin).0
}

/// Like [`expand_word_with_stdin`], but also returns the exit status of the
/// last command substitution performed, if any (XCU 2.9.1).
pub fn expand_word_status(
    word: &str,
    status: i32,
    vars: &Variables,
    stdin: Option<BorrowedFd<'_>>,
) -> (String, Option<i32>) {
    let mut subst_status = None;
    let mut out = String::with_capacity(word.len());
    let mut in_single = false;
    let mut in_double = false;
    let mut i = 0;
    while let Some(c) = word[i..].chars().next() {
        let rest = &word[i..];
        match c {
            '\'' if !in_double => in_single = !in_single,
            '"' if !in_single => in_double = !in_double,
            '\\' if !in_single => {
                let len = 1 + rest[1..].chars().next().map_or(0, char::len_utf8);
                out.push_str(&rest[..len]);
                i += len;
                continue;
            }
            '$' if !in_single && rest[1..].starts_with('?') => {
                out.push_str(&status.to_string());
                i += 2;
                continue;
            }
            '$' if !in_single && rest[1..].starts_with('(') && !rest[2..].starts_with('(') => {
                if let Some(len) = scan_dollar_paren(rest) {
                    let script = &rest[2..len - 1];
                    let (text, s) = command_subst::substitute(script, status, vars, stdin);
                    out.push_str(&text);
                    subst_status = Some(s);
                    i += len;
                    continue;
                }
            }
            '`' if !in_single => {
                if let Some(len) = scan_backquote(rest) {
                    let script = command_subst::unescape_backquoted(&rest[1..len - 1]);
                    let (text, s) = command_subst::substitute(&script, status, vars, stdin);
                    out.push_str(&text);
                    subst_status = Some(s);
                    i += len;
                    continue;
                }
            }
            '$' if !in_single && rest[1..].chars().next().is_some_and(is_name_start) => {
                let len = 1 + rest[1..]
                    .find(|n: char| !is_name_char(n))
                    .unwrap_or(rest.len() - 1);
                out.push_str(vars.get(&rest[1..len]).unwrap_or(""));
                i += len;
                continue;
            }
            _ => {}
        }
        out.push(c);
        i += c.len_utf8();
    }
    (out, subst_status)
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
    fn issue_31_leaves_quoted_and_arithmetic_alone() {
        assert_eq!(expand_exit_status("'$(echo hi)'", 0), "'$(echo hi)'");
        assert_eq!(expand_exit_status("'`echo hi`'", 0), "'`echo hi`'");
        assert_eq!(expand_exit_status("\\$(x", 0), "\\$(x");
        assert_eq!(expand_exit_status("$((1))", 0), "$((1))");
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
