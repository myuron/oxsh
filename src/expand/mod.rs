//! Word expansion (XCU 2.6).
//!
//! Only the special parameters `?` and `!` are expanded so far; full
//! parameter expansion arrives with #26 and quote removal with #35.

/// Values of the special parameters expanded by [`expand_special`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SpecialParams {
    /// `$?`: exit status of the most recent pipeline.
    pub status: i32,
    /// `$!`: process ID of the most recent background command, if any.
    pub last_bg_pid: Option<u32>,
}

/// Replaces each unquoted or double-quoted `$?` and `$!` in `word` with the
/// values in `params` (XCU 2.5.2). An unset `$!` expands to nothing. Text
/// inside single quotes and backslash-escaped `$` are left untouched.
pub fn expand_special(word: &str, params: &SpecialParams) -> String {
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
                out.push_str(&params.status.to_string());
                continue;
            }
            '$' if !in_single && chars.peek() == Some(&'!') => {
                chars.next();
                if let Some(pid) = params.last_bg_pid {
                    out.push_str(&pid.to_string());
                }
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

    fn expand_exit_status(word: &str, status: i32) -> String {
        expand_special(
            word,
            &SpecialParams {
                status,
                last_bg_pid: None,
            },
        )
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
        assert_eq!(expand_exit_status("$x", 1), "$x");
        assert_eq!(expand_exit_status("\"'\"$?", 2), "\"'\"2");
    }

    #[test]
    fn issue_15_expands_dollar_bang() {
        let set = SpecialParams {
            status: 0,
            last_bg_pid: Some(42),
        };
        assert_eq!(expand_special("$!", &set), "42");
        assert_eq!(expand_special("a$!b", &SpecialParams::default()), "ab");
        assert_eq!(expand_special("'$!'", &set), "'$!'");
        assert_eq!(expand_special("\\$!", &set), "\\$!");
        assert_eq!(expand_special("\"$!\"", &set), "\"42\"");
    }
}
