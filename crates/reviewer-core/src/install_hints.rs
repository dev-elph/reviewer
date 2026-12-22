//! The commands that install the tools Reviewer needs, worded for the platform it runs on.

/// How to install git.
#[cfg(windows)]
pub(crate) const INSTALL_GIT: &str = "`winget install --id Git.Git`";
#[cfg(not(windows))]
pub(crate) const INSTALL_GIT: &str = "`xcode-select --install` or `brew install git`";

/// How to get a newer git.
#[cfg(windows)]
pub(crate) const UPDATE_GIT: &str = "`winget install --id Git.Git`";
#[cfg(not(windows))]
pub(crate) const UPDATE_GIT: &str = "`brew install git`";

/// How to install the GitHub CLI.
#[cfg(windows)]
pub(crate) const INSTALL_GH: &str = "`winget install --id GitHub.cli`";
#[cfg(not(windows))]
pub(crate) const INSTALL_GH: &str = "`brew install gh`";
