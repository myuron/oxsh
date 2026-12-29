//! Word expansion (XCU 2.6).
//!
//! Only the special parameter `?` and command substitution are expanded so
//! far; full parameter expansion arrives with #26, field splitting with #33
//! and quote removal with #35. Pathname expansion (#34) is in [`glob`].

pub mod glob;
pub mod pattern;

mod command_subst;

use std::os::fd::BorrowedFd;

use crate::lexer::{scan_backquote, scan_dollar_paren};

/// Expands each unquoted or double-quoted `$?` (XCU 2.5.2), `$(...)` and
/// `` `...` `` (XCU 2.6.3) in `word`; `status` is the value of `$?`, also in
/// the substitution's subshell. Text inside single quotes and
/// backslash-escaped characters are left untouched. `$((` is left for
/// arithmetic expansion (#32).
pub fn expand_word(word: &str, status: i32) -> String {
    expand_word_with_stdin(word, status, None)
}

/// Like [`expand_word`], but command substitutions read `stdin` instead of
/// the shell's standard input. Used for pipeline stages, whose words are
/// expanded once the stage's input pipe exists (XCU 2.9.2).
pub fn expand_word_with_stdin(word: &str, status: i32, stdin: Option<BorrowedFd<'_>>) -> String {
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
                    out.push_str(&command_subst::substitute(&rest[2..len - 1], status, stdin));
                    i += len;
                    continue;
                }
            }
            '`' if !in_single => {
                if let Some(len) = scan_backquote(rest) {
                    let script = command_subst::unescape_backquoted(&rest[1..len - 1]);
                    out.push_str(&command_subst::substitute(&script, status, stdin));
                    i += len;
                    continue;
                }
            }
            _ => {}
        }
        out.push(c);
        i += c.len_utf8();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn issue_10_expands_dollar_question() {
        assert_eq!(expand_word("$?", 1), "1");
        assert_eq!(expand_word("a$?$?b", 127), "a127127b");
        assert_eq!(expand_word("\"$?\"", 3), "\"3\"");
    }

    #[test]
    fn issue_10_leaves_quoted_and_escaped_alone() {
        assert_eq!(expand_word("'$?'", 1), "'$?'");
        assert_eq!(expand_word("\\$?", 1), "\\$?");
        assert_eq!(expand_word("$x", 1), "$x");
        assert_eq!(expand_word("\"'\"$?", 2), "\"'\"2");
    }

    #[test]
    fn issue_31_leaves_quoted_and_arithmetic_alone() {
        assert_eq!(expand_word("'$(echo hi)'", 0), "'$(echo hi)'");
        assert_eq!(expand_word("'`echo hi`'", 0), "'`echo hi`'");
        assert_eq!(expand_word("\\$(x", 0), "\\$(x");
        assert_eq!(expand_word("$((1))", 0), "$((1))");
    }
}
