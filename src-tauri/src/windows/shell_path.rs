//! The PATH every process the app spawns resolves its program on. The macOS sibling is
//! `src/shell_path.rs`.
//!
//! Nothing to enrich on Windows: Explorer starts apps with the user's full PATH (the system and
//! user `Path` from the registry, where the installers of `git`, `gh`, winget and Scoop add
//! themselves), so the inherited PATH already finds every tool. macOS, by contrast, gives a
//! Finder-launched app a minimal PATH, which is why the macOS module asks the login shell.

/// The PATH every process the app spawns resolves its program on: the inherited one.
pub fn enriched_path() -> String {
    std::env::var_os("PATH")
        .map(|path| path.to_string_lossy().into_owned())
        .unwrap_or_default()
}
