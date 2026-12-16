//! Finding installed Windows apps and launching them: shared by terminals and editors. The macOS
//! sibling is `src/apps.rs`.
//!
//! Windows has no Spotlight to ask: an app is found at the places its installers put it, each an
//! environment variable (`%LOCALAPPDATA%`, `%ProgramFiles%`, `%SystemRoot%`) and a path under it.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc;
use std::time::Duration;

/// The first of `usual` places, as (environment variable, path under it), that holds the app.
pub fn locate(usual: &[(&str, &str)]) -> Option<PathBuf> {
    let candidates: Vec<PathBuf> = usual
        .iter()
        .filter_map(|(var, rest)| under(var, rest))
        .collect();
    first_existing(&candidates)
}

/// The first candidate that is a file. The Store apps' aliases in
/// `%LOCALAPPDATA%\Microsoft\WindowsApps` (`wt.exe`, a Store `pwsh.exe`) count: the standard
/// library reads them as files.
pub fn first_existing(candidates: &[PathBuf]) -> Option<PathBuf> {
    candidates.iter().find(|path| path.is_file()).cloned()
}

/// `rest` under the folder the environment variable `var` names; `None` when it isn't set.
pub fn under(var: &str, rest: &str) -> Option<PathBuf> {
    std::env::var_os(var)
        .filter(|root| !root.is_empty())
        .map(|root| Path::new(&root).join(rest))
}

/// Starts `command` and waits up to `timeout` for it to finish: a non-zero exit is an error, and
/// a program still running after `timeout` (an editor or a shell that stays open) counts as
/// started. Leaves the command's standard handles as its caller set them.
pub fn spawn_and_wait(mut command: Command, timeout: Duration) -> Result<(), String> {
    let mut child = command.spawn().map_err(|error| error.to_string())?;
    let (sender, receiver) = mpsc::channel();
    // Waiting on a thread of its own lets a program that stays open outlive the timeout.
    std::thread::spawn(move || {
        let _ = sender.send(child.wait());
    });
    match receiver.recv_timeout(timeout) {
        Ok(Ok(status)) if status.success() => Ok(()),
        Ok(Ok(status)) => Err(format!("it exited with {status}")),
        Ok(Err(error)) => Err(error.to_string()),
        Err(_) => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_candidate_that_is_a_file_wins() {
        let dir = tempfile::tempdir().expect("temporary folder");
        let folder = dir.path().join("Ł N");
        std::fs::create_dir_all(folder.join("a.exe")).expect("folder");
        std::fs::write(folder.join("b.exe"), "").expect("file");
        std::fs::write(folder.join("c.exe"), "").expect("file");
        let candidates = ["missing.exe", "a.exe", "b.exe", "c.exe"].map(|name| folder.join(name));
        assert_eq!(first_existing(&candidates), Some(folder.join("b.exe")));
        assert_eq!(first_existing(&candidates[..2]), None);
    }

    #[test]
    fn a_candidate_lives_under_an_environment_variable() {
        assert_eq!(under("REVIEWER_TEST_NEVER_SET", "x.exe"), None);
        let cmd = under("SystemRoot", r"System32\cmd.exe").expect("SystemRoot is set");
        assert!(cmd.ends_with(r"System32\cmd.exe"));
    }
}
