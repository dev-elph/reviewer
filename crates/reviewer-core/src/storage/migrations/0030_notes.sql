-- Notes (spec: user stories 256-262; Implementation Decisions › Notes): private remarks on a
-- followed PR's code, by the user or by a coding agent over MCP. They never leave this machine:
-- they are kept apart from `drafts` and `outbox_items`, so nothing that publishes ever reads them.
--
-- Notes belong to the followed PR: unfollowing it (or removing its repository) deletes them. They
-- are no unfinished work, so they don't keep a merged or closed PR followed, as drafts do.
CREATE TABLE notes (
    id             INTEGER PRIMARY KEY,
    followed_pr_id INTEGER NOT NULL REFERENCES followed_pull_requests (id) ON DELETE CASCADE,
    -- The revision (`pull_request_revisions.number`) the anchor is on. Moving the review takes the
    -- note along; one whose lines can't be found there keeps the revision and anchor it had.
    revision       INTEGER NOT NULL,
    -- JSON `reviewer_anchor::Anchor`, as in `drafts.anchor`.
    anchor         TEXT NOT NULL,
    -- 1 once a move put it at the likeliest place rather than on the very same lines.
    approximate    INTEGER NOT NULL DEFAULT 0,
    created_at     TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
);

CREATE INDEX notes_by_pull_request ON notes (followed_pr_id);

-- What a note says: the first entry, then the replies to it. A note always has one or more.
CREATE TABLE note_entries (
    id         INTEGER PRIMARY KEY,
    note_id    INTEGER NOT NULL REFERENCES notes (id) ON DELETE CASCADE,
    author     TEXT NOT NULL CHECK (author IN ('you', 'agent')),
    -- Markdown.
    body       TEXT NOT NULL,
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
);

CREATE INDEX note_entries_by_note ON note_entries (note_id);
