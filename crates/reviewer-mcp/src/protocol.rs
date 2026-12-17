//! The part of MCP this server speaks: JSON-RPC 2.0 messages, one per line (the stdio transport),
//! `initialize`, `ping`, `tools/list` and `tools/call`. Results of tool calls are JSON text, so
//! every client can read them.

use serde::Serialize;
use serde_json::{Value, json};

/// Protocol versions this server accepts, newest first. Tools work the same in all of them.
pub const PROTOCOL_VERSIONS: &[&str] = &["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];

/// What `initialize` tells the agent about Reviewer and how to use it.
pub const INSTRUCTIONS: &str = "Reviewer is the user's pull request review app. Use it to find \
where their review stands (the PRs they follow, the pinned revision they review, what they're \
looking at now), to leave draft comments, draft replies and reactions for them to check, and to \
write private notes only they see, right at the code. Read the code itself from the repository: \
get_pull_request gives the local folder, the commits and the refs Reviewer keeps for the pinned \
revision. Line numbers are those of the pinned revision: the new side as the file at its head, the \
old side as the file at its merge base. Nothing you do here reaches GitHub; the user publishes.";

/// JSON-RPC error codes used here.
pub mod codes {
    pub const PARSE_ERROR: i64 = -32700;
    pub const INVALID_REQUEST: i64 = -32600;
    pub const METHOD_NOT_FOUND: i64 = -32601;
    pub const INVALID_PARAMS: i64 = -32602;
}

/// One incoming JSON-RPC message.
#[derive(Debug, Clone, PartialEq)]
pub struct Incoming {
    /// `None` for a notification (or a response the client sent back).
    pub id: Option<Value>,
    /// `None` for a response.
    pub method: Option<String>,
    pub params: Value,
}

/// Parses one line. `Err` holds the error response to send back.
pub fn parse(line: &str) -> Result<Incoming, String> {
    let value: Value = serde_json::from_str(line)
        .map_err(|error| error_response(&Value::Null, codes::PARSE_ERROR, &error.to_string()))?;
    let Value::Object(mut object) = value else {
        return Err(error_response(
            &Value::Null,
            codes::INVALID_REQUEST,
            "Expected one JSON-RPC message (an object) per line.",
        ));
    };
    let id = object.remove("id").filter(|id| !id.is_null());
    let method = match object.remove("method") {
        Some(Value::String(method)) => Some(method),
        Some(_) => {
            return Err(error_response(
                id.as_ref().unwrap_or(&Value::Null),
                codes::INVALID_REQUEST,
                "The method must be a string.",
            ));
        }
        None => None,
    };
    Ok(Incoming {
        id,
        method,
        params: object.remove("params").unwrap_or(Value::Null),
    })
}

/// A success response, on one line.
pub fn response(id: &Value, result: Value) -> String {
    json!({ "jsonrpc": "2.0", "id": id, "result": result }).to_string()
}

/// An error response, on one line.
pub fn error_response(id: &Value, code: i64, message: &str) -> String {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } }).to_string()
}

/// `initialize`'s result: the version asked for when this server speaks it, else its newest.
pub fn initialize_result(requested: Option<&str>) -> Value {
    let version = requested
        .filter(|version| PROTOCOL_VERSIONS.contains(version))
        .unwrap_or(PROTOCOL_VERSIONS[0]);
    json!({
        "protocolVersion": version,
        "capabilities": { "tools": { "listChanged": false } },
        "serverInfo": {
            "name": "reviewer",
            "title": "Reviewer",
            "version": env!("CARGO_PKG_VERSION"),
        },
        "instructions": INSTRUCTIONS,
    })
}

/// A `tools/call`: which tool, with what arguments (an object; empty when none were given).
#[derive(Debug, Clone, PartialEq)]
pub struct ToolCall {
    pub name: String,
    pub arguments: Value,
}

impl ToolCall {
    /// From a `tools/call`'s params.
    pub fn from_params(params: &Value) -> Result<Self, String> {
        let name = params
            .get("name")
            .and_then(Value::as_str)
            .ok_or("tools/call needs the tool's name.")?;
        let arguments = match params.get("arguments") {
            None | Some(Value::Null) => json!({}),
            Some(Value::Object(arguments)) => Value::Object(arguments.clone()),
            Some(_) => return Err("A tool's arguments must be an object.".to_owned()),
        };
        Ok(Self {
            name: name.to_owned(),
            arguments,
        })
    }
}

/// What a tool call gives back: JSON text, or a message saying why it failed (a tool error,
/// which the agent reads, rather than a protocol error).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolResult {
    pub text: String,
    pub is_error: bool,
}

impl ToolResult {
    /// `value` as pretty JSON text.
    pub fn json(value: &impl Serialize) -> Self {
        match serde_json::to_string_pretty(value) {
            Ok(text) => Self {
                text,
                is_error: false,
            },
            Err(error) => Self::error(format!("Couldn't write the result: {error}")),
        }
    }

    pub fn error(message: impl Into<String>) -> Self {
        Self {
            text: message.into(),
            is_error: true,
        }
    }

    /// As `tools/call`'s result.
    pub fn to_value(&self) -> Value {
        json!({
            "content": [{ "type": "text", "text": self.text }],
            "isError": self.is_error,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_parse_and_answers_are_one_line() {
        let call = parse(
            r#"{"jsonrpc":"2.0","id":7,"method":"tools/call","params":{"name":"list_drafts"}}"#,
        )
        .unwrap();
        assert_eq!(call.id, Some(json!(7)));
        assert_eq!(call.method.as_deref(), Some("tools/call"));
        let tool = ToolCall::from_params(&call.params).unwrap();
        assert_eq!(tool.name, "list_drafts");
        assert_eq!(tool.arguments, json!({}));

        let note = parse(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#).unwrap();
        assert_eq!(note.id, None);

        let bad = parse("{nope").unwrap_err();
        assert!(bad.contains("-32700"), "{bad}");
        assert!(!bad.contains('\n'));
        let text = ToolResult::json(&json!({"a": [1, 2]}))
            .to_value()
            .to_string();
        assert!(!response(&json!(1), json!({ "text": text })).contains('\n'));
    }

    #[test]
    fn initialize_speaks_the_version_asked_for_when_it_can() {
        let asked = initialize_result(Some("2025-06-18"));
        assert_eq!(asked["protocolVersion"], "2025-06-18");
        let unknown = initialize_result(Some("1999-01-01"));
        assert_eq!(unknown["protocolVersion"], PROTOCOL_VERSIONS[0]);
        assert_eq!(asked["serverInfo"]["name"], "reviewer");
        assert!(asked["capabilities"]["tools"].is_object());
    }
}
