// Prevent the additional console window on Windows release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    // `reviewer --mcp`: what a coding agent launches to reach Reviewer over MCP (stdio). It never
    // starts the app itself.
    if std::env::args().skip(1).any(|arg| arg == "--mcp") {
        std::process::exit(reviewer_app::run_mcp_bridge());
    }
    reviewer_app::run();
}
