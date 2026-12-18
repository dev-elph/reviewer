//! The tools' behaviour: arguments in, JSON out, on the core service API. The shapes here are
//! the agents' contract (snake_case, repositories named `owner/name`, ids to act on), kept apart
//! from the UI's types so either can change on its own.

use reviewer_git::refs;
use reviewer_mcp::{Tool, ToolResult};
use serde_json::{Map, Value, json};

use crate::Core;
use crate::drafts::{DiffSide, Draft, DraftId, DraftTarget, NewDraft};
use crate::error::{CoreError, ErrorMessage};
use crate::follow::{FollowedPr, PrState, RevisionInfo};
use crate::notes::{NewNote, Note, NoteAuthor, NoteEntryId, NoteId};
use crate::outbox::{NewOutboxItem, OutboxEdit, OutboxItem, OutboxItemId, OutboxKind};
use crate::reactions::Reaction;
use crate::registry::Repository;
use crate::threads::{Thread, ThreadComment, ThreadFit, ThreadPosition};
use crate::{ConversationItem, ReactionContent};

/// Why a call failed, for the agent.
pub(super) type Outcome = std::result::Result<Value, String>;

pub(super) fn core_error(error: CoreError) -> String {
    ErrorMessage::from(error).message
}

impl Core {
    pub(super) fn run_tool(&self, tool: Tool, arguments: &Value) -> ToolResult {
        let args = Args(arguments);
        let outcome = match tool {
            Tool::ListPullRequests => self.tool_list_pull_requests(),
            Tool::GetPullRequest => self.tool_get_pull_request(&args),
            Tool::GetCurrentView => self.tool_current_view(),
            Tool::ListThreads => self.tool_list_threads(&args),
            Tool::ListConversation => self.tool_list_conversation(&args),
            Tool::ListDrafts => self.tool_list_drafts(&args),
            Tool::ListOutbox => self.tool_list_outbox(&args),
            Tool::CreateDraft => self.tool_create_draft(&args),
            Tool::UpdateDraft => self.tool_update_draft(&args),
            Tool::DeleteDraft => self.tool_delete_draft(&args),
            Tool::QueueReply => self.tool_queue_reply(&args),
            Tool::UpdateQueuedReply => self.tool_update_queued_reply(&args),
            Tool::QueueReaction => self.tool_queue_reaction(&args),
            Tool::DeleteQueuedItem => self.tool_delete_queued_item(&args),
            Tool::ListNotes => self.tool_list_notes(&args),
            Tool::CreateNote => self.tool_create_note(&args),
            Tool::ReplyToNote => self.tool_reply_to_note(&args),
            Tool::UpdateNote => self.tool_update_note(&args),
            Tool::DeleteNote => self.tool_delete_note(&args),
            Tool::ListChangeBlocks => self.tool_list_change_blocks(&args),
            Tool::SetViewed => self.tool_set_viewed(&args),
        };
        match outcome {
            Ok(value) => ToolResult::json(&value),
            Err(message) => ToolResult::error(message),
        }
    }

    /// The followed PR the arguments name (`repository`, `number`).
    pub(super) fn named_pr(
        &self,
        args: &Args,
    ) -> std::result::Result<(Repository, FollowedPr), String> {
        let name = args.string("repository")?;
        let number = args.number("number")?;
        let repository = self
            .list_repositories()
            .map_err(core_error)?
            .into_iter()
            .find(|repository| repository.full_name.eq_ignore_ascii_case(name))
            .ok_or_else(|| {
                format!(
                    "Reviewer has no repository {name}. list_pull_requests shows the PRs the user follows."
                )
            })?;
        let followed = self
            .followed_pull_request(repository.id, number)
            .map_err(|error| match error {
                CoreError::NotFollowed { .. } => format!(
                    "The user doesn't follow {}#{number} in Reviewer. list_pull_requests shows the PRs they follow.",
                    repository.full_name
                ),
                other => core_error(other),
            })?;
        Ok((repository, followed))
    }

    fn tool_list_pull_requests(&self) -> Outcome {
        let repositories = self.list_repositories().map_err(core_error)?;
        let outbox = self.list_outbox().map_err(core_error)?;
        let mut list = Vec::new();
        for followed in self.list_followed_pull_requests().map_err(core_error)? {
            let Some(repository) = repositories.iter().find(|r| r.id == followed.repository_id)
            else {
                continue;
            };
            let queued = outbox
                .iter()
                .find(|group| {
                    group.repository_id == followed.repository_id && group.number == followed.number
                })
                .map_or(0, |group| group.items.len());
            list.push(json!({
                "repository": repository.full_name,
                "number": followed.number,
                "title": followed.title,
                "url": followed.url,
                "state": state(followed.state),
                "is_draft": followed.is_draft,
                "author": followed.author.as_ref().map(|author| &author.login),
                "head_branch": followed.head_ref_name,
                "base_branch": followed.base_ref_name,
                "local_folders": folders(repository),
                "pinned_head": followed.pinned_revision.head_oid,
                "new_revision_available": followed.has_new_revision,
                "drafts": followed.drafts,
                "notes": followed.notes,
                "outbox_items": queued,
            }));
        }
        Ok(json!({ "pull_requests": list }))
    }

    fn tool_get_pull_request(&self, args: &Args) -> Outcome {
        let (repository, followed) = self.named_pr(args)?;
        let number = followed.number;
        let pinned = &followed.pinned_revision;
        let mut pr = json!({
            "repository": repository.full_name,
            "number": number,
            "title": followed.title,
            "url": followed.url,
            "state": state(followed.state),
            "is_draft": followed.is_draft,
            "author": followed.author.as_ref().map(|author| &author.login),
            "description": followed.body,
            "head_branch": followed.head_ref_name,
            "base_branch": followed.base_ref_name,
            "head_repository": followed.head_repository,
            "local_folders": folders(&repository),
            "pinned_revision": revision(number, pinned),
            "new_revision_available": followed.has_new_revision,
            "refs": {
                "head": refs::head(number),
                "base": refs::base(number),
                "note": "Reviewer's refs in the repository (every worktree reads them): `head` and `base` as last fetched; the pinned revision's head is pinned_revision.ref. Never check them out in the user's worktree.",
            },
            "how_to_read": format!(
                "git diff {merge_base} {head}   # the changes under review (GitHub's three-dot diff); \
                 git show {head}:<path> for a file at the pinned head",
                merge_base = pinned.merge_base_oid,
                head = pinned.head_oid,
            ),
            "drafts": followed.drafts,
            "drafts_needing_triage": followed.drafts_needing_triage,
            "notes": followed.notes,
        });
        if followed.has_new_revision {
            pr["latest_revision"] = revision(number, &followed.latest);
        }
        if let Some(deleted) = &followed.refs_deleted_at {
            pr["refs_deleted_at"] = json!(deleted);
        }
        Ok(pr)
    }

    fn tool_current_view(&self) -> Outcome {
        let Some(view) = self.current_view() else {
            return Ok(json!({ "open": false, "note": "No PR is open in Reviewer." }));
        };
        let followed = self
            .followed_pull_request(view.repository_id, view.number)
            .map_err(core_error)?;
        let repository = self.repository(view.repository_id).map_err(core_error)?;
        let mut current = json!({
            "open": true,
            "repository": repository.full_name,
            "number": view.number,
            "title": followed.title,
            "tab": view.tab,
            "pinned_head": followed.pinned_revision.head_oid,
        });
        if let Some(path) = &view.path {
            current["path"] = json!(path);
        }
        if let (Some(side), Some(start), Some(end)) = (view.side, view.start_line, view.end_line) {
            current["side"] = json!(side);
            current["start_line"] = json!(start);
            current["end_line"] = json!(end);
        }
        Ok(current)
    }

    fn tool_list_threads(&self, args: &Args) -> Outcome {
        let (repository, followed) = self.named_pr(args)?;
        let threads = self
            .pull_request_threads(repository.id, followed.number)
            .map_err(core_error)?;
        let list: Vec<Value> = threads
            .placed
            .iter()
            .chain(&threads.outdated)
            .map(thread)
            .collect();
        Ok(json!({
            "pinned_head": threads.head_oid,
            "threads": list,
            "fetched_at": threads.fetched_at,
        }))
    }

    fn tool_list_conversation(&self, args: &Args) -> Outcome {
        let (repository, followed) = self.named_pr(args)?;
        let conversation = self
            .conversation(repository.id, followed.number)
            .map_err(core_error)?;
        let items: Vec<Value> = conversation.items.iter().map(conversation_item).collect();
        Ok(json!({ "items": items, "fetched_at": conversation.fetched_at }))
    }

    fn tool_list_drafts(&self, args: &Args) -> Outcome {
        let (repository, followed) = self.named_pr(args)?;
        let drafts = self
            .pull_request_drafts(repository.id, followed.number)
            .map_err(core_error)?;
        let list: Vec<Value> = drafts.iter().map(draft).collect();
        Ok(json!({
            "pinned_head": followed.pinned_revision.head_oid,
            "drafts": list,
        }))
    }

    fn tool_list_outbox(&self, args: &Args) -> Outcome {
        let (repository, followed) = self.named_pr(args)?;
        let items = self
            .pull_request_outbox(repository.id, followed.number)
            .map_err(core_error)?;
        let list: Vec<Value> = items.iter().map(outbox_item).collect();
        Ok(json!({ "items": list }))
    }

    fn tool_create_draft(&self, args: &Args) -> Outcome {
        let (repository, followed) = self.named_pr(args)?;
        let path = args.string("path")?.to_owned();
        let body = args.string("body")?.to_owned();
        let target = args.target()?;
        let created = self
            .create_draft(
                repository.id,
                followed.number,
                &NewDraft { path, target, body },
            )
            .map_err(core_error)?;
        let mut answer = json!({ "draft": draft(&created) });
        if created.outside_diff {
            answer["note"] = json!(
                "These lines are outside the diff: the draft will be posted as a comment on the whole file that quotes them."
            );
        }
        Ok(answer)
    }

    fn tool_update_draft(&self, args: &Args) -> Outcome {
        let id = DraftId(args.id("draft_id")?);
        let body = args.string("body")?;
        let updated = self.update_draft(id, body).map_err(core_error)?;
        Ok(json!({ "draft": draft(&updated) }))
    }

    fn tool_delete_draft(&self, args: &Args) -> Outcome {
        let id = DraftId(args.id("draft_id")?);
        // Deleting a missing draft does nothing in the core; tell the agent its id is wrong.
        self.draft(id).map_err(core_error)?;
        self.delete_draft(id).map_err(core_error)?;
        Ok(json!({ "deleted_draft_id": id.0 }))
    }

    fn tool_queue_reply(&self, args: &Args) -> Outcome {
        let (repository, followed) = self.named_pr(args)?;
        let thread_id = args.string("thread_id")?.to_owned();
        let body = args.string("body")?.to_owned();
        let item = self
            .queue_outbox_item(
                repository.id,
                followed.number,
                &NewOutboxItem::Reply {
                    thread_id,
                    body,
                    action: None,
                },
            )
            .map_err(core_error)?;
        Ok(json!({ "item": outbox_item(&item) }))
    }

    fn tool_update_queued_reply(&self, args: &Args) -> Outcome {
        let id = OutboxItemId(args.id("item_id")?);
        let body = args.string("body")?.to_owned();
        let current = self.outbox_item(id).map_err(core_error)?;
        if current.kind != OutboxKind::Reply {
            return Err(format!(
                "Outbox item {id} is {}, not a draft reply.",
                kind_phrase(current.kind)
            ));
        }
        let edit = OutboxEdit {
            body: Some(body),
            // Keeps a resolve action the user put after the reply.
            action: current.action,
        };
        let updated = self.update_outbox_item(id, &edit).map_err(core_error)?;
        Ok(json!({ "item": outbox_item(&updated) }))
    }

    fn tool_queue_reaction(&self, args: &Args) -> Outcome {
        let (repository, followed) = self.named_pr(args)?;
        let subject_id = args.string("subject_id")?;
        let content = reaction_content(args.string("content")?)?;
        let remove = args.optional_bool("remove")?.unwrap_or(false);
        let shown = self
            .queue_reaction(repository.id, followed.number, subject_id, content, !remove)
            .map_err(core_error)?;
        let queued = self
            .pull_request_outbox(repository.id, followed.number)
            .map_err(core_error)?
            .into_iter()
            .find(|item| {
                item.kind == OutboxKind::Reaction
                    && item.subject_id.as_deref() == Some(subject_id)
                    && item.reaction == Some(content)
            });
        let mut answer = json!({
            "reactions": shown.iter().map(reaction).collect::<Vec<_>>(),
            "item": queued.as_ref().map(outbox_item),
        });
        if queued.is_none() {
            answer["note"] = json!(
                "Nothing waits in the outbox: GitHub already shows it that way (as of the last sync), or this took back a queued reaction."
            );
        }
        Ok(answer)
    }

    fn tool_delete_queued_item(&self, args: &Args) -> Outcome {
        let id = OutboxItemId(args.id("item_id")?);
        let current = self.outbox_item(id).map_err(core_error)?;
        if !matches!(current.kind, OutboxKind::Reply | OutboxKind::Reaction) {
            return Err(format!(
                "Outbox item {id} is {}: only draft replies and reactions can be removed here.",
                kind_phrase(current.kind)
            ));
        }
        self.delete_outbox_item(id).map_err(core_error)?;
        Ok(json!({ "deleted_item_id": id.0 }))
    }

    fn tool_list_notes(&self, args: &Args) -> Outcome {
        let (repository, followed) = self.named_pr(args)?;
        let notes = self
            .pull_request_notes(repository.id, followed.number)
            .map_err(core_error)?;
        Ok(json!({
            "pinned_head": followed.pinned_revision.head_oid,
            "notes": notes.iter().map(note).collect::<Vec<_>>(),
        }))
    }

    fn tool_create_note(&self, args: &Args) -> Outcome {
        let (repository, followed) = self.named_pr(args)?;
        let new = NewNote {
            path: args.string("path")?.to_owned(),
            body: args.string("body")?.to_owned(),
            target: args.target()?,
        };
        let created = self
            .create_note(repository.id, followed.number, &new, NoteAuthor::Agent)
            .map_err(core_error)?;
        Ok(json!({ "note": note(&created) }))
    }

    fn tool_reply_to_note(&self, args: &Args) -> Outcome {
        let id = NoteId(args.id("note_id")?);
        let replied = self
            .reply_to_note(id, args.string("body")?, NoteAuthor::Agent)
            .map_err(core_error)?;
        Ok(json!({ "note": note(&replied) }))
    }

    fn tool_update_note(&self, args: &Args) -> Outcome {
        let id = NoteEntryId(args.id("entry_id")?);
        let updated = self
            .update_note_entry(id, args.string("body")?, NoteAuthor::Agent)
            .map_err(core_error)?;
        Ok(json!({ "note": note(&updated) }))
    }

    fn tool_delete_note(&self, args: &Args) -> Outcome {
        let id = NoteEntryId(args.id("entry_id")?);
        let (_, entry) = self.note_entry(id).map_err(core_error)?;
        if entry.author != NoteAuthor::Agent {
            return Err("The user wrote that: only they can delete it.".to_owned());
        }
        let left = self.delete_note_entry(id).map_err(core_error)?;
        Ok(json!({ "deleted_entry_id": id.0, "note": left.as_ref().map(note) }))
    }
}

fn state(state: PrState) -> &'static str {
    match state {
        PrState::Open => "open",
        PrState::Closed => "closed",
        PrState::Merged => "merged",
    }
}

fn folders(repository: &Repository) -> Vec<Value> {
    repository
        .folders
        .iter()
        .map(|folder| {
            json!({
                "path": folder.path,
                "branch": folder.branch,
                "is_main_clone": folder.is_main,
            })
        })
        .collect()
}

fn revision(number: u64, revision: &RevisionInfo) -> Value {
    json!({
        "head": revision.head_oid,
        "base": revision.base_oid,
        "merge_base": revision.merge_base_oid,
        "base_branch": revision.base_ref_name,
        "ref": refs::revision(number, revision.number),
        "fetched_at": revision.fetched_at,
    })
}

fn lines(start: Option<u32>, end: Option<u32>) -> (Option<u32>, Option<u32>) {
    (start.or(end), end.or(start))
}

fn thread(thread: &Thread) -> Value {
    let origin = &thread.origin;
    let (written_start, written_end) = lines(origin.start_line, origin.end_line);
    let mut value = json!({
        "id": thread.id,
        "resolved": thread.is_resolved,
        "pending": thread.pending,
        "can_reply": thread.viewer_can_reply,
        "written_on": {
            "path": origin.path,
            "side": origin.side,
            "start_line": written_start,
            "end_line": written_end,
            "commit": origin.commit,
        },
        "comments": thread.comments.iter().map(thread_comment).collect::<Vec<_>>(),
    });
    match &thread.position {
        ThreadPosition::Placed {
            path,
            side,
            start_line,
            end_line,
            fit,
        } => {
            let (start, end) = lines(*start_line, *end_line);
            value["on_pinned_revision"] = json!({
                "path": path,
                "side": side,
                "start_line": start,
                "end_line": end,
                "fit": match fit {
                    ThreadFit::Carried => "exact",
                    ThreadFit::Probable { .. } => "moved",
                },
            });
        }
        ThreadPosition::Outdated { reason } => {
            value["outdated"] = json!(reason);
        }
    }
    value
}

fn thread_comment(comment: &ThreadComment) -> Value {
    let mut value = json!({
        "id": comment.id,
        "author": comment.author,
        "is_bot": comment.is_bot,
        "body": comment.body,
        "created_at": comment.created_at,
        "url": comment.url,
        "reactions": comment.reactions.iter().map(reaction).collect::<Vec<_>>(),
    });
    flag(&mut value, "pending", comment.pending);
    flag(&mut value, "minimized", comment.is_minimized);
    value
}

fn conversation_item(item: &ConversationItem) -> Value {
    json!({
        "kind": item.kind,
        "id": item.id,
        "author": item.author,
        "is_bot": item.is_bot,
        "review_state": item.state,
        "body": item.body,
        "at": item.at,
        "url": item.url,
        "reactions": item.reactions.iter().map(reaction).collect::<Vec<_>>(),
    })
}

fn reaction(reaction: &Reaction) -> Value {
    let mut value = json!({
        "content": reaction.content,
        "count": reaction.count,
        "mine": reaction.viewer_reacted,
    });
    flag(&mut value, "queued", reaction.pending);
    value
}

fn draft(draft: &Draft) -> Value {
    let mut value = json!({
        "id": draft.id.0,
        "path": draft.path,
        "side": draft.side,
        "start_line": draft.start_line,
        "end_line": draft.end_line,
        "body": draft.body,
        "head": draft.head_oid,
    });
    flag(&mut value, "outside_diff", draft.outside_diff);
    flag(&mut value, "needs_triage", draft.needs_triage);
    flag(&mut value, "general_comment", draft.general);
    value
}

fn note(note: &Note) -> Value {
    let mut value = json!({
        "id": note.id.0,
        "path": note.path,
        "side": note.side,
        "start_line": note.start_line,
        "end_line": note.end_line,
        "head": note.head_oid,
        "entries": note.entries.iter().map(|entry| json!({
            "id": entry.id.0,
            "author": match entry.author {
                NoteAuthor::You => "user",
                NoteAuthor::Agent => "agent",
            },
            "body": entry.body,
            "created_at": entry.created_at,
        })).collect::<Vec<_>>(),
    });
    flag(&mut value, "not_placed", !note.placed);
    flag(&mut value, "moved", note.approximate);
    value
}

fn outbox_item(item: &OutboxItem) -> Value {
    let mut object = Map::new();
    let mut put = |key: &str, field: Value| {
        if !field.is_null() {
            object.insert(key.to_owned(), field);
        }
    };
    put("id", json!(item.id.0));
    put("kind", json!(kind_name(item.kind)));
    put("thread_id", json!(item.thread_id));
    put("body", json!(item.body));
    put("then", json!(item.action));
    put("subject_id", json!(item.subject_id));
    put("reaction", json!(item.reaction));
    put("remove", json!(item.reacted.map(|reacted| !reacted)));
    if let Some(thread) = &item.thread {
        put(
            "thread",
            json!({
                "path": thread.origin.path,
                "line": thread.origin.end_line.or(thread.origin.start_line),
                "first_comment_by": thread.author,
            }),
        );
    }
    put("created_at", json!(item.created_at));
    Value::Object(object)
}

/// Adds `key: true` when `set` (a flag left out when false keeps answers short).
fn flag(value: &mut Value, key: &str, set: bool) {
    if let (true, Some(object)) = (set, value.as_object_mut()) {
        object.insert(key.to_owned(), json!(true));
    }
}

fn kind_name(kind: OutboxKind) -> &'static str {
    match kind {
        OutboxKind::Reply => "reply",
        OutboxKind::ResolveAction => "resolve_action",
        OutboxKind::Comment => "comment",
        OutboxKind::Reaction => "reaction",
    }
}

fn kind_phrase(kind: OutboxKind) -> &'static str {
    match kind {
        OutboxKind::Reply => "a draft reply",
        OutboxKind::ResolveAction => "a resolve action",
        OutboxKind::Comment => "a top-level comment",
        OutboxKind::Reaction => "a reaction",
    }
}

fn reaction_content(name: &str) -> std::result::Result<ReactionContent, String> {
    serde_json::from_value(json!(name.to_ascii_uppercase())).map_err(|_| {
        format!(
            "{name} isn't one of GitHub's reactions: {}.",
            reviewer_mcp::catalog::REACTIONS.join(", ")
        )
    })
}

/// A call's arguments.
pub(super) struct Args<'a>(&'a Value);

impl Args<'_> {
    pub(super) fn field(&self, key: &str) -> Option<&Value> {
        self.0.get(key).filter(|value| !value.is_null())
    }

    pub(super) fn string(&self, key: &str) -> std::result::Result<&str, String> {
        self.optional_string(key)?
            .ok_or_else(|| format!("{key} is missing."))
    }

    pub(super) fn optional_string(&self, key: &str) -> std::result::Result<Option<&str>, String> {
        match self.field(key) {
            None => Ok(None),
            Some(Value::String(text)) if !text.trim().is_empty() => Ok(Some(text)),
            Some(Value::String(_)) => Err(format!("{key} is empty.")),
            Some(_) => Err(format!("{key} must be a string.")),
        }
    }

    fn number(&self, key: &str) -> std::result::Result<u64, String> {
        self.field(key)
            .and_then(Value::as_u64)
            .filter(|number| *number > 0)
            .ok_or_else(|| format!("{key} must be a positive whole number."))
    }

    fn id(&self, key: &str) -> std::result::Result<i64, String> {
        self.field(key)
            .and_then(Value::as_i64)
            .ok_or_else(|| format!("{key} must be a whole number (an id from a list tool)."))
    }

    fn optional_line(&self, key: &str) -> std::result::Result<Option<u32>, String> {
        match self.field(key) {
            None => Ok(None),
            Some(value) => value
                .as_u64()
                .filter(|line| *line > 0)
                .and_then(|line| u32::try_from(line).ok())
                .map(Some)
                .ok_or_else(|| format!("{key} must be a line number (1 or more).")),
        }
    }

    /// The lines (or whole file) `side`, `start_line` and `end_line` name.
    fn target(&self) -> std::result::Result<DraftTarget, String> {
        let side = match self.optional_string("side")? {
            None => None,
            Some(side) if side.eq_ignore_ascii_case("RIGHT") => Some(DiffSide::Right),
            Some(side) if side.eq_ignore_ascii_case("LEFT") => Some(DiffSide::Left),
            Some(other) => return Err(format!("side is RIGHT or LEFT, not {other}.")),
        };
        let start = self.optional_line("start_line")?;
        let end = self.optional_line("end_line")?;
        match lines(start, end) {
            (Some(start), Some(end)) if start > end => {
                Err(format!("start_line {start} is after end_line {end}."))
            }
            (Some(start), Some(end)) => Ok(DraftTarget::Lines {
                side: side.unwrap_or(DiffSide::Right),
                start,
                end,
            }),
            _ if side.is_some() => Err("Give end_line (and start_line for several lines) with side, or leave all three out for a comment on the whole file.".to_owned()),
            _ => Ok(DraftTarget::File),
        }
    }

    pub(super) fn optional_bool(&self, key: &str) -> std::result::Result<Option<bool>, String> {
        match self.field(key) {
            None => Ok(None),
            Some(Value::Bool(value)) => Ok(Some(*value)),
            Some(_) => Err(format!("{key} must be true or false.")),
        }
    }

    pub(super) fn bool(&self, key: &str) -> std::result::Result<bool, String> {
        self.optional_bool(key)?
            .ok_or_else(|| format!("{key} is missing: true or false."))
    }

    /// A whole number from 1 to `max`, if given.
    pub(super) fn optional_count(
        &self,
        key: &str,
        max: u64,
    ) -> std::result::Result<Option<u64>, String> {
        match self.field(key) {
            None => Ok(None),
            Some(value) => value
                .as_u64()
                .filter(|count| (1..=max).contains(count))
                .map(Some)
                .ok_or_else(|| format!("{key} must be a whole number from 1 to {max}.")),
        }
    }

    /// A non-empty list of strings, if given.
    pub(super) fn optional_strings(
        &self,
        key: &str,
    ) -> std::result::Result<Option<Vec<&str>>, String> {
        if self.field(key).is_none() {
            return Ok(None);
        }
        self.strings(key).map(Some)
    }

    /// A non-empty list of strings.
    pub(super) fn strings(&self, key: &str) -> std::result::Result<Vec<&str>, String> {
        let list = self
            .field(key)
            .and_then(Value::as_array)
            .ok_or_else(|| format!("{key} must be a list of ids."))?;
        if list.is_empty() {
            return Err(format!("{key} is empty."));
        }
        list.iter()
            .map(|value| {
                value
                    .as_str()
                    .ok_or_else(|| format!("{key} must be a list of ids (strings)."))
            })
            .collect()
    }
}
