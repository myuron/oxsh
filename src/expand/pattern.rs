//! Pattern Matching Notation (XCU 2.13).
//!
//! A pattern is a sequence of [`PatChar`]s: characters that came from
//! quoted text (or were backslash-escaped) only match themselves, while
//! unquoted `*`, `?` and `[` are special.

/// One character of a pattern and whether it was quoted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PatChar {
    pub ch: char,
    pub quoted: bool,
}

impl PatChar {
    fn is(&self, c: char) -> bool {
        !self.quoted && self.ch == c
    }
}

/// Converts a shell word into pattern characters, recording which
/// characters were quoted (XCU 2.2). The quote characters themselves are
/// dropped.
pub fn parse_word(word: &str) -> Vec<PatChar> {
    let mut out = Vec::with_capacity(word.len());
    let mut chars = word.chars().peekable();
    let quoted = |ch| PatChar { ch, quoted: true };
    while let Some(c) = chars.next() {
        match c {
            '\'' => {
                for ch in chars.by_ref() {
                    if ch == '\'' {
                        break;
                    }
                    out.push(quoted(ch));
                }
            }
            '"' => {
                while let Some(ch) = chars.next() {
                    match ch {
                        '"' => break,
                        '\\' => match chars.peek() {
                            Some(&n @ ('$' | '`' | '"' | '\\' | '\n')) => {
                                chars.next();
                                out.push(quoted(n));
                            }
                            _ => out.push(quoted('\\')),
                        },
                        _ => out.push(quoted(ch)),
                    }
                }
            }
            '\\' => match chars.next() {
                Some(n) => out.push(quoted(n)),
                None => out.push(quoted('\\')),
            },
            _ => out.push(PatChar {
                ch: c,
                quoted: false,
            }),
        }
    }
    out
}

/// Whether the pattern contains an unquoted `*`, `?` or `[`.
pub fn has_special(pattern: &[PatChar]) -> bool {
    pattern.iter().any(|p| p.is('*') || p.is('?') || p.is('['))
}

/// Whether `name` matches the whole `pattern`.
pub fn matches(pattern: &[PatChar], name: &[char]) -> bool {
    match pattern.split_first() {
        None => name.is_empty(),
        Some((p, rest)) if p.is('*') => (0..=name.len()).any(|skip| matches(rest, &name[skip..])),
        Some((p, rest)) => {
            let Some((&c, name_rest)) = name.split_first() else {
                return false;
            };
            if p.is('?') {
                return matches(rest, name_rest);
            }
            if p.is('[')
                && let Some((hit, len)) = bracket(rest, c)
            {
                return hit && matches(&rest[len..], name_rest);
            }
            p.ch == c && matches(rest, name_rest)
        }
    }
}

/// Matches `c` against the bracket expression that starts just after an
/// unquoted `[` (XCU 2.13.1, XBD 9.3.5). Returns whether it matched and
/// the number of pattern characters consumed (including the closing `]`),
/// or `None` if the bracket is not terminated, in which case the `[` is an
/// ordinary character.
fn bracket(pat: &[PatChar], c: char) -> Option<(bool, usize)> {
    let mut i = 0;
    let negate = pat.first().is_some_and(|p| p.is('!') || p.is('^'));
    if negate {
        i += 1;
    }
    let mut hit = false;
    let mut first = true;
    loop {
        let p = pat.get(i)?;
        if p.is(']') && !first {
            return Some((hit != negate, i + 1));
        }
        first = false;
        if p.is('[')
            && pat.get(i + 1).is_some_and(|n| n.is(':'))
            && let Some((class, len)) = char_class(&pat[i + 2..])
        {
            hit |= class_matches(&class, c);
            i += 2 + len;
            continue;
        }
        let lo = p.ch;
        let is_range =
            pat.get(i + 1).is_some_and(|n| n.is('-')) && pat.get(i + 2).is_some_and(|n| !n.is(']'));
        if is_range {
            let hi = pat[i + 2].ch;
            hit |= lo <= c && c <= hi;
            i += 3;
        } else {
            hit |= lo == c;
            i += 1;
        }
    }
}

/// Parses `name:]` after `[:`; returns the class name and its length
/// including the closing `:]`.
fn char_class(pat: &[PatChar]) -> Option<(String, usize)> {
    let end = pat.windows(2).position(|w| w[0].is(':') && w[1].is(']'))?;
    Some((pat[..end].iter().map(|p| p.ch).collect(), end + 2))
}

fn class_matches(class: &str, c: char) -> bool {
    match class {
        "alnum" => c.is_ascii_alphanumeric(),
        "alpha" => c.is_ascii_alphabetic(),
        "blank" => c == ' ' || c == '\t',
        "cntrl" => c.is_ascii_control(),
        "digit" => c.is_ascii_digit(),
        "graph" => c.is_ascii_graphic(),
        "lower" => c.is_ascii_lowercase(),
        "print" => c.is_ascii_graphic() || c == ' ',
        "punct" => c.is_ascii_punctuation(),
        "space" => c.is_ascii_whitespace() || c == '\x0b',
        "upper" => c.is_ascii_uppercase(),
        "xdigit" => c.is_ascii_hexdigit(),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn m(pattern: &str, name: &str) -> bool {
        let name: Vec<char> = name.chars().collect();
        matches(&parse_word(pattern), &name)
    }

    #[test]
    fn issue_34_star_and_question() {
        assert!(m("*.rs", "main.rs"));
        assert!(m("*.rs", ".rs"));
        assert!(!m("*.rs", "main.rsx"));
        assert!(m("a?c", "abc"));
        assert!(!m("a?c", "ac"));
        assert!(m("*", ""));
    }

    #[test]
    fn issue_34_bracket_expressions() {
        assert!(m("[a-z]", "q"));
        assert!(!m("[a-z]", "Q"));
        assert!(m("[!a]", "b"));
        assert!(!m("[!a]", "a"));
        assert!(m("[^a]", "b"));
        assert!(m("[]a]", "]"));
        assert!(m("[a-]", "-"));
        assert!(m("[[:upper:]]b", "Ab"));
        assert!(!m("[[:digit:]]", "x"));
        // An unterminated bracket is an ordinary `[`.
        assert!(m("[z", "[z"));
    }

    #[test]
    fn issue_34_quoted_characters_are_literal() {
        assert!(!m("\"*\"", "a"));
        assert!(m("\"*\"", "*"));
        assert!(m("\\?", "?"));
        assert!(!m("\\?", "a"));
        assert!(m("'a'*", "abc"));
        assert!(!has_special(&parse_word("'[a]' \\* \"?\"")));
        assert!(has_special(&parse_word("\"a\"*")));
    }
}
