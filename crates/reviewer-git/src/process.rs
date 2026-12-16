//! Finding programs on an injected PATH and spawning them without a console window.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::Command;

/// The first match for `program` over the directories of `search_path` (empty entries skipped).
///
/// Unix: a file with an executable bit. Windows: a name without an extension is tried only as
/// `name<ext>` for each `PATHEXT` extension in order, never bare (npm and Scoop leave an
/// extensionless sh shim next to `gh.cmd`, which `CreateProcess` cannot run); a name that already
/// ends in a `PATHEXT` extension is looked up as given.
pub fn find_program(search_path: &OsStr, program: &str) -> Option<PathBuf> {
    let extensions = extensions();
    std::env::split_paths(search_path)
        .filter(|dir| !dir.as_os_str().is_empty())
        .find_map(|dir| find_in(&dir, program, &extensions))
}

// Unused on Unix (the executable bit decides); kept so both platforms share one call shape.
#[cfg(unix)]
fn extensions() -> Vec<String> {
    Vec::new()
}

#[cfg(unix)]
fn find_in(dir: &Path, program: &str, _extensions: &[String]) -> Option<PathBuf> {
    use std::os::unix::fs::PermissionsExt;
    let candidate = dir.join(program);
    let meta = std::fs::metadata(&candidate).ok()?;
    (meta.is_file() && meta.permissions().mode() & 0o111 != 0).then_some(candidate)
}

// Windows has no executable bit; the extension list in PATHEXT decides what is a program.
#[cfg(windows)]
fn extensions() -> Vec<String> {
    let pathext = std::env::var_os("PATHEXT")
        .map(|v| v.to_string_lossy().into_owned())
        .filter(|v| !v.trim().is_empty())
        .unwrap_or_else(|| ".COM;.EXE;.BAT;.CMD".to_owned());
    pathext
        .split(';')
        .map(str::trim)
        .filter(|ext| !ext.is_empty())
        // Lower-cased: PATHEXT is upper-case by convention, the file system is case-insensitive.
        .map(str::to_lowercase)
        .collect()
}

#[cfg(windows)]
fn find_in(dir: &Path, program: &str, extensions: &[String]) -> Option<PathBuf> {
    let lower = program.to_lowercase();
    if extensions.iter().any(|ext| lower.ends_with(ext.as_str())) {
        let exact = dir.join(program);
        return exact.is_file().then_some(exact);
    }
    extensions
        .iter()
        .map(|ext| dir.join(format!("{program}{ext}")))
        .find(|candidate| candidate.is_file())
}

/// Spawn without a console window. Windows only: a GUI app that starts `git` would otherwise
/// flash a console for every process. Elsewhere `command` is returned untouched.
pub fn hide_console_window(command: &mut Command) -> &mut Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // CREATE_NO_WINDOW
        command.creation_flags(0x0800_0000);
    }
    command
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;

    fn scratch(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("reviewer-process-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[cfg(unix)]
    fn make_program(dir: &std::path::Path, name: &str, mode: u32) {
        use std::os::unix::fs::PermissionsExt;
        let path = dir.join(name);
        fs::write(&path, "#!/bin/sh\n").unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(mode)).unwrap();
    }

    #[cfg(windows)]
    fn make_program(dir: &std::path::Path, name: &str, _mode: u32) {
        fs::write(dir.join(name), "").unwrap();
    }

    #[test]
    fn finds_a_program_on_the_search_path() {
        let dir = scratch("a b");
        let file = if cfg!(windows) { "tool.exe" } else { "tool" };
        make_program(&dir, file, 0o755);
        assert_eq!(find_program(dir.as_os_str(), "tool"), Some(dir.join(file)));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_missing_program_or_a_directory_is_none() {
        let dir = scratch("missing");
        fs::create_dir(dir.join("tool")).unwrap();
        assert_eq!(find_program(dir.as_os_str(), "missing"), None);
        assert_eq!(find_program(dir.as_os_str(), "tool"), None);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn pathext_order_decides() {
        let dir = scratch("pathext");
        make_program(&dir, "tool.cmd", 0);
        make_program(&dir, "tool.exe", 0);
        assert_eq!(
            find_program(dir.as_os_str(), "tool"),
            Some(dir.join("tool.exe"))
        );
        fs::remove_dir_all(&dir).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn a_cmd_shim_is_found() {
        let dir = scratch("shim");
        make_program(&dir, "gh.cmd", 0);
        assert_eq!(
            find_program(dir.as_os_str(), "gh"),
            Some(dir.join("gh.cmd"))
        );
        fs::remove_dir_all(&dir).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn an_extensionless_shim_is_skipped() {
        let dir = scratch("extless");
        make_program(&dir, "tool", 0);
        assert_eq!(find_program(dir.as_os_str(), "tool"), None);
        make_program(&dir, "tool.exe", 0);
        assert_eq!(
            find_program(dir.as_os_str(), "tool"),
            Some(dir.join("tool.exe"))
        );
        fs::remove_dir_all(&dir).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn a_name_with_an_extension_is_used_as_given() {
        let dir = scratch("given");
        make_program(&dir, "tool.exe", 0);
        assert_eq!(
            find_program(dir.as_os_str(), "tool.exe"),
            Some(dir.join("tool.exe"))
        );
        fs::remove_dir_all(&dir).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn a_file_without_the_executable_bit_is_skipped() {
        let dir = scratch("noexec");
        make_program(&dir, "tool", 0o644);
        assert_eq!(find_program(dir.as_os_str(), "tool"), None);
        fs::remove_dir_all(&dir).unwrap();
    }
}
