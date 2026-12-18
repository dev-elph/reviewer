//! The Tauri shell. Deliberately thin: it captures the user's shell PATH, opens the core service
//! with the app's local data folder (Application Support on macOS, `%LOCALAPPDATA%` on Windows),
//! and exposes core methods as Tauri commands.
//! No business logic lives here (see `reviewer-core`).

// The desktop integration (finding and launching apps, the PATH) is per platform: Windows builds
// use the siblings in `src/windows/`, with the same public API.
#[cfg_attr(windows, path = "windows/apps.rs")]
mod apps;
mod commands;
#[cfg_attr(windows, path = "windows/editors.rs")]
mod editors;
mod github_token;
mod identity;
mod mcp;
#[cfg_attr(windows, path = "windows/shell_path.rs")]
mod shell_path;
mod state;
mod sync;
#[cfg_attr(windows, path = "windows/terminals.rs")]
mod terminals;
mod updates;

use tauri::Manager;

use mcp::McpServer;
use state::AppState;
use sync::SyncWorker;
use updates::Updates;

/// The `id` of the maximize button the page draws on Windows (`MAXIMIZE_BUTTON_ID` in
/// `src/components/windowControls.tsx`): the Snap Layouts overlay follows it.
#[cfg(windows)]
const MAXIMIZE_BUTTON_ID: &str = "window-maximize";

/// `reviewer --mcp` (see [`mcp::run_bridge`]); returns the exit code.
pub fn run_mcp_bridge() -> i32 {
    mcp::run_bridge()
}

pub fn run() {
    let context = tauri::generate_context!();
    // Before Tauri opens the window, and with it WebKit's folder.
    let moved = identity::move_folders(&context.config().identifier);
    let builder = tauri::Builder::default();
    // macOS runs one copy of an app by itself; on Windows a second launch (the shortcut clicked
    // twice) would open a second core on the same database. It brings the first window forward
    // and exits instead. First in the chain, before any other plugin starts.
    #[cfg(windows)]
    let builder = builder.plugin(tauri_plugin_single_instance::init(|app, _, _| {
        if let Some(window) = app.get_webview_window("main") {
            let _ = window.unminimize();
            let _ = window.set_focus();
        }
    }));
    // The window has no native title bar on Windows (`tauri.windows.conf.json`): the page draws
    // the window controls (`windowControls.tsx`). Windows 11 shows Snap Layouts only over a
    // maximize button its hit test finds, so the plugin keeps a transparent native window over
    // ours, placed from the button's position in the page, and maximizes or restores on its click.
    // It does nothing on Windows 10.
    #[cfg(windows)]
    let builder = builder.plugin(
        tauri_plugin_snap_layout::init()
            .button_id(MAXIMIZE_BUTTON_ID)
            .build(),
    );
    builder
        // Links in the default browser, folders in Finder / File Explorer (`commands.rs`). Without
        // its click handler for `<a target="_blank">`: every link goes through `open_url`, and the
        // webview has no permission for the plugin's own commands.
        .plugin(
            tauri_plugin_opener::Builder::new()
                .open_js_links_on_click(false)
                .build(),
        )
        .plugin(tauri_plugin_dialog::init())
        // Checks and installs updates from GitHub releases (see `updates`).
        .plugin(tauri_plugin_updater::Builder::new().build())
        .setup(move |app| {
            github_token::set_service(&app.config().identifier);
            // `~/Library/Application Support/dev.elph.reviewer` on macOS (the same folder as
            // `app_data_dir`), `%LOCALAPPDATA%\dev.elph.reviewer` on Windows.
            let data_dir = moved.and_then(|()| {
                app.path().app_local_data_dir().map_err(|error| {
                    // Windows has no Application Support folder (no test reaches this branch).
                    let folder = if cfg!(windows) {
                        "data folder"
                    } else {
                        "Application Support folder"
                    };
                    format!("Couldn't find the {folder}: {error}")
                })
            });
            app.manage(AppState::new(data_dir));
            #[cfg(windows)]
            if let Some(window) = app.get_webview_window("main") {
                disable_browser_accelerators(&window);
            }

            // Capturing the shell PATH and opening the database takes a moment; start it now, off
            // the main thread, so the first command finds the core ready.
            let handle = app.handle().clone();
            app.manage(McpServer::default());
            std::thread::spawn(move || {
                // Serves agents once the core is open, when Settings › MCP is on.
                if let Ok(core) = handle.state::<AppState>().core() {
                    handle.state::<McpServer>().apply(&handle, &core);
                }
            });

            // Followed PRs sync in the background while the app runs (ticket 10).
            app.manage(SyncWorker::new());
            sync::start(app.handle().clone());
            app.manage(Updates::default());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::environment,
            commands::mcp_status,
            commands::set_mcp_enabled,
            commands::set_current_view,
            commands::github_status,
            commands::github_access_status,
            commands::set_github_access_mode,
            commands::save_github_token,
            commands::delete_github_token,
            commands::set_github_read_only,
            commands::test_github_connection,
            commands::refresh_repository_details,
            commands::operation_catalog,
            commands::list_repositories,
            commands::register_repository,
            commands::remove_repository,
            commands::open_repository,
            commands::list_terminals,
            commands::list_editors,
            commands::pull_request_list,
            commands::refresh_pull_request_list,
            commands::cached_avatars,
            commands::download_avatars,
            commands::disk_usage,
            commands::compact_database,
            commands::cached_attachments,
            commands::attach_file,
            commands::follow_pull_request,
            commands::unfollow_pull_request,
            commands::review_data,
            commands::clear_review_data,
            commands::list_followed_pull_requests,
            commands::followed_pull_request,
            commands::conversation,
            commands::open_url,
            commands::diff_between,
            commands::diff_revision,
            commands::diff_file,
            commands::diff_context,
            commands::diff_full_file,
            commands::revision_commits,
            commands::newer_commits,
            commands::sync_now,
            commands::sync_followed_pull_request,
            commands::queue_reaction,
            commands::sync_progress,
            commands::newer_revision,
            commands::review_state,
            commands::review_progress,
            commands::apply_blocks,
            commands::unapply_blocks,
            commands::noise_settings,
            commands::set_noise_settings,
            commands::reset_noise_settings,
            commands::noise_preview,
            commands::test_settings,
            commands::assignable_users,
            commands::mention_candidates,
            commands::set_pull_request_assignee,
            commands::set_test_settings,
            commands::move_to_revision,
            commands::applied_match_scope,
            commands::set_applied_match_scope,
            commands::pr_structure,
            commands::index_symbols,
            commands::search_symbols,
            commands::search_text,
            commands::search_files,
            commands::symbol_file,
            commands::create_draft,
            commands::update_draft,
            commands::delete_draft,
            commands::pull_request_drafts,
            commands::list_drafts,
            commands::create_note,
            commands::reply_to_note,
            commands::update_note_entry,
            commands::delete_note_entry,
            commands::pull_request_notes,
            commands::list_notes,
            commands::note_entry_to_draft,
            commands::draft_to_note,
            commands::draft_triage,
            commands::resolve_draft,
            commands::editor_location,
            commands::open_in_editor,
            commands::pull_request_threads,
            commands::mark_pull_request_opened,
            commands::publish_preview,
            commands::publish_review,
            commands::audit_log,
            commands::adopted_review,
            commands::check_pending_review,
            commands::pending_review,
            commands::edit_pending_comment,
            commands::delete_pending_comment,
            commands::add_to_pending_review,
            commands::queue_outbox_item,
            commands::update_outbox_item,
            commands::delete_outbox_item,
            commands::pull_request_outbox,
            commands::list_outbox,
            commands::send_now,
            commands::send_outbox_item_now,
            commands::find_in_revision,
            commands::check_for_update,
            commands::install_update,
        ])
        .run(context)
        .expect("error while running Reviewer");
}

/// Browser shortcuts (Ctrl+R reload, F5, Ctrl+P print, Ctrl+F find bar, Ctrl+J, ...) must not reach
/// WebView2; editing keys (Ctrl+C/V/X/Z/A) still work and the page still receives every key.
/// Tauri doesn't expose the setting, so it goes through the platform webview. A WebView2 without
/// `ICoreWebView2Settings3` keeps its defaults (no test reaches this: it needs a live webview).
#[cfg(windows)]
fn disable_browser_accelerators(window: &tauri::WebviewWindow) {
    use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2Settings3;
    use windows_core::Interface;

    let result = window.with_webview(|webview| {
        // SAFETY: COM calls on the controller Tauri hands over, made on the webview's own thread
        // (`with_webview` runs the closure there); the interfaces are reference-counted wrappers.
        let applied = unsafe {
            webview
                .controller()
                .CoreWebView2()
                .and_then(|core| core.Settings())
                .and_then(|settings| settings.cast::<ICoreWebView2Settings3>())
                .and_then(|settings| settings.SetAreBrowserAcceleratorKeysEnabled(false))
        };
        if let Err(error) = applied {
            eprintln!("Couldn't switch WebView2's browser shortcuts off: {error}");
        }
    });
    if let Err(error) = result {
        eprintln!("Couldn't reach the webview to switch its browser shortcuts off: {error}");
    }
}
