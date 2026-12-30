//! Integration tests for issue #31: command substitution (XCU 2.6.3).

use std::process::{Command, Output};

fn oxsh(script: &str) -> Output {
    Command::new(env!("CARGO_BIN_EXE_oxsh"))
        .arg("-c")
        .arg(script)
        .current_dir(std::env::temp_dir())
        .output()
        .expect("failed to run oxsh")
}

fn check(script: &str, expected_stdout: &str, expected_status: i32) {
    let o = oxsh(script);
    assert_eq!(
        String::from_utf8_lossy(&o.stdout),
        expected_stdout,
        "{script}"
    );
    assert_eq!(String::from_utf8_lossy(&o.stderr), "", "{script}");
    assert_eq!(o.status.code(), Some(expected_status), "{script}");
}

#[test]
fn issue_31_dollar_paren_substitutes_output() {
    check("echo $(echo hi)", "hi\n", 0);
    check("echo a$(echo b)c", "abc\n", 0);
    check("echo $(echo a | tr a b)", "b\n", 0);
}

#[test]
fn issue_31_trailing_newlines_removed() {
    check("echo $(echo x; echo; echo)y", "xy\n", 0);
}

#[test]
fn issue_31_nested_dollar_paren() {
    check("echo $(echo $(echo nested))", "nested\n", 0);
    check("echo $(echo `echo mix`)", "mix\n", 0);
}

#[test]
fn issue_31_backquote_form() {
    check("echo `echo back`", "back\n", 0);
    check("echo `echo \\`echo inner\\``", "inner\n", 0);
}

#[test]
fn issue_31_inherits_exit_status() {
    check("false; echo $(echo $?)", "1\n", 0);
    check("echo $(false)x; echo $?", "x\n0\n", 0);
}

#[test]
fn issue_31_not_found_inside_substitution() {
    let o = oxsh("echo $(nonexistent_cmd_x)z");
    assert_eq!(String::from_utf8_lossy(&o.stdout), "z\n");
    assert!(!o.stderr.is_empty());
    assert_eq!(o.status.code(), Some(0));
}

#[test]
fn issue_31_unterminated_is_syntax_error() {
    let o = oxsh("echo $(echo hi");
    assert_eq!(o.stdout, b"");
    assert_eq!(o.status.code(), Some(2));
}

#[test]
fn issue_31_substitution_in_pipeline_reads_pipe() {
    let o = Command::new(env!("CARGO_BIN_EXE_oxsh"))
        .arg("-c")
        .arg("echo hi | echo $(cat)")
        .stdin(std::process::Stdio::null())
        .output()
        .expect("failed to run oxsh");
    assert_eq!(String::from_utf8_lossy(&o.stdout), "hi\n");
    assert_eq!(String::from_utf8_lossy(&o.stderr), "");
    assert_eq!(o.status.code(), Some(0));
}

#[test]
fn issue_31_substitution_sees_shell_variables() {
    let o = oxsh("A=1; echo $(echo $A) `echo $A`");
    assert_eq!(String::from_utf8_lossy(&o.stdout), "1 1\n");
    assert_eq!(String::from_utf8_lossy(&o.stderr), "");
    assert_eq!(o.status.code(), Some(0));
}

#[test]
fn issue_31_substitution_assignment_does_not_leak() {
    let o = oxsh("A=1; echo $(A=2; echo $A) $A");
    assert_eq!(String::from_utf8_lossy(&o.stdout), "2 1\n");
    assert_eq!(o.status.code(), Some(0));
}

#[test]
fn issue_31_assignment_takes_substitution_status() {
    // XCU 2.9.1: without a command name, the status is that of the last
    // command substitution performed, or zero if there was none.
    check("x=$(false); echo $?", "1\n", 0);
    check("x=$(false) || echo failed", "failed\n", 0);
    check("x=`false`; echo $?", "1\n", 0);
    check("false; x=$(true); echo $?", "0\n", 0);
    check("false; x=1; echo $?", "0\n", 0);
    check("x=$(false) y=$(true); echo $?", "0\n", 0);
    check("x=$(true) y=$(false); echo $?", "1\n", 0);
    // Redirections only, or together with assignments; the assignments are
    // expanded after the redirections.
    check("x=$(false) </dev/null; echo $?", "1\n", 0);
    check("false; x=1 </dev/null; echo $?", "0\n", 0);
    check("<$(false)/dev/null; echo $?", "1\n", 0);
    check("x=$(true) <$(false)/dev/null; echo $?", "0\n", 0);
    check("x=$(false) <$(true)/dev/null; echo $?", "1\n", 0);
    check("true | x=$(false); echo $?", "1\n", 0);
}
