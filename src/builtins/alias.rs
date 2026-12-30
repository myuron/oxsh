//! The `alias` built-in and the shell's alias table (XCU 2.3.1, `alias`).

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::io::Write;

thread_local! {
    /// Alias name to value. Kept sorted so that `alias` lists in a stable order.
    static ALIASES: RefCell<BTreeMap<String, String>> = const { RefCell::new(BTreeMap::new()) };
}

/// Returns the value of the alias `name`, if defined.
pub fn lookup(name: &str) -> Option<String> {
    ALIASES.with(|a| a.borrow().get(name).cloned())
}

/// Defines (or redefines) the alias `name`.
pub fn define(name: &str, value: &str) {
    ALIASES.with(|a| a.borrow_mut().insert(name.to_string(), value.to_string()));
}

/// Removes the alias `name`; returns whether it existed.
pub fn remove(name: &str) -> bool {
    ALIASES.with(|a| a.borrow_mut().remove(name).is_some())
}

/// Removes every alias.
pub fn clear() {
    ALIASES.with(|a| a.borrow_mut().clear());
}

/// Whether `word` can be an alias name: an unquoted word made only of the
/// portable alias-name characters (XBD 3.10).
pub fn is_alias_name(word: &str) -> bool {
    !word.is_empty()
        && word
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '!' | '%' | ',' | '@'))
}

/// `alias [name[=value]...]`: defines each `name=value` operand and writes
/// each `name` operand's definition; with no operands writes all of them.
pub fn run(args: &[String]) -> i32 {
    let mut out = std::io::stdout().lock();
    if args.is_empty() {
        let all: Vec<(String, String)> = ALIASES.with(|a| {
            a.borrow()
                .iter()
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect()
        });
        for (name, value) in all {
            if write_definition(&mut out, &name, &value).is_err() {
                return 1;
            }
        }
        return 0;
    }
    let mut status = 0;
    for arg in args {
        if let Some((name, value)) = arg.split_once('=').filter(|(n, _)| !n.is_empty()) {
            if !is_alias_name(name) {
                eprintln!("oxsh: alias: {name}: invalid alias name");
                return 2;
            }
            define(name, value);
            continue;
        }
        match lookup(arg) {
            Some(value) => {
                if write_definition(&mut out, arg, &value).is_err() {
                    status = 1;
                }
            }
            None => {
                eprintln!("oxsh: alias: {arg} not found");
                status = 1;
            }
        }
    }
    status
}

/// Writes `name='value'` in a form suitable for reinput to the shell.
fn write_definition(out: &mut impl Write, name: &str, value: &str) -> std::io::Result<()> {
    writeln!(out, "{name}='{}'", value.replace('\'', r"'\''"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn issue_43_alias_table() {
        clear();
        define("ll", "ls -l");
        assert_eq!(lookup("ll").as_deref(), Some("ls -l"));
        assert!(remove("ll"));
        assert!(!remove("ll"));
        assert_eq!(lookup("ll"), None);
    }

    #[test]
    fn issue_43_alias_name_chars() {
        assert!(is_alias_name("ll"));
        assert!(is_alias_name("a_1@%,!"));
        assert!(!is_alias_name("'ll'"));
        assert!(!is_alias_name("a\\b"));
        assert!(!is_alias_name(""));
    }

    #[test]
    fn issue_43_write_definition_quotes() {
        let mut buf = Vec::new();
        write_definition(&mut buf, "q", "it's").unwrap();
        assert_eq!(String::from_utf8(buf).unwrap(), "q='it'\\''s'\n");
    }
}
