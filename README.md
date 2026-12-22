# Reviewer

An offline-first macOS and Windows app for reviewing GitHub pull requests. It works on the clones you already have: follow a PR, and its commits, conversation and threads are kept on your machine, so the whole review works offline. You read the diff as one continuous stream (or as a guided flow built from the code's own structure), mark changes as viewed hunk by hunk, write comments as local drafts, and publish them as one GitHub review when you're ready.

## Requirements

- macOS 11 or later (the built app is for Apple Silicon).
- [`git`](https://git-scm.com) 2.36 or later on your shell's PATH: Xcode's Command Line Tools (`xcode-select --install`) or Homebrew. With git 2.42 or later, diffs read `.gitattributes` from the PR's commit; older gits read them from your clone's checkout.
- A local clone of each repository you review, with a github.com remote (GitHub Enterprise isn't supported). PRs are fetched into it with your own git credentials (an SSH key or a credential helper), which must work without a password prompt.
- Access to GitHub: the GitHub CLI [`gh`](https://cli.github.com), logged in (`gh auth login`), or a fine-grained personal access token kept in the macOS Keychain (Settings › GitHub access). With a token, `gh` isn't needed.
- Windows 10 (1803 or later) or 11, x64, is supported for testers; see [Windows (testers)](#windows-testers).
- To build: [Rust](https://rustup.rs) 1.88 or later (edition 2024, let chains) and [Node.js](https://nodejs.org) 18 or later.

## Build and run

```sh
npm install
npm run tauri:dev                                   # run in development
npm run tauri build -- --debug --bundles app        # a debug Reviewer.app in target/debug/bundle/macos/
```

Then register a repository: pick any local folder of it (the main clone or one of its worktrees). Reviewer never checks anything out or touches your working copies; the commits it fetches live under `refs/reviewer/` in your clone.

## Windows (testers)

Reviewer also runs on Windows 10 (1803+) and 11, x64, from an unsigned per-user installer (`Reviewer_<version>_x64-setup.exe`; no admin rights needed, and WebView2 is downloaded if it's missing). It behaves as on macOS, with these differences.

- Install what it shells out to: `winget install --id Git.Git` and, unless you use a personal access token, `winget install --id GitHub.cli` followed by `gh auth login`. A token is kept in Windows Credential Manager.
- The build isn't code-signed. SmartScreen shows "Windows protected your PC": choose "More info", then "Run anyway". Smart App Control (Windows 11) can block unsigned apps outright, so use a machine where it's off.
- The data folder is `%LOCALAPPDATA%\dev.elph.reviewer`.
- Updates come through the app, as on macOS: Settings › About checks `latest.json` and "Install and Restart" runs the new setup (the app must have been installed with the setup; a build run from `target\release` refuses). The setup is still unsigned, so SmartScreen may ask again. It closes every running `reviewer.exe`, including the `--mcp` processes of connected coding agents: reconnect them afterwards (in Claude Code, `/mcp`).
- Editors: VS Code and Cursor. Terminals: Windows Terminal, PowerShell 7, Windows PowerShell and Command Prompt.
- To build the installer yourself: `npx tauri build --bundles nsis` (the CI workflow's manual `installer` job does the same). To check MCP over stdio against the built app: `node scripts/mcp-smoke.mjs target/release/reviewer.exe`.

## Releasing

A release is a signed and notarized `Reviewer.dmg`, and the update that installed copies download, built by `scripts/release.sh` from a clean commit. Once per Mac you need:

- a **Developer ID Application** certificate (with its private key) in the login keychain, from developer.apple.com → Certificates;
- a notarization profile in the Keychain, from an app-specific password made on appleid.apple.com:
  `xcrun notarytool store-credentials reviewer-notary --apple-id <Apple ID> --team-id <Team ID>`;
- the **update signing key** in the Keychain (service `reviewer-updater`). `scripts/updater-key.sh` makes it, once ever, and writes its public key into `src-tauri/tauri.conf.json`; keep a copy of the key and its password in a password manager, as the script says. On another Mac, put your copy back. A lost key means installed copies accept no more updates: each would need the next version installed by hand.

Bump the version in `src-tauri/tauri.conf.json` and `package.json`, and give it a section in `CHANGELOG.md` (`## <version> — <date>`): its text becomes the release's notes, on GitHub and in the app's update dialog. Then `scripts/release.sh`:

1. builds the app signed with the Developer ID, notarizes and staples it;
2. packs that app as `Reviewer.app.tar.gz`, signs it with the update key (for this version) and checks the signature as the app will, then writes `latest.json` (the version, its notes, the archive's URL and signature) and `notes.md`;
3. wraps the app in `Reviewer.dmg` (signed, notarized and stapled too), and checks the app, the image and the unpacked update with `spctl`.

Optionally, `WINDOWS_SETUP=<path to the CI-built *-setup.exe> scripts/release.sh` also copies that installer as `Reviewer-setup.exe`, signs it with the same update key (for this version) and lists it in `latest.json` as `windows-x86_64`, so Windows copies update too. The script refuses an installer built for another version; take it from the CI run of the commit you release. Without the variable the release is exactly as above.

Everything lands in `target/release-dmg/<version>/`, and the script ends with the `gh release create` command that publishes the assets (three, or four with the Windows installer). Their names are fixed: the page links to `releases/latest/download/Reviewer.dmg`, and the app checks `releases/latest/download/latest.json`.

### Updates

Reviewer checks that `latest.json` a few seconds after it opens and every few hours (Settings › About can turn that off, and checks on demand). The request is anonymous: no token, no `gh`. When there's a newer version, the sidebar shows it, and clicking it opens a dialog with its notes. "Install and Restart" downloads the archive, and the updater plugin checks it before replacing the app: it must be signed by the key whose public half is built into the app, for the version `latest.json` announces. The app then restarts, after any sync or publish that's running finishes. A draft release isn't `latest`, so `gh release create --draft` lets you look before anyone is offered the update.

To try the whole flow without publishing, build a debug app (`npm run tauri build -- --debug --bundles app`) and run it with `REVIEWER_UPDATE_ENDPOINT=http://127.0.0.1:<port>/latest.json`. Only debug builds read that variable. The endpoint serves a `latest.json` for a higher version, whose archive is signed with a key matching the build's public key (`--config` can swap that in).

To try the Windows update end to end on a Windows machine, `node scripts/update-e2e-windows.mjs` builds an old (0.1.7) and a new (0.1.8) installer with a throwaway key, signs the new one, and serves `latest.json` on `127.0.0.1:8787`; it prints the steps to follow (install the old one, check for updates in Settings › About, install). It never touches the real update key or tracked files.

## Tests

```sh
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
npx tsc --noEmit -p . && npm run build
```

Tests make no network calls: git runs for real on scripted fixture repositories, GitHub is faked, and recorded GitHub responses are synthetic.

## Layout

| Path | What's there |
|---|---|
| `crates/reviewer-git` | All git work: fetching PRs into private refs, revisions, diffs, change blocks |
| `crates/reviewer-github` | The catalog of GitHub operations, the `gh` and token transports, a fake for tests |
| `crates/reviewer-core` | The app's service API: storage (SQLite), following, sync, review state, drafts, publishing |
| `crates/reviewer-structure` | The Guided view's engine: tree-sitter parsing and the reading flow |
| `src-tauri` | The Tauri shell: commands, Keychain access, window, updates |
| `src` | The React UI |

[`AGENTS.md`](AGENTS.md) has the conventions for working on the code.

## Safety

Every GitHub call goes through a fixed catalog of operations, listed in Settings with the permission each one needs; every write is recorded in an audit log, and a read-only mode refuses writes before anything is sent. The GitHub token, if you use one, lives only in the macOS Keychain. The one other request to GitHub is the update check: an anonymous download of `latest.json` from this repository's latest release.

## License

[MIT](LICENSE) © 2026 Szymon Fraszczak. Use it, change it and share it however you like; keep the copyright notice.

The app lists the open-source software it ships with, and each one's license, in Settings › About; after changing dependencies, regenerate that list with `npm run licenses` (needs `cargo` and an installed `node_modules`) and commit `src/generated/third-party-licenses.json`, which `scripts/release.sh` checks.
