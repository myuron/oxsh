//! The command history list of an interactive shell (POSIX.1-2017 XCU sh:
//! Command History List, and the HISTFILE / HISTSIZE variables).
//!
//! Commands are numbered from 1. Until shell variables exist, HISTFILE and
//! HISTSIZE are taken from the environment. The history is only active in
//! an interactive shell; [`init`] activates it.

use std::collections::VecDeque;
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};

/// Number of commands kept when HISTSIZE is unset or invalid (XCU requires
/// at least 128).
pub const DEFAULT_SIZE: usize = 128;

/// The history of the running shell; `None` while history is inactive.
static HISTORY: Mutex<Option<History>> = Mutex::new(None);

/// A numbered list of the most recent commands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct History {
    entries: VecDeque<String>,
    /// Number of the oldest entry.
    first: usize,
    /// Maximum number of entries kept.
    limit: usize,
    /// File the history is saved to after each command.
    file: Option<PathBuf>,
}

impl History {
    /// An empty history keeping at most `limit` commands.
    pub fn new(limit: usize, file: Option<PathBuf>) -> Self {
        History {
            entries: VecDeque::new(),
            first: 1,
            limit: limit.max(1),
            file,
        }
    }

    /// Appends a command, dropping the oldest ones beyond the limit.
    pub fn add(&mut self, command: &str) {
        self.entries.push_back(command.to_string());
        while self.entries.len() > self.limit {
            self.entries.pop_front();
            self.first += 1;
        }
    }

    /// Number of the newest command, or `first - 1` when empty.
    pub fn newest(&self) -> usize {
        self.first + self.entries.len() - 1
    }

    /// Number of the oldest command.
    pub fn oldest(&self) -> usize {
        self.first
    }

    /// The command numbered `number`, if it is still in the list.
    pub fn get(&self, number: usize) -> Option<&str> {
        let index = number.checked_sub(self.first)?;
        self.entries.get(index).map(String::as_str)
    }

    /// Replaces the newest command (the one being executed).
    pub fn replace_newest(&mut self, command: &str) {
        match self.entries.back_mut() {
            Some(last) => *last = command.to_string(),
            None => self.add(command),
        }
    }

    /// Removes the newest command (an `fc` whose edit failed).
    pub fn remove_newest(&mut self) {
        self.entries.pop_back();
    }

    /// Writes all commands to the history file, one per line.
    fn save(&self) -> std::io::Result<()> {
        let Some(file) = &self.file else {
            return Ok(());
        };
        let mut text = String::new();
        for entry in &self.entries {
            text.push_str(entry);
            text.push('\n');
        }
        // Created readable by the owner only, as the commands may contain
        // secrets; the mode of an existing file is left alone.
        std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(file)
            .and_then(|mut f| f.write_all(text.as_bytes()))
    }
}

/// Parses a HISTSIZE value; invalid or zero values give the default.
pub fn parse_size(value: Option<&str>) -> usize {
    value
        .and_then(|v| v.trim().parse().ok())
        .filter(|&n: &usize| n > 0)
        .unwrap_or(DEFAULT_SIZE)
}

fn lock() -> MutexGuard<'static, Option<History>> {
    // A poisoned lock only means another thread panicked; the data is
    // still a valid history.
    HISTORY.lock().unwrap_or_else(|e| e.into_inner())
}

/// Activates the history, loading the commands in HISTFILE if it is set
/// and readable.
pub fn init() {
    let limit = parse_size(std::env::var("HISTSIZE").ok().as_deref());
    let file = std::env::var_os("HISTFILE")
        .filter(|f| !f.is_empty())
        .map(PathBuf::from);
    let mut history = History::new(limit, file.clone());
    if let Some(text) = file.and_then(|f| std::fs::read_to_string(f).ok()) {
        for line in text.lines() {
            history.add(line);
        }
        // Renumber the commands that survived the limit from 1.
        history.first = 1;
    }
    *lock() = Some(history);
}

/// Enters a command read by the shell into the history, if active.
pub fn add(command: &str) {
    if let Some(history) = lock().as_mut() {
        history.add(command.strip_suffix('\n').unwrap_or(command));
    }
}

/// Saves the history to HISTFILE after a command has run.
pub fn save() {
    let Some(history) = lock().clone() else {
        return;
    };
    if let (Err(e), Some(file)) = (history.save(), &history.file) {
        eprintln!("oxsh: {}: {e}", file.display());
    }
}

/// A copy of the history, or `None` if it is inactive.
pub fn snapshot() -> Option<History> {
    lock().clone()
}

/// Replaces the newest command, if history is active.
pub fn replace_newest(command: &str) {
    if let Some(history) = lock().as_mut() {
        history.replace_newest(command);
    }
}

/// Removes the newest command, if history is active.
pub fn remove_newest() {
    if let Some(history) = lock().as_mut() {
        history.remove_newest();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn issue_85_history_numbers_and_limit() {
        let mut h = History::new(2, None);
        h.add("a");
        h.add("b");
        h.add("c");
        assert_eq!((h.oldest(), h.newest()), (2, 3));
        assert_eq!(h.get(1), None);
        assert_eq!(h.get(2), Some("b"));
        h.replace_newest("d");
        assert_eq!(h.get(3), Some("d"));
    }

    #[test]
    fn issue_85_parse_histsize() {
        assert_eq!(parse_size(Some("5")), 5);
        assert_eq!(parse_size(Some("0")), DEFAULT_SIZE);
        assert_eq!(parse_size(Some("x")), DEFAULT_SIZE);
        assert_eq!(parse_size(None), DEFAULT_SIZE);
    }
}
