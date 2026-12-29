//! Reserved word recognition (POSIX.1-2017 XCU 2.4, grammar rules in 2.10.2).
//!
//! Reserved words are only recognized in specific positions: the first word
//! of a command, the first word after another reserved word (other than
//! `case`, `for` and `in`), the third word of `case` / `for` (`in`, and `do`
//! for `for`), and `esac` where a case pattern is expected.

use super::{Op, Token};

/// Reserved words (XCU 2.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reserved {
    If,
    Then,
    Else,
    Elif,
    Fi,
    Do,
    Done,
    Case,
    Esac,
    While,
    Until,
    For,
    In,
    /// `{`
    LBrace,
    /// `}`
    RBrace,
    /// `!`
    Bang,
}

impl Reserved {
    /// Returns the reserved word spelled exactly as `s`, if any.
    pub fn from_word(s: &str) -> Option<Reserved> {
        Some(match s {
            "if" => Reserved::If,
            "then" => Reserved::Then,
            "else" => Reserved::Else,
            "elif" => Reserved::Elif,
            "fi" => Reserved::Fi,
            "do" => Reserved::Do,
            "done" => Reserved::Done,
            "case" => Reserved::Case,
            "esac" => Reserved::Esac,
            "while" => Reserved::While,
            "until" => Reserved::Until,
            "for" => Reserved::For,
            "in" => Reserved::In,
            "{" => Reserved::LBrace,
            "}" => Reserved::RBrace,
            "!" => Reserved::Bang,
            _ => return None,
        })
    }

    /// The spelling of this reserved word.
    pub fn as_str(self) -> &'static str {
        match self {
            Reserved::If => "if",
            Reserved::Then => "then",
            Reserved::Else => "else",
            Reserved::Elif => "elif",
            Reserved::Fi => "fi",
            Reserved::Do => "do",
            Reserved::Done => "done",
            Reserved::Case => "case",
            Reserved::Esac => "esac",
            Reserved::While => "while",
            Reserved::Until => "until",
            Reserved::For => "for",
            Reserved::In => "in",
            Reserved::LBrace => "{",
            Reserved::RBrace => "}",
            Reserved::Bang => "!",
        }
    }
}

/// Lexical context deciding which words may be reserved.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    /// Command-name position: every reserved word is recognized.
    CmdStart,
    /// Arguments, assignments' successors, redirection targets: none.
    Args,
    /// The word after `case`.
    CaseWord,
    /// After `case WORD`: only `in`.
    CaseIn,
    /// The word after `for`.
    ForName,
    /// After `for NAME`: only `in` and `do`.
    ForIn,
    /// Where a case pattern starts: only `esac`.
    Pattern,
    /// Inside a pattern list (after `(` or `|`): none.
    PatternRest,
}

fn is_redirect(op: Op) -> bool {
    matches!(
        op,
        Op::Less
            | Op::Great
            | Op::DGreat
            | Op::DLess
            | Op::DLessDash
            | Op::LessAnd
            | Op::GreatAnd
            | Op::LessGreat
            | Op::Clobber
    )
}

fn next_after_op(state: State, op: Op) -> State {
    match (state, op) {
        (_, Op::DSemi) => State::Pattern,
        (State::Pattern | State::PatternRest, Op::LParen | Op::Pipe) => State::PatternRest,
        (State::Pattern | State::PatternRest, Op::RParen) => State::CmdStart,
        (_, op) if is_redirect(op) => State::Args,
        _ => State::CmdStart,
    }
}

fn after_reserved(r: Reserved) -> State {
    match r {
        Reserved::Case => State::CaseWord,
        Reserved::For => State::ForName,
        _ => State::CmdStart,
    }
}

/// Converts `Token::Word`s that are reserved words in their position into
/// `Token::Reserved`.
pub fn classify(tokens: Vec<Token>) -> Vec<Token> {
    let mut state = State::CmdStart;
    tokens
        .into_iter()
        .map(|tok| match tok {
            Token::Word(w) => {
                let r = Reserved::from_word(&w);
                let (accepted, next) = match (state, r) {
                    (State::CmdStart, Some(r)) => (Some(r), after_reserved(r)),
                    (State::CaseWord, _) => (None, State::CaseIn),
                    (State::CaseIn, Some(Reserved::In)) => (r, State::Pattern),
                    (State::ForName, _) => (None, State::ForIn),
                    (State::ForIn, Some(Reserved::In)) => (r, State::Args),
                    (State::ForIn, Some(Reserved::Do)) => (r, State::CmdStart),
                    (State::Pattern, Some(Reserved::Esac)) => (r, State::CmdStart),
                    (State::Pattern | State::PatternRest, _) => (None, State::PatternRest),
                    _ => (None, State::Args),
                };
                state = next;
                match accepted {
                    Some(r) => Token::Reserved(r),
                    None => Token::Word(w),
                }
            }
            Token::IoNumber(n) => {
                state = State::Args;
                Token::IoNumber(n)
            }
            Token::Op(op) => {
                state = next_after_op(state, op);
                Token::Op(op)
            }
            Token::Newline => {
                // Line breaks are allowed before `in`/`do` and before patterns.
                state = match state {
                    State::CaseIn | State::ForIn | State::Pattern => state,
                    _ => State::CmdStart,
                };
                Token::Newline
            }
            Token::Reserved(r) => {
                state = after_reserved(r);
                Token::Reserved(r)
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::super::tokenize;
    use super::*;

    /// Renders tokens compactly: reserved words as `<if>`, words as-is,
    /// operators/newlines as `op` / `nl`.
    fn kinds(input: &str) -> Vec<String> {
        tokenize(input)
            .unwrap()
            .into_iter()
            .map(|t| match t {
                Token::Word(w) | Token::IoNumber(w) => w,
                Token::Reserved(r) => format!("<{r:?}>"),
                Token::Op(_) => "op".to_string(),
                Token::Newline => "nl".to_string(),
            })
            .collect()
    }

    #[test]
    fn issue_3_all_reserved_words_at_command_start() {
        for (s, r) in [
            ("if", Reserved::If),
            ("then", Reserved::Then),
            ("else", Reserved::Else),
            ("elif", Reserved::Elif),
            ("fi", Reserved::Fi),
            ("do", Reserved::Do),
            ("done", Reserved::Done),
            ("case", Reserved::Case),
            ("esac", Reserved::Esac),
            ("while", Reserved::While),
            ("until", Reserved::Until),
            ("for", Reserved::For),
            ("in", Reserved::In),
            ("{", Reserved::LBrace),
            ("}", Reserved::RBrace),
            ("!", Reserved::Bang),
        ] {
            assert_eq!(
                tokenize(s).unwrap().first(),
                Some(&Token::Reserved(r)),
                "{s}"
            );
            assert_eq!(r.as_str(), s);
        }
    }

    #[test]
    fn issue_3_reserved_only_at_command_start() {
        assert_eq!(
            kinds("if true; then echo y; fi"),
            ["<If>", "true", "op", "<Then>", "echo", "y", "op", "<Fi>"]
        );
        assert_eq!(
            kinds("while false\ndo :; done && until x; do y; done"),
            [
                "<While>", "false", "nl", "<Do>", ":", "op", "<Done>", "op", "<Until>", "x", "op",
                "<Do>", "y", "op", "<Done>"
            ]
        );
        assert_eq!(
            kinds("if if a; then b; fi; then c; elif d; then e; else f; fi"),
            [
                "<If>", "<If>", "a", "op", "<Then>", "b", "op", "<Fi>", "op", "<Then>", "c", "op",
                "<Elif>", "d", "op", "<Then>", "e", "op", "<Else>", "f", "op", "<Fi>"
            ]
        );
        assert_eq!(
            kinds("a | ! b || { c & }"),
            [
                "a", "op", "<Bang>", "b", "op", "<LBrace>", "c", "op", "<RBrace>"
            ]
        );
        assert_eq!(
            kinds("(if a; then b; fi)"),
            ["op", "<If>", "a", "op", "<Then>", "b", "op", "<Fi>", "op"]
        );
        assert_eq!(
            kinds("f() { g; }"),
            ["f", "op", "op", "<LBrace>", "g", "op", "<RBrace>"]
        );
    }

    #[test]
    fn issue_3_reserved_words_as_arguments_are_words() {
        assert_eq!(kinds("echo if then fi"), ["echo", "if", "then", "fi"]);
        assert_eq!(kinds("echo { } !"), ["echo", "{", "}", "!"]);
        assert_eq!(kinds("echo fi done"), ["echo", "fi", "done"]);
        // `}` not at command start does not close the group.
        assert_eq!(kinds("{ echo a }"), ["<LBrace>", "echo", "a", "}"]);
        // Quoted or partial matches are never reserved.
        assert_eq!(kinds("\"if\" ifx"), ["\"if\"", "ifx"]);
    }

    #[test]
    fn issue_3_not_reserved_after_assignment_or_redirect() {
        assert_eq!(kinds("a=1 if true"), ["a=1", "if", "true"]);
        assert_eq!(
            kinds(">/dev/null if true"),
            ["op", "/dev/null", "if", "true"]
        );
        assert_eq!(kinds("2>f fi"), ["2", "op", "f", "fi"]);
    }

    #[test]
    fn issue_3_for_loop_positions() {
        assert_eq!(
            kinds("for if in do done; do echo $if; done"),
            [
                "<For>", "if", "<In>", "do", "done", "op", "<Do>", "echo", "$if", "op", "<Done>"
            ]
        );
        assert_eq!(
            kinds("for x do echo; done"),
            ["<For>", "x", "<Do>", "echo", "op", "<Done>"]
        );
        assert_eq!(
            kinds("for x\nin a\ndo b\ndone"),
            [
                "<For>", "x", "nl", "<In>", "a", "nl", "<Do>", "b", "nl", "<Done>"
            ]
        );
        // Only `in`/`do` are reserved as the third word of `for`.
        assert_eq!(kinds("for x if"), ["<For>", "x", "if"]);
    }

    #[test]
    fn issue_3_case_positions() {
        assert_eq!(
            kinds("case if in if) echo m;; esac"),
            [
                "<Case>", "if", "<In>", "if", "op", "echo", "m", "op", "<Esac>"
            ]
        );
        assert_eq!(
            kinds("case x in\nx|esac) if a; then b; fi;;\n(y) c\nesac"),
            [
                "<Case>", "x", "<In>", "nl", "x", "op", "esac", "op", "<If>", "a", "op", "<Then>",
                "b", "op", "<Fi>", "op", "nl", "op", "y", "op", "c", "nl", "<Esac>"
            ]
        );
        assert_eq!(
            kinds("case x in esac; echo ok"),
            ["<Case>", "x", "<In>", "<Esac>", "op", "echo", "ok"]
        );
        // The word after `case` is a plain word (POSIX; dash differs).
        assert_eq!(kinds("case esac in"), ["<Case>", "esac", "<In>"]);
    }
}
