//! Alias substitution (POSIX.1-2017 XCU 2.3.1).
//!
//! A word in command-name position that is a defined alias is replaced by
//! the tokens of its value before the grammar is applied to it. If the value
//! ends in a blank, the word following it is checked as well.

use super::Parser;
use crate::builtins::alias;
use crate::lexer::{Token, tokenize_partial};

impl Parser {
    /// Substitutes aliases for the word at the current position, which must
    /// be in command-name position. The value's first word is checked again,
    /// but an alias is not expanded inside its own expansion. Aliases already
    /// expanded for this word are recorded in `alias_seen`, which the caller
    /// clears when a new command starts.
    pub(super) fn expand_command_alias(&mut self) {
        while let Some(Token::Word(word)) = self.peek() {
            if !alias::is_alias_name(word) || self.alias_seen.contains(word) {
                break;
            }
            let Some(value) = alias::lookup(word) else {
                break;
            };
            let word = word.clone();
            self.alias_seen.push(word);
            // An unterminated quote in the value is left as literal text in
            // the tokens recognized so far.
            let (tokens, _) = tokenize_partial(&value);
            let len = tokens.len();
            self.tokens.splice(self.pos..=self.pos, tokens);
            self.alias_next = value.ends_with([' ', '\t']).then_some(self.pos + len);
        }
    }

    /// Substitutes aliases for the current word if it follows an alias value
    /// that ended in a blank.
    pub(super) fn expand_following_alias(&mut self) {
        if self.alias_next == Some(self.pos) {
            self.alias_next = None;
            self.alias_seen.clear();
            self.expand_command_alias();
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::builtins::alias;
    use crate::parser::ast::{Command, List};
    use crate::parser::parse;

    fn words(list: &List) -> Vec<Vec<String>> {
        list.iter()
            .flat_map(|item| {
                std::iter::once(&item.and_or.first)
                    .chain(item.and_or.rest.iter().map(|(_, p)| p))
                    .flat_map(|p| p.commands.iter())
                    .map(|c| match c {
                        Command::Simple(s) => s.words.clone(),
                        _ => vec!["<compound>".to_string()],
                    })
                    .collect::<Vec<_>>()
            })
            .collect()
    }

    fn parsed(input: &str) -> Vec<Vec<String>> {
        words(&parse(input).unwrap())
    }

    #[test]
    fn issue_43_command_name_is_expanded() {
        alias::clear();
        alias::define("ll", "ls -l");
        assert_eq!(parsed("ll x"), vec![vec!["ls", "-l", "x"]]);
        assert_eq!(parsed("echo ll"), vec![vec!["echo", "ll"]]);
        assert_eq!(
            parsed("true && ll | ll"),
            vec![vec!["true"], vec!["ls", "-l"], vec!["ls", "-l"]]
        );
    }

    #[test]
    fn issue_43_quoted_word_is_not_expanded() {
        alias::clear();
        alias::define("e", "echo ");
        assert_eq!(parsed("e 'e' \\e x"), vec![vec!["echo", "'e'", "\\e", "x"]]);
    }

    #[test]
    fn issue_43_trailing_blank_checks_next_word() {
        alias::clear();
        alias::define("a", "echo ");
        alias::define("b", "hi ");
        alias::define("c", "there");
        assert_eq!(parsed("a b c d"), vec![vec!["echo", "hi", "there", "d"]]);
        alias::define("a", "echo");
        assert_eq!(parsed("a b c"), vec![vec!["echo", "b", "c"]]);
    }

    #[test]
    fn issue_43_self_reference_stops() {
        alias::clear();
        alias::define("ls", "ls -F");
        alias::define("x", "y");
        alias::define("y", "x");
        assert_eq!(parsed("ls"), vec![vec!["ls", "-F"]]);
        assert_eq!(parsed("x"), vec![vec!["x"]]);
    }

    #[test]
    fn issue_43_value_with_compound_command() {
        alias::clear();
        alias::define("x", "if true; then echo y; fi");
        assert_eq!(parsed("x"), vec![vec!["<compound>"]]);
        alias::define("x", "echo a; echo b");
        assert_eq!(parsed("x"), vec![vec!["echo", "a"], vec!["echo", "b"]]);
    }

    #[test]
    fn issue_43_reserved_word_is_not_expanded() {
        alias::clear();
        alias::define("if", "echo");
        assert_eq!(parsed("if true; then :; fi"), vec![vec!["<compound>"]]);
    }
}
