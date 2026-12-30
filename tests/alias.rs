//! Integration tests for issue #43: alias substitution and the `alias` /
//! `unalias` built-ins (XCU 2.3.1).

use std::process::{Command, Output};

fn oxsh(script: &str) -> Output {
    Command::new(env!("CARGO_BIN_EXE_oxsh"))
        .arg("-c")
        .arg(script)
        .current_dir(std::env::temp_dir())
        .output()
        .expect("failed to run oxsh")
}

fn check(script: &str, expected_stdout: &str, expected_stderr: &str, expected_status: i32) {
    let o = oxsh(script);
    assert_eq!(
        String::from_utf8_lossy(&o.stdout),
        expected_stdout,
        "{script}"
    );
    assert_eq!(
        String::from_utf8_lossy(&o.stderr),
        expected_stderr,
        "{script}"
    );
    assert_eq!(o.status.code(), Some(expected_status), "{script}");
}

#[test]
fn issue_43_alias_is_expanded_on_later_line() {
    check("alias ll='echo -l'\nll x", "-l x\n", "", 0);
}

#[test]
fn issue_43_alias_not_expanded_on_same_line() {
    check("alias ll='echo -l'; ll x", "", "oxsh: ll: not found\n", 127);
}

#[test]
fn issue_43_alias_value_with_list() {
    check("alias x='echo a;echo b'\nx", "a\nb\n", "", 0);
}

#[test]
fn issue_43_trailing_blank_expands_next_word() {
    check("alias a='echo ' b='hi'\na b c", "hi c\n", "", 0);
}

#[test]
fn issue_43_no_trailing_blank_leaves_next_word() {
    check("alias a='echo' b='hi'\na b c", "b c\n", "", 0);
}

#[test]
fn issue_43_trailing_blank_chains() {
    check("alias e='echo '\ne e e", "echo echo\n", "", 0);
}

#[test]
fn issue_43_recursive_alias_stops() {
    check("alias a='echo  '\nalias b=a\nb b x", "echo x\n", "", 0);
}

#[test]
fn issue_43_unalias_a_removes_all() {
    check(
        "alias ll='echo x' e=echo\nunalias -a\nalias\nll",
        "",
        "oxsh: ll: not found\n",
        127,
    );
}

#[test]
fn issue_43_unalias_name() {
    check("alias a=b c=d\nunalias a\nalias", "c='d'\n", "", 0);
}

#[test]
fn issue_43_unalias_missing_name() {
    check("unalias zz", "", "oxsh: unalias: zz not found\n", 1);
}

#[test]
fn issue_43_alias_lists_definitions() {
    check(
        "alias q=\"it's\" a='x y'\nalias\nalias q",
        "a='x y'\nq='it'\\''s'\nq='it'\\''s'\n",
        "",
        0,
    );
}

#[test]
fn issue_43_alias_missing_name() {
    check(
        "alias a=b\nalias zz a",
        "a='b'\n",
        "oxsh: alias: zz not found\n",
        1,
    );
}

#[test]
fn issue_43_empty_alias_value_on_own_line() {
    check("alias e=\ne\necho ok", "ok\n", "", 0);
    check("alias e=\" \"\ne\necho ok", "ok\n", "", 0);
    check("alias e=\ne echo hi", "hi\n", "", 0);
    check("alias e=\nfalse\ne", "", "", 1);
    check("alias e=\ne\n\ne\necho ok", "ok\n", "", 0);
}

#[test]
fn issue_43_empty_alias_value_after_operator() {
    check("alias e=\nfalse; e\necho ok", "ok\n", "", 0);
    check("alias e=\nfalse && e\necho ok", "", "", 1);
    check("alias e=\necho x | e\ncat; echo ok", "x\nok\n", "", 0);
}

#[test]
fn issue_43_empty_alias_value_before_semicolon_is_error() {
    check(
        "alias e=\ne;\necho ok",
        "",
        "oxsh: syntax error: \";\" unexpected\n",
        2,
    );
}

#[test]
fn issue_43_trailing_blank_in_last_command_of_value() {
    check("alias a='echo x; echo ' b=hi\na b", "x\nhi\n", "", 0);
    check("alias a='b; echo ' b=true c=hi\na c", "hi\n", "", 0);
}

#[test]
fn issue_43_unterminated_quote_in_value_is_error() {
    check(
        "alias x=\"echo 'a\"\nx\necho after",
        "",
        "oxsh: Syntax error: Unterminated quoted string\n",
        2,
    );
}

#[test]
fn issue_43_alias_rejects_invalid_name() {
    check(
        "alias 'a b=c' ok=1; echo $?; alias ok",
        "2\n",
        "oxsh: alias: a b: invalid alias name\noxsh: alias: ok not found\n",
        1,
    );
}

#[test]
fn issue_43_alias_in_if_pipeline_member() {
    check(
        "alias say=echo\nif true; then say hi; fi | cat",
        "hi\n",
        "",
        0,
    );
}

#[test]
fn issue_43_self_reference_in_later_command_of_value() {
    for script in ["alias a='echo x; a'\na", "alias a='echo x && a'\na"] {
        check(script, "x\n", "oxsh: a: not found\n", 127);
    }
    check("alias a='echo x | a'\na", "", "oxsh: a: not found\n", 127);
}

#[test]
fn issue_43_mutual_reference_in_later_command_of_value() {
    check(
        "alias a='b; echo y' b='a; echo z'\na",
        "z\ny\n",
        "oxsh: a: not found\n",
        0,
    );
}

#[test]
fn issue_43_alias_after_its_expansion_is_expanded_again() {
    check("alias a='echo x'\na; a", "x\nx\n", "", 0);
    check(
        "alias a=\na a; echo s",
        "",
        "oxsh: syntax error: \";\" unexpected\n",
        2,
    );
}

#[test]
fn issue_43_unalias_invalid_option() {
    check(
        "alias a=b\nunalias -x a\necho $?\nalias",
        "2\na='b'\n",
        "oxsh: unalias: -x: invalid option\n",
        0,
    );
    check("unalias -- -x", "", "oxsh: unalias: -x not found\n", 1);
    check("unalias -", "", "oxsh: unalias: - not found\n", 1);
}
