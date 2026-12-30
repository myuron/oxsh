//! Converts a parsed command back into shell source, so that a compound
//! command can be run by a child copy of the shell (a subshell environment,
//! XCU 2.12) as a member of a pipeline.
//!
//! Only constructs the executor implements are converted; anything else is
//! reported as unsupported, just as running it directly would be.

use crate::parser::ast::{AndOr, AndOrOp, Command, CompoundCommand, List, Pipeline};

use super::simple::ExecError;

/// Shell source for a compound command.
pub fn compound_source(cmd: &CompoundCommand) -> Result<String, ExecError> {
    let mut out = String::new();
    write_compound(&mut out, cmd)?;
    Ok(out)
}

/// Shell source for a list.
pub fn list_source(list: &List) -> Result<String, ExecError> {
    let mut out = String::new();
    write_list(&mut out, list)?;
    Ok(out)
}

fn write_list(out: &mut String, list: &List) -> Result<(), ExecError> {
    for item in list {
        write_and_or(out, &item.and_or)?;
        out.push_str(if item.is_async { " &\n" } else { "\n" });
    }
    Ok(())
}

fn write_and_or(out: &mut String, and_or: &AndOr) -> Result<(), ExecError> {
    write_pipeline(out, &and_or.first)?;
    for (op, pipeline) in &and_or.rest {
        out.push_str(match op {
            AndOrOp::And => " && ",
            AndOrOp::Or => " || ",
        });
        write_pipeline(out, pipeline)?;
    }
    Ok(())
}

fn write_pipeline(out: &mut String, pipeline: &Pipeline) -> Result<(), ExecError> {
    if pipeline.negated {
        out.push_str("! ");
    }
    for (i, cmd) in pipeline.commands.iter().enumerate() {
        if i > 0 {
            out.push_str(" | ");
        }
        write_command(out, cmd)?;
    }
    Ok(())
}

fn write_command(out: &mut String, cmd: &Command) -> Result<(), ExecError> {
    match cmd {
        Command::Simple(simple) => {
            if !simple.redirects.is_empty() {
                return Err(ExecError::Unsupported("redirections"));
            }
            // Assignment values and words are kept as raw source text,
            // quoting included.
            let assignments = simple
                .assignments
                .iter()
                .map(|a| format!("{}={}", a.name, a.value));
            let words = simple.words.iter().cloned();
            out.push_str(&assignments.chain(words).collect::<Vec<_>>().join(" "));
            Ok(())
        }
        Command::Compound(compound, redirects) => {
            if !redirects.is_empty() {
                return Err(ExecError::Unsupported("redirections"));
            }
            write_compound(out, compound)
        }
        Command::FunctionDef(_) => Err(ExecError::Unsupported("function definitions")),
    }
}

fn write_compound(out: &mut String, cmd: &CompoundCommand) -> Result<(), ExecError> {
    match cmd {
        CompoundCommand::If {
            cond,
            then,
            elifs,
            else_part,
        } => {
            out.push_str("if\n");
            write_list(out, cond)?;
            out.push_str("then\n");
            write_list(out, then)?;
            for (cond, body) in elifs {
                out.push_str("elif\n");
                write_list(out, cond)?;
                out.push_str("then\n");
                write_list(out, body)?;
            }
            if let Some(body) = else_part {
                out.push_str("else\n");
                write_list(out, body)?;
            }
            out.push_str("fi");
            Ok(())
        }
        CompoundCommand::BraceGroup(_) => Err(ExecError::Unsupported("brace groups")),
        CompoundCommand::Subshell(list) => {
            out.push_str("(\n");
            write_list(out, list)?;
            out.push(')');
            Ok(())
        }
        CompoundCommand::For { .. } => Err(ExecError::Unsupported("for loops")),
        CompoundCommand::Case { word, items } => {
            out.push_str("case ");
            out.push_str(word);
            out.push_str(" in\n");
            for item in items {
                out.push('(');
                out.push_str(&item.patterns.join("|"));
                out.push_str(")\n");
                write_list(out, &item.body)?;
                out.push_str(";;\n");
            }
            out.push_str("esac");
            Ok(())
        }
        CompoundCommand::While { cond, body } => write_loop(out, "while", cond, body),
        CompoundCommand::Until { cond, body } => write_loop(out, "until", cond, body),
    }
}

fn write_loop(out: &mut String, keyword: &str, cond: &List, body: &List) -> Result<(), ExecError> {
    out.push_str(keyword);
    out.push('\n');
    write_list(out, cond)?;
    out.push_str("do\n");
    write_list(out, body)?;
    out.push_str("done");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser::parse;

    fn round_trip(script: &str) -> String {
        let list = parse(script).expect("parse");
        match &list[0].and_or.first.commands[0] {
            Command::Compound(cmd, _) => compound_source(cmd).expect("source"),
            other => panic!("not compound: {other:?}"),
        }
    }

    #[test]
    fn issue_36_if_source_reparses_to_same_ast() {
        let script =
            "if ! a 'b c' && d || e | f; then g; elif h; then i; else if j; then k; fi; fi";
        let source = round_trip(script);
        let original = parse(script).expect("parse");
        let reparsed = parse(&source).expect("reparse");
        assert_eq!(original, reparsed, "{source}");
    }

    #[test]
    fn issue_37_while_until_source_reparses_to_same_ast() {
        for script in [
            "while ! a 'b c' && d || e | f; do g; until h; do i; done; done",
            "until while a; do b; done; do if c; then d; fi; done",
        ] {
            let source = round_trip(script);
            let original = parse(script).expect("parse");
            let reparsed = parse(&source).expect("reparse");
            assert_eq!(original, reparsed, "{source}");
        }
    }

    #[test]
    fn issue_39_case_source_reparses_to_same_ast() {
        for script in [
            "case 'a b' in (a|\"b\") c && d;; *.[ch]) ;; \\*) case x in x) e | f; esac; esac",
            "case x in esac",
        ] {
            let source = round_trip(script);
            let original = parse(script).expect("parse");
            let reparsed = parse(&source).expect("reparse");
            assert_eq!(original, reparsed, "{source}");
        }
    }

    #[test]
    fn issue_22_assignment_source_reparses_to_same_ast() {
        let script = "if A=1 B='x y' c \"$A\"; then D=$A; fi";
        let source = round_trip(script);
        let original = parse(script).expect("parse");
        let reparsed = parse(&source).expect("reparse");
        assert_eq!(original, reparsed, "{source}");
    }

    #[test]
    fn issue_36_unsupported_compound_source() {
        let list = parse("if true; then { a; }; fi").expect("parse");
        let Command::Compound(cmd, _) = &list[0].and_or.first.commands[0] else {
            panic!("not compound");
        };
        assert!(matches!(
            compound_source(cmd),
            Err(ExecError::Unsupported("brace groups"))
        ));
    }
}
