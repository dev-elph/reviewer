//! The app's bundle identifier, and the move from the one it had until 0.1.6.
//!
//! macOS names an app's folders after its identifier: its data in Application Support, WebKit's
//! local storage (the UI's preferences), and here the token's Keychain service too. Under a new
//! identifier Reviewer would start empty, so before anything opens them, [`move_folders`] gives
//! the old folders their new names. The token moves when it's first read (see `github_token`).
//!
//! Temporary: the plan is to remove the move, here and in `github_token`, around March 2027, three
//! months after 0.1.7 brought it. From then on, a copy older than 0.1.7 that updates starts empty,
//! with its data left under the old identifier.

#[cfg(target_os = "macos")]
use std::fs;
#[cfg(target_os = "macos")]
use std::io;
#[cfg(target_os = "macos")]
use std::os::unix::fs::symlink;
#[cfg(target_os = "macos")]
use std::path::Path;

#[cfg(target_os = "macos")]
use reviewer_core::DATABASE_FILE;

/// The bundle identifier, as in tauri.conf.json. `reviewer --mcp` runs without Tauri, so it
/// can't read it from there.
pub const IDENTIFIER: &str = "dev.elph.reviewer";

/// What it was until 0.1.6.
#[cfg(target_os = "macos")]
pub const PREVIOUS_IDENTIFIER: &str = "io.fraszczakszymon.reviewer";

/// Moves the folders of the previous identifier, when there are any and `identifier` is the
/// regular app's (a demo instance, with its own, leaves them alone). Call it before Tauri starts:
/// it opens the window, and with it WebKit's folder, before its `setup` hook runs.
///
/// An error is a message for the user, and means the app must not open its data folder: it would
/// start a new, empty database, and the next start would take that for the user's.
pub fn move_folders(identifier: &str) -> Result<(), String> {
    if identifier != IDENTIFIER {
        return Ok(());
    }
    // Only macOS ever shipped under the previous identifier: nothing to move elsewhere.
    #[cfg(not(target_os = "macos"))]
    {
        Ok(())
    }
    #[cfg(target_os = "macos")]
    {
        match std::env::home_dir() {
            Some(home) => move_in_library(&home.join("Library")),
            // No data folder either: opening the core says so.
            None => Ok(()),
        }
    }
}

#[cfg(target_os = "macos")]
fn move_in_library(library: &Path) -> Result<(), String> {
    // First, because the window makes a new one even when the data can't be moved. Without it the
    // UI only falls back to its defaults, which isn't worth an error.
    let webkit = library.join("WebKit");
    let preferences = webkit.join(IDENTIFIER);
    if !preferences.exists() {
        let _ = fs::rename(webkit.join(PREVIOUS_IDENTIFIER), preferences);
    }

    let support = library.join("Application Support");
    let previous = support.join(PREVIOUS_IDENTIFIER);
    let current = support.join(IDENTIFIER);
    move_data(&previous, &current).map_err(|error| {
        format!(
            "Reviewer couldn't move its data to its new folder: {error}. Nothing was lost: it's \
             still in {}. Quit Reviewer, rename that folder to {}, and open Reviewer again.",
            previous.display(),
            current.display(),
        )
    })
}

/// Renames `previous` to `current`, in one step, so the database and its write-ahead log stay
/// together. Does nothing when there's no previous folder, or `current` already has a database.
#[cfg(target_os = "macos")]
fn move_data(previous: &Path, current: &Path) -> io::Result<()> {
    // The link left below isn't a folder to move.
    let is_folder = fs::symlink_metadata(previous).is_ok_and(|found| found.is_dir());
    if !is_folder || current.join(DATABASE_FILE).try_exists()? {
        return Ok(());
    }
    // Replaces `current` if it's an empty folder, and fails if anything is in it.
    fs::rename(previous, current)?;
    // What still looks in the old place finds the same data instead of starting anew: agents'
    // `reviewer --mcp` started before the update, an older copy of the app. Relative (they're side
    // by side), so it survives the home folder moving.
    if let Some(name) = current.file_name() {
        let _ = symlink(name, previous);
    }
    Ok(())
}

/// On every platform: the Windows MCP bridge relies on `IDENTIFIER` too.
#[cfg(test)]
mod identifier_tests {
    use super::*;

    #[test]
    fn the_identifier_is_the_one_the_app_is_built_with() {
        let config: serde_json::Value =
            serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        assert_eq!(config["identifier"], IDENTIFIER);
    }
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;
    use std::path::PathBuf;

    struct Library {
        root: tempfile::TempDir,
    }

    impl Library {
        fn new() -> Self {
            let root = tempfile::tempdir().unwrap();
            fs::create_dir_all(root.path().join("Application Support")).unwrap();
            fs::create_dir_all(root.path().join("WebKit")).unwrap();
            Self { root }
        }

        /// As 0.1.6 leaves it.
        fn with_previous() -> Self {
            let library = Self::new();
            let data = library.data(PREVIOUS_IDENTIFIER);
            write(&data.join(DATABASE_FILE), "reviews");
            write(
                &data.join(format!("{DATABASE_FILE}-wal")),
                "the last review",
            );
            write(&data.join("attachments/a.png"), "image");
            write(
                &library.preferences(PREVIOUS_IDENTIFIER).join("storage"),
                "wide sidebar",
            );
            library
        }

        fn data(&self, identifier: &str) -> PathBuf {
            self.root
                .path()
                .join("Application Support")
                .join(identifier)
        }

        fn preferences(&self, identifier: &str) -> PathBuf {
            self.root.path().join("WebKit").join(identifier)
        }

        fn move_folders(&self) -> Result<(), String> {
            move_in_library(self.root.path())
        }
    }

    fn write(path: &Path, text: &str) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn read(path: PathBuf) -> String {
        fs::read_to_string(path).unwrap()
    }

    #[test]
    fn data_and_preferences_come_along() {
        let library = Library::with_previous();
        library.move_folders().unwrap();

        let data = library.data(IDENTIFIER);
        assert_eq!(read(data.join(DATABASE_FILE)), "reviews");
        assert_eq!(
            read(data.join(format!("{DATABASE_FILE}-wal"))),
            "the last review"
        );
        assert_eq!(read(data.join("attachments/a.png")), "image");
        assert_eq!(
            read(library.preferences(IDENTIFIER).join("storage")),
            "wide sidebar"
        );
        assert!(!library.preferences(PREVIOUS_IDENTIFIER).exists());
    }

    #[test]
    fn the_old_place_leads_to_the_same_data() {
        let library = Library::with_previous();
        library.move_folders().unwrap();
        write(&library.data(IDENTIFIER).join(DATABASE_FILE), "newer");
        assert_eq!(
            read(library.data(PREVIOUS_IDENTIFIER).join(DATABASE_FILE)),
            "newer"
        );

        assert_eq!(
            fs::read_link(library.data(PREVIOUS_IDENTIFIER)).unwrap(),
            Path::new(IDENTIFIER)
        );

        // The next start leaves it all as it is.
        library.move_folders().unwrap();
        assert_eq!(read(library.data(IDENTIFIER).join(DATABASE_FILE)), "newer");
    }

    #[test]
    fn a_first_install_has_nothing_to_move() {
        let library = Library::new();
        library.move_folders().unwrap();
        assert!(!library.data(IDENTIFIER).exists());
        assert!(fs::symlink_metadata(library.data(PREVIOUS_IDENTIFIER)).is_err());
    }

    #[test]
    fn an_empty_new_folder_is_replaced() {
        let library = Library::with_previous();
        fs::create_dir(library.data(IDENTIFIER)).unwrap();
        library.move_folders().unwrap();
        assert_eq!(
            read(library.data(IDENTIFIER).join(DATABASE_FILE)),
            "reviews"
        );
    }

    #[test]
    fn a_new_database_is_never_replaced() {
        let library = Library::with_previous();
        write(&library.data(IDENTIFIER).join(DATABASE_FILE), "in use");
        library.move_folders().unwrap();
        assert_eq!(read(library.data(IDENTIFIER).join(DATABASE_FILE)), "in use");
        assert_eq!(
            read(library.data(PREVIOUS_IDENTIFIER).join(DATABASE_FILE)),
            "reviews"
        );
    }

    #[test]
    fn data_that_cant_be_moved_stays_and_the_error_says_where() {
        let library = Library::with_previous();
        write(&library.data(IDENTIFIER).join("something"), "in the way");
        let error = library.move_folders().unwrap_err();
        assert!(error.contains(PREVIOUS_IDENTIFIER), "{error}");
        assert_eq!(
            read(library.data(PREVIOUS_IDENTIFIER).join(DATABASE_FILE)),
            "reviews"
        );
    }

    #[test]
    fn another_instance_leaves_the_folders_alone() {
        // Would look in the real home folder otherwise.
        assert_eq!(move_folders("dev.elph.reviewer.demo"), Ok(()));
    }
}
