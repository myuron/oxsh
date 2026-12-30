//! Recognition of command substitutions inside words (XCU 2.3 rule 5,
//! XCU 2.6.3).
//!
//! The lexer only needs to find where a `$(...)` or `` `...` `` ends so that
//! blanks and operators inside it do not split the word; the text is kept
//! verbatim and parsed again when the substitution is expanded.

/// Returns the byte length of the `$(...)` at the start of `rest` (which must
/// begin with `$(`), including the closing `)`, or `None` if it is
/// unterminated.
///
/// Parentheses are balanced while skipping quoted text, escapes and nested
/// backquotes. A `)` that ends an unparenthesized `case` pattern is not
/// recognized yet (that needs the full grammar).
pub fn scan_dollar_paren(rest: &str) -> Option<usize> {
    let mut depth = 1usize;
    let mut i = 2;
    while let Some(c) = rest[i..].chars().next() {
        match c {
            '\\' => i += 1 + rest[i + 1..].chars().next().map_or(0, char::len_utf8),
            '\'' => i += 2 + rest[i + 1..].find('\'')?,
            '"' => i += scan_double_quoted_len(&rest[i..])?,
            '`' => i += scan_backquote(&rest[i..])?,
            '(' => {
                depth += 1;
                i += 1;
            }
            ')' => {
                depth -= 1;
                i += 1;
                if depth == 0 {
                    return Some(i);
                }
            }
            _ => i += c.len_utf8(),
        }
    }
    None
}

/// Returns the byte length of the `` `...` `` at the start of `rest` (which
/// must begin with a backquote), including the closing backquote, or `None`
/// if it is unterminated. A backslash escapes the next character.
pub fn scan_backquote(rest: &str) -> Option<usize> {
    let mut i = 1;
    while let Some(c) = rest[i..].chars().next() {
        match c {
            '\\' => i += 1 + rest[i + 1..].chars().next().map_or(0, char::len_utf8),
            '`' => return Some(i + 1),
            _ => i += c.len_utf8(),
        }
    }
    None
}

/// Returns the byte length of the double-quoted string at the start of
/// `rest`, including both quotes, or `None` if it is unterminated.
fn scan_double_quoted_len(rest: &str) -> Option<usize> {
    let mut i = 1;
    while let Some(c) = rest[i..].chars().next() {
        match c {
            '"' => return Some(i + 1),
            '\\' => i += 1 + rest[i + 1..].chars().next()?.len_utf8(),
            '`' => i += scan_backquote(&rest[i..])?,
            '$' if rest[i + 1..].starts_with('(') => i += scan_dollar_paren(&rest[i..])?,
            _ => i += c.len_utf8(),
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn issue_31_scan_dollar_paren() {
        assert_eq!(scan_dollar_paren("$(echo hi) x"), Some(10));
        assert_eq!(scan_dollar_paren("$(a $(b) c)d"), Some(11));
        assert_eq!(scan_dollar_paren("$(echo \\))x"), Some(10));
        assert_eq!(scan_dollar_paren("$(echo ')')x"), Some(11));
        assert_eq!(scan_dollar_paren("$(echo \")\")x"), Some(11));
        assert_eq!(scan_dollar_paren("$(echo `)`)x"), Some(11));
        assert_eq!(scan_dollar_paren("$((1 + 2))x"), Some(10));
        assert_eq!(scan_dollar_paren("$(echo hi"), None);
        assert_eq!(scan_dollar_paren("$(echo ')"), None);
    }

    #[test]
    fn issue_31_scan_backquote() {
        assert_eq!(scan_backquote("`echo hi` x"), Some(9));
        assert_eq!(scan_backquote("`a \\` b`x"), Some(8));
        assert_eq!(scan_backquote("`echo"), None);
    }
}

#[cfg(test)]
mod token_tests {
    use crate::lexer::{LexError, Token, tokenize};

    fn w(s: &str) -> Token {
        Token::Word(s.to_string())
    }

    #[test]
    fn issue_31_substitution_stays_in_one_word() {
        assert_eq!(
            tokenize("echo a$(echo b; c | d)e `f g`"),
            Ok(vec![w("echo"), w("a$(echo b; c | d)e"), w("`f g`")])
        );
        assert_eq!(
            tokenize("echo \"$(echo \")\")\""),
            Ok(vec![w("echo"), w("\"$(echo \")\")\"")])
        );
        assert_eq!(tokenize("echo $(echo"), Err(LexError::UnterminatedQuote));
        assert_eq!(tokenize("echo `echo"), Err(LexError::UnterminatedQuote));
    }
}
