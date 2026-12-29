# Changelog

## 0.1.10 — 2026-12-29

### Added
- **Reviewer for Windows** 10 (version 1803 or later) and 11, x64: the same app, with Ctrl for the Command key, your GitHub token in Windows Credential Manager, VS Code, Cursor and the Windows terminals, coding agents over MCP, and updates from the app. The installer needs no administrator rights. It isn't code-signed yet, so SmartScreen may ask: choose "More info", then "Run anyway".
- **Settings › Appearance**: light, dark, or as your system has it.

## 0.1.9 — 2026-12-18

### Added
- **Coding agents can mark changes viewed**: ask the agent connected over MCP to mark what you don't need to read (a rename repeated across hundreds of files, all the tests), and it marks those changes viewed in Reviewer with its reason. They stay recognisably the agent's: "Agent · GenesisError → DomainError" on their hunks, a line in the progress details, and a toolbar list of each batch with its files, to open a few and check, or to unmark the whole batch. Tests are the ones Guided puts last, your repository's own test globs included. An agent can only unmark what an agent marked.
- The update dialog shows what's new in every version since yours, not only the newest (from the next update on).

## 0.1.8 — 2026-12-18

### Added
- **Private notes**: "Save note" (⌥⌘↵) in the comment box keeps what you wrote for yourself instead of as a draft. A note sits in the diff at its lines, takes replies, moves along when you move to new commits, and never goes to GitHub. Turn a note into a draft, or a draft into a note, in place. Notes go when you unfollow the PR.
- Coding agents connected over MCP can read your notes, answer them and leave their own, marked "Agent": ask yours to explain a PR and it can do it right at the code. Only you can change what you wrote.
- **Tests last**: an option in Guided's view options that puts every test in one section at the end, instead of next to the code it tests.

### Fixed
- A reopened change no longer shows lines as removed that are still right there. When the base takes over a part of a change you viewed (the PR below in the stack gets the same import or function), only what really changed since you viewed it shows, and a change with nothing else new stays viewed.

## 0.1.7 — 2026-12-16

### Changed
- Reviewer lives at [github.com/dev-elph/reviewer](https://github.com/dev-elph/reviewer) and [reviewer.elph.dev](https://reviewer.elph.dev) now, and its identifier on your Mac is `dev.elph.reviewer`. Your reviews, drafts and settings move along on the first start. If you use a GitHub token, macOS may ask once to let Reviewer read it from the Keychain, and if your clones are in Desktop, Documents or Downloads, to let it into that folder again.

## 0.1.6 — 2026-12-13

### Added
- **Add to pending review** (⌘⇧↵ in the review dialog) sends your comments and queued replies to GitHub as your pending review, without submitting it: only you see them there, next to the ones a tool working as you adds. Your pending review shows in the PR's threads, its comments can be edited and deleted, and it moves to the revision you're on.
- **Coding agents over MCP**: turn it on in Settings › MCP and Claude Code, Codex or another agent sees the PR you have open (the lines you focused, the pinned commits) and can leave drafts, replies and reactions in your review. Nothing it does reaches GitHub; you read and publish. One line connects it, ready to copy in Settings.

### Changed
- One title bar runs across the window: the traffic lights, the sidebar toggle, then the view's header. Home and Repositories are rows at the top of the sidebar, and the folded sidebar is a narrow rail of icons.
- The sidebar groups followed PRs under their repository, each group folding away from its name. A tall stack stays in one column instead of stepping right with every PR, and hovering a PR lights up its repository too.
- Guided reads in a steadier order: a file's imports and constants come before its other changes instead of after them, a composition (a page putting components together, say) comes after the adoption groups it uses, and the files of an adoption group or of the file-level changes follow what they depend on instead of the alphabet.
- Discussions read more clearly: each card has a header with who and when, approvals and change requests are tinted, and collapsible sections (CodeRabbit's) open as panels. CodeRabbit's severity badges and icons are drawn by Reviewer, so they work offline.

## 0.1.5 — 2026-12-02

### Changed
- A PR's Commits tab lists the newer commits your review doesn't have yet, marked "Pushed, not in your review yet": those of a newer revision (once a sync has found one, the one "Move" takes you to) and those you've pushed from your local branch. They become the revision's own when you move the review. Before, a commit you pushed disappeared from the list until then, and a newer revision's commits didn't show at all. "Not pushed" marks the commits no remote has, and a line says when a force-push replaced commits.

## 0.1.4 — 2026-12-02

### Added
- Click a commit in a PR's Commits tab to see only its changes, in the Tree view. ⌘F, `f` (full file), `h` (one hunk at a time) and ⌘O (the code as that commit left it) work there; ⌘← / ⌘→ (or `[` / `]`) step to the previous / next commit, and Esc goes back to the list where you left it.
- The commits you've made on your local copy of the PR's branch and haven't pushed yet show at the end of the Commits list, marked "Not pushed", and open like the others. If you've rewritten the branch locally (an amend, a rebase), the list says so.
- The back swipe (two fingers to the right) moves the view with your fingers, as in Safari: the view it goes back to shows underneath. Let go past a third of the width, or with a flick, to go back; short of that the view springs back. One swipe goes back once, however hard.

## 0.1.3 — 2026-12-01

### Added
- Reviewer updates itself. It checks GitHub for a newer release when it opens and every few hours. When there is one, the sidebar shows it, and a click opens its notes and "Install and Restart". The update is checked against Reviewer's own signing key before it replaces the app, and the restart waits for a sync or publish that's running. Settings › About checks on demand, or stops the automatic checks. This version still needs installing by hand; the ones after it come this way.

### Fixed
- On Home, ⌘R refreshes the PR list of every repository, as the Refresh button does. Before, only the first repository's list refreshed.

## 0.1.2 — 2026-12-01

### Added
- Settings › About: Reviewer's version and MIT license, and every piece of open-source software inside the app (Rust crates, npm packages, SQLite and the Rust standard library) with its full license text, searchable. The list is generated from the dependency tree, and a release stops if it's out of date.

## 0.1.1 — 2026-12-01

### Fixed
- Reviewer works with git 2.36 and later, including the git that comes with Xcode's Command Line Tools on macOS 14 and 15 (2.39). Before, every PR failed with `unknown option: --attr-source`, because the diff used an option that git only has from 2.42. Older gits now read `.gitattributes` from your clone's checkout instead of the PR's commit.

### Added
- Settings › System shows the version of git Reviewer uses, and a git older than 2.36 gets a warning saying what to install instead of failing later.

## 0.1.0 — 2026-11-30

The first release, signed with a Developer ID and notarized by Apple.

- **Guided view:** a reading order built from the code (new concepts, threads from each entry point, adoption, removals and tests) for Python, TypeScript, JavaScript, Go, Java, Kotlin, C# and PHP.
- **Viewed state per hunk** that survives rebases: a reworked hunk reopens and shows what changed since you viewed it; hold ⌥ for the diff against the base.
- **⌘O** finds any symbol, text or file in the repository and shows it without losing your place.
- **Offline drafts, replies and reactions** that wait in an outbox until you publish them as one review; `@` suggests people to mention, and links to other PRs open in Reviewer.
- **The keyboard for every step**: `j`/`k` between hunks, `v` to view and move on, ⌘F across the PR, ↑↓ and ↵ in the PR lists, ⌘↑/⌘↓ through a stack.
- **A fixed list of GitHub operations**, an audit log of every write, and a read-only mode; your GitHub login through the GitHub CLI or a fine-grained token kept in the Keychain.
