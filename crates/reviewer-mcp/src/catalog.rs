//! The tools an agent can call: their names, descriptions and argument schemas, in one place.
//! The bridge lists them (`tools/list`) without the app; the core's dispatcher matches calls to
//! them by [`Tool::from_name`]. Only reads, and writes that stay in Reviewer (drafts, private notes,
//! queued replies and reactions, viewed changes): nothing here reaches GitHub (story 247).

use serde_json::{Value, json};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Tool {
    ListPullRequests,
    GetPullRequest,
    GetCurrentView,
    ListThreads,
    ListConversation,
    ListDrafts,
    ListOutbox,
    CreateDraft,
    UpdateDraft,
    DeleteDraft,
    QueueReply,
    UpdateQueuedReply,
    QueueReaction,
    DeleteQueuedItem,
    ListNotes,
    CreateNote,
    ReplyToNote,
    UpdateNote,
    DeleteNote,
    ListChangeBlocks,
    SetViewed,
}

/// GitHub's reactions, as tools name them.
pub const REACTIONS: [&str; 8] = [
    "THUMBS_UP",
    "THUMBS_DOWN",
    "LAUGH",
    "HOORAY",
    "CONFUSED",
    "HEART",
    "ROCKET",
    "EYES",
];

impl Tool {
    pub const ALL: [Tool; 21] = [
        Tool::ListPullRequests,
        Tool::GetPullRequest,
        Tool::GetCurrentView,
        Tool::ListThreads,
        Tool::ListConversation,
        Tool::ListDrafts,
        Tool::ListOutbox,
        Tool::CreateDraft,
        Tool::UpdateDraft,
        Tool::DeleteDraft,
        Tool::QueueReply,
        Tool::UpdateQueuedReply,
        Tool::QueueReaction,
        Tool::DeleteQueuedItem,
        Tool::ListNotes,
        Tool::CreateNote,
        Tool::ReplyToNote,
        Tool::UpdateNote,
        Tool::DeleteNote,
        Tool::ListChangeBlocks,
        Tool::SetViewed,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Tool::ListPullRequests => "list_pull_requests",
            Tool::GetPullRequest => "get_pull_request",
            Tool::GetCurrentView => "get_current_view",
            Tool::ListThreads => "list_threads",
            Tool::ListConversation => "list_conversation",
            Tool::ListDrafts => "list_drafts",
            Tool::ListOutbox => "list_outbox",
            Tool::CreateDraft => "create_draft",
            Tool::UpdateDraft => "update_draft",
            Tool::DeleteDraft => "delete_draft",
            Tool::QueueReply => "queue_reply",
            Tool::UpdateQueuedReply => "update_queued_reply",
            Tool::QueueReaction => "queue_reaction",
            Tool::DeleteQueuedItem => "delete_queued_item",
            Tool::ListNotes => "list_notes",
            Tool::CreateNote => "create_note",
            Tool::ReplyToNote => "reply_to_note",
            Tool::UpdateNote => "update_note",
            Tool::DeleteNote => "delete_note",
            Tool::ListChangeBlocks => "list_change_blocks",
            Tool::SetViewed => "set_viewed",
        }
    }

    pub fn from_name(name: &str) -> Option<Tool> {
        Tool::ALL.into_iter().find(|tool| tool.name() == name)
    }

    /// Changes something in Reviewer (never on GitHub).
    pub fn writes(self) -> bool {
        matches!(
            self,
            Tool::CreateDraft
                | Tool::UpdateDraft
                | Tool::DeleteDraft
                | Tool::QueueReply
                | Tool::UpdateQueuedReply
                | Tool::QueueReaction
                | Tool::DeleteQueuedItem
                | Tool::CreateNote
                | Tool::ReplyToNote
                | Tool::UpdateNote
                | Tool::DeleteNote
                | Tool::SetViewed
        )
    }

    fn title(self) -> &'static str {
        match self {
            Tool::ListPullRequests => "List followed pull requests",
            Tool::GetPullRequest => "Get a pull request's review",
            Tool::GetCurrentView => "What the user is looking at",
            Tool::ListThreads => "List review threads",
            Tool::ListConversation => "List the conversation",
            Tool::ListDrafts => "List draft comments",
            Tool::ListOutbox => "List the outbox",
            Tool::CreateDraft => "Add a draft comment",
            Tool::UpdateDraft => "Edit a draft comment",
            Tool::DeleteDraft => "Delete a draft comment",
            Tool::QueueReply => "Add a draft reply",
            Tool::UpdateQueuedReply => "Edit a draft reply",
            Tool::QueueReaction => "Queue a reaction",
            Tool::DeleteQueuedItem => "Remove a queued reply or reaction",
            Tool::ListNotes => "List private notes",
            Tool::CreateNote => "Add a private note",
            Tool::ReplyToNote => "Reply in a private note",
            Tool::UpdateNote => "Edit your text in a private note",
            Tool::DeleteNote => "Delete your text from a private note",
            Tool::ListChangeBlocks => "List the changes and what's viewed",
            Tool::SetViewed => "Mark changes viewed",
        }
    }

    fn description(self) -> &'static str {
        match self {
            Tool::ListPullRequests => {
                "The pull requests the user follows in Reviewer: repository (owner/name), the \
                 repository's local folder, number, title, state, branches, the head of the \
                 revision under review, and how many drafts and queued items wait. Start here to \
                 find a PR, then read its code from that folder."
            }
            Tool::GetPullRequest => {
                "Where the user's review of a PR stands: the pinned revision they review (head, \
                 base and merge-base commits, and the refs Reviewer keeps for it in the repository, \
                 readable from every worktree), whether a newer revision exists, and the local \
                 folder. Diff the code yourself, e.g. `git diff <merge_base> <head>`. Draft line \
                 numbers refer to this revision: the new side is the file at head, the old side the \
                 file at merge_base."
            }
            Tool::GetCurrentView => {
                "What the user has open in Reviewer now: the PR, its tab, and the file and lines \
                 they last focused. Use it when they say \"this\". Empty when no PR is open."
            }
            Tool::ListThreads => {
                "A PR's review threads from GitHub: each with its id (for replies), where it is on \
                 the pinned revision (or that it's outdated), whether it's resolved, and its \
                 comments with ids (for reactions), authors, text and reactions. Comments of the \
                 user's pending review are marked pending: only they see them, and they can't be \
                 reacted to."
            }
            Tool::ListConversation => {
                "A PR's description, top-level comments and review summaries, with ids (for \
                 reactions), authors, text and reactions."
            }
            Tool::ListDrafts => {
                "The user's draft comments on a PR (kept only in Reviewer until they publish): id, \
                 file, side and lines on the pinned revision, and text. Drafts waiting for triage \
                 (from an earlier revision) are marked."
            }
            Tool::ListOutbox => {
                "What waits in a PR's outbox for the user's next publish: draft replies (with their \
                 thread), reactions, resolve actions and top-level comments, each with an id."
            }
            Tool::CreateDraft => {
                "Adds a draft comment on lines, or on a whole file, of the pinned revision. It's an \
                 ordinary draft: the user reviews, edits and publishes it. Give side and lines as \
                 on the pinned revision (RIGHT: the file at head; LEFT: at merge_base); leave them \
                 out for a comment on the whole file. Lines outside the diff become a file comment \
                 that quotes them. Suggestions use GitHub's ```suggestion blocks."
            }
            Tool::UpdateDraft => "Replaces the text of a draft comment (any draft, by its id).",
            Tool::DeleteDraft => "Deletes a draft comment (any draft, by its id).",
            Tool::QueueReply => {
                "Adds a draft reply to an existing review thread. It waits in the outbox and goes \
                 out with the user's next publish (or into their pending review); nothing is sent \
                 now."
            }
            Tool::UpdateQueuedReply => {
                "Replaces the text of a draft reply in the outbox, by its id."
            }
            Tool::QueueReaction => {
                "Queues a reaction to an existing comment, review or PR description (by its id, \
                 from list_threads or list_conversation), or takes the user's own back \
                 (remove: true). It goes out with the user's next publish."
            }
            Tool::DeleteQueuedItem => {
                "Removes a draft reply or a queued reaction from the outbox, by its id."
            }
            Tool::ListNotes => {
                "The private notes on a PR, which only the user sees and which are never published: \
                 each with its id (for replies), file, side and lines, and its entries (the first \
                 text, then the replies) with ids, authors (user or agent) and text. A note marked \
                 not_placed is on an earlier revision: its lines weren't found on the pinned one."
            }
            Tool::CreateNote => {
                "Adds a private note on lines, or on a whole file, of the pinned revision, shown in \
                 the diff right there. Only the user sees it, marked as an agent's; it's never \
                 published. Use it to explain code to the user (what it does, how the flow goes, \
                 what to check); use create_draft for what the PR's author should read. Side and \
                 lines as in create_draft."
            }
            Tool::ReplyToNote => {
                "Adds a reply under a private note (the user's or an agent's), by the note's id. \
                 Only the user sees it."
            }
            Tool::UpdateNote => {
                "Replaces the text of an entry an agent wrote in a private note, by the entry's id. \
                 The user's own entries can't be changed: reply to them."
            }
            Tool::DeleteNote => {
                "Deletes an entry an agent wrote in a private note, by the entry's id; the note goes \
                 with its last entry. The user's own entries can't be deleted."
            }
            Tool::ListChangeBlocks => {
                "A PR's change blocks on the pinned revision: each run of removed and added lines \
                 (a diff without context lines), the unit Reviewer keeps \"Viewed\" for; a hunk the \
                 user sees is viewed once all its blocks are. Each block has an id (for \
                 set_viewed), its file, its hunk (1 is the file's first), its lines (old side at \
                 merge_base, new side at head), whether it is viewed and by whom (the user, or an \
                 agent with its reason), and its text: the removed lines (-), then the added ones \
                 (+). Blocks over 40 lines and whole-file changes (binary, renamed only, generated) \
                 come without text (truncated): read them from the repository. Blocks of test \
                 files are marked test: true, as Reviewer recognises tests (common conventions \
                 plus the repository's own globs, as in its Guided view). Filter by path (a file, \
                 or a folder such as src/errors/), by tests and by viewed. Long lists come in \
                 pages: pass next_cursor back as cursor."
            }
            Tool::SetViewed => {
                "Marks change blocks viewed for the user (or not viewed): by their ids from \
                 list_change_blocks, or every block of the files that tests and/or path choose \
                 (tests: true is every test file, as Reviewer recognises tests; \"mark the tests \
                 viewed\" is one call). Only when the user asks, for changes they described (a \
                 rename repeated across files, the tests): a viewed block reads as plain resulting \
                 code, so they won't read it. Give a short reason they'll recognise \
                 (\"GenesisError → DomainError\", \"Tests\"): Reviewer shows it on those blocks, \
                 marked as an agent's, and the user can unmark the batch by it. Blocks already \
                 viewed stay as they are. viewed: false unmarks only what an agent marked; the \
                 user's own stay viewed. Ids the pinned revision doesn't have (the user moved to \
                 another) come back as not_found. Nothing reaches GitHub."
            }
        }
    }

    fn input_schema(self) -> Value {
        let pr = |extra: Value| -> Value {
            let mut properties = json!({
                "repository": {
                    "type": "string",
                    "description": "The repository as owner/name (list_pull_requests)."
                },
                "number": { "type": "integer", "minimum": 1, "description": "The PR's number." }
            });
            let mut required = vec![json!("repository"), json!("number")];
            if let (Value::Object(properties), Value::Object(extra)) = (&mut properties, extra) {
                for (key, value) in extra {
                    if value.get("optional").is_none() {
                        required.push(json!(key));
                    }
                    let mut value = value;
                    if let Value::Object(value) = &mut value {
                        value.remove("optional");
                    }
                    properties.insert(key, value);
                }
            }
            json!({ "type": "object", "properties": properties, "required": required, "additionalProperties": false })
        };
        let body = json!({ "type": "string", "description": "GitHub-flavoured markdown." });
        match self {
            Tool::ListPullRequests | Tool::GetCurrentView => {
                json!({ "type": "object", "properties": {}, "additionalProperties": false })
            }
            Tool::GetPullRequest
            | Tool::ListThreads
            | Tool::ListConversation
            | Tool::ListDrafts
            | Tool::ListOutbox
            | Tool::ListNotes => pr(json!({})),
            Tool::CreateDraft | Tool::CreateNote => pr(json!({
                "path": { "type": "string", "description": "The file's path at the pinned head (at the merge base for a deleted file)." },
                "side": {
                    "type": "string",
                    "enum": ["RIGHT", "LEFT"],
                    "description": "RIGHT: lines of the file at head; LEFT: removed lines, as at merge_base. Leave out (with the lines) for a comment on the whole file.",
                    "optional": true
                },
                "start_line": { "type": "integer", "minimum": 1, "description": "First line (leave out for one line).", "optional": true },
                "end_line": { "type": "integer", "minimum": 1, "description": "Last line, or the only one.", "optional": true },
                "body": body.clone()
            })),
            Tool::UpdateDraft => json!({
                "type": "object",
                "properties": { "draft_id": { "type": "integer" }, "body": body },
                "required": ["draft_id", "body"],
                "additionalProperties": false
            }),
            Tool::DeleteDraft => json!({
                "type": "object",
                "properties": { "draft_id": { "type": "integer" } },
                "required": ["draft_id"],
                "additionalProperties": false
            }),
            Tool::QueueReply => pr(json!({
                "thread_id": { "type": "string", "description": "The thread's id (list_threads)." },
                "body": body
            })),
            Tool::UpdateQueuedReply => json!({
                "type": "object",
                "properties": { "item_id": { "type": "integer" }, "body": body },
                "required": ["item_id", "body"],
                "additionalProperties": false
            }),
            Tool::QueueReaction => pr(json!({
                "subject_id": { "type": "string", "description": "The comment's, review's or description's id." },
                "content": { "type": "string", "enum": REACTIONS },
                "remove": { "type": "boolean", "description": "Take the user's own reaction back instead.", "optional": true }
            })),
            Tool::DeleteQueuedItem => json!({
                "type": "object",
                "properties": { "item_id": { "type": "integer" } },
                "required": ["item_id"],
                "additionalProperties": false
            }),
            Tool::ReplyToNote => json!({
                "type": "object",
                "properties": {
                    "note_id": { "type": "integer", "description": "The note's id (list_notes)." },
                    "body": body
                },
                "required": ["note_id", "body"],
                "additionalProperties": false
            }),
            Tool::UpdateNote => json!({
                "type": "object",
                "properties": {
                    "entry_id": { "type": "integer", "description": "The entry's id (list_notes)." },
                    "body": body
                },
                "required": ["entry_id", "body"],
                "additionalProperties": false
            }),
            Tool::DeleteNote => json!({
                "type": "object",
                "properties": {
                    "entry_id": { "type": "integer", "description": "The entry's id (list_notes)." }
                },
                "required": ["entry_id"],
                "additionalProperties": false
            }),
            Tool::ListChangeBlocks => pr(json!({
                "path": { "type": "string", "description": "Only files whose path starts with this: a file, or a folder such as src/errors/.", "optional": true },
                "tests": { "type": "boolean", "description": "Only test files (true) or only the others (false).", "optional": true },
                "viewed": { "type": "boolean", "description": "Only viewed blocks (true) or only blocks not viewed yet (false).", "optional": true },
                "cursor": { "type": "string", "description": "next_cursor from the previous page.", "optional": true },
                "limit": { "type": "integer", "minimum": 1, "maximum": 500, "description": "Most blocks in a page (200 if left out); a page also ends before its text gets long.", "optional": true }
            })),
            Tool::SetViewed => pr(json!({
                "blocks": {
                    "type": "array",
                    "items": { "type": "string" },
                    "minItems": 1,
                    "description": "Block ids from list_change_blocks. Or leave out and choose files with tests and/or path.",
                    "optional": true
                },
                "tests": { "type": "boolean", "description": "Instead of ids: every block of test files (true) or of the other files (false).", "optional": true },
                "path": { "type": "string", "description": "Instead of ids: every block of files whose path starts with this (with tests, both apply).", "optional": true },
                "viewed": { "type": "boolean", "description": "true marks them viewed, false unmarks what an agent marked." },
                "reason": { "type": "string", "description": "Why the user needn't read them, in a few words they'll recognise. Required to mark viewed.", "optional": true }
            })),
        }
    }

    /// The tool as `tools/list` gives it.
    pub fn definition(self) -> Value {
        let writes = self.writes();
        json!({
            "name": self.name(),
            "title": self.title(),
            "description": self.description(),
            "inputSchema": self.input_schema(),
            "annotations": {
                "title": self.title(),
                "readOnlyHint": !writes,
                "destructiveHint": matches!(self, Tool::DeleteDraft | Tool::DeleteQueuedItem | Tool::DeleteNote),
                "idempotentHint": !writes || matches!(self, Tool::UpdateDraft | Tool::UpdateQueuedReply | Tool::DeleteDraft | Tool::DeleteQueuedItem | Tool::UpdateNote | Tool::DeleteNote | Tool::SetViewed),
                "openWorldHint": false
            }
        })
    }
}

/// `tools/list`'s result.
pub fn tools_list() -> Value {
    json!({ "tools": Tool::ALL.iter().map(|tool| tool.definition()).collect::<Vec<_>>() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_tool_has_a_unique_valid_name_and_an_object_schema() {
        let mut names = std::collections::HashSet::new();
        for tool in Tool::ALL {
            let name = tool.name();
            assert!(names.insert(name), "{name} twice");
            assert!(
                name.len() <= 64 && name.chars().all(|c| c.is_ascii_lowercase() || c == '_'),
                "{name}"
            );
            assert_eq!(Tool::from_name(name), Some(tool));
            let definition = tool.definition();
            assert_eq!(definition["inputSchema"]["type"], "object");
            assert!(!definition["description"].as_str().unwrap().is_empty());
            // No helper keys leak into the schema.
            assert!(!definition.to_string().contains("\"optional\""), "{name}");
        }
        assert_eq!(Tool::from_name("publish_review"), None);
    }

    #[test]
    fn pr_tools_require_the_repository_and_number_and_optional_arguments_stay_optional() {
        let schema = Tool::CreateDraft.definition()["inputSchema"].clone();
        let required: Vec<&str> = schema["required"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap())
            .collect();
        assert_eq!(required, ["repository", "number", "path", "body"]);
        assert!(schema["properties"]["side"].is_object());
        assert_eq!(
            Tool::ListThreads.definition()["annotations"]["readOnlyHint"],
            true
        );
        assert_eq!(
            Tool::DeleteDraft.definition()["annotations"]["destructiveHint"],
            true
        );
        assert_eq!(
            Tool::CreateNote.input_schema(),
            Tool::CreateDraft.input_schema()
        );
    }
}
