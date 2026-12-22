//! The bridge (what an agent launches) and the app's socket server together, over a real socket
//! in a temporary folder.

use std::io::Cursor;
use std::sync::{Arc, Mutex};

use reviewer_mcp::server::{Handler, Server};
use reviewer_mcp::{ToolCall, ToolResult, bridge, socket_path};
use serde_json::{Value, json};
#[cfg(unix)]
use std::os::unix::net::UnixListener as Listener;
#[cfg(windows)]
use uds_windows::UnixListener as Listener;

/// Runs the bridge over `messages` (one per line) and returns its answers, parsed.
fn talk(socket: &std::path::Path, messages: &[Value]) -> Vec<Value> {
    let input: String = messages.iter().map(|m| format!("{m}\n")).collect();
    let mut output = Vec::new();
    bridge::run(socket, Cursor::new(input), &mut output).unwrap();
    String::from_utf8(output)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

fn call(id: u64, name: &str, arguments: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "method": "tools/call",
            "params": { "name": name, "arguments": arguments } })
}

#[test]
fn an_agent_initializes_lists_the_tools_and_its_calls_reach_the_app() {
    let dir = tempfile::tempdir().unwrap();
    // A space and a non-ASCII letter in the folder name: the path must reach the socket intact.
    let folder = dir.path().join("agents ł b");
    let socket = socket_path(&folder);
    let seen: Arc<Mutex<Vec<ToolCall>>> = Arc::default();
    let handler: Handler = {
        let seen = Arc::clone(&seen);
        Arc::new(move |call: ToolCall| {
            seen.lock().unwrap().push(call.clone());
            ToolResult::json(&json!({ "echo": call.arguments }))
        })
    };
    let server = Server::start(&socket, handler).unwrap();
    #[cfg(unix)]
    {
        let mode = std::fs::metadata(&socket).unwrap();
        assert_eq!(
            std::os::unix::fs::PermissionsExt::mode(&mode.permissions()) & 0o777,
            0o600,
            "only the user can open the socket"
        );
    }

    let answers = talk(
        &socket,
        &[
            json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize",
                    "params": { "protocolVersion": "2025-06-18", "capabilities": {},
                                "clientInfo": { "name": "test", "version": "1" } } }),
            json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }),
            json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" }),
            call(
                3,
                "list_drafts",
                json!({ "repository": "octo/app", "number": 7 }),
            ),
            call(4, "merge_pull_request", json!({})),
            json!({ "jsonrpc": "2.0", "id": 5, "method": "resources/list" }),
        ],
    );
    // The notification gets no answer.
    assert_eq!(answers.len(), 5, "{answers:?}");
    assert_eq!(answers[0]["result"]["protocolVersion"], "2025-06-18");
    assert_eq!(answers[0]["result"]["serverInfo"]["name"], "reviewer");
    let tools: Vec<&str> = answers[1]["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|tool| tool["name"].as_str().unwrap())
        .collect();
    assert!(tools.contains(&"create_draft") && tools.contains(&"get_current_view"));
    assert!(!tools.iter().any(|name| name.contains("publish")));

    let result = &answers[2]["result"];
    assert_eq!(result["isError"], false);
    let text: Value = serde_json::from_str(result["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(text["echo"]["number"], 7);

    // An unknown tool never reaches the app.
    assert_eq!(answers[3]["result"]["isError"], true);
    assert_eq!(answers[4]["error"]["code"], -32601);
    assert_eq!(seen.lock().unwrap().len(), 1);
    assert_eq!(seen.lock().unwrap()[0].name, "list_drafts");

    server.stop();
    assert!(!socket.exists(), "stopping removes the socket");
}

#[test]
fn without_the_app_the_tools_are_listed_and_calls_say_to_open_reviewer() {
    let dir = tempfile::tempdir().unwrap();
    let socket = socket_path(dir.path());
    let answers = talk(
        &socket,
        &[
            json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" }),
            call(2, "list_pull_requests", json!({})),
        ],
    );
    assert!(!answers[0]["result"]["tools"].as_array().unwrap().is_empty());
    let result = &answers[1]["result"];
    assert_eq!(result["isError"], true);
    assert_eq!(result["content"][0]["text"], bridge::NOT_RUNNING);
}

/// Something at the socket's path that isn't a socket stays, and the server says why it can't
/// start.
fn assert_left_alone(socket: &std::path::Path) {
    let error = Server::start(socket, Arc::new(|_| ToolResult::error("unused")))
        .err()
        .expect("refused");
    assert_eq!(error.kind(), std::io::ErrorKind::AlreadyExists, "{error}");
    assert!(socket.symlink_metadata().is_ok(), "still there");
}

#[test]
fn a_symlink_at_the_socket_path_is_left_alone() {
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("theirs.txt");
    std::fs::write(&target, "theirs").unwrap();
    let socket = socket_path(dir.path());
    #[cfg(unix)]
    std::os::unix::fs::symlink(&target, &socket).unwrap();
    // Windows lets only administrators (CI's user is one) and Developer Mode make symlinks.
    #[cfg(windows)]
    if let Err(error) = std::os::windows::fs::symlink_file(&target, &socket) {
        const ERROR_PRIVILEGE_NOT_HELD: i32 = 1314;
        assert_eq!(error.raw_os_error(), Some(ERROR_PRIVILEGE_NOT_HELD));
        eprintln!("skipped: this user can't make symlinks");
        return;
    }
    assert_left_alone(&socket);
    assert_eq!(std::fs::read_to_string(&target).unwrap(), "theirs");
}

/// A junction is a reparse point too, like an AF_UNIX socket, and needs no privilege to make.
#[cfg(windows)]
#[test]
fn a_junction_at_the_socket_path_is_left_alone() {
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("theirs");
    std::fs::create_dir(&target).unwrap();
    let socket = socket_path(dir.path());
    let made = std::process::Command::new("cmd")
        .args(["/c", "mklink", "/J"])
        .arg(&socket)
        .arg(&target)
        .output()
        .unwrap();
    assert!(made.status.success(), "{made:?}");
    assert_left_alone(&socket);
}

#[test]
fn a_second_server_is_refused_and_a_left_over_socket_is_replaced() {
    let dir = tempfile::tempdir().unwrap();
    let socket = socket_path(dir.path());
    let handler: Handler = Arc::new(|_| ToolResult::error("first"));
    let first = Server::start(&socket, Arc::clone(&handler)).unwrap();
    let error = Server::start(&socket, Arc::clone(&handler)).err().unwrap();
    assert_eq!(error.kind(), std::io::ErrorKind::AddrInUse);
    drop(first);

    // A socket file left behind by an app that didn't stop cleanly.
    let stale = Listener::bind(&socket).unwrap();
    drop(stale);
    assert!(socket.exists());
    let second = Server::start(&socket, Arc::new(|_| ToolResult::error("second"))).unwrap();
    let answers = talk(&socket, &[call(1, "list_pull_requests", json!({}))]);
    assert_eq!(answers[0]["result"]["content"][0]["text"], "second");
    second.stop();
}
