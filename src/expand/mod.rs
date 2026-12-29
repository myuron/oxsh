//! Word expansion (XCU 2.6).
//!
//! Only the special parameter `?` is expanded so far; full parameter
//! expansion arrives with #26 and quote removal with #35. Pathname
//! expansion (#34) is in [`glob`].

pub mod glob;
pub mod pattern;

/// Replaces each unquoted or double-quoted `$?` in `word` with `status`
/// (XCU 2.5.2). Text inside single quotes and backslash-escaped `$` are
/// left untouched.
pub fn expand_exit_status(word: &str, status: i32) -> String {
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
            _ => {}
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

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
        assert_eq!(expand_exit_status("$x", 1), "$x");
        assert_eq!(expand_exit_status("\"'\"$?", 2), "\"'\"2");
    }
}
