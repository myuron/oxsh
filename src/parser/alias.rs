//! Alias substitution (POSIX.1-2017 XCU 2.3.1).
//!
//! A word in command-name position that is a defined alias is replaced by
//! the tokens of its value before the grammar is applied to it. If the value
//! ends in a blank, the word following it is checked as well.

use super::{PResult, ParseError, Parser};
use crate::builtins::alias;
use crate::lexer::{Token, tokenize_partial};

impl Parser {
    /// Starts a new command at the current position: substitutes aliases for
    /// its command-name word. A position already handled is left alone, so
    /// callers may check what follows the substitution before parsing it.
    pub(super) fn begin_command(&mut self) -> PResult<()> {
        if self.alias_checked == Some(self.pos) {
            return Ok(());
        }
        if self.alias_next.is_some_and(|i| i <= self.pos) {
            self.alias_next = None;
        }
        self.expand_command_alias()?;
        self.alias_checked = Some(self.pos);
        Ok(())
    }

    /// Skips a linebreak where a command is expected next, together with
    /// lines that alias substitution leaves empty: after an empty alias
    /// value, the newline is an ordinary newline (XCU 2.3.1, 2.10.2).
    pub(super) fn skip_linebreak(&mut self) -> PResult<()> {
        loop {
            self.skip_newlines();
            self.begin_command()?;
            if self.peek() != Some(&Token::Newline) {
                return Ok(());
            }
        }
    }

    /// Substitutes aliases for the word at the current position, which must
    /// be in command-name position. The value's first word is checked again,
    /// but an alias is not expanded inside its own expansion: while the
    /// current position is within the tokens its value was replaced by,
    /// including the commands after the first one in that value.
    pub(super) fn expand_command_alias(&mut self) -> PResult<()> {
        loop {
            let pos = self.pos;
            self.alias_seen.retain(|(_, end)| pos < *end);
            let Some(Token::Word(word)) = self.peek() else {
                break;
            };
            if !alias::is_alias_name(word) || self.alias_seen.iter().any(|(w, _)| w == word) {
                break;
            }
            let Some(value) = alias::lookup(word) else {
                break;
            };
            let word = word.clone();
            let (tokens, lex_error) = tokenize_partial(&value);
            if let Some(e) = lex_error {
                return Err(ParseError::Lex(e));
            }
            let len = tokens.len();
            self.tokens.splice(self.pos..=self.pos, tokens);
            // The expansions this word is part of (all entries left, as
            // they contain `pos`) grow with its value.
            for (_, end) in &mut self.alias_seen {
                *end = *end + len - 1;
            }
            self.alias_seen.push((word, self.pos + len));
            // A pending check of the word after an enclosing alias's value
            // moves with the tokens after the substituted word.
            if let Some(i) = self.alias_next.filter(|&i| i > self.pos) {
                self.alias_next = Some(i + len - 1);
            }
            if value.ends_with([' ', '\t']) {
                self.alias_next = Some(self.pos + len);
            }
        }
        Ok(())
    }

    /// Substitutes aliases for the current word if it follows an alias value
    /// that ended in a blank.
    pub(super) fn expand_following_alias(&mut self) -> PResult<()> {
        if self.alias_next == Some(self.pos) {
            self.alias_next = None;
            self.expand_command_alias()?;
        }
        Ok(())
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
