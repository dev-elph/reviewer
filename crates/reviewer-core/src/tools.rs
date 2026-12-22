//! Spawning external tools (`git`, `gh`) with an injected environment.
//!
//! A Finder-launched app gets a minimal PATH, so the shell passes in the user's interactive-shell
//! PATH and every process the core spawns resolves its program on that PATH. Without one, the
//! inherited environment is used.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Debug, Clone, Default)]
pub struct ToolEnv {
    path: Option<OsString>,
    vars: Vec<(OsString, OsString)>,
}

impl ToolEnv {
    /// Resolve and run tools with the current process environment.
    pub fn inherited() -> Self {
        Self::default()
    }

    /// Resolve and run tools on this PATH (in the platform's separator) instead of the inherited one.
    pub fn with_path(path: impl Into<OsString>) -> Self {
        Self {
            path: Some(path.into()),
            vars: Vec::new(),
        }
    }

    /// Adds an environment variable for every spawned process (for example `GIT_TERMINAL_PROMPT`).
    pub fn var(mut self, key: impl Into<OsString>, value: impl Into<OsString>) -> Self {
        self.vars.push((key.into(), value.into()));
        self
    }

    /// The PATH tools are resolved on.
    pub fn search_path(&self) -> Option<OsString> {
        self.path.clone().or_else(|| std::env::var_os("PATH"))
    }

    /// The absolute path of `program` on the search PATH, if it is installed.
    pub fn which(&self, program: &str) -> Option<PathBuf> {
        let search_path = self.search_path()?;
        reviewer_git::find_program(&search_path, program)
    }

    /// The `reviewer-git` spawner for this environment: the same PATH and extra variables, so git
    /// work resolves the same `git` as everything else the core spawns.
    pub fn git(&self) -> reviewer_git::Git {
        let git = reviewer_git::Git::new().with_envs(self.vars.iter().cloned());
        match &self.path {
            Some(path) => git.with_path(path.clone()),
            None => git,
        }
    }

    /// A command for `program` (already resolved to an absolute path) with this environment.
    pub(crate) fn command(&self, program: &Path) -> Command {
        let mut command = Command::new(program);
        reviewer_git::hide_console_window(&mut command);
        if let Some(path) = &self.path {
            command.env("PATH", path);
        }
        for (key, value) in &self.vars {
            command.env(key, value);
        }
        command
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explicit_path_wins_over_inherited() {
        let env = ToolEnv::with_path("/nowhere");
        assert_eq!(env.search_path(), Some(OsString::from("/nowhere")));
        assert_eq!(env.which("git"), None);
    }
}
