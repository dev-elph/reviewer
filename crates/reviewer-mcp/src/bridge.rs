//! The stdio side: what an agent launches (`reviewer --mcp`). It reads one JSON-RPC message per
//! line from the agent, answers `initialize`, `ping` and `tools/list` itself, and forwards each
//! `tools/call` to the app over its socket, one connection per call. Nothing is retried: a call
//! that can't reach the app comes back as a tool error saying to open Reviewer.

use std::io::{self, BufRead, BufReader, Write};
#[cfg(unix)]
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::time::Duration;

use serde_json::{Value, json};
#[cfg(windows)]
use uds_windows::UnixStream;

use crate::catalog;
use crate::protocol::{self, ToolCall, ToolResult, codes};

/// What a call says when the app can't be reached.
pub const NOT_RUNNING: &str = "Reviewer isn't running, or MCP is turned off in its \
Settings › MCP. Open Reviewer (and turn MCP on there), then try again.";

/// How long a call waits for the app's answer. Calls are local reads and writes; the first read
/// of a PR's threads on a new revision places them, which can take a few seconds.
const ANSWER_TIMEOUT: Duration = Duration::from_secs(120);

/// Serves the agent on `input` / `output` until `input` ends, forwarding tool calls to the app
/// listening on `socket`.
pub fn run(socket: &Path, input: impl BufRead, mut output: impl Write) -> io::Result<()> {
    for line in input.lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        if let Some(answer) = answer(socket, &line) {
            output.write_all(answer.as_bytes())?;
            output.write_all(b"\n")?;
            output.flush()?;
        }
    }
    Ok(())
}

/// The answer to one message; `None` for notifications and responses, which get none.
fn answer(socket: &Path, line: &str) -> Option<String> {
    let message = match protocol::parse(line) {
        Ok(message) => message,
        Err(error) => return Some(error),
    };
    let (id, method) = match (message.id, message.method) {
        (Some(id), Some(method)) => (id, method),
        // A notification (`notifications/initialized`, `notifications/cancelled`) or a
        // response to something this server never asks.
        _ => return None,
    };
    Some(match method.as_str() {
        "initialize" => {
            let requested = message
                .params
                .get("protocolVersion")
                .and_then(Value::as_str);
            protocol::response(&id, protocol::initialize_result(requested))
        }
        "ping" => protocol::response(&id, json!({})),
        "tools/list" => protocol::response(&id, catalog::tools_list()),
        "tools/call" => match ToolCall::from_params(&message.params) {
            Ok(call) => {
                let result = if catalog::Tool::from_name(&call.name).is_some() {
                    forward(socket, &call)
                } else {
                    ToolResult::error(format!("Reviewer has no tool named {}.", call.name))
                };
                protocol::response(&id, result.to_value())
            }
            Err(message) => protocol::error_response(&id, codes::INVALID_PARAMS, &message),
        },
        other => protocol::error_response(
            &id,
            codes::METHOD_NOT_FOUND,
            &format!("Reviewer doesn't support {other}."),
        ),
    })
}

/// Sends one call to the app and reads its answer.
pub fn forward(socket: &Path, call: &ToolCall) -> ToolResult {
    let Ok(stream) = UnixStream::connect(socket) else {
        return ToolResult::error(NOT_RUNNING);
    };
    match exchange(stream, call) {
        Ok(result) => result,
        Err(error) => ToolResult::error(format!(
            "Reviewer didn't answer ({error}). If it was just closed or MCP was turned off, open \
             it and try again."
        )),
    }
}

fn exchange(stream: UnixStream, call: &ToolCall) -> io::Result<ToolResult> {
    stream.set_read_timeout(Some(ANSWER_TIMEOUT))?;
    let mut writer = &stream;
    let request = json!({ "name": call.name, "arguments": call.arguments });
    writer.write_all(request.to_string().as_bytes())?;
    writer.write_all(b"\n")?;
    writer.flush()?;
    let mut line = String::new();
    if BufReader::new(&stream).read_line(&mut line)? == 0 {
        return Err(io::Error::new(
            io::ErrorKind::UnexpectedEof,
            "the connection closed",
        ));
    }
    decode_result(&line).ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "a bad answer"))
}

/// A result as the app's side of the socket writes it ([`encode_result`]).
pub(crate) fn decode_result(line: &str) -> Option<ToolResult> {
    let value: Value = serde_json::from_str(line).ok()?;
    Some(ToolResult {
        text: value.get("text")?.as_str()?.to_owned(),
        is_error: value.get("isError")?.as_bool()?,
    })
}

/// A result on the socket: one line.
pub(crate) fn encode_result(result: &ToolResult) -> String {
    json!({ "text": result.text, "isError": result.is_error }).to_string()
}
