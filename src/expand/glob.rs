//! Pathname expansion (XCU 2.6.6).

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use super::pattern::{self, PatChar};

/// The `noglob` shell option (`set -f`).
static NOGLOB: AtomicBool = AtomicBool::new(false);

/// Sets the `noglob` option; while it is on, pathname expansion is skipped.
pub fn set_noglob(on: bool) {
    NOGLOB.store(on, Ordering::Relaxed);
}

/// Whether the `noglob` option is on.
pub fn noglob() -> bool {
    NOGLOB.load(Ordering::Relaxed)
}

/// Expands `word` into the sorted pathnames it matches. A word with no
/// unquoted pattern characters, a word that matches nothing, and any word
/// while `noglob` is on are left unchanged.
pub fn expand_pathname(word: &str) -> Vec<String> {
    if noglob() {
        return vec![word.to_string()];
    }
    let pat = pattern::parse_word(word);
    if !pattern::has_special(&pat) {
        return vec![word.to_string()];
    }
    let mut found = glob(&pat);
    if found.is_empty() {
        return vec![word.to_string()];
    }
    found.sort();
    found
}

/// Returns every existing pathname matching `pat`, unsorted.
fn glob(pat: &[PatChar]) -> Vec<String> {
    let mut paths = vec![String::new()];
    for (i, comp) in pat.split(|p| p.ch == '/').enumerate() {
        if i > 0 {
            for path in &mut paths {
                path.push('/');
            }
        }
        if pattern::has_special(comp) {
            paths = paths
                .iter()
                .flat_map(|prefix| matching_entries(prefix, comp))
                .collect();
        } else {
            let literal: String = comp.iter().map(|p| p.ch).collect();
            for path in &mut paths {
                path.push_str(&literal);
            }
        }
        if paths.is_empty() {
            break;
        }
    }
    paths.retain(|p| Path::new(p).symlink_metadata().is_ok());
    paths
}

/// Returns `prefix` joined with each entry of the directory `prefix` that
/// matches the single path component `comp`. A leading `.` must be matched
/// explicitly (XCU 2.13.3).
fn matching_entries(prefix: &str, comp: &[PatChar]) -> Vec<String> {
    let dir = if prefix.is_empty() { "." } else { prefix };
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let explicit_dot = comp.first().is_some_and(|p| p.ch == '.');
    let names = entries
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .chain([".".to_string(), "..".to_string()]);
    names
        .filter(|name| explicit_dot || !name.starts_with('.'))
        .filter(|name| pattern::matches(comp, &name.chars().collect::<Vec<_>>()))
        .map(|name| format!("{prefix}{name}"))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn issue_34_glob_absolute_path() {
        let got = glob(&pattern::parse_word("/d?v"));
        assert_eq!(got, vec!["/dev".to_string()]);
        let got = glob(&pattern::parse_word("/de[v]/"));
        assert_eq!(got, vec!["/dev/".to_string()]);
    }
}
