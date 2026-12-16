//! Terminals on Windows: which are installed, which one "Open in Terminal" should use, and how to
//! open a folder in each. The macOS sibling is `src/terminals.rs`.
//!
//! The automatic choice is Windows Terminal when it's installed, else PowerShell 7, else Windows
//! PowerShell, which ships with Windows. Windows keeps no "last used" date for apps to go by. An
//! explicit choice in Settings overrides it.

use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::Command;
use std::time::Duration;

use reviewer_core::ToolEnv;
use serde::Serialize;

use crate::apps::{locate, spawn_and_wait};
use crate::shell_path::enriched_path;

/// A console window of the shell's own (Reviewer, a GUI app, has none to share).
const CREATE_NEW_CONSOLE: u32 = 0x0000_0010;

/// How long a terminal may take to fail before Reviewer counts it as open. Windows Terminal hands
/// the folder to its window and exits at once; a shell is the terminal itself and stays open, so
/// only a failure at its start shows.
const LAUNCH_TIMEOUT: Duration = Duration::from_secs(2);

/// How a terminal opens a folder.
#[derive(Clone, Copy)]
enum Launch {
    /// `wt.exe -d <folder>`.
    WindowsTerminal,
    /// The shell with these arguments, started in the folder, in a console window of its own.
    Shell(&'static [&'static str]),
}

struct Known {
    id: &'static str,
    name: &'static str,
    /// A program looked up on the PATH before the usual places (PowerShell 7 and Windows Terminal
    /// come from the Store, an installer, winget, Scoop or a portable copy, each in a place of its
    /// own).
    on_path: Option<&'static str>,
    /// Where it usually lives, as (environment variable, path under it).
    usual: &'static [(&'static str, &'static str)],
    launch: Launch,
}

const WINDOWS_TERMINAL: &str = "windows-terminal";
const PWSH: &str = "pwsh";
const WINDOWS_POWERSHELL: &str = "powershell";

const KNOWN: &[Known] = &[
    Known {
        id: WINDOWS_TERMINAL,
        name: "Windows Terminal",
        on_path: Some("wt.exe"),
        usual: &[("LOCALAPPDATA", r"Microsoft\WindowsApps\wt.exe")],
        launch: Launch::WindowsTerminal,
    },
    Known {
        id: PWSH,
        name: "PowerShell 7",
        on_path: Some("pwsh.exe"),
        usual: &[("ProgramFiles", r"PowerShell\7\pwsh.exe")],
        launch: Launch::Shell(&["-NoExit"]),
    },
    Known {
        id: WINDOWS_POWERSHELL,
        name: "Windows PowerShell",
        on_path: None,
        usual: &[(
            "SystemRoot",
            r"System32\WindowsPowerShell\v1.0\powershell.exe",
        )],
        launch: Launch::Shell(&["-NoExit"]),
    },
    Known {
        id: "cmd",
        name: "Command Prompt",
        on_path: None,
        usual: &[("SystemRoot", r"System32\cmd.exe")],
        launch: Launch::Shell(&[]),
    },
];

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TerminalApp {
    pub id: String,
    pub name: String,
    /// Always `None` on Windows, which doesn't record when an app was last used.
    pub last_used: Option<String>,
    #[serde(skip)]
    path: PathBuf,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Terminals {
    pub installed: Vec<TerminalApp>,
    /// The id the automatic choice resolves to.
    pub automatic: String,
}

pub fn detect() -> Terminals {
    let tools = ToolEnv::with_path(enriched_path());
    let installed: Vec<TerminalApp> = KNOWN
        .iter()
        .filter_map(|known| {
            let path = known
                .on_path
                .and_then(|program| tools.which(program))
                .or_else(|| locate(known.usual))?;
            Some(TerminalApp {
                id: known.id.into(),
                name: known.name.into(),
                last_used: None,
                path,
            })
        })
        .collect();
    let automatic = automatic(&installed);
    Terminals {
        installed,
        automatic,
    }
}

/// Windows Terminal, else PowerShell 7, else Windows PowerShell.
fn automatic(installed: &[TerminalApp]) -> String {
    [WINDOWS_TERMINAL, PWSH]
        .into_iter()
        .find(|id| installed.iter().any(|app| app.id == *id))
        .unwrap_or(WINDOWS_POWERSHELL)
        .to_string()
}

/// Opens `folder` in the terminal `choice` (an id from [`detect`]); `None`, or a terminal that
/// isn't installed any more, means the automatic choice. Returns the name of the app used.
pub fn open(folder: &str, choice: Option<&str>) -> Result<String, String> {
    let terminals = detect();
    let id = choice
        .filter(|id| terminals.installed.iter().any(|app| app.id == *id))
        .unwrap_or(&terminals.automatic);
    // Windows PowerShell missing from System32 (a stripped-down system): any other one found.
    let app = terminals
        .installed
        .iter()
        .find(|app| app.id == id)
        .or_else(|| terminals.installed.first())
        .ok_or_else(|| {
            "No terminal was found (Windows Terminal, PowerShell or Command Prompt).".to_string()
        })?;
    spawn_and_wait(launch_command(app, folder), LAUNCH_TIMEOUT)
        .map(|()| app.name.clone())
        .map_err(|error| format!("{} couldn't open {folder}: {error}", app.name))
}

/// The command that opens `folder` in the terminal `app`.
fn launch_command(app: &TerminalApp, folder: &str) -> Command {
    let launch = KNOWN
        .iter()
        .find(|known| known.id == app.id)
        .map_or(Launch::Shell(&[]), |known| known.launch);
    let mut command = Command::new(&app.path);
    match launch {
        // wt reads a `;` anywhere on its command line as the start of its next command; `\;` is
        // a literal one.
        Launch::WindowsTerminal => command.arg("-d").arg(folder.replace(';', r"\;")),
        // The standard handles stay unset: Reviewer has none (a GUI app), so the shell gets those
        // of its new console. Set to null, it would read an empty input and quit. (A debug build
        // has the console it was started from, and the shell would use that one's handles.)
        Launch::Shell(args) => command
            .args(args)
            .current_dir(folder)
            .creation_flags(CREATE_NEW_CONSOLE),
    };
    command
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    const WT: &str = r"C:\Users\Ł N\AppData\Local\Microsoft\WindowsApps\wt.exe";
    const PWSH: &str = r"C:\Program Files\PowerShell\7\pwsh.exe";
    const POWERSHELL: &str = r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe";
    const CMD: &str = r"C:\Windows\System32\cmd.exe";

    fn app(id: &str, path: &str) -> TerminalApp {
        TerminalApp {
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
    fn windows_terminal_opens_the_folder() {
        let command = launch_command(&app("windows-terminal", WT), r"D:\My Projects\Łódź");
        assert_eq!(args(&command), [WT, "-d", r"D:\My Projects\Łódź"]);
    }

    #[test]
    fn a_semicolon_in_the_folder_is_escaped_for_wt() {
        let command = launch_command(&app("windows-terminal", WT), r"C:\a;b");
        assert_eq!(args(&command), [WT, "-d", r"C:\a\;b"]);
    }

    #[test]
    fn powershell_starts_in_the_folder() {
        let folder = r"D:\My Projects\Łódź";
        for (id, path) in [("pwsh", PWSH), ("powershell", POWERSHELL)] {
            let command = launch_command(&app(id, path), folder);
            assert_eq!(args(&command), [path, "-NoExit"]);
            assert_eq!(command.get_current_dir(), Some(Path::new(folder)));
        }
    }

    /// Only Windows Terminal reads `;` as a separator: a shell gets the folder as it is.
    #[test]
    fn command_prompt_starts_in_the_folder() {
        let folder = r"D:\My Projects\a;b";
        let command = launch_command(&app("cmd", CMD), folder);
        assert_eq!(args(&command), [CMD]);
        assert_eq!(command.get_current_dir(), Some(Path::new(folder)));
    }

    #[test]
    fn windows_terminal_is_automatic_when_installed_else_powershell() {
        let everything = [
            app("windows-terminal", WT),
            app("pwsh", PWSH),
            app("powershell", POWERSHELL),
            app("cmd", CMD),
        ];
        assert_eq!(automatic(&everything), "windows-terminal");
        assert_eq!(automatic(&everything[1..]), "pwsh");
        assert_eq!(automatic(&everything[2..]), "powershell");
        // Windows PowerShell ships with Windows, so it's the answer even when nothing was found.
        assert_eq!(automatic(&everything[3..]), "powershell");
        assert_eq!(automatic(&[]), "powershell");
    }
}
