//! Built-in utilities run inside the shell process.

mod fc;

/// A built-in: takes its arguments (without the name) and the current `$?`,
/// and returns its exit status.
pub type Builtin = fn(args: &[String], last_status: i32) -> i32;

/// Looks up the built-in named `name`.
pub fn find(name: &str) -> Option<Builtin> {
    match name {
        "fc" => Some(fc::fc),
        _ => None,
    }
}
