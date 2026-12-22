//! Coding agents over MCP (spec: user stories 239–249; Implementation Decisions › Agents over
//! MCP).
//!
//! The app serves agents over a socket (`reviewer-mcp`) while MCP is on in Settings ›
//! MCP; every call comes here, to [`Core::call_mcp_tool`], which answers it with the same core
//! methods the UI uses. Agents read where the review stands (followed PRs with their local
//! folders, the pinned revision's commits and refs, what the user has open, threads, the
//! conversation, drafts, the outbox, notes, the change blocks and what is viewed) and write only
//! what stays here: drafts, queued replies and queued reactions, by id, private notes
//! ([`crate::notes`]) and viewed changes (`viewed`), where they change only what an agent wrote
//! or marked. Nothing reaches GitHub (story 247): no tool publishes, adds to the pending review,
//! sends now or resolves.
//!
//! - **Current view** (story 241): the UI reports the PR, tab and focused lines when they change
//!   ([`Core::set_current_view`]); it is kept in memory only.
//! - **Setting:** whether MCP is on is stored (`mcp_settings`); the app starts and stops its
//!   socket by it.
//! - **Activity:** the last call (tool and time), in memory, for Settings › MCP.

mod tools;
mod viewed;

use std::sync::Mutex;
use std::time::SystemTime;

use reviewer_mcp::{Tool, ToolCall, ToolResult};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};

use crate::Core;
use crate::drafts::DiffSide;
use crate::error::Result;
use crate::registry::RepositoryId;

/// What the user has open in a PR, as the UI reports it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CurrentView {
    pub repository_id: RepositoryId,
    pub number: u64,
    /// The PR's tab: `overview`, `changes`, `guided`, `commits`, `discussions`, …
    #[serde(default)]
    pub tab: Option<String>,
    /// The focused file, as the diff names it.
    #[serde(default)]
    pub path: Option<String>,
    /// The focused change's side and lines on the pinned revision, when a change (not only a
    /// file) is focused.
    #[serde(default)]
    pub side: Option<DiffSide>,
    #[serde(default)]
    pub start_line: Option<u32>,
    #[serde(default)]
    pub end_line: Option<u32>,
}

/// An agent's last call, for Settings › MCP.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct McpCall {
    pub tool: String,
    pub at: String,
    /// It failed (an unknown id, lines not in the file, …).
    pub failed: bool,
}

/// What the core holds for MCP while the app runs.
#[derive(Default)]
pub(crate) struct McpState {
    view: Mutex<Option<CurrentView>>,
    last_call: Mutex<Option<McpCall>>,
}

impl Core {
    /// Answers an agent's tool call (see the module docs). Never reaches GitHub.
    pub fn call_mcp_tool(&self, call: &ToolCall) -> ToolResult {
        let result = match Tool::from_name(&call.name) {
            Some(tool) => self.run_tool(tool, &call.arguments),
            None => ToolResult::error(format!("Reviewer has no tool named {}.", call.name)),
        };
        if let Ok(mut last) = self.mcp.last_call.lock() {
            *last = Some(McpCall {
                tool: call.name.clone(),
                at: crate::sync::rfc3339(SystemTime::now()),
                failed: result.is_error,
            });
        }
        result
    }

    /// Records what the user has open (`None`: no PR). Kept in memory only.
    pub fn set_current_view(&self, view: Option<CurrentView>) {
        if let Ok(mut current) = self.mcp.view.lock() {
            *current = view;
        }
    }

    /// What the user has open, as last reported.
    pub fn current_view(&self) -> Option<CurrentView> {
        self.mcp.view.lock().ok().and_then(|view| view.clone())
    }

    /// The last call an agent made since the app started.
    pub fn last_mcp_call(&self) -> Option<McpCall> {
        self.mcp.last_call.lock().ok().and_then(|call| call.clone())
    }

    /// Whether MCP is on (off until turned on in Settings › MCP).
    pub fn mcp_enabled(&self) -> Result<bool> {
        self.store
            .with(|conn| Ok(setting(conn, "enabled")?.as_deref() == Some("1")))
    }

    /// Turns MCP on or off; the app starts or stops serving agents by it.
    pub fn set_mcp_enabled(&self, enabled: bool) -> Result<bool> {
        self.store.with(|conn| {
            conn.execute(
                "INSERT INTO mcp_settings (key, value) VALUES ('enabled', ?1)
                 ON CONFLICT (key) DO UPDATE SET value = excluded.value",
                params![if enabled { "1" } else { "0" }],
            )?;
            Ok(())
        })?;
        Ok(enabled)
    }
}

fn setting(conn: &Connection, key: &str) -> Result<Option<String>> {
    Ok(conn
        .query_row(
            "SELECT value FROM mcp_settings WHERE key = ?1",
            [key],
            |row| row.get(0),
        )
        .optional()?)
}
