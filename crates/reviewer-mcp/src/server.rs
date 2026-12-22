//! The app's side: a Unix-domain socket in the app's data folder, served while agents are turned
//! on. On macOS it is readable and writable only by the user (0600, inside `~/Library`, which is
//! theirs alone); on Windows it is an AF_UNIX socket (`uds_windows`) whose access is limited by
//! the data folder's ACL.
//! One thread waits for connections; each connection gets a thread that answers its calls (the
//! bridge sends one per connection) and ends with it. Idle, nothing runs.

use std::fs;
use std::io::{self, BufRead, BufReader, Write};
#[cfg(unix)]
use std::os::unix::fs::{FileTypeExt, PermissionsExt};
#[cfg(unix)]
use std::os::unix::net::{UnixListener, UnixStream};
#[cfg(windows)]
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;

use serde_json::Value;
#[cfg(windows)]
use uds_windows::{UnixListener, UnixStream};

use crate::bridge::encode_result;
use crate::protocol::{ToolCall, ToolResult};

/// Answers one tool call (the core's dispatcher, in the app).
pub type Handler = Arc<dyn Fn(ToolCall) -> ToolResult + Send + Sync>;

/// A running socket server; stopped (and its socket removed) by [`Server::stop`] or on drop.
pub struct Server {
    path: PathBuf,
    stopping: Arc<AtomicBool>,
    accept: Option<JoinHandle<()>>,
}

impl Server {
    /// Listens on `path`. Refused when another process already serves it (another copy of
    /// Reviewer); a socket file left behind by one that quit is replaced.
    pub fn start(path: &Path, handler: Handler) -> io::Result<Server> {
        if let Ok(metadata) = fs::symlink_metadata(path) {
            if !is_socket(&metadata) {
                return Err(io::Error::new(
                    io::ErrorKind::AlreadyExists,
                    format!("{} exists and isn't a socket", path.display()),
                ));
            }
            if UnixStream::connect(path).is_ok() {
                return Err(io::Error::new(
                    io::ErrorKind::AddrInUse,
                    "another copy of Reviewer is already serving agents",
                ));
            }
            fs::remove_file(path)?;
        }
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let listener = UnixListener::bind(path)?;
        #[cfg(unix)]
        fs::set_permissions(path, fs::Permissions::from_mode(0o600))?;
        // Windows has no chmod: access is limited by the data folder's ACL (inside the user
        // profile: the user, SYSTEM, Administrators), and connecting to an AF_UNIX socket on
        // Windows needs write access to its file.

        let stopping = Arc::new(AtomicBool::new(false));
        let accept = {
            let stopping = Arc::clone(&stopping);
            std::thread::Builder::new()
                .name("agents-accept".into())
                .spawn(move || accept_loop(listener, handler, stopping))?
        };
        Ok(Server {
            path: path.to_owned(),
            stopping,
            accept: Some(accept),
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Stops listening and removes the socket. Calls being answered finish on their threads.
    pub fn stop(mut self) {
        self.shut_down();
    }

    fn shut_down(&mut self) {
        let Some(accept) = self.accept.take() else {
            return;
        };
        self.stopping.store(true, Ordering::SeqCst);
        // Wakes the accepting thread, which then sees `stopping`.
        let _ = UnixStream::connect(&self.path);
        let _ = accept.join();
        let _ = fs::remove_file(&self.path);
    }
}

#[cfg(unix)]
fn is_socket(metadata: &fs::Metadata) -> bool {
    metadata.file_type().is_socket()
}

// An AF_UNIX socket file on Windows is a reparse point. So are symlinks and junctions, which
// `is_symlink` tells apart; they, and anything else at the path, aren't ours.
#[cfg(windows)]
fn is_socket(metadata: &fs::Metadata) -> bool {
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
    metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
        && !metadata.file_type().is_symlink()
}

impl Drop for Server {
    fn drop(&mut self) {
        self.shut_down();
    }
}

fn accept_loop(listener: UnixListener, handler: Handler, stopping: Arc<AtomicBool>) {
    for stream in listener.incoming() {
        if stopping.load(Ordering::SeqCst) {
            break;
        }
        let Ok(stream) = stream else { continue };
        let handler = Arc::clone(&handler);
        let _ = std::thread::Builder::new()
            .name("agents-call".into())
            .spawn(move || {
                let _ = serve(stream, &handler);
            });
    }
}

/// Answers each line (`{"name", "arguments"}`) with one line (`{"text", "isError"}`) until the
/// bridge closes the connection.
fn serve(stream: UnixStream, handler: &Handler) -> io::Result<()> {
    let mut writer = &stream;
    for line in BufReader::new(&stream).lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        let result = match serde_json::from_str::<Value>(&line)
            .map_err(|error| error.to_string())
            .and_then(|value| ToolCall::from_params(&value))
        {
            Ok(call) => handler(call),
            Err(message) => ToolResult::error(format!("A malformed call: {message}")),
        };
        writer.write_all(encode_result(&result).as_bytes())?;
        writer.write_all(b"\n")?;
        writer.flush()?;
    }
    Ok(())
}
