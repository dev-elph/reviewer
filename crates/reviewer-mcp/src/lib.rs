//! Reviewer as an MCP server for coding agents (spec: user stories 239–249; Implementation
//! Decisions › Agents over MCP).
//!
//! An agent (Claude Code, Codex, Antigravity, any MCP client) launches Reviewer's executable with
//! `--mcp` and talks MCP to it over stdio: newline-delimited JSON-RPC. That process is the
//! **bridge** ([`bridge`]): it answers `initialize`, `ping` and `tools/list` itself, from the
//! static [`catalog`], and forwards every `tools/call` to the running app over a Unix-domain socket
//! in the app's data folder (AF_UNIX on Windows too, through `uds_windows`). The app's side is the [`server`]: it listens only while agents are
//! turned on, and hands each call to a handler (the core's tool dispatcher).
//!
//! Without the app, or with agents turned off, the socket isn't there and a call comes back as a
//! tool error that says so: the agent keeps its tools, and the next call works once Reviewer runs.
//!
//! This crate knows nothing of the core: the tools' behaviour lives in `reviewer-core`, which
//! takes their definitions from here. Everything is synchronous (threads, blocking sockets).

pub mod bridge;
pub mod catalog;
pub mod protocol;
pub mod server;

use std::path::{Path, PathBuf};

pub use catalog::Tool;
pub use protocol::{ToolCall, ToolResult};

/// The socket's file name in the app's data folder.
pub const SOCKET_NAME: &str = "agents.sock";

/// Where the app listens: `agents.sock` in its data folder.
pub fn socket_path(data_dir: &Path) -> PathBuf {
    data_dir.join(SOCKET_NAME)
}

/// The data folder the OS gives an app with bundle identifier `identifier`:
/// `~/Library/Application Support/<identifier>` on macOS; on Windows `<identifier>` under the
/// folder the `LOCALAPPDATA` variable names, which normally is the one Tauri's
/// `app_local_data_dir` finds with its known-folder lookup.
pub fn data_dir_for(identifier: &str) -> Option<PathBuf> {
    // Windows keeps per-user app data in %LOCALAPPDATA%, not under a Library folder.
    #[cfg(windows)]
    {
        let local = std::env::var_os("LOCALAPPDATA")?;
        Some(PathBuf::from(local).join(identifier))
    }
    #[cfg(not(windows))]
    {
        data_dir_in_home(identifier)
    }
}

#[cfg(not(windows))]
fn data_dir_in_home(identifier: &str) -> Option<PathBuf> {
    let home = std::env::var_os("HOME")?;
    Some(
        PathBuf::from(home)
            .join("Library")
            .join("Application Support")
            .join(identifier),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    #[test]
    fn the_data_folder_is_in_local_app_data() {
        let local = std::env::var_os("LOCALAPPDATA").unwrap();
        assert_eq!(data_dir_for("x"), Some(PathBuf::from(local).join("x")));
    }

    #[test]
    fn the_socket_lives_in_the_data_folder() {
        assert_eq!(
            socket_path(Path::new("/data")),
            PathBuf::from("/data/agents.sock")
        );
    }
}
