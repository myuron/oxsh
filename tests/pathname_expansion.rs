//! Integration tests for issue #34: pathname expansion with `*`, `?` and
//! `[...]` (XCU 2.6.6, 2.13). Expected output was checked against dash.

use std::path::PathBuf;
use std::process::Command;

/// Runs `script` in a fresh empty directory named after `name`.
fn check(name: &str, script: &str, expected_stdout: &str) {
    let dir: PathBuf = std::env::temp_dir().join(format!("oxsh-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("failed to create test directory");
    let o = Command::new(env!("CARGO_BIN_EXE_oxsh"))
        .arg("-c")
        .arg(script)
        .current_dir(&dir)
        .output()
        .expect("failed to run oxsh");
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(
        String::from_utf8_lossy(&o.stdout),
        expected_stdout,
        "{script}"
    );
    assert_eq!(String::from_utf8_lossy(&o.stderr), "", "{script}");
    assert_eq!(o.status.code(), Some(0), "{script}");
}

#[test]
fn issue_34_star_matches_files() {
    check(
        "star",
        "touch b.rs a.rs c.txt .h.rs; echo *.rs",
        "a.rs b.rs\n",
    );
}

#[test]
fn issue_34_bracket_expressions() {
    check(
        "bracket",
        "touch a b c ab; echo [a-b] [!a] ?",
        "a b b c a b c\n",
    );
    check(
        "class",
        "touch Ab 1b; echo [[:upper:]]b [[:digit:]]*",
        "Ab 1b\n",
    );
}

#[test]
fn issue_34_leading_dot_must_be_explicit() {
    check(
        "dot",
        "touch .x y; echo * .*; echo .?",
        "y . .. .x\n.. .x\n",
    );
}

#[test]
fn issue_34_no_match_keeps_pattern() {
    check("nomatch", "echo *.nomatch [z", "*.nomatch [z\n");
}

#[test]
fn issue_34_set_f_disables_expansion() {
    check(
        "noglob",
        "touch a.rs; set -f; echo *.rs; set +f; echo *.rs",
        "*.rs\na.rs\n",
    );
}

#[test]
fn issue_34_directories() {
    check(
        "dirs",
        "mkdir d e; touch d/1 e/2 f; echo */ */*; echo d/*",
        "d/ e/ d/1 e/2\nd/1\n",
    );
}

#[test]
fn issue_34_quoted_pattern_characters_are_literal() {
    check("quoted", "touch ab; echo \"a\"* 'a'?", "ab ab\n");
}

#[test]
fn issue_34_pathname_expansion_after_command_substitution() {
    check(
        "after-cmdsubst",
        "touch a.rs b.rs; echo $(ls a.rs | sed s/a/?/); echo `ls b.rs | sed s/b/*/`",
        "a.rs b.rs\na.rs b.rs\n",
    );
}
