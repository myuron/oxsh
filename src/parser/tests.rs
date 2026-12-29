use super::ast::*;
use super::*;

fn simple(words: &[&str]) -> Command {
    Command::Simple(SimpleCommand {
        words: words.iter().map(|s| s.to_string()).collect(),
        ..Default::default()
    })
}

fn pipeline(cmds: Vec<Command>) -> Pipeline {
    Pipeline {
        negated: false,
        commands: cmds,
    }
}

fn item(cmd: Command) -> ListItem {
    ListItem {
        and_or: AndOr {
            first: pipeline(vec![cmd]),
            rest: vec![],
        },
        is_async: false,
    }
}

fn list(cmds: &[&[&str]]) -> List {
    cmds.iter().map(|c| item(simple(c))).collect()
}

fn only_compound(input: &str) -> CompoundCommand {
    let l = parse(input).unwrap();
    assert_eq!(l.len(), 1);
    match &l[0].and_or.first.commands[0] {
        Command::Compound(cc, _) => cc.clone(),
        other => panic!("not compound: {other:?}"),
    }
}

fn err(input: &str) -> String {
    parse(input).unwrap_err().to_string()
}

#[test]
fn issue_7_simple_command_and_list() {
    assert_eq!(
        parse("echo a b; ls\npwd &").unwrap(),
        vec![
            item(simple(&["echo", "a", "b"])),
            item(simple(&["ls"])),
            ListItem {
                is_async: true,
                ..item(simple(&["pwd"]))
            },
        ]
    );
    assert_eq!(parse("\n\n").unwrap(), vec![]);
}

#[test]
fn issue_7_pipeline_and_or() {
    let l = parse("! a | b && c ||\n d").unwrap();
    assert_eq!(l.len(), 1);
    let ao = &l[0].and_or;
    assert_eq!(
        ao.first,
        Pipeline {
            negated: true,
            commands: vec![simple(&["a"]), simple(&["b"])],
        }
    );
    assert_eq!(
        ao.rest,
        vec![
            (AndOrOp::And, pipeline(vec![simple(&["c"])])),
            (AndOrOp::Or, pipeline(vec![simple(&["d"])])),
        ]
    );
}

#[test]
fn issue_7_assignments_and_redirects() {
    let l = parse("A=1 B= cmd x=y 2>err <in >>out").unwrap();
    let Command::Simple(sc) = &l[0].and_or.first.commands[0] else {
        panic!("not simple");
    };
    assert_eq!(
        sc.assignments,
        vec![
            Assignment {
                name: "A".into(),
                value: "1".into()
            },
            Assignment {
                name: "B".into(),
                value: "".into()
            },
        ]
    );
    assert_eq!(sc.words, vec!["cmd", "x=y"]);
    assert_eq!(
        sc.redirects,
        vec![
            Redirect {
                fd: Some(2),
                kind: RedirectKind::Output,
                target: "err".into()
            },
            Redirect {
                fd: None,
                kind: RedirectKind::Input,
                target: "in".into()
            },
            Redirect {
                fd: None,
                kind: RedirectKind::Append,
                target: "out".into()
            },
        ]
    );
    // Redirect-only and assignment-only commands are valid.
    assert!(parse(">file").is_ok());
    assert!(parse("a=b").is_ok());
}

#[test]
fn issue_7_reserved_words_only_in_command_position() {
    assert_eq!(
        parse("echo if then fi").unwrap(),
        list(&[&["echo", "if", "then", "fi"]])
    );
}

#[test]
fn issue_7_if_elif_else() {
    assert_eq!(
        only_compound("if a; then b; elif c\nthen d; else e; fi"),
        CompoundCommand::If {
            cond: list(&[&["a"]]),
            then: list(&[&["b"]]),
            elifs: vec![(list(&[&["c"]]), list(&[&["d"]]))],
            else_part: Some(list(&[&["e"]])),
        }
    );
}

#[test]
fn issue_7_loops() {
    assert_eq!(
        only_compound("while a; do b; done"),
        CompoundCommand::While {
            cond: list(&[&["a"]]),
            body: list(&[&["b"]]),
        }
    );
    assert_eq!(
        only_compound("until a\ndo\nb\ndone"),
        CompoundCommand::Until {
            cond: list(&[&["a"]]),
            body: list(&[&["b"]]),
        }
    );
    assert_eq!(
        only_compound("for i in x y; do echo; done"),
        CompoundCommand::For {
            var: "i".into(),
            words: Some(vec!["x".into(), "y".into()]),
            body: list(&[&["echo"]]),
        }
    );
    assert_eq!(
        only_compound("for i\ndo echo; done"),
        CompoundCommand::For {
            var: "i".into(),
            words: None,
            body: list(&[&["echo"]]),
        }
    );
    assert!(matches!(
        only_compound("for i in; do echo; done"),
        CompoundCommand::For { words: Some(w), .. } if w.is_empty()
    ));
}

#[test]
fn issue_7_case() {
    assert_eq!(
        only_compound("case $x in\n(a|b) echo ab;;\nc) ;;\n*) echo d\nesac"),
        CompoundCommand::Case {
            word: "$x".into(),
            items: vec![
                CaseItem {
                    patterns: vec!["a".into(), "b".into()],
                    body: list(&[&["echo", "ab"]]),
                },
                CaseItem {
                    patterns: vec!["c".into()],
                    body: vec![],
                },
                CaseItem {
                    patterns: vec!["*".into()],
                    body: list(&[&["echo", "d"]]),
                },
            ],
        }
    );
    assert!(matches!(
        only_compound("case x in esac"),
        CompoundCommand::Case { items, .. } if items.is_empty()
    ));
}

#[test]
fn issue_7_groups_and_function() {
    assert_eq!(
        only_compound("{ a; b; }"),
        CompoundCommand::BraceGroup(list(&[&["a"], &["b"]]))
    );
    assert_eq!(
        only_compound("(a)"),
        CompoundCommand::Subshell(list(&[&["a"]]))
    );
    let l = parse("f() { a; } >out").unwrap();
    assert_eq!(
        l[0].and_or.first.commands[0],
        Command::FunctionDef(FunctionDef {
            name: "f".into(),
            body: Box::new(CompoundCommand::BraceGroup(list(&[&["a"]]))),
            redirects: vec![Redirect {
                fd: None,
                kind: RedirectKind::Output,
                target: "out".into()
            }],
        })
    );
    // Compound commands accept redirections.
    let l = parse("while a; do b; done <in | c").unwrap();
    let cmds = &l[0].and_or.first.commands;
    assert_eq!(cmds.len(), 2);
    assert!(matches!(&cmds[0], Command::Compound(_, r) if r.len() == 1));
}

#[test]
fn issue_7_syntax_errors() {
    // Messages mirror dash's "Syntax error: ..." wording.
    assert_eq!(err("fi"), "syntax error: \"fi\" unexpected");
    assert_eq!(err("echo a; fi"), "syntax error: \"fi\" unexpected");
    assert_eq!(err("( )"), "syntax error: \")\" unexpected");
    assert_eq!(err("echo )"), "syntax error: \")\" unexpected");
    assert_eq!(err("in"), "syntax error: \"in\" unexpected");
    assert_eq!(err("! ! true"), "syntax error: \"!\" unexpected");
    assert_eq!(
        err("while true; do done"),
        "syntax error: \"done\" unexpected"
    );
    assert_eq!(err("if true; then fi"), "syntax error: \"fi\" unexpected");
    assert_eq!(
        err("echo > ;"),
        "syntax error: \";\" unexpected (expecting word)"
    );
    assert_eq!(
        err("for 1 in a; do :; done"),
        "syntax error: bad for loop variable"
    );
    assert_eq!(err("a-b() { :; }"), "syntax error: a-b: bad function name");
    assert!(!parse("fi").unwrap_err().is_incomplete());
}

#[test]
fn issue_7_incomplete_input() {
    for input in [
        "if",
        "if true; then",
        "if true\n",
        "echo a &&",
        "echo a |\n",
        "{ echo }",
        "case x in",
        "case x in a) echo",
        "for i in a b",
        "while true; do echo",
        "(echo",
        "f()",
        "!",
    ] {
        let e = parse(input).unwrap_err();
        assert!(e.is_incomplete(), "{input:?}: {e}");
    }
    assert_eq!(
        err("if true; then"),
        "syntax error: end of file unexpected (expecting \"fi\")"
    );
    assert_eq!(
        err("{ echo }"),
        "syntax error: end of file unexpected (expecting \"}\")"
    );
    assert_eq!(err("echo a &&"), "syntax error: end of file unexpected");
    // A newline-terminated dangling redirection is an error, not incomplete.
    assert!(!parse("echo <\n").unwrap_err().is_incomplete());
}

#[test]
fn issue_7_complete_command_by_line() {
    let mut p = Parser::new("echo a; echo b\nls\n");
    assert_eq!(
        p.parse_complete_command().unwrap(),
        Some(list(&[&["echo", "a"], &["echo", "b"]]))
    );
    assert_eq!(p.parse_complete_command().unwrap(), Some(list(&[&["ls"]])));
    assert_eq!(p.parse_complete_command().unwrap(), None);
}

#[test]
fn issue_5_unterminated_quote_is_incomplete() {
    for input in ["echo 'abc", "echo 'a\nb\n", "if true; then echo '"] {
        let e = parse(input).unwrap_err();
        assert!(e.is_incomplete(), "{input:?}: {e}");
        assert_eq!(e.to_string(), "Syntax error: Unterminated quoted string");
    }
    // A backslash inside single quotes is literal and does not escape `'`.
    assert_eq!(
        parse("echo 'a\\' b").unwrap(),
        list(&[&["echo", "'a\\'", "b"]])
    );
}

#[test]
fn issue_6_double_quotes_in_commands() {
    assert_eq!(
        parse("echo \"a; b\" \"x\\\"y\" && echo \"\\$\"").unwrap(),
        vec![ListItem {
            and_or: AndOr {
                first: pipeline(vec![simple(&["echo", "\"a; b\"", "\"x\\\"y\""])]),
                rest: vec![(AndOrOp::And, pipeline(vec![simple(&["echo", "\"\\$\""])]))],
            },
            is_async: false,
        }]
    );
    let e = parse("echo \"abc").unwrap_err();
    assert!(e.is_incomplete(), "{e}");
    assert_eq!(e.to_string(), "Syntax error: Unterminated quoted string");
}

#[test]
fn issue_5_unterminated_quote_after_complete_command() {
    // Commands before the bad quote are still returned; the error appears
    // only when parsing reaches it.
    let mut p = Parser::new("echo a\necho 'b");
    assert_eq!(
        p.parse_complete_command().unwrap(),
        Some(list(&[&["echo", "a"]]))
    );
    let e = p.parse_complete_command().unwrap_err();
    assert!(e.is_incomplete(), "{e}");
    assert_eq!(e.to_string(), "Syntax error: Unterminated quoted string");
    // Inside a construct, the lex error takes precedence over EOF.
    for input in ["echo a && echo 'b", "if true; then echo 'b", "for 'x", "'"] {
        let e = Parser::new(input).parse_complete_command().unwrap_err();
        assert_eq!(e, ParseError::Lex(LexError::UnterminatedQuote), "{input:?}");
    }
}
