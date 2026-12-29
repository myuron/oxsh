//! Token recognition (POSIX.1-2017 XCU 2.3).
//!
//! Splits input into words, operators and newlines, then marks reserved words
//! by position (see [`reserved`]). A backslash quotes the next character
//! (XCU 2.2.1): the pair is kept verbatim in the word for quote removal, and
//! backslash-newline is a line continuation that is removed. Other quoting and
//! expansions are handled by later stages / issues. Single quotes (XCU 2.2.2)
//! make every enclosed character literal; the quotes are kept in the word for
//! quote removal. Inside double quotes (XCU 2.2.3) a backslash escapes only
//! `$`, `` ` ``, `"`, `\` and newline; everything else (blanks, operators,
//! `#`, `'`) is literal. The quotes and escape pairs are kept in the word,
//! except backslash-newline, which is removed as a line continuation.

mod reserved;
mod subst;

pub use reserved::Reserved;
pub use subst::{scan_backquote, scan_dollar_paren};

/// Control and redirection operators (XCU 2.10.2 operator tokens).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Op {
    /// `&&`
    AndIf,
    /// `||`
    OrIf,
    /// `;;`
    DSemi,
    /// `;`
    Semi,
    /// `&`
    Amp,
    /// `|`
    Pipe,
    /// `(`
    LParen,
    /// `)`
    RParen,
    /// `<`
    Less,
    /// `>`
    Great,
    /// `>>`
    DGreat,
    /// `<<`
    DLess,
    /// `<<-`
    DLessDash,
    /// `<&`
    LessAnd,
    /// `>&`
    GreatAnd,
    /// `<>`
    LessGreat,
    /// `>|`
    Clobber,
}

/// Operators ordered so that longer ones are tried first (longest match).
const OPERATORS: &[(&str, Op)] = &[
    ("<<-", Op::DLessDash),
    ("&&", Op::AndIf),
    ("||", Op::OrIf),
    (";;", Op::DSemi),
    (">>", Op::DGreat),
    ("<<", Op::DLess),
    ("<&", Op::LessAnd),
    (">&", Op::GreatAnd),
    ("<>", Op::LessGreat),
    (">|", Op::Clobber),
    (";", Op::Semi),
    ("&", Op::Amp),
    ("|", Op::Pipe),
    ("(", Op::LParen),
    (")", Op::RParen),
    ("<", Op::Less),
    (">", Op::Great),
];

/// A lexical token.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Token {
    Word(String),
    /// A word consisting only of digits immediately followed by `<` or `>`
    /// (XCU 2.10.1 rule for IO_NUMBER).
    IoNumber(String),
    Op(Op),
    Newline,
    /// A word recognized as a reserved word in its position (XCU 2.4).
    Reserved(Reserved),
}

/// Line continuation: backslash immediately followed by newline (XCU 2.2.1).
const CONTINUATION: &str = "\\\n";

/// Matches the longest operator at the start of `rest`, allowing line
/// continuations between its characters. Returns the operator and the number
/// of bytes consumed (including any continuations inside it).
fn match_operator(rest: &str) -> Option<(Op, usize)> {
    // Logical characters (continuations removed) and the byte offset just
    // past each one. Operators are at most 3 characters long.
    let mut logical = String::new();
    let mut ends = Vec::new();
    let mut i = 0;
    while ends.len() < 3 {
        if rest[i..].starts_with(CONTINUATION) {
            i += CONTINUATION.len();
            continue;
        }
        let Some(c) = rest[i..].chars().next() else {
            break;
        };
        i += c.len_utf8();
        logical.push(c);
        ends.push(i);
    }
    OPERATORS
        .iter()
        .find(|(s, _)| logical.starts_with(s))
        .and_then(|(s, op)| ends.get(s.len() - 1).map(|&end| (*op, end)))
}

fn is_blank(c: char) -> bool {
    c == ' ' || c == '\t'
}

/// Errors detected while recognizing tokens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LexError {
    /// Input ended inside a quoted string. An interactive caller may prompt
    /// for more input (PS2); otherwise it is a syntax error.
    UnterminatedQuote,
}

impl std::fmt::Display for LexError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            LexError::UnterminatedQuote => f.write_str("Syntax error: Unterminated quoted string"),
        }
    }
}

impl std::error::Error for LexError {}

/// Splits `input` into tokens.
///
/// Returns [`LexError::UnterminatedQuote`] if the input ends inside quotes.
pub fn tokenize(input: &str) -> Result<Vec<Token>, LexError> {
    match tokenize_partial(input) {
        (tokens, None) => Ok(tokens),
        (_, Some(e)) => Err(e),
    }
}

/// Like [`tokenize`], but on error also returns the tokens recognized before
/// the point of the error, so a parser can still use the commands preceding
/// it and report the error only when it gets there.
pub fn tokenize_partial(input: &str) -> (Vec<Token>, Option<LexError>) {
    let mut tokens = Vec::new();
    let mut word = String::new();
    let mut i = 0;
    while let Some(c) = input[i..].chars().next() {
        let rest = &input[i..];
        if c == '\'' {
            // Single quotes: everything up to the next `'` is literal,
            // including backslashes and newlines. The quotes are kept in the
            // word for quote removal.
            let Some(len) = rest[1..].find('\'') else {
                return (
                    reserved::classify(tokens),
                    Some(LexError::UnterminatedQuote),
                );
            };
            word.push_str(&rest[..len + 2]);
            i += len + 2;
            continue;
        }
        if c == '"' {
            let Some(len) = scan_double_quoted(rest, &mut word) else {
                return (
                    reserved::classify(tokens),
                    Some(LexError::UnterminatedQuote),
                );
            };
            i += len;
            continue;
        }
        if c == '`' || (c == '$' && rest[1..].starts_with('(')) {
            // Command substitution (XCU 2.3 rule 5): kept verbatim in the
            // word up to its matching end.
            let Some(len) = substitution_len(rest) else {
                return (
                    reserved::classify(tokens),
                    Some(LexError::UnterminatedQuote),
                );
            };
            word.push_str(&rest[..len]);
            i += len;
            continue;
        }
        if c == '\\' {
            match rest[1..].chars().next() {
                // Line continuation: removed entirely.
                Some('\n') => i += CONTINUATION.len(),
                // Escaped character: kept verbatim (for quote removal) and
                // never treated as an operator, blank or comment start.
                Some(next) => {
                    word.push(c);
                    word.push(next);
                    i += 1 + next.len_utf8();
                }
                // A trailing backslash at end of input stays literal.
                None => {
                    word.push(c);
                    i += 1;
                }
            }
            continue;
        }
        if let Some((op, len)) = match_operator(rest) {
            if !word.is_empty() {
                let w = std::mem::take(&mut word);
                let is_io = rest.starts_with('<') || rest.starts_with('>');
                if is_io && w.bytes().all(|b| b.is_ascii_digit()) {
                    tokens.push(Token::IoNumber(w));
                } else {
                    tokens.push(Token::Word(w));
                }
            }
            tokens.push(Token::Op(op));
            i += len;
            continue;
        }
        if c == '\n' {
            flush(&mut word, &mut tokens);
            tokens.push(Token::Newline);
        } else if is_blank(c) {
            flush(&mut word, &mut tokens);
        } else if c == '#' && word.is_empty() {
            // Comment: discard up to (not including) the next newline.
            let len = rest.find('\n').unwrap_or(rest.len());
            i += len;
            continue;
        } else {
            word.push(c);
        }
        i += c.len_utf8();
    }
    flush(&mut word, &mut tokens);
    (reserved::classify(tokens), None)
}

/// Scans a double-quoted string starting at the opening `"` of `rest`,
/// appending it (quotes included, line continuations removed) to `word`.
/// Command substitutions inside it are kept verbatim.
/// Returns the number of bytes consumed, or `None` if it is unterminated.
fn scan_double_quoted(rest: &str, word: &mut String) -> Option<usize> {
    let mut out = String::from('"');
    let mut i = 1;
    while let Some(c) = rest[i..].chars().next() {
        match c {
            '"' => {
                out.push(c);
                word.push_str(&out);
                return Some(i + 1);
            }
            '\\' => match rest[i + 1..].chars().next() {
                // Line continuation: removed entirely.
                Some('\n') => i += CONTINUATION.len(),
                // The pair is kept verbatim (so an escaped `"` does not end
                // the string); its meaning is applied at quote removal.
                Some(next) => {
                    out.push(c);
                    out.push(next);
                    i += 1 + next.len_utf8();
                }
                None => return None,
            },
            '`' | '$' => {
                let len = substitution_len(&rest[i..])?;
                out.push_str(&rest[i..i + len]);
                i += len;
            }
            _ => {
                out.push(c);
                i += c.len_utf8();
            }
        }
    }
    None
}

/// Returns the length of the command substitution (or lone `$`) at the start
/// of `rest`, or `None` if a substitution is unterminated.
fn substitution_len(rest: &str) -> Option<usize> {
    if rest.starts_with('`') {
        scan_backquote(rest)
    } else if rest[1..].starts_with('(') {
        scan_dollar_paren(rest)
    } else {
        Some(1)
    }
}

fn flush(word: &mut String, tokens: &mut Vec<Token>) {
    if !word.is_empty() {
        tokens.push(Token::Word(std::mem::take(word)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lex(s: &str) -> Vec<Token> {
        tokenize(s).unwrap()
    }

    fn w(s: &str) -> Token {
        Token::Word(s.to_string())
    }

    #[test]
    fn issue_2_split_words_on_blanks() {
        assert_eq!(
            lex("echo   foo\tbar  "),
            vec![w("echo"), w("foo"), w("bar")]
        );
        assert_eq!(lex(""), vec![]);
        assert_eq!(lex(" \t "), vec![]);
    }

    #[test]
    fn issue_2_newline_token() {
        assert_eq!(
            lex("a\nb\n"),
            vec![w("a"), Token::Newline, w("b"), Token::Newline]
        );
    }

    #[test]
    fn issue_2_control_operators() {
        assert_eq!(
            lex("a&&b||c;d&e|f;;(g)"),
            vec![
                w("a"),
                Token::Op(Op::AndIf),
                w("b"),
                Token::Op(Op::OrIf),
                w("c"),
                Token::Op(Op::Semi),
                w("d"),
                Token::Op(Op::Amp),
                w("e"),
                Token::Op(Op::Pipe),
                w("f"),
                Token::Op(Op::DSemi),
                Token::Op(Op::LParen),
                w("g"),
                Token::Op(Op::RParen),
            ]
        );
    }

    #[test]
    fn issue_2_redirection_operators_longest_match() {
        let ops = |s: &str| -> Vec<Token> { lex(s) };
        assert_eq!(ops("<"), vec![Token::Op(Op::Less)]);
        assert_eq!(ops(">"), vec![Token::Op(Op::Great)]);
        assert_eq!(ops(">>"), vec![Token::Op(Op::DGreat)]);
        assert_eq!(ops("<<"), vec![Token::Op(Op::DLess)]);
        assert_eq!(ops("<<-"), vec![Token::Op(Op::DLessDash)]);
        assert_eq!(ops("<&"), vec![Token::Op(Op::LessAnd)]);
        assert_eq!(ops(">&"), vec![Token::Op(Op::GreatAnd)]);
        assert_eq!(ops("<>"), vec![Token::Op(Op::LessGreat)]);
        assert_eq!(ops(">|"), vec![Token::Op(Op::Clobber)]);
        assert_eq!(
            ops(">>>"),
            vec![Token::Op(Op::DGreat), Token::Op(Op::Great)]
        );
        assert_eq!(ops("&&&"), vec![Token::Op(Op::AndIf), Token::Op(Op::Amp)]);
        assert_eq!(ops("|||"), vec![Token::Op(Op::OrIf), Token::Op(Op::Pipe)]);
        assert_eq!(
            ops("echo a>>out"),
            vec![w("echo"), w("a"), Token::Op(Op::DGreat), w("out")]
        );
    }

    #[test]
    fn issue_2_io_number() {
        assert_eq!(
            lex("cmd 2>err 2 >x a2>y"),
            vec![
                w("cmd"),
                Token::IoNumber("2".to_string()),
                Token::Op(Op::Great),
                w("err"),
                w("2"),
                Token::Op(Op::Great),
                w("x"),
                w("a2"),
                Token::Op(Op::Great),
                w("y"),
            ]
        );
        assert_eq!(lex("1;"), vec![w("1"), Token::Op(Op::Semi)]);
    }

    #[test]
    fn issue_2_comments_ignored() {
        assert_eq!(lex("echo a # comment"), vec![w("echo"), w("a")]);
        assert_eq!(lex("# whole line\necho"), vec![Token::Newline, w("echo")]);
        assert_eq!(
            lex("echo a#b c;#x"),
            vec![w("echo"), w("a#b"), w("c"), Token::Op(Op::Semi)]
        );
        assert_eq!(
            lex("echo #x ; y\nz"),
            vec![w("echo"), Token::Newline, w("z")]
        );
    }

    #[test]
    fn issue_4_backslash_escapes_next_char() {
        // The pair is kept verbatim; quote removal happens later.
        assert_eq!(lex("echo \\$HOME"), vec![w("echo"), w("\\$HOME")]);
        assert_eq!(
            lex("echo \\#x a\\;b \\ c a\\|b"),
            vec![w("echo"), w("\\#x"), w("a\\;b"), w("\\ c"), w("a\\|b")]
        );
        assert_eq!(lex("echo \\\\"), vec![w("echo"), w("\\\\")]);
        assert_eq!(lex("\\あ"), vec![w("\\あ")]);
        // A quoted digit is not an IO_NUMBER; a quoted `>` is not an operator.
        assert_eq!(
            lex("\\2>x 2\\>x"),
            vec![w("\\2"), Token::Op(Op::Great), w("x"), w("2\\>x")]
        );
        // A quoted reserved word is an ordinary word.
        assert_eq!(lex("\\if"), vec![w("\\if")]);
    }

    #[test]
    fn issue_4_trailing_backslash_is_literal() {
        assert_eq!(lex("echo a\\"), vec![w("echo"), w("a\\")]);
    }

    #[test]
    fn issue_4_line_continuation() {
        assert_eq!(lex("echo a\\\nb"), vec![w("echo"), w("ab")]);
        assert_eq!(lex("ec\\\nho hi"), vec![w("echo"), w("hi")]);
        assert_eq!(lex("echo \\\n\\\nx"), vec![w("echo"), w("x")]);
        assert_eq!(lex("echo a\\\n"), vec![w("echo"), w("a")]);
        // Continuations inside operators.
        assert_eq!(
            lex("a &\\\n& b"),
            vec![w("a"), Token::Op(Op::AndIf), w("b")]
        );
        assert_eq!(
            lex("x <\\\n<\\\n- y"),
            vec![w("x"), Token::Op(Op::DLessDash), w("y")]
        );
        assert_eq!(
            lex("2\\\n>x"),
            vec![
                Token::IoNumber("2".to_string()),
                Token::Op(Op::Great),
                w("x")
            ]
        );
        // A continued reserved word is still recognized.
        assert_eq!(lex("i\\\nf")[0], Token::Reserved(Reserved::If));
        // A comment ends at the newline even after a backslash.
        assert_eq!(
            lex("echo a #c \\\nb"),
            vec![w("echo"), w("a"), Token::Newline, w("b")]
        );
    }

    #[test]
    fn issue_5_single_quotes_are_literal() {
        assert_eq!(lex("echo '$HOME *'"), vec![w("echo"), w("'$HOME *'")]);
        // Operators, blanks, comments, backslashes and newlines are literal.
        assert_eq!(
            lex("echo '; | && # x' 'a\\\nb' '\\'"),
            vec![w("echo"), w("'; | && # x'"), w("'a\\\nb'"), w("'\\'")]
        );
        // Quotes join with adjacent characters into one word.
        assert_eq!(
            lex("echo a'#'b '' x"),
            vec![w("echo"), w("a'#'b"), w("''"), w("x")]
        );
        // A quoted digit is not an IO_NUMBER; a quoted reserved word is a word.
        assert_eq!(
            lex("'2'>x 'if'"),
            vec![w("'2'"), Token::Op(Op::Great), w("x"), w("'if'")]
        );
        // An escaped quote does not start a quoted string; a quote in a
        // comment is ignored.
        assert_eq!(lex("echo \\'x # it's"), vec![w("echo"), w("\\'x")]);
        assert_eq!(lex("'あ'い"), vec![w("'あ'い")]);
    }

    #[test]
    fn issue_5_unterminated_single_quote() {
        assert_eq!(tokenize("echo 'abc"), Err(LexError::UnterminatedQuote));
        assert_eq!(tokenize("echo 'a\nb\n"), Err(LexError::UnterminatedQuote));
        assert_eq!(tokenize("'"), Err(LexError::UnterminatedQuote));
        assert_eq!(
            LexError::UnterminatedQuote.to_string(),
            "Syntax error: Unterminated quoted string"
        );
    }

    #[test]
    fn issue_6_double_quotes_keep_word_together() {
        // `$VAR`, blanks and glob characters stay in one word for expansion.
        assert_eq!(lex("echo \"$HOME *\""), vec![w("echo"), w("\"$HOME *\"")]);
        // Operators, `#`, single quotes and newlines are literal.
        assert_eq!(
            lex("echo \"; | && # it's\" \"a\nb\""),
            vec![w("echo"), w("\"; | && # it's\""), w("\"a\nb\"")]
        );
        // Quotes join with adjacent characters into one word.
        assert_eq!(
            lex("echo a\"#\"b \"\" 'x'\"y\""),
            vec![w("echo"), w("a\"#\"b"), w("\"\""), w("'x'\"y\"")]
        );
        // A quoted digit is not an IO_NUMBER; a quoted reserved word is a word.
        assert_eq!(
            lex("\"2\">x \"if\""),
            vec![w("\"2\""), Token::Op(Op::Great), w("x"), w("\"if\"")]
        );
        assert_eq!(lex("\"あ\"い"), vec![w("\"あ\"い")]);
    }

    #[test]
    fn issue_6_double_quote_escapes() {
        // `\"`, `\$`, `\\` and `` \` `` are kept verbatim; `\"` and `\\` do
        // not end the string.
        assert_eq!(
            lex(r#"echo "a\"b" "\$x" "\\" "\`" "\\"x"#),
            vec![
                w("echo"),
                w(r#""a\"b""#),
                w(r#""\$x""#),
                w(r#""\\""#),
                w(r#""\`""#),
                w(r#""\\"x"#),
            ]
        );
        // Other backslashes are literal and kept as-is.
        assert_eq!(lex(r#"echo "\a\'""#), vec![w("echo"), w(r#""\a\'""#)]);
        // Backslash-newline is a line continuation and is removed.
        assert_eq!(lex("echo \"a\\\nb\""), vec![w("echo"), w("\"ab\"")]);
        // An escaped `"` outside quotes does not start a quoted string.
        assert_eq!(lex("echo \\\"x # y\""), vec![w("echo"), w("\\\"x")]);
    }

    #[test]
    fn issue_6_unterminated_double_quote() {
        for input in ["echo \"abc", "echo \"a\nb\n", "\"", "echo \"a\\\"", "\"\\"] {
            assert_eq!(
                tokenize(input),
                Err(LexError::UnterminatedQuote),
                "{input:?}"
            );
        }
        // A single quote inside double quotes does not need a partner.
        assert_eq!(lex("\"'\""), vec![w("\"'\"")]);
    }

    #[test]
    fn issue_2_non_ascii_word() {
        assert_eq!(
            lex("echo あい|x"),
            vec![w("echo"), w("あい"), Token::Op(Op::Pipe), w("x")]
        );
    }
}
