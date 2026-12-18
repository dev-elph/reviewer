//! MCP for coding agents (spec: user stories 239–249). Two halves, both thin over
//! `reviewer-mcp` and the core:
//!
//! - `reviewer --mcp` ([`run_bridge`]): what an agent launches. It speaks MCP on stdio and
//!   forwards tool calls to the running app; it never opens a window or the database.
//! - The app's socket ([`McpServer`]): served while Settings › MCP is on. Calls go to
//!   [`Core::call_mcp_tool`]; a call that changed drafts, notes or the outbox emits [`MCP_EVENT`]
//!   so the UI reloads them.

use std::io;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};

use reviewer_core::{Core, McpCall};
use reviewer_mcp::server::{Handler, Server};
use reviewer_mcp::{Tool, ToolCall};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

use crate::identity::IDENTIFIER;

/// Emitted when an agent changed drafts, notes, the outbox or queued reactions; the UI reloads them.
pub const MCP_EVENT: &str = "mcp-changed";

/// `reviewer --mcp`: serves an agent on stdio until it closes stdin. Returns the exit code.
pub fn run_bridge() -> i32 {
    let Some(data_dir) = reviewer_mcp::data_dir_for(IDENTIFIER) else {
        // Windows has no HOME to blame (no test reaches this branch).
        let why = if cfg!(windows) {
            "Reviewer's data folder can't be found."
        } else {
            "HOME isn't set, so Reviewer's data folder can't be found."
        };
        eprintln!("reviewer --mcp: {why}");
        return 1;
    };
    let socket = reviewer_mcp::socket_path(&data_dir);
    match reviewer_mcp::bridge::run(&socket, io::stdin().lock(), io::stdout().lock()) {
        Ok(()) => 0,
        Err(error) => {
            eprintln!("reviewer --mcp: {error}");
            1
        }
    }
}

/// What Settings › MCP shows.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct McpStatus {
    pub enabled: bool,
    /// The socket is served (on, and started without an error).
    pub listening: bool,
    /// Why it couldn't start (another copy of Reviewer serves it…).
    pub error: Option<String>,
    /// The executable agents run, with `--mcp`: this app's own.
    pub executable: String,
    pub last_call: Option<McpCall>,
}

#[derive(Default)]
pub struct McpServer {
    state: Mutex<ServerState>,
}

#[derive(Default)]
struct ServerState {
    server: Option<Server>,
    error: Option<String>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct McpChange {
    tool: String,
}

impl McpServer {
    /// Starts or stops serving agents to match the setting.
    pub fn apply(&self, app: &AppHandle, core: &Arc<Core>) {
        let enabled = core.mcp_enabled().unwrap_or(false);
        let mut state = self.lock();
        if !enabled {
            if let Some(server) = state.server.take() {
                server.stop();
            }
            state.error = None;
            return;
        }
        if state.server.is_some() {
            return;
        }
        match socket_path(app).and_then(|path| Server::start(&path, handler(app, core))) {
            Ok(server) => {
                state.server = Some(server);
                state.error = None;
            }
            Err(error) => state.error = Some(format!("Couldn't start MCP: {error}.")),
        }
    }

    pub fn status(&self, core: &Core) -> McpStatus {
        let state = self.lock();
        McpStatus {
            enabled: core.mcp_enabled().unwrap_or(false),
            listening: state.server.is_some(),
            error: state.error.clone(),
            executable: executable(),
            last_call: core.last_mcp_call(),
        }
    }

    fn lock(&self) -> MutexGuard<'_, ServerState> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

/// Answers calls with the core; tells the UI when one changed something.
fn handler(app: &AppHandle, core: &Arc<Core>) -> Handler {
    let app = app.clone();
    let core = Arc::clone(core);
    Arc::new(move |call: ToolCall| {
        let result = core.call_mcp_tool(&call);
        if !result.is_error && Tool::from_name(&call.name).is_some_and(Tool::writes) {
            let _ = app.emit(
                MCP_EVENT,
                McpChange {
                    tool: call.name.clone(),
                },
            );
        }
        result
    })
}

fn socket_path(app: &AppHandle) -> io::Result<PathBuf> {
    let data_dir = app
        .path()
        .app_local_data_dir()
        .map_err(|error| io::Error::other(error.to_string()))?;
    Ok(reviewer_mcp::socket_path(&data_dir))
}

/// This executable, as an agent's configuration names it.
fn executable() -> String {
    std::env::current_exe()
        .map(|path| path.display().to_string())
        .unwrap_or_else(|_| {
            // Only when `current_exe` fails; the binary is `reviewer.exe` on Windows (no test reaches it).
            if cfg!(windows) {
                "reviewer.exe".into()
            } else {
                "/Applications/Reviewer.app/Contents/MacOS/reviewer".into()
            }
        })
}
