//! Shell variables (XCU 2.5.3) and the environment passed to commands
//! (XCU 2.5, 2.9.1).

use std::collections::HashMap;

#[derive(Debug, Clone, PartialEq, Eq)]
struct Var {
    value: String,
    exported: bool,
}

/// The shell's variables. Variables inherited from the environment are
/// marked for export; new ones are not.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Variables {
    map: HashMap<String, Var>,
    /// `$!`; kept here because it is part of the shell state words see.
    last_bg_pid: Option<u32>,
}

impl Variables {
    /// Creates an empty set of variables.
    pub fn new() -> Self {
        Self::default()
    }

    /// Imports the process environment. Entries whose name or value is not
    /// valid UTF-8 are skipped.
    pub fn from_env() -> Self {
        let mut vars = Self::new();
        for (name, value) in std::env::vars_os() {
            if let (Ok(name), Ok(value)) = (name.into_string(), value.into_string()) {
                vars.map.insert(
                    name,
                    Var {
                        value,
                        exported: true,
                    },
                );
            }
        }
        vars
    }

    /// Returns the value of `name`, or `None` when it is unset.
    pub fn get(&self, name: &str) -> Option<&str> {
        self.map.get(name).map(|v| v.value.as_str())
    }

    /// Sets `name` to `value`, keeping its export attribute.
    pub fn set(&mut self, name: &str, value: String) {
        match self.map.get_mut(name) {
            Some(var) => var.value = value,
            None => {
                self.map.insert(
                    name.to_string(),
                    Var {
                        value,
                        exported: false,
                    },
                );
            }
        }
    }

    /// Returns `true` when `name` is set and marked for export.
    pub fn is_exported(&self, name: &str) -> bool {
        self.map.get(name).is_some_and(|v| v.exported)
    }

    /// `$!`: process ID of the most recent background command, if any.
    pub fn last_bg_pid(&self) -> Option<u32> {
        self.last_bg_pid
    }

    /// Records `pid` as the value of `$!` (XCU 2.5.2).
    pub fn set_last_bg_pid(&mut self, pid: u32) {
        self.last_bg_pid = Some(pid);
    }
    /// Every variable that is set but not marked for export, as
    /// `(name, value)` pairs.
    pub fn unexported(&self) -> impl Iterator<Item = (&str, &str)> {
        self.map
            .iter()
            .filter(|(_, v)| !v.exported)
            .map(|(k, v)| (k.as_str(), v.value.as_str()))
    }

    /// The environment for a command: every exported variable, with the
    /// command's prefix assignments `overrides` added or replacing them
    /// (XCU 2.9.1: prefix assignments are exported to the command).
    pub fn environment(&self, overrides: &[(String, String)]) -> Vec<(String, String)> {
        let mut env: HashMap<&str, &str> = self
            .map
            .iter()
            .filter(|(_, v)| v.exported)
            .map(|(k, v)| (k.as_str(), v.value.as_str()))
            .collect();
        for (name, value) in overrides {
            env.insert(name, value);
        }
        env.into_iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn issue_22_set_and_get() {
        let mut vars = Variables::new();
        assert_eq!(vars.get("A"), None);
        vars.set("A", "1".into());
        assert_eq!(vars.get("A"), Some("1"));
        vars.set("A", "2".into());
        assert_eq!(vars.get("A"), Some("2"));
    }

    #[test]
    fn issue_22_new_variables_are_not_exported() {
        let mut vars = Variables::new();
        vars.set("A", "1".into());
        assert!(!vars.is_exported("A"));
        assert!(vars.environment(&[]).is_empty());
        assert_eq!(vars.unexported().collect::<Vec<_>>(), vec![("A", "1")]);
    }

    #[test]
    fn issue_22_environment_applies_overrides() {
        let mut vars = Variables::new();
        vars.map.insert(
            "E".into(),
            Var {
                value: "old".into(),
                exported: true,
            },
        );
        vars.set("E", "new".into());
        assert!(vars.is_exported("E"));
        let mut env = vars.environment(&[("P".into(), "x".into())]);
        env.sort();
        assert_eq!(
            env,
            vec![("E".into(), "new".into()), ("P".into(), "x".into())]
        );
    }
}
