//! Built-in utilities run inside the shell process (XCU 2.14, XCU 4).
//!
//! Each built-in lives in its own module; [`find`] is the registry.

pub mod alias;
mod unalias;

/// A built-in: takes its operands (without the command name) and returns
/// its exit status.
pub type Builtin = fn(&[String]) -> i32;

/// Looks up the built-in named `name`.
pub fn find(name: &str) -> Option<Builtin> {
    Some(match name {
        "alias" => alias::run,
        "unalias" => unalias::run,
        _ => return None,
    })
}

/// Minimal quote removal (XCU 2.6.7) for built-in operands until general
/// quote removal arrives with #35: drops unquoted `\`, `'` and `"`, keeping
/// the characters they quote.
pub fn remove_quotes(word: &str) -> String {
    let mut out = String::with_capacity(word.len());
    let mut chars = word.chars().peekable();
    let mut in_double = false;
    while let Some(c) = chars.next() {
        match c {
            '\'' if !in_double => {
                for q in chars.by_ref() {
                    if q == '\'' {
                        break;
                    }
                    out.push(q);
                }
            }
            '"' => in_double = !in_double,
            '\\' => match chars.peek() {
                Some('\n') => {
                    chars.next();
                }
                Some(&n) if !in_double || matches!(n, '$' | '`' | '"' | '\\') => {
                    out.push(n);
                    chars.next();
                }
                _ => out.push(c),
            },
            _ => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn issue_43_remove_quotes() {
        assert_eq!(remove_quotes("ll='ls -l'"), "ll=ls -l");
        assert_eq!(remove_quotes(r#"a="x \"y\" \z""#), r#"a=x "y" \z"#);
        assert_eq!(remove_quotes(r"a\ b"), "a b");
        assert_eq!(remove_quotes(r#"q="it's""#), "q=it's");
    }

    #[test]
    fn issue_43_registry() {
        assert!(find("alias").is_some());
        assert!(find("unalias").is_some());
        assert!(find("ls").is_none());
    }
}
