//! Syntax analysis (POSIX.1-2017 XCU 2.10 Shell Grammar).
//!
//! Builds an [`ast`] from the token stream produced by [`crate::lexer`].
//! Reserved words arrive already classified by position as `Token::Reserved`.

pub mod ast;
#[cfg(test)]
mod tests;

use std::fmt;

use crate::lexer::{LexError, Op, Reserved, Token, tokenize_partial};
use ast::*;

/// A syntax error.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParseError {
    /// A token appeared where the grammar does not allow it.
    Unexpected {
        found: String,
        expecting: Option<String>,
    },
    /// The input ended before the construct was complete. An interactive
    /// shell can read more input and parse again.
    Incomplete { expecting: Option<String> },
    /// `for` was not followed by a valid name.
    BadForVar,
    /// A function definition with an invalid name.
    BadFunctionName(String),
    /// The lexer rejected the input (e.g. an unterminated quote).
    Lex(LexError),
}

impl ParseError {
    /// Whether more input could complete the command (e.g. `if` alone).
    pub fn is_incomplete(&self) -> bool {
        matches!(
            self,
            ParseError::Incomplete { .. } | ParseError::Lex(LexError::UnterminatedQuote)
        )
    }
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (what, expecting) = match self {
            ParseError::Unexpected { found, expecting } => (found.as_str(), expecting),
            ParseError::Incomplete { expecting } => ("end of file", expecting),
            ParseError::BadForVar => return write!(f, "syntax error: bad for loop variable"),
            ParseError::BadFunctionName(name) => {
                return write!(f, "syntax error: {name}: bad function name");
            }
            ParseError::Lex(e) => return write!(f, "{e}"),
        };
        write!(f, "syntax error: {what} unexpected")?;
        if let Some(e) = expecting {
            write!(f, " (expecting {e})")?;
        }
        Ok(())
    }
}

impl std::error::Error for ParseError {}

impl From<LexError> for ParseError {
    fn from(e: LexError) -> Self {
        ParseError::Lex(e)
    }
}

type PResult<T> = Result<T, ParseError>;

/// Reserved words that end a compound list.
const LIST_END: &[Reserved] = &[
    Reserved::RBrace,
    Reserved::Do,
    Reserved::Done,
    Reserved::Elif,
    Reserved::Else,
    Reserved::Esac,
    Reserved::Fi,
    Reserved::Then,
];

/// Whether `s` is a valid name (XCU 3.235).
pub fn is_name(s: &str) -> bool {
    let mut chars = s.chars();
    matches!(chars.next(), Some(c) if c == '_' || c.is_ascii_alphabetic())
        && chars.all(|c| c == '_' || c.is_ascii_alphanumeric())
}

fn op_str(op: Op) -> &'static str {
    match op {
        Op::AndIf => "&&",
        Op::OrIf => "||",
        Op::DSemi => ";;",
        Op::Semi => ";",
        Op::Amp => "&",
        Op::Pipe => "|",
        Op::LParen => "(",
        Op::RParen => ")",
        Op::Less => "<",
        Op::Great => ">",
        Op::DGreat => ">>",
        Op::DLess => "<<",
        Op::DLessDash => "<<-",
        Op::LessAnd => "<&",
        Op::GreatAnd => ">&",
        Op::LessGreat => "<>",
        Op::Clobber => ">|",
    }
}

fn redirect_kind(op: Op) -> Option<RedirectKind> {
    Some(match op {
        Op::Less => RedirectKind::Input,
        Op::Great => RedirectKind::Output,
        Op::Clobber => RedirectKind::Clobber,
        Op::DGreat => RedirectKind::Append,
        Op::LessAnd => RedirectKind::DupInput,
        Op::GreatAnd => RedirectKind::DupOutput,
        Op::LessGreat => RedirectKind::ReadWrite,
        Op::DLess => RedirectKind::HereDoc,
        Op::DLessDash => RedirectKind::HereDocStrip,
        _ => return None,
    })
}

/// Parses a whole program into a single list.
pub fn parse(input: &str) -> PResult<List> {
    let mut parser = Parser::new(input);
    let mut list = Vec::new();
    while let Some(mut cmd) = parser.parse_complete_command()? {
        list.append(&mut cmd);
    }
    Ok(list)
}

/// Recursive-descent parser over a token stream.
pub struct Parser {
    tokens: Vec<Token>,
    pos: usize,
    /// Lexical error found just after the last token; reported when parsing
    /// reaches the end of `tokens`.
    lex_error: Option<LexError>,
}

impl Parser {
    /// Tokenizes `input`. A lexical error is not reported here but by the
    /// parse call that reaches its position, so the complete commands before
    /// it can still be parsed.
    pub fn new(input: &str) -> Self {
        let (tokens, lex_error) = tokenize_partial(input);
        Parser {
            tokens,
            pos: 0,
            lex_error,
        }
    }

    pub fn from_tokens(tokens: Vec<Token>) -> Self {
        Parser {
            tokens,
            pos: 0,
            lex_error: None,
        }
    }

    /// Parses the next complete command (one line's worth of list), or
    /// returns `None` at end of input.
    pub fn parse_complete_command(&mut self) -> PResult<Option<List>> {
        self.skip_newlines();
        if self.peek().is_none() {
            return match self.lex_error {
                Some(e) => Err(ParseError::Lex(e)),
                None => Ok(None),
            };
        }
        let mut list = Vec::new();
        loop {
            let and_or = self.parse_and_or()?;
            let is_async = match self.peek() {
                Some(Token::Op(Op::Semi)) => false,
                Some(Token::Op(Op::Amp)) => true,
                None if self.lex_error.is_some() => return Err(self.unexpected(None)),
                None | Some(Token::Newline) => {
                    list.push(ListItem {
                        and_or,
                        is_async: false,
                    });
                    break;
                }
                Some(_) => return Err(self.unexpected(None)),
            };
            self.pos += 1;
            list.push(ListItem { and_or, is_async });
            if self.peek().is_none() && self.lex_error.is_some() {
                return Err(self.unexpected(None));
            }
            if matches!(self.peek(), None | Some(Token::Newline)) {
                break;
            }
        }
        Ok(Some(list))
    }

    // ---- token helpers ----

    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.pos)
    }

    fn peek_at(&self, offset: usize) -> Option<&Token> {
        self.tokens.get(self.pos + offset)
    }

    fn peek_op(&self, op: Op) -> bool {
        self.peek() == Some(&Token::Op(op))
    }

    /// The current token as a reserved word, if it is one.
    fn peek_reserved(&self) -> Option<Reserved> {
        match self.peek() {
            Some(Token::Reserved(r)) => Some(*r),
            _ => None,
        }
    }

    fn is_reserved(&self, r: Reserved) -> bool {
        self.peek_reserved() == Some(r)
    }

    fn skip_newlines(&mut self) {
        while self.peek() == Some(&Token::Newline) {
            self.pos += 1;
        }
    }

    /// Error for the current token.
    fn unexpected(&self, expecting: Option<&str>) -> ParseError {
        let expecting = expecting.map(str::to_string);
        let found = match self.peek() {
            None => {
                return match self.lex_error {
                    Some(e) => ParseError::Lex(e),
                    None => ParseError::Incomplete { expecting },
                };
            }
            Some(Token::Word(w)) | Some(Token::IoNumber(w)) => format!("\"{w}\""),
            Some(Token::Op(op)) => format!("\"{}\"", op_str(*op)),
            Some(Token::Reserved(r)) => format!("\"{}\"", r.as_str()),
            Some(Token::Newline) => "newline".to_string(),
        };
        ParseError::Unexpected { found, expecting }
    }

    fn expect_reserved(&mut self, r: Reserved) -> PResult<()> {
        if self.is_reserved(r) {
            self.pos += 1;
            Ok(())
        } else {
            Err(self.unexpected(Some(&format!("\"{}\"", r.as_str()))))
        }
    }

    fn expect_op(&mut self, op: Op) -> PResult<()> {
        if self.peek_op(op) {
            self.pos += 1;
            Ok(())
        } else {
            Err(self.unexpected(Some(&format!("\"{}\"", op_str(op)))))
        }
    }

    fn expect_word(&mut self) -> PResult<String> {
        match self.peek() {
            Some(Token::Word(w)) => {
                let w = w.clone();
                self.pos += 1;
                Ok(w)
            }
            _ => Err(self.unexpected(Some("word"))),
        }
    }

    // ---- grammar ----

    fn at_list_end(&self) -> bool {
        match self.peek() {
            None | Some(Token::Op(Op::RParen)) | Some(Token::Op(Op::DSemi)) => true,
            _ => self.peek_reserved().is_some_and(|r| LIST_END.contains(&r)),
        }
    }

    /// `compound_list`: a non-empty list inside a compound command. `end`
    /// is the token expected after it, reported when the input ends early.
    fn parse_compound_list(&mut self, end: &str) -> PResult<List> {
        let list = self.parse_compound_list_opt()?;
        if list.is_empty() {
            if self.peek().is_none() {
                return Err(self.unexpected(Some(&format!("\"{end}\""))));
            }
            return Err(self.unexpected(None));
        }
        Ok(list)
    }

    /// Like `compound_list` but may be empty (used for case item bodies).
    fn parse_compound_list_opt(&mut self) -> PResult<List> {
        let mut list = Vec::new();
        self.skip_newlines();
        while !self.at_list_end() {
            let and_or = self.parse_and_or()?;
            let (is_async, sep) = match self.peek() {
                Some(Token::Op(Op::Semi)) => (false, true),
                Some(Token::Op(Op::Amp)) => (true, true),
                Some(Token::Newline) => (false, false),
                _ => {
                    list.push(ListItem {
                        and_or,
                        is_async: false,
                    });
                    break;
                }
            };
            if sep {
                self.pos += 1;
            }
            list.push(ListItem { and_or, is_async });
            self.skip_newlines();
        }
        Ok(list)
    }

    fn parse_and_or(&mut self) -> PResult<AndOr> {
        let first = self.parse_pipeline()?;
        let mut rest = Vec::new();
        loop {
            let op = match self.peek() {
                Some(Token::Op(Op::AndIf)) => AndOrOp::And,
                Some(Token::Op(Op::OrIf)) => AndOrOp::Or,
                _ => break,
            };
            self.pos += 1;
            self.skip_newlines();
            rest.push((op, self.parse_pipeline()?));
        }
        Ok(AndOr { first, rest })
    }

    fn parse_pipeline(&mut self) -> PResult<Pipeline> {
        let negated = self.is_reserved(Reserved::Bang);
        if negated {
            self.pos += 1;
        }
        let mut commands = vec![self.parse_command()?];
        while self.peek_op(Op::Pipe) {
            self.pos += 1;
            self.skip_newlines();
            commands.push(self.parse_command()?);
        }
        Ok(Pipeline { negated, commands })
    }

    fn parse_command(&mut self) -> PResult<Command> {
        if let Some(cc) = self.parse_compound_command()? {
            let redirects = self.parse_redirect_list()?;
            return Ok(Command::Compound(cc, redirects));
        }
        if self.peek_reserved().is_some() {
            return Err(self.unexpected(None));
        }
        if let (Some(Token::Word(name)), Some(Token::Op(Op::LParen))) =
            (self.peek(), self.peek_at(1))
        {
            let name = name.clone();
            return self.parse_function_def(name).map(Command::FunctionDef);
        }
        self.parse_simple_command().map(Command::Simple)
    }

    /// Parses a compound command if the current token starts one.
    fn parse_compound_command(&mut self) -> PResult<Option<CompoundCommand>> {
        if self.peek_op(Op::LParen) {
            self.pos += 1;
            let list = self.parse_compound_list(")")?;
            self.expect_op(Op::RParen)?;
            return Ok(Some(CompoundCommand::Subshell(list)));
        }
        let cc = match self.peek_reserved() {
            Some(Reserved::LBrace) => {
                self.pos += 1;
                let list = self.parse_compound_list("}")?;
                self.expect_reserved(Reserved::RBrace)?;
                CompoundCommand::BraceGroup(list)
            }
            Some(Reserved::If) => self.parse_if()?,
            Some(Reserved::While) => {
                self.pos += 1;
                let cond = self.parse_compound_list("do")?;
                let body = self.parse_do_group()?;
                CompoundCommand::While { cond, body }
            }
            Some(Reserved::Until) => {
                self.pos += 1;
                let cond = self.parse_compound_list("do")?;
                let body = self.parse_do_group()?;
                CompoundCommand::Until { cond, body }
            }
            Some(Reserved::For) => self.parse_for()?,
            Some(Reserved::Case) => self.parse_case()?,
            _ => return Ok(None),
        };
        Ok(Some(cc))
    }

    fn parse_do_group(&mut self) -> PResult<List> {
        self.expect_reserved(Reserved::Do)?;
        let body = self.parse_compound_list("done")?;
        self.expect_reserved(Reserved::Done)?;
        Ok(body)
    }

    fn parse_if(&mut self) -> PResult<CompoundCommand> {
        self.pos += 1; // `if`
        let cond = self.parse_compound_list("then")?;
        self.expect_reserved(Reserved::Then)?;
        let then = self.parse_compound_list("fi")?;
        let mut elifs = Vec::new();
        let mut else_part = None;
        loop {
            match self.peek_reserved() {
                Some(Reserved::Elif) => {
                    self.pos += 1;
                    let c = self.parse_compound_list("then")?;
                    self.expect_reserved(Reserved::Then)?;
                    elifs.push((c, self.parse_compound_list("fi")?));
                }
                Some(Reserved::Else) => {
                    self.pos += 1;
                    else_part = Some(self.parse_compound_list("fi")?);
                    break;
                }
                _ => break,
            }
        }
        self.expect_reserved(Reserved::Fi)?;
        Ok(CompoundCommand::If {
            cond,
            then,
            elifs,
            else_part,
        })
    }

    fn parse_for(&mut self) -> PResult<CompoundCommand> {
        self.pos += 1; // `for`
        let var = match self.peek() {
            Some(Token::Word(w)) if is_name(w) => w.clone(),
            None => return Err(self.unexpected(None)),
            Some(_) => return Err(ParseError::BadForVar),
        };
        self.pos += 1;
        let mut words = None;
        if self.peek_op(Op::Semi) {
            self.pos += 1;
        } else {
            self.skip_newlines();
            if self.is_reserved(Reserved::In) {
                self.pos += 1;
                let mut list = Vec::new();
                while let Some(Token::Word(w)) = self.peek() {
                    list.push(w.clone());
                    self.pos += 1;
                }
                // sequential_sep: `;` linebreak | newline_list
                match self.peek() {
                    Some(Token::Op(Op::Semi)) | Some(Token::Newline) => self.pos += 1,
                    _ => return Err(self.unexpected(None)),
                }
                words = Some(list);
            }
        }
        self.skip_newlines();
        let body = self.parse_do_group()?;
        Ok(CompoundCommand::For { var, words, body })
    }

    fn parse_case(&mut self) -> PResult<CompoundCommand> {
        self.pos += 1; // `case`
        let word = self.expect_word()?;
        self.skip_newlines();
        self.expect_reserved(Reserved::In)?;
        let mut items = Vec::new();
        loop {
            self.skip_newlines();
            if self.is_reserved(Reserved::Esac) {
                self.pos += 1;
                break;
            }
            if self.peek_op(Op::LParen) {
                self.pos += 1;
            }
            let mut patterns = vec![self.expect_word()?];
            while self.peek_op(Op::Pipe) {
                self.pos += 1;
                patterns.push(self.expect_word()?);
            }
            self.expect_op(Op::RParen)?;
            let body = self.parse_compound_list_opt()?;
            items.push(CaseItem { patterns, body });
            if self.peek_op(Op::DSemi) {
                self.pos += 1;
            } else if self.is_reserved(Reserved::Esac) {
                self.pos += 1;
                break;
            } else {
                return Err(self.unexpected(Some("\"esac\"")));
            }
        }
        Ok(CompoundCommand::Case { word, items })
    }

    fn parse_function_def(&mut self, name: String) -> PResult<FunctionDef> {
        if !is_name(&name) {
            return Err(ParseError::BadFunctionName(name));
        }
        self.pos += 1; // name
        self.expect_op(Op::LParen)?;
        self.expect_op(Op::RParen)?;
        self.skip_newlines();
        let Some(body) = self.parse_compound_command()? else {
            return Err(self.unexpected(None));
        };
        let redirects = self.parse_redirect_list()?;
        Ok(FunctionDef {
            name,
            body: Box::new(body),
            redirects,
        })
    }

    fn parse_simple_command(&mut self) -> PResult<SimpleCommand> {
        let mut cmd = SimpleCommand::default();
        loop {
            if let Some(r) = self.parse_redirect()? {
                cmd.redirects.push(r);
                continue;
            }
            let Some(Token::Word(w)) = self.peek() else {
                break;
            };
            match w.split_once('=') {
                Some((name, value)) if cmd.words.is_empty() && is_name(name) => {
                    cmd.assignments.push(Assignment {
                        name: name.to_string(),
                        value: value.to_string(),
                    });
                }
                _ => cmd.words.push(w.clone()),
            }
            self.pos += 1;
        }
        if cmd.assignments.is_empty() && cmd.words.is_empty() && cmd.redirects.is_empty() {
            return Err(self.unexpected(None));
        }
        Ok(cmd)
    }

    fn parse_redirect_list(&mut self) -> PResult<Vec<Redirect>> {
        let mut redirects = Vec::new();
        while let Some(r) = self.parse_redirect()? {
            redirects.push(r);
        }
        Ok(redirects)
    }

    /// Parses `[IO_NUMBER] redir_op WORD` if the current token starts one.
    fn parse_redirect(&mut self) -> PResult<Option<Redirect>> {
        let (fd, op_offset) = match self.peek() {
            Some(Token::IoNumber(n)) => match n.parse::<u32>() {
                Ok(fd) => (Some(fd), 1),
                Err(_) => return Err(self.unexpected(None)),
            },
            _ => (None, 0),
        };
        let kind = match self.peek_at(op_offset) {
            Some(Token::Op(op)) => redirect_kind(*op),
            _ => None,
        };
        let Some(kind) = kind else {
            return Ok(None);
        };
        self.pos += op_offset + 1;
        let target = self.expect_word()?;
        Ok(Some(Redirect { fd, kind, target }))
    }
}
