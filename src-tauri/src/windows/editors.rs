//! Code editors on Windows (spec: Editor launcher): "Open › In <editor>" opens a repository's
//! folder, and "Open in <editor>" in the diff opens a file at a line, in the folder
//! `reviewer-core` picks (see `reviewer_core::editor`). The macOS sibling is `src/editors.rs`.
//!
//! Windows keeps no "last used" date for apps, so the automatic choice is the first installed
//! editor in [`KNOWN`] order; an explicit choice in Settings overrides it.
//!
//! Each editor's own `.exe` is run with the folder (and the file) as arguments, never its
//! `code.cmd`-style launcher on the PATH: a batch file would mangle paths with spaces or `%`, and
//! nothing has to be on the PATH. A running editor takes the arguments over and the `.exe` exits;
//! otherwise the `.exe` is the editor.

use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::Duration;

use serde::Serialize;

use crate::apps::{locate, spawn_and_wait};

/// How long an editor may take to hand a file over before Reviewer stops waiting. A running
/// editor takes it over and its `.exe` exits in a moment; when it wasn't running, the `.exe` stays
/// open as the editor (the file opens anyway), so "Opening…" stays up for the whole wait. Shorter
/// than macOS's 10 s for that reason.
const CLI_TIMEOUT: Duration = Duration::from_secs(3);

struct Known {
    id: &'static str,
    name: &'static str,
    /// Where its installers put it, as (environment variable, path under it): the per-user
    /// install (the default download) first.
    usual: &'static [(&'static str, &'static str)],
}

/// The same ids as on macOS, so a choice in Settings means the same editor. Both are VS Code
/// builds and take the same arguments.
const KNOWN: &[Known] = &[
    Known {
        id: "vscode",
        name: "VS Code",
        usual: &[
            ("LOCALAPPDATA", r"Programs\Microsoft VS Code\Code.exe"),
            ("ProgramFiles", r"Microsoft VS Code\Code.exe"),
        ],
    },
    Known {
        id: "cursor",
        name: "Cursor",
        usual: &[
            ("LOCALAPPDATA", r"Programs\cursor\Cursor.exe"),
            ("ProgramFiles", r"cursor\Cursor.exe"),
        ],
    },
];

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EditorApp {
    pub id: String,
    pub name: String,
    /// Always `None` on Windows, which doesn't record when an app was last used.
    pub last_used: Option<String>,
    #[serde(skip)]
    path: PathBuf,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Editors {
    pub installed: Vec<EditorApp>,
    /// What the automatic choice resolves to; `None` when no supported editor is installed.
    pub automatic: Option<String>,
}

pub fn detect() -> Editors {
    let installed: Vec<EditorApp> = KNOWN
        .iter()
        .filter_map(|known| {
            Some(EditorApp {
                id: known.id.into(),
                name: known.name.into(),
                last_used: None,
                path: locate(known.usual)?,
            })
        })
        .collect();
    let automatic = automatic(&installed);
    Editors {
        installed,
        automatic,
    }
}

/// The first installed editor, in [`KNOWN`] order.
fn automatic(installed: &[EditorApp]) -> Option<String> {
    installed.first().map(|app| app.id.clone())
}

/// The editor `choice` (an id from [`detect`]); `None`, or an editor that isn't installed any
/// more, means the automatic choice.
fn chosen(choice: Option<&str>) -> Result<EditorApp, String> {
    let editors = detect();
    let id = choice
        .filter(|id| editors.installed.iter().any(|app| app.id == *id))
        .map(str::to_string)
        .or(editors.automatic)
        .ok_or_else(|| "No supported editor was found (VS Code or Cursor).".to_string())?;
    editors
        .installed
        .into_iter()
        .find(|app| app.id == id)
        .ok_or_else(|| format!("The editor {id} isn't installed."))
}

/// Opens `folder` in the editor `choice` (see [`chosen`]). Returns the name of the editor used.
pub fn open(folder: &str, choice: Option<&str>) -> Result<String, String> {
    let app = chosen(choice)?;
    spawn_and_wait(folder_command(&app, folder), CLI_TIMEOUT)
        .map(|()| app.name.clone())
        .map_err(|error| format!("{} couldn't open {folder}: {error}", app.name))
}

/// Opens `file` at `line` (1-based; `None` for its top) in the editor `choice` (see [`chosen`]),
/// with `folder` (the worktree holding it) as the workspace. `path` is the PATH the editor runs
/// with (and its terminals inherit, when Reviewer starts it). Returns the name of the editor used.
pub fn open_file(
    folder: &str,
    file: &str,
    line: Option<u32>,
    choice: Option<&str>,
    path: &str,
) -> Result<String, String> {
    let app = chosen(choice)?;
    let mut command = file_command(&app, folder, file, line);
    command.env("PATH", path);
    spawn_and_wait(command, CLI_TIMEOUT)
        .map(|()| app.name.clone())
        .map_err(|error| format!("{} couldn't open {file}: {error}", app.name))
}

/// `<exe> <folder>`.
fn folder_command(app: &EditorApp, folder: &str) -> Command {
    let mut command = editor_command(app);
    command.arg(folder);
    command
}

/// `<exe> <folder> -g <file>[:<line>]`: the file at the line, with the folder as the workspace.
fn file_command(app: &EditorApp, folder: &str, file: &str, line: Option<u32>) -> Command {
    let at_line = match line {
        Some(line) => format!("{file}:{line}"),
        None => file.to_string(),
    };
    let mut command = editor_command(app);
    command.arg(folder).arg("-g").arg(at_line);
    command
}

fn editor_command(app: &EditorApp) -> Command {
    let mut command = Command::new(&app.path);
    command
        // Set when Reviewer itself was started from an editor's terminal: the editor would then
        // run as plain Node, or talk to that window, instead of opening.
        .env_remove("VSCODE_IPC_HOOK_CLI")
        .env_remove("ELECTRON_RUN_AS_NODE")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    command
}

#[cfg(test)]
mod tests {
    use super::*;

    const CODE: &str = r"C:\Users\Ł N\AppData\Local\Programs\Microsoft VS Code\Code.exe";

    fn app(id: &str, path: &str) -> EditorApp {
        EditorApp {
            id: id.into(),
            name: id.into(),
            last_used: None,
            path: PathBuf::from(path),
        }
    }

    fn args(command: &Command) -> Vec<String> {
        std::iter::once(command.get_program())
            .chain(command.get_args())
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect()
    }

    #[test]
    fn vscode_opens_the_file_at_the_line_with_its_folder() {
        let vscode = app("vscode", CODE);
        let open = |line| {
            args(&file_command(
                &vscode,
                r"C:\wt dir",
                r"C:\wt dir\a.py",
                line,
            ))
        };
        assert_eq!(
            open(Some(12)),
            [CODE, r"C:\wt dir", "-g", r"C:\wt dir\a.py:12"]
        );
        assert_eq!(open(None), [CODE, r"C:\wt dir", "-g", r"C:\wt dir\a.py"]);
    }

    #[test]
    fn vscode_opens_a_folder() {
        let command = folder_command(&app("vscode", CODE), r"D:\My Projects\repo");
        assert_eq!(args(&command), [CODE, r"D:\My Projects\repo"]);
    }

    /// Set when Reviewer was started from an editor's terminal: `Code.exe` would then run as plain
    /// Node (or talk to that window) instead of opening the editor.
    #[test]
    fn the_editor_never_inherits_the_variables_of_an_editor_terminal() {
        let vscode = app("vscode", CODE);
        for command in [
            folder_command(&vscode, r"C:\wt"),
            file_command(&vscode, r"C:\wt", r"C:\wt\a.py", Some(1)),
        ] {
            let removed: Vec<String> = command
                .get_envs()
                .filter(|(_, value)| value.is_none())
                .map(|(key, _)| key.to_string_lossy().into_owned())
                .collect();
            assert!(removed.iter().any(|key| key == "ELECTRON_RUN_AS_NODE"));
            assert!(removed.iter().any(|key| key == "VSCODE_IPC_HOOK_CLI"));
        }
    }

    #[test]
    fn an_editor_installed_for_all_users_is_looked_for_too() {
        for known in KNOWN {
            for var in ["LOCALAPPDATA", "ProgramFiles"] {
                assert!(
                    known.usual.iter().any(|(root, _)| *root == var),
                    "{} under %{var}%",
                    known.name
                );
            }
        }
    }

    #[test]
    fn the_first_installed_editor_is_automatic() {
        let known: Vec<&str> = KNOWN.iter().map(|known| known.id).collect();
        assert_eq!(known, ["vscode", "cursor"]);
        let installed = [app("vscode", CODE), app("cursor", "")];
        assert_eq!(automatic(&installed).as_deref(), Some("vscode"));
        assert_eq!(automatic(&installed[1..]).as_deref(), Some("cursor"));
        assert_eq!(automatic(&[]), None);
    }
}
