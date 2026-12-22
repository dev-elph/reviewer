//! The restricted GitHub token (ticket 31), kept only in the macOS Keychain or Windows Credential
//! Manager (service: the app's bundle identifier, `dev.elph.reviewer`; account `github-token`),
//! and the choice between it and the `gh` CLI login.
//!
//! The token never leaves Rust except as [`TokenStatus`] ("set" plus its last four characters),
//! and it is never logged or stored in SQLite. This module is deliberately thin and untested: it
//! needs the real Keychain. The mode and read-only flag live in the core.

#[cfg(target_os = "macos")]
use std::sync::Once;
use std::sync::{Arc, OnceLock};

use keyring::Entry;
use reviewer_core::{AccessMode, Core, ErrorMessage, GitHubAccess, SharedGitHub};
use reviewer_github::{Client, PatTransport};
#[cfg(target_os = "macos")]
use security_framework::item::{ItemClass, ItemSearchOptions, Reference, SearchResult};
#[cfg(target_os = "macos")]
use security_framework::os::macos::passwords::find_generic_password;
use serde::Serialize;

use crate::identity::IDENTIFIER;
#[cfg(target_os = "macos")]
use crate::identity::PREVIOUS_IDENTIFIER;
use crate::shell_path;

const ACCOUNT: &str = "github-token";

/// Where the token is kept, as the error text names it.
#[cfg(target_os = "macos")]
const STORE: &str = "the macOS Keychain";
#[cfg(not(target_os = "macos"))]
const STORE: &str = "Windows Credential Manager";

/// The Keychain service: the bundle identifier, so a build with another identifier (a demo
/// instance) keeps its own token and never reads the regular app's.
static SERVICE: OnceLock<String> = OnceLock::new();

/// Sets the Keychain service to the app's bundle identifier. Call once, at startup.
pub fn set_service(identifier: &str) {
    let _ = SERVICE.set(identifier.to_owned());
}

fn service() -> &'static str {
    SERVICE.get().map_or(IDENTIFIER, String::as_str)
}

/// What the UI may know about the token.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TokenStatus {
    pub set: bool,
    /// The last four characters, for "••••abcd".
    pub last4: Option<String>,
}

/// Settings › GitHub access: the mode, read-only state and token status together.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AccessStatus {
    #[serde(flatten)]
    pub access: GitHubAccess,
    pub token: TokenStatus,
}

fn entry() -> Result<Entry, ErrorMessage> {
    Entry::new(service(), ACCOUNT).map_err(keychain_error)
}

fn keychain_error(error: keyring::Error) -> ErrorMessage {
    ErrorMessage::new("keychain", format!("Couldn't use {STORE}: {error}"))
}

fn read() -> Result<Option<String>, ErrorMessage> {
    if let Some(token) = stored()? {
        return Ok(Some(token));
    }
    move_previous();
    stored()
}

fn stored() -> Result<Option<String>, ErrorMessage> {
    match entry()?.get_password() {
        Ok(token) => Ok(Some(token)),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(error) => Err(keychain_error(error)),
    }
}

/// Nothing to move: no previous identifier ever shipped outside macOS.
#[cfg(not(target_os = "macos"))]
fn move_previous() {}

/// Moves the token saved under the identifier Reviewer had until 0.1.6 to the current one. To
/// macOS another app saved it, so it asks the user to allow reading it. When they don't, the token
/// counts as not set, and Settings asks for a new one. Tried once per run; a second caller waits
/// for the first one's answer.
#[cfg(target_os = "macos")]
fn move_previous() {
    static MOVE: Once = Once::new();
    if service() != IDENTIFIER {
        return;
    }
    MOVE.call_once(|| {
        let Ok((token, previous)) = find_generic_password(None, PREVIOUS_IDENTIFIER, ACCOUNT)
        else {
            return;
        };
        let saved = entry()
            .ok()
            .is_some_and(|entry| entry.set_secret(&token).is_ok());
        if saved {
            previous.delete();
        }
    });
}

/// Nothing to forget: no previous identifier ever shipped outside macOS.
#[cfg(not(target_os = "macos"))]
fn forget_previous() {}

/// Deletes the previous identifier's token, if it's still there, so it can't come back after the
/// user replaced or removed theirs. Only looks it up, without reading it, so macOS doesn't ask.
#[cfg(target_os = "macos")]
fn forget_previous() {
    if service() != IDENTIFIER {
        return;
    }
    let found = ItemSearchOptions::new()
        .class(ItemClass::generic_password())
        .service(PREVIOUS_IDENTIFIER)
        .account(ACCOUNT)
        .load_refs(true)
        .search();
    for item in found.unwrap_or_default() {
        if let SearchResult::Ref(Reference::KeychainItem(item)) = item {
            item.delete();
        }
    }
}

pub fn token_status() -> Result<TokenStatus, ErrorMessage> {
    Ok(match read()? {
        Some(token) => TokenStatus {
            set: true,
            last4: Some(
                token
                    .chars()
                    .rev()
                    .take(4)
                    .collect::<Vec<_>>()
                    .into_iter()
                    .rev()
                    .collect(),
            ),
        },
        None => TokenStatus {
            set: false,
            last4: None,
        },
    })
}

pub fn status(core: &Core) -> Result<AccessStatus, ErrorMessage> {
    Ok(AccessStatus {
        access: core.github_access(),
        token: token_status()?,
    })
}

pub fn save(token: &str) -> Result<(), ErrorMessage> {
    let token = token.trim();
    if token.is_empty() {
        return Err(ErrorMessage::new(
            "invalid_github_token",
            "Paste your GitHub token first.",
        ));
    }
    entry()?.set_password(token).map_err(keychain_error)?;
    forget_previous();
    Ok(())
}

pub fn delete() -> Result<(), ErrorMessage> {
    forget_previous();
    match entry()?.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(error) => Err(keychain_error(error)),
    }
}

/// Builds the GitHub client for `mode` (with the audit observer) and swaps it into the core.
/// In token mode without a saved token the client has an empty token, so GitHub answers 401 and
/// Settings shows "token rejected". Call at startup and whenever the mode or token changes.
pub fn apply_to_core(core: &Core, mode: AccessMode) -> Result<(), ErrorMessage> {
    let observer = core.audit_observer();
    let client: SharedGitHub = match mode {
        AccessMode::Gh => Arc::new(
            Client::gh(Some(shell_path::enriched_path().into())).with_write_observer(observer),
        ),
        AccessMode::Pat => {
            let token = read()?.unwrap_or_default();
            let transport = PatTransport::new(token)
                .map_err(|error| ErrorMessage::new("github", error.to_string()))?;
            Arc::new(Client::new(transport).with_write_observer(observer))
        }
    };
    core.set_github(client, mode).map_err(ErrorMessage::from)
}

/// Rebuilds the client for the mode the core has stored (startup).
pub fn apply_stored_mode(core: &Core) -> Result<(), ErrorMessage> {
    apply_to_core(core, core.github_access().mode)
}
