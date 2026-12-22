#![cfg(windows)]
//! Which git runs on Windows: the first on the PATH, as `find_program` (what Settings shows and
//! registering a clone uses) finds it, even when that's a `git.cmd` wrapper.
//! `Command::new("git")` alone only ever finds a `git.exe`.

mod common;

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use common::{diff, file, follow};
use reviewer_git::{Git, GitVersion, Repo, find_program};
use reviewer_testkit::{Fixture, write};

/// The inherited PATH behind a folder that holds only `git.cmd` with this script.
fn path_with_wrapper(dir: &Path, script: &str) -> OsString {
    std::fs::create_dir_all(dir).unwrap();
    std::fs::write(dir.join("git.cmd"), script).unwrap();
    std::env::join_paths(
        std::iter::once(dir.to_owned()).chain(std::env::split_paths(&inherited_path())),
    )
    .unwrap()
}

fn inherited_path() -> OsString {
    std::env::var_os("PATH").expect("PATH")
}

fn real_git() -> PathBuf {
    find_program(&inherited_path(), "git").expect("git on PATH")
}

#[test]
fn the_git_that_is_found_is_the_git_that_runs() {
    let fx = Fixture::with_initial_files(vec![write("README.md", "readme\n")]);
    let dir = fx.scratch_path("wrapper");
    let path = path_with_wrapper(&dir, "@echo git version 9.8.7\r\n");
    assert_eq!(
        find_program(&path, "git"),
        Some(dir.join("git.cmd")),
        "the wrapper comes first"
    );
    assert_eq!(
        Git::new().with_path(path).version().unwrap(),
        GitVersion {
            major: 9,
            minor: 8,
            patch: 7
        }
    );
}

#[test]
fn a_pr_is_followed_and_diffed_through_a_wrapper() {
    let fx = Fixture::with_initial_files(vec![write("README.md", "readme\n")]);
    fx.create_branch("feature", "main");
    fx.commit(
        "feature",
        "feature",
        vec![write("src/100% new ^file.py", "print('hi')\n")],
    );
    let pr = fx.open_pr("feature", "main");

    let log = fx.scratch_path("wrapper-ran");
    let script = format!(
        "@type nul > \"{}\"\r\n@\"{}\" %*\r\n",
        log.display(),
        real_git().display()
    );
    let path = path_with_wrapper(&fx.scratch_path("wrapper"), &script);
    let git = Git::new().with_envs(fx.git_env()).with_path(path);
    let repo = Repo::open(git, fx.clone_dir()).expect("open clone");
    let revision = follow(&fx, &repo, pr);
    let diff = diff(&repo, &revision);
    assert_eq!(
        file(&diff, "src/100% new ^file.py").path(),
        "src/100% new ^file.py"
    );
    assert!(log.exists(), "the wrapper ran");
}
