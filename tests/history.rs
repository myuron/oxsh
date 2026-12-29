//! Integration tests for issue #85: the command history list, HISTFILE /
//! HISTSIZE and the `fc` built-in (POSIX.1-2017 XCU fc). Listing uses the
//! POSIX `"%d\t%s\n"` format rather than dash's `"%5d %s\n"`.

use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

/// Runs an interactive oxsh reading `input`, with `env` added.
fn interactive(input: &str, env: &[(&str, &Path)]) -> Output {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_oxsh"));
    cmd.arg("-i")
        .env_remove("HISTFILE")
        .env_remove("HISTSIZE")
        .env_remove("FCEDIT")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for (k, v) in env {
        cmd.env(k, v);
    }
    let mut child = cmd.spawn().expect("failed to run oxsh");
    child
        .stdin
        .take()
        .expect("stdin")
        .write_all(input.as_bytes())
        .expect("write stdin");
    child.wait_with_output().expect("wait oxsh")
}

fn s(b: &[u8]) -> String {
    String::from_utf8_lossy(b).into_owned()
}

/// A fresh empty directory for one test.
fn test_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("oxsh-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create test directory");
    dir
}

#[test]
fn issue_85_fc_l_lists_previous_commands() {
    let o = interactive("echo a\necho b\nfc -l\n", &[]);
    assert_eq!(s(&o.stdout), "a\nb\n1\techo a\n2\techo b\n");
    assert_eq!(o.status.code(), Some(0));
}

#[test]
fn issue_85_fc_l_ranges_reverse_and_no_numbers() {
    let o = interactive(
        "echo a\necho b\necho c\nfc -l -r\nfc -ln 1 2\nfc -l 3 1\nfc -l 2 99\nfc -l ech\n",
        &[],
    );
    assert_eq!(
        s(&o.stdout),
        "a\nb\nc\n\
         3\techo c\n2\techo b\n1\techo a\n\
         \techo a\n\techo b\n\
         3\techo c\n2\techo b\n1\techo a\n\
         2\techo b\n3\techo c\n4\tfc -l -r\n5\tfc -ln 1 2\n6\tfc -l 3 1\n\
         3\techo c\n4\tfc -l -r\n5\tfc -ln 1 2\n6\tfc -l 3 1\n7\tfc -l 2 99\n"
    );
    assert_eq!(o.status.code(), Some(0));
}

#[test]
fn issue_85_fc_s_reexecutes_previous_command() {
    let o = interactive("echo a\nfc -s\n", &[]);
    assert_eq!(s(&o.stdout), "a\na\n");
    // The re-executed command is echoed to standard error, like dash.
    assert_eq!(s(&o.stderr), "$ $ echo a\n$ \n");
}

#[test]
fn issue_85_fc_s_substitution_and_history_entry() {
    let o = interactive(
        "echo a\necho x\nfc -s a=b 1\nfc -s ech\nfc -s -3\nfc -l\n",
        &[],
    );
    // The fc command itself is replaced by the command it re-executes.
    assert_eq!(
        s(&o.stdout),
        "a\nx\nb\nb\nx\n\
         1\techo a\n2\techo x\n3\techo b\n4\techo b\n5\techo x\n"
    );
    assert_eq!(o.status.code(), Some(0));
}

#[test]
fn issue_85_fc_s_status_and_errors() {
    let o = interactive("false\nfc -s\n", &[]);
    assert_eq!(o.status.code(), Some(1));
    let o = interactive("echo a\nfc -s zzz\n", &[]);
    assert_eq!(s(&o.stdout), "a\n");
    assert!(s(&o.stderr).contains("oxsh: fc: zzz: no command found"));
    assert_eq!(o.status.code(), Some(2));
    let o = interactive("fc -q\n", &[]);
    assert!(s(&o.stderr).contains("oxsh: fc: -q: invalid option"));
    assert_eq!(o.status.code(), Some(2));
}

#[test]
fn issue_85_fc_without_history_is_an_error() {
    let o = Command::new(env!("CARGO_BIN_EXE_oxsh"))
        .args(["-c", "fc -l"])
        .output()
        .expect("run oxsh");
    assert_eq!(s(&o.stdout), "");
    assert_eq!(s(&o.stderr), "oxsh: fc: history not active\n");
    assert_eq!(o.status.code(), Some(2));
}

/// A built-in in a pipeline is still found (XCU 2.9.1.1); it runs in a
/// child shell, where history is not active.
#[test]
fn issue_85_fc_in_pipeline_is_a_builtin() {
    let o = Command::new(env!("CARGO_BIN_EXE_oxsh"))
        .args(["-c", "true | fc -l; echo st=$?; fc -l | cat; echo st=$?"])
        .output()
        .expect("run oxsh");
    assert_eq!(s(&o.stdout), "st=2\nst=0\n");
    assert_eq!(
        s(&o.stderr),
        "oxsh: fc: history not active\noxsh: fc: history not active\n"
    );
    assert_eq!(o.status.code(), Some(0));
}

#[test]
fn issue_85_fc_edits_with_editor() {
    let dir = test_dir("issue85-edit");
    let editor = dir.join("ed.sh");
    std::fs::write(
        &editor,
        "#!/bin/sh\nsed 's/a/b/' \"$1\" >\"$1.new\" && mv \"$1.new\" \"$1\"\n",
    )
    .expect("write editor");
    std::fs::set_permissions(&editor, std::fs::Permissions::from_mode(0o755))
        .expect("chmod editor");
    let o = interactive(&format!("echo a\nfc -e {}\nfc -l\n", editor.display()), &[]);
    assert_eq!(s(&o.stdout), "a\nb\n1\techo a\n2\techo b\n");
    // FCEDIT names the default editor; a failing editor runs nothing.
    let o = interactive("echo a\nfc\n", &[("FCEDIT", Path::new("false"))]);
    assert_eq!(s(&o.stdout), "a\n");
    assert_eq!(o.status.code(), Some(1));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn issue_85_histfile_saves_and_restores_history() {
    let dir = test_dir("issue85-histfile");
    let file = dir.join("hist");
    let o = interactive("echo a\necho a=b\nfc -s a=c 1\n", &[("HISTFILE", &file)]);
    assert_eq!(s(&o.stdout), "a\na=b\nc\n");
    assert_eq!(
        std::fs::read_to_string(&file).expect("read HISTFILE"),
        "echo a\necho a=b\necho c\n"
    );
    let mode = std::fs::metadata(&file)
        .expect("stat HISTFILE")
        .permissions()
        .mode();
    assert_eq!(mode & 0o777, 0o600, "a new HISTFILE is private");
    let o = interactive("fc -l\n", &[("HISTFILE", &file)]);
    assert_eq!(s(&o.stdout), "1\techo a\n2\techo a=b\n3\techo c\n");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn issue_85_histsize_limits_history() {
    let dir = test_dir("issue85-histsize");
    let file = dir.join("hist");
    std::fs::write(&file, "echo 1\necho 2\necho 3\necho 4\n").expect("write HISTFILE");
    let o = interactive(
        "echo 5\nfc -l\n",
        &[("HISTFILE", &file), ("HISTSIZE", Path::new("3"))],
    );
    // Only the last HISTSIZE commands are kept, numbered from 1 on load,
    // and HISTFILE is rewritten to hold the same commands.
    assert_eq!(s(&o.stdout), "5\n3\techo 4\n4\techo 5\n");
    assert_eq!(
        std::fs::read_to_string(&file).expect("read HISTFILE"),
        "echo 4\necho 5\nfc -l\n"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// `fc -s 1` naming itself re-executes itself; the nesting is bounded
/// instead of overflowing the stack.
#[test]
fn issue_85_fc_s_recursion_is_bounded() {
    let o = interactive("fc -s 1\necho hi\nfc -s 1\n", &[]);
    assert_eq!(s(&o.stdout), "hi\n");
    assert!(
        s(&o.stderr).contains("oxsh: fc: called recursively too many times"),
        "stderr: {}",
        s(&o.stderr)
    );
    assert_eq!(o.status.code(), Some(2));
}

/// When the editor fails nothing is run and the `fc` command itself is not
/// left in the history (XCU fc DESCRIPTION).
#[test]
fn issue_85_fc_failed_edit_leaves_no_history_entry() {
    let o = interactive("echo a\nfc -e false\nfc -l\n", &[]);
    assert_eq!(s(&o.stdout), "a\n1\techo a\n");
}
