//! Integration tests for issue #39: the case conditional construct (XCU 2.9.4).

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
fn issue_39_case_alternatives_and_default() {
    let script = |w: &str| format!("case {w} in a|b) echo ab;; *) echo other;; esac");
    check(&script("a"), "ab\n", 0);
    check(&script("b"), "ab\n", 0);
    check(&script("zz"), "other\n", 0);
    check("case x in (x) echo paren;; esac", "paren\n", 0);
    check("case x in x) echo 1;; x) echo 2;; esac", "1\n", 0);
    check("case x in x) echo a; echo b; esac", "a\nb\n", 0);
    check(
        "case x in\n  y) echo y ;;\n  x)\n    echo x\n    ;;\nesac",
        "x\n",
        0,
    );
    check("false; case $? in 1) echo one;; esac", "one\n", 0);
}

#[test]
fn issue_39_case_exit_status() {
    check("false; case x in y) echo y;; esac; echo $?", "0\n", 0);
    check("false; case x in x) ;; esac; echo $?", "0\n", 0);
    check("case x in x) false;; esac", "", 1);
    check("case x in x) false;; esac; echo $?", "1\n", 0);
}

#[test]
fn issue_39_case_glob_patterns() {
    check(
        "case foo.c in *.h) echo h;; *.[ch]) echo c;; esac",
        "c\n",
        0,
    );
    check("case abc in a?c) echo q;; esac", "q\n", 0);
    check("case a in [!a]) echo n;; [a]) echo y;; esac", "y\n", 0);
    check("case .x in *x) echo dot;; esac", "dot\n", 0);
    check("case a/b in a*b) echo slash;; esac", "slash\n", 0);
}

#[test]
fn issue_39_case_quoted_patterns_are_literal() {
    check("case '*' in \"*\") echo star;; esac", "star\n", 0);
    check(
        "case a in \"*\") echo bad;; \\*) echo bad2;; '[a]') echo bad3;; *) echo ok;; esac",
        "ok\n",
        0,
    );
    check("case 'a b' in a\\ b) echo sp;; esac", "sp\n", 0);
}

#[test]
fn issue_39_case_in_pipeline() {
    check("case x in x) echo hi;; esac | cat", "hi\n", 0);
    check("case x in x) false;; esac | cat; echo $?", "0\n", 0);
    check("echo | case y in x|y) echo p;; esac", "p\n", 0);
}
