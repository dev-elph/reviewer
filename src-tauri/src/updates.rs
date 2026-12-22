//! Updates: Reviewer checks the latest release in its GitHub repository for a newer version and
//! installs it, with the updater plugin. The release's `latest.json` (written by
//! `scripts/release.sh`) names the version, its notes, and per platform the artifact with its
//! signature: `Reviewer.app.tar.gz` on macOS, the NSIS `Reviewer-setup.exe` on Windows. Before it
//! replaces the app, the plugin checks that signature against the public key in `tauri.conf.json`,
//! and checks that it was made for the version `latest.json` announces.
//!
//! What's new covers every version since the one running (story 267): when an update is found,
//! `CHANGELOG.md` is read at the new version's tag, and its sections after the running version
//! are shown. Without it (offline, a development endpoint) the update's own notes are.
//!
//! The check is the one exception to "only catalog operations reach GitHub": anonymous downloads
//! of `latest.json`, `CHANGELOG.md` and the update from Reviewer's own public repository. They go
//! without the user's token or `gh`, and say nothing about them beyond the app's version.

use std::path::Path;
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use reviewer_core::ErrorMessage;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_updater::{Update, Updater, UpdaterExt};

use crate::state::AppState;

/// Emitted with an [`UpdateProgress`] as an update downloads, installs and restarts the app.
pub const UPDATE_EVENT: &str = "update-progress";

/// How long a check may take: it's one small file.
const CHECK_TIMEOUT: Duration = Duration::from_secs(20);

/// How long reading the changelog may take; without it the update's own notes show.
const CHANGELOG_TIMEOUT: Duration = Duration::from_secs(10);

/// How long the download may take in all: the app is tens of megabytes.
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(15 * 60);

/// How often the download's progress is reported.
const PROGRESS_INTERVAL: Duration = Duration::from_millis(100);

/// The update the last check found, for [`install`]. Managed by the app.
#[derive(Default)]
pub struct Updates {
    found: Mutex<Option<Update>>,
}

impl Updates {
    fn found(&self) -> MutexGuard<'_, Option<Update>> {
        // Plain data, consistent at every step.
        self.found
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

/// A newer version of Reviewer, as the UI shows it.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AvailableUpdate {
    pub version: String,
    /// The version running now.
    pub current_version: String,
    /// What's new since `current_version`, newest first: this version's section of CHANGELOG.md
    /// and those of the versions skipped. Just this one's when the changelog couldn't be read;
    /// empty when the update has no notes.
    pub releases: Vec<ReleaseNotes>,
    /// When it was released (RFC 3339).
    pub date: Option<String>,
}

/// One version's section of CHANGELOG.md.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReleaseNotes {
    pub version: String,
    /// As the section's heading has it (`2026-12-18`).
    pub date: Option<String>,
    /// Markdown, without the heading.
    pub notes: String,
}

/// How installing an update goes.
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "phase", rename_all = "camelCase")]
pub enum UpdateProgress {
    /// Bytes so far, out of `total` when the server said.
    Downloading { downloaded: u64, total: Option<u64> },
    /// Checking the signature and replacing the app.
    Installing,
    /// Waiting for a sync, publish or "Send now" that's running to finish, then restarting.
    Restarting,
}

/// Asks the latest release whether there's a newer version. `None`: this is the newest.
pub async fn check(app: &AppHandle) -> Result<Option<AvailableUpdate>, ErrorMessage> {
    let found = updater(app)?
        .check()
        .await
        .map_err(|error| failure("update_check", "Couldn't check for updates", error))?;
    let available = match &found {
        Some(update) => Some(AvailableUpdate {
            version: update.version.clone(),
            current_version: update.current_version.clone(),
            releases: releases(app, update).await,
            // As `latest.json` has it: RFC 3339.
            date: update
                .raw_json
                .get("pub_date")
                .and_then(|date| date.as_str())
                .map(str::to_owned),
        }),
        None => None,
    };
    *app.state::<Updates>().found() = found;
    Ok(available)
}

/// What's new in `update` since the running version: CHANGELOG.md's sections, read at the new
/// version's tag, else the update's own notes.
async fn releases(app: &AppHandle, update: &Update) -> Vec<ReleaseNotes> {
    let from_changelog = match changelog_url(app, &update.version) {
        Some(url) => read_changelog(&url)
            .await
            .map(|changelog| since(&changelog, &update.current_version, &update.version)),
        None => None,
    };
    match from_changelog {
        Some(releases) if !releases.is_empty() => releases,
        _ => update
            .body
            .iter()
            .filter(|notes| !notes.trim().is_empty())
            .map(|notes| ReleaseNotes {
                version: update.version.clone(),
                date: None,
                notes: notes.trim().to_owned(),
            })
            .collect(),
    }
}

/// CHANGELOG.md at `version`'s tag in the repository whose releases the updater reads
/// (`https://github.com/<owner>/<repo>/releases/…`); `None` for any other endpoint.
fn changelog_url(app: &AppHandle, version: &str) -> Option<String> {
    let endpoint = app
        .config()
        .plugins
        .0
        .get("updater")?
        .get("endpoints")?
        .get(0)?
        .as_str()?
        .to_owned();
    #[cfg(debug_assertions)]
    let endpoint = std::env::var("REVIEWER_UPDATE_ENDPOINT").unwrap_or(endpoint);
    raw_changelog_url(&endpoint, version)
}

fn raw_changelog_url(endpoint: &str, version: &str) -> Option<String> {
    let path = endpoint.strip_prefix("https://github.com/")?;
    let mut parts = path.split('/');
    let (owner, repo) = (parts.next()?, parts.next()?);
    if owner.is_empty() || repo.is_empty() || parts.next() != Some("releases") {
        return None;
    }
    Some(format!(
        "https://raw.githubusercontent.com/{owner}/{repo}/v{version}/CHANGELOG.md"
    ))
}

/// The changelog's text, or `None` when it can't be read (offline, no such tag).
async fn read_changelog(url: &str) -> Option<String> {
    let client = reqwest::Client::builder()
        .timeout(CHANGELOG_TIMEOUT)
        .user_agent(concat!("Reviewer/", env!("CARGO_PKG_VERSION")))
        .build()
        .ok()?;
    let response = client.get(url).send().await.ok()?.error_for_status().ok()?;
    response.text().await.ok()
}

/// What's new since `current`: the sections of `changelog` (`## <version> — <date>`, newest
/// first) above `current`'s own, which the running app already has. Empty unless the first is
/// `target`'s and `current`'s is there: the update's own notes then say more.
fn since(changelog: &str, current: &str, target: &str) -> Vec<ReleaseNotes> {
    let mut releases: Vec<ReleaseNotes> = Vec::new();
    let mut lines: Vec<&str> = Vec::new();
    let mut reached_current = false;
    for line in changelog.lines() {
        let Some(title) = line.strip_prefix("## ") else {
            if !releases.is_empty() {
                lines.push(line);
            }
            continue;
        };
        if let Some(last) = releases.last_mut() {
            last.notes = lines.join("\n").trim().to_owned();
        }
        lines.clear();
        let mut words = title.splitn(2, char::is_whitespace);
        let version = words.next().unwrap_or_default().trim_start_matches('v');
        if version == current {
            reached_current = true;
            break;
        }
        let date = words
            .next()
            .map(|rest| rest.trim().trim_start_matches(['—', '–', '-']).trim())
            .filter(|date| !date.is_empty());
        releases.push(ReleaseNotes {
            version: version.to_owned(),
            date: date.map(str::to_owned),
            notes: String::new(),
        });
    }
    let first_is_target = releases
        .first()
        .is_some_and(|first| first.version == target);
    if !reached_current || !first_is_target {
        return Vec::new();
    }
    releases.retain(|release| !release.notes.is_empty());
    releases
}

/// Downloads the update the last check found, replaces the app with it, and restarts (on
/// Windows the installer does, and the process exits inside the plugin). Only returns on
/// failure, with the running app as it was.
pub async fn install(app: AppHandle) -> Result<(), ErrorMessage> {
    ensure_installed_app()?;
    let mut update = app.state::<Updates>().found().clone().ok_or_else(|| {
        ErrorMessage::new(
            "update_gone",
            "There's no update to install. Check for updates again.",
        )
    })?;
    update.timeout = Some(DOWNLOAD_TIMEOUT);

    let mut downloaded = 0u64;
    let mut reported = Instant::now() - PROGRESS_INTERVAL;
    let emitter = app.clone();
    #[cfg(windows)]
    {
        let bytes = update
            .download(
                |chunk, total| {
                    downloaded += chunk as u64;
                    let done = total.is_some_and(|total| downloaded >= total);
                    if done || reported.elapsed() >= PROGRESS_INTERVAL {
                        reported = Instant::now();
                        let progress = UpdateProgress::Downloading { downloaded, total };
                        let _ = emitter.emit(UPDATE_EVENT, progress);
                    }
                },
                || {
                    let _ = emitter.emit(UPDATE_EVENT, UpdateProgress::Installing);
                },
            )
            .await
            .map_err(|error| failure("update_install", "Couldn't install the update", error))?;

        let _ = app.emit(UPDATE_EVENT, UpdateProgress::Restarting);
        // Installing runs the installer and exits the process from inside `install` (the plugin
        // does it, not us), so writes are held only around that call: waiting for a sync, publish
        // or "Send now" that's running, then keeping new ones off. If the installer can't be
        // launched, `install` returns the error and the guard drops, leaving the app as it was.
        tauri::async_runtime::spawn_blocking(move || {
            let core = app.state::<AppState>().core();
            let _held = core.as_ref().map(|core| core.hold_writes());
            update.install(bytes)
        })
        .await
        .map_err(|error| {
            ErrorMessage::new(
                "update_install",
                format!("Couldn't install the update: {error}"),
            )
        })?
        .map_err(|error| failure("update_install", "Couldn't install the update", error))
    }

    #[cfg(not(windows))]
    {
        update
            .download_and_install(
                |chunk, total| {
                    downloaded += chunk as u64;
                    let done = total.is_some_and(|total| downloaded >= total);
                    if done || reported.elapsed() >= PROGRESS_INTERVAL {
                        reported = Instant::now();
                        let progress = UpdateProgress::Downloading { downloaded, total };
                        let _ = emitter.emit(UPDATE_EVENT, progress);
                    }
                },
                || {
                    let _ = emitter.emit(UPDATE_EVENT, UpdateProgress::Installing);
                },
            )
            .await
            .map_err(|error| failure("update_install", "Couldn't install the update", error))?;

        let _ = app.emit(UPDATE_EVENT, UpdateProgress::Restarting);
        // The new app is in place. Restart once nothing is half-written, holding writes off so none
        // starts meanwhile (see `reviewer_core::quitting`).
        tauri::async_runtime::spawn_blocking(move || {
            let core = app.state::<AppState>().core();
            let _held = core.as_ref().map(|core| core.hold_writes());
            app.restart();
        })
        .await
        .map_err(|error| {
            ErrorMessage::new(
                "update_restart",
                format!("The update is installed, but Reviewer couldn't restart: {error}. Quit and open it again."),
            )
        })
    }
}

fn updater(app: &AppHandle) -> Result<Updater, ErrorMessage> {
    let builder = app.updater_builder().timeout(CHECK_TIMEOUT);
    // Development builds can check a local `latest.json` instead, to try the whole flow.
    #[cfg(debug_assertions)]
    let builder = match std::env::var("REVIEWER_UPDATE_ENDPOINT") {
        Ok(endpoint) => {
            let endpoint = endpoint.parse().map_err(|error| {
                ErrorMessage::new(
                    "update_check",
                    format!("REVIEWER_UPDATE_ENDPOINT isn't a URL: {error}"),
                )
            })?;
            builder
                .endpoints(vec![endpoint])
                .map_err(|error| failure("update_check", "Couldn't check for updates", error))?
        }
        Err(_) => builder,
    };
    builder
        .build()
        .map_err(|error| failure("update_check", "Couldn't check for updates", error))
}

/// Refuses to install over anything but an installed Reviewer: on macOS the plugin replaces the
/// folder the executable is in, which in a development build is `target/debug`; on Windows only
/// the NSIS-installed app (with its uninstaller beside it) updates.
fn ensure_installed_app() -> Result<(), ErrorMessage> {
    let executable = std::env::current_exe().map_err(|error| {
        ErrorMessage::new(
            "update_install",
            format!("Couldn't find where Reviewer is installed: {error}"),
        )
    })?;
    #[cfg(windows)]
    if !is_nsis_install(&executable) {
        return Err(ErrorMessage::new(
            "update_not_installed",
            "This copy of Reviewer isn't an installed app (it's a development build), so it can't update itself.",
        ));
    }
    #[cfg(not(windows))]
    if !is_in_app_bundle(&executable) {
        return Err(ErrorMessage::new(
            "update_not_installed",
            "This copy of Reviewer isn't an installed app (it's a development build), so it can't update itself.",
        ));
    }
    #[cfg(not(windows))]
    let path = executable.to_string_lossy();
    #[cfg(not(windows))]
    if path.starts_with("/Volumes/") || path.contains("/AppTranslocation/") {
        return Err(ErrorMessage::new(
            "update_not_installed",
            "Reviewer is running from its disk image or the Downloads folder, where it can't update itself. Move it to Applications, open it from there, and update again.",
        ));
    }
    Ok(())
}

/// `…/Reviewer.app/Contents/MacOS/<executable>`.
#[cfg(any(not(windows), test))]
fn is_in_app_bundle(executable: &Path) -> bool {
    let mut folders = executable.ancestors().skip(1);
    let macos = folders.next().and_then(Path::file_name);
    let contents = folders.next().and_then(Path::file_name);
    let bundle = folders.next().and_then(Path::extension);
    macos.is_some_and(|name| name == "MacOS")
        && contents.is_some_and(|name| name == "Contents")
        && bundle.is_some_and(|extension| extension == "app")
}

/// The NSIS installer puts `uninstall.exe` beside `reviewer.exe`; a development build in
/// `target\…` has none.
#[cfg(windows)]
fn is_nsis_install(executable: &Path) -> bool {
    executable
        .parent()
        .is_some_and(|folder| folder.join("uninstall.exe").is_file())
}

fn failure(code: &str, what: &str, error: tauri_plugin_updater::Error) -> ErrorMessage {
    use tauri_plugin_updater::Error;
    let message = match error {
        Error::Reqwest(_) | Error::Network(_) => {
            format!("{what}: GitHub couldn't be reached. Check your connection and try again.")
        }
        // GitHub answered, but not with a `latest.json` (the latest release has none).
        Error::ReleaseNotFound => {
            format!("{what}: the latest release on GitHub has no update information.")
        }
        // `latest.json` has no entry for this system (e.g. no Windows installer in the release).
        Error::TargetNotFound(_) | Error::TargetsNotFound(_) => {
            "The latest release has no update for this system yet.".to_owned()
        }
        Error::Minisign(_) | Error::SignedVersionMismatch { .. } | Error::MissingSignedVersion => {
            format!(
                "{what}: the download isn't signed by Reviewer's release key, so it wasn't installed."
            )
        }
        error => format!("{what}: {error}"),
    };
    ErrorMessage::new(code, message)
}

#[cfg(test)]
mod tests {
    use super::*;

    const CHANGELOG: &str = "# Changelog

## 0.1.9 — 2026-12-20

### Added
- Agents mark changes viewed.

## 0.1.8 — 2026-12-18

### Added
- Private notes.

### Fixed
- Reopened changes.

## 0.1.7 — 2026-12-16

### Changed
- A new home.
";

    fn versions(releases: &[ReleaseNotes]) -> Vec<&str> {
        releases
            .iter()
            .map(|release| release.version.as_str())
            .collect()
    }

    #[test]
    fn whats_new_is_what_the_changelog_has_above_the_running_version() {
        let releases = since(CHANGELOG, "0.1.7", "0.1.9");
        assert_eq!(versions(&releases), ["0.1.9", "0.1.8"]);
        assert_eq!(releases[1].date.as_deref(), Some("2026-12-18"));
        assert_eq!(
            releases[1].notes,
            "### Added\n- Private notes.\n\n### Fixed\n- Reopened changes."
        );
        assert_eq!(versions(&since(CHANGELOG, "0.1.8", "0.1.9")), ["0.1.9"]);
        // The running version isn't in it (a development build), or the update's section isn't
        // first: the update's own notes say more.
        assert!(since(CHANGELOG, "0.1.6", "0.1.9").is_empty());
        assert!(since(CHANGELOG, "0.1.7", "0.2.0").is_empty());
    }

    #[test]
    fn the_changelog_is_read_at_the_new_versions_tag() {
        assert_eq!(
            raw_changelog_url(
                "https://github.com/dev-elph/reviewer/releases/latest/download/latest.json",
                "0.1.9"
            )
            .as_deref(),
            Some("https://raw.githubusercontent.com/dev-elph/reviewer/v0.1.9/CHANGELOG.md")
        );
        assert_eq!(
            raw_changelog_url("http://localhost:8000/latest.json", "0.1.9"),
            None
        );
    }

    #[test]
    fn only_an_app_bundle_is_installed_over() {
        assert!(is_in_app_bundle(Path::new(
            "/Applications/Reviewer.app/Contents/MacOS/reviewer"
        )));
        assert!(!is_in_app_bundle(Path::new(
            "/Users/me/reviewer/target/debug/reviewer"
        )));
        assert!(!is_in_app_bundle(Path::new(
            "/Applications/Contents/MacOS/reviewer"
        )));
        assert!(!is_in_app_bundle(Path::new("reviewer")));
    }

    #[cfg(windows)]
    #[test]
    fn an_nsis_install_has_its_uninstaller_beside_the_exe() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("reviewer.exe");
        std::fs::write(&exe, b"").unwrap();
        assert!(!is_nsis_install(&exe));
        std::fs::write(dir.path().join("uninstall.exe"), b"").unwrap();
        assert!(is_nsis_install(&exe));
    }
}
