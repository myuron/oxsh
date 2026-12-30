//! Redirection parsing (XCU 2.7, grammar `io_redirect`).

use super::{PResult, Parser};
use crate::lexer::{Op, Token};
use crate::parser::ast::{Redirect, RedirectKind};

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

impl Parser {
    pub(super) fn parse_redirect_list(&mut self) -> PResult<Vec<Redirect>> {
        let mut redirects = Vec::new();
        while let Some(r) = self.parse_redirect()? {
            redirects.push(r);
        }
        Ok(redirects)
    }

    /// Parses `[IO_NUMBER] redir_op WORD` if the current token starts one.
    pub(super) fn parse_redirect(&mut self) -> PResult<Option<Redirect>> {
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
