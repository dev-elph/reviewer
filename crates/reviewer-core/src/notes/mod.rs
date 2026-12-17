//! Notes (spec: user stories 256–262; Implementation Decisions › Notes): private remarks on a
//! followed PR's code, written by the user or by a coding agent ([`crate::mcp`]), for the user
//! alone. Nothing here reaches GitHub: notes have their own tables, which publishing never reads.
//!
//! - **A note** sits on lines of one side of a file, or on a whole file, of the pinned revision,
//!   anchored as a draft is ([`crate::drafts`]). It holds one or more **entries**, the first and
//!   the replies to it, each by [`NoteAuthor::You`] or [`NoteAuthor::Agent`]. An entry is edited
//!   only by its author, so it always says what its author wrote. A note goes with its last entry.
//! - **Moving the review** re-anchors every note that isn't on the new revision with the engine
//!   that places drafts and threads. Unlike a draft, a note never waits for triage: found for
//!   certain or only nearby ([`Note::approximate`]), it moves; not found, it keeps the place it
//!   had ([`Note::placed`] is false) and the next move tries again.
//! - **Drafts and notes turn into each other**, where they stand: [`Core::note_entry_to_draft`]
//!   takes one entry out of its note as a draft, [`Core::draft_to_note`] keeps a draft's text as a
//!   note instead of publishing it.
//! - **Unfollowing a PR deletes its notes.** They don't hold a merged or closed PR back from being
//!   unfollowed ([`crate::sync`]): they have served once the review is over.

mod store;

use reviewer_anchor::{Anchor, ProbableReason, Reanchored, reanchor_all, texts_needed};
use serde::{Deserialize, Serialize};

use crate::Core;
use crate::drafts::{self, DiffSide, Draft, DraftId, DraftTarget};
use crate::error::{CoreError, Result};
use crate::follow::{PrState, RevisionInfo};
use crate::registry::RepositoryId;

pub(crate) use store::NOTE_COUNT_SQL;

/// A note's id, unique across every PR.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct NoteId(pub i64);

/// The id of one entry of a note, unique across every note.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct NoteEntryId(pub i64);

/// Who wrote an entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum NoteAuthor {
    You,
    /// A coding agent, over MCP.
    Agent,
}

/// A note to write on a followed PR's pinned revision.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewNote {
    /// The file, as [`crate::DiffFile::path`] names it (its new path, or old path if deleted).
    pub path: String,
    pub target: DraftTarget,
    /// Markdown.
    pub body: String,
}

/// A private note on a followed PR's code.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Note {
    pub id: NoteId,
    pub repository_id: RepositoryId,
    pub number: u64,
    /// The file's path in the diff (its new path, or old path if deleted).
    pub path: String,
    /// `None` for a note on the whole file.
    pub side: Option<DiffSide>,
    pub start_line: Option<u32>,
    pub end_line: Option<u32>,
    /// The lines it is on, as they read there; empty for a note on the whole file.
    pub quote: Vec<String>,
    /// The head commit of the revision its lines are numbered on.
    pub head_oid: String,
    /// It is on the pinned revision. False when the review moved and its lines weren't found.
    pub placed: bool,
    /// A move found its lines changed and put it at the likeliest place.
    pub approximate: bool,
    /// Oldest first; never empty.
    pub entries: Vec<NoteEntry>,
    pub created_at: String,
    /// Not sent to the UI.
    #[serde(skip)]
    pub(crate) revision: u32,
    #[serde(skip)]
    pub(crate) anchor: Anchor,
}

/// The first text of a note, or a reply to it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NoteEntry {
    pub id: NoteEntryId,
    pub author: NoteAuthor,
    /// Markdown.
    pub body: String,
    pub created_at: String,
    pub updated_at: String,
}

/// The notes of one followed PR, for the drafts panel.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PullRequestNotes {
    pub repository_id: RepositoryId,
    /// `owner/repo`.
    pub repository: String,
    pub number: u64,
    pub title: String,
    pub state: PrState,
    /// In file order, notes on whole files first, then by line.
    pub notes: Vec<Note>,
}

impl Core {
    /// Writes a note on a followed PR's pinned revision. Works offline.
    pub fn create_note(
        &self,
        repository_id: RepositoryId,
        number: u64,
        note: &NewNote,
        author: NoteAuthor,
    ) -> Result<Note> {
        let body = checked_body(&note.body)?;
        let pinned = self
            .followed_pull_request(repository_id, number)?
            .pinned_revision;
        let anchor = self
            .capture_anchor(repository_id, &pinned, &note.path, note.target)
            .map_err(|error| match error {
                CoreError::InvalidDraft { message } => CoreError::InvalidNote { message },
                other => other,
            })?;
        let id = self.store.with(|conn| {
            store::insert(
                conn,
                repository_id,
                number,
                pinned.number,
                &anchor,
                author,
                body,
            )
        })?;
        self.note(id)
    }

    /// Adds an entry to a note.
    pub fn reply_to_note(&self, id: NoteId, body: &str, author: NoteAuthor) -> Result<Note> {
        let body = checked_body(body)?;
        if !self
            .store
            .with(|conn| store::insert_entry(conn, id, author, body))?
        {
            return Err(CoreError::NoteNotFound);
        }
        self.note(id)
    }

    /// Replaces the text of an entry, for its author `by` (refused for anyone else).
    pub fn update_note_entry(&self, id: NoteEntryId, body: &str, by: NoteAuthor) -> Result<Note> {
        let body = checked_body(body)?;
        let (note, entry) = self.note_entry(id)?;
        if entry.author != by {
            return Err(CoreError::InvalidNote {
                message: match entry.author {
                    NoteAuthor::You => "You wrote that: an agent can reply to it, not change it.",
                    NoteAuthor::Agent => "An agent wrote that: reply to it, or delete it.",
                }
                .into(),
            });
        }
        if !self
            .store
            .with(|conn| store::update_entry(conn, id, body))?
        {
            return Err(CoreError::NoteNotFound);
        }
        self.note(note.id)
    }

    /// Deletes an entry, and its note when nothing else is in it. Returns what's left of the
    /// note. Deleting an entry that is already gone does nothing.
    pub fn delete_note_entry(&self, id: NoteEntryId) -> Result<Option<Note>> {
        let Some(note) = self.store.with(|conn| store::delete_entry(conn, id))? else {
            return Ok(None);
        };
        Ok(self
            .store
            .with(|conn| store::load(conn, store::Filter::Note(note)))?
            .pop())
    }

    /// One note.
    pub fn note(&self, id: NoteId) -> Result<Note> {
        self.store
            .with(|conn| store::load(conn, store::Filter::Note(id)))?
            .pop()
            .ok_or(CoreError::NoteNotFound)
    }

    /// An entry and the note it is in.
    pub fn note_entry(&self, id: NoteEntryId) -> Result<(Note, NoteEntry)> {
        let note = self
            .store
            .with(|conn| store::load(conn, store::Filter::Entry(id)))?
            .pop()
            .ok_or(CoreError::NoteNotFound)?;
        let entry = note
            .entries
            .iter()
            .find(|entry| entry.id == id)
            .cloned()
            .ok_or(CoreError::NoteNotFound)?;
        Ok((note, entry))
    }

    /// The notes of a followed PR: in file order (by path), notes on whole files first, then by
    /// line.
    pub fn pull_request_notes(
        &self,
        repository_id: RepositoryId,
        number: u64,
    ) -> Result<Vec<Note>> {
        // Only followed PRs have notes; say so rather than answer with an empty list.
        self.followed_pull_request(repository_id, number)?;
        self.store
            .with(|conn| store::load(conn, store::Filter::PullRequest(repository_id, number)))
    }

    /// Every note on every followed PR, grouped by PR (repository `owner/repo` order, then PR
    /// number). PRs without notes are left out.
    pub fn list_notes(&self) -> Result<Vec<PullRequestNotes>> {
        let (mut groups, notes) = self.store.with(|conn| {
            Ok((
                store::pull_requests_with_notes(conn)?,
                store::load(conn, store::Filter::All)?,
            ))
        })?;
        for note in notes {
            if let Some(group) = groups
                .iter_mut()
                .find(|g| g.repository_id == note.repository_id && g.number == note.number)
            {
                group.notes.push(note);
            }
        }
        groups.retain(|group| !group.notes.is_empty());
        Ok(groups)
    }

    /// Takes an entry out of its note as a draft on the same lines, to publish it. A note left
    /// empty goes. When the note isn't placed on the pinned revision, neither is the draft: it
    /// waits for triage, like any draft whose lines weren't found.
    pub fn note_entry_to_draft(&self, id: NoteEntryId) -> Result<Draft> {
        let (note, entry) = self.note_entry(id)?;
        drafts::check_suggestion(&note.anchor, &entry.body)?;
        let draft = self
            .store
            .with(|conn| store::entry_to_draft(conn, &entry))?
            .ok_or(CoreError::NoteNotFound)?;
        self.draft(draft)
    }

    /// Keeps a draft's text as a note on the same lines, by the user: it won't be published.
    pub fn draft_to_note(&self, id: DraftId) -> Result<Note> {
        let note = self
            .store
            .with(|conn| store::draft_to_note(conn, id))?
            .ok_or(CoreError::DraftNotFound { id: id.0 })?;
        self.note(note)
    }

    /// **Move hook** (from [`Core::pinned_revision_moved`]): takes the PR's notes along onto `to`
    /// after the review moved there (see the module docs). Best effort: the move stands either
    /// way, and notes left behind are tried again by the next one.
    pub(crate) fn reanchor_notes_after_move(
        &self,
        repository_id: RepositoryId,
        number: u64,
        to: &RevisionInfo,
    ) {
        let _ = self.reanchor_notes(repository_id, number, to);
    }

    fn reanchor_notes(
        &self,
        repository_id: RepositoryId,
        number: u64,
        target: &RevisionInfo,
    ) -> Result<()> {
        let notes: Vec<Note> = self
            .pull_request_notes(repository_id, number)?
            .into_iter()
            .filter(|note| note.revision != target.number)
            .collect();
        if notes.is_empty() {
            return Ok(());
        }
        let repo = self.open_git_repo(repository_id)?;
        let mut loaded = self.load_revision(repository_id, target)?;
        let requests = texts_needed(&loaded.diff.files, notes.iter().map(|note| &note.anchor));
        loaded.read(&repo, requests)?;
        let results = reanchor_all(
            notes.iter().map(|note| (note, &note.anchor)),
            &loaded.view(),
        )
        .results;
        self.store.with(|conn| {
            let tx = conn.transaction()?;
            for (note, found) in &results {
                let (anchor, approximate) = match found {
                    Reanchored::Carried(anchor) => (anchor, note.approximate),
                    Reanchored::Probable(suggestion) => (
                        &suggestion.anchor,
                        note.approximate || !lines_intact(suggestion.reason),
                    ),
                    Reanchored::Orphaned(_) => continue,
                };
                store::set_anchor(&tx, note, target.number, anchor, approximate)?;
            }
            tx.commit()?;
            Ok(())
        })
    }
}

/// Whether the lines were found as they were, in one place: what changed is only around them, or
/// their whitespace.
fn lines_intact(reason: ProbableReason) -> bool {
    match reason {
        ProbableReason::BlockChanged
        | ProbableReason::ContextChanged
        | ProbableReason::WhitespaceChanged => true,
        ProbableReason::PartiallyFound { .. }
        | ProbableReason::LinesEdited
        | ProbableReason::Ambiguous { .. } => false,
    }
}

/// The text to store: without trailing whitespace, and not empty.
fn checked_body(body: &str) -> Result<&str> {
    let body = body.trim_end();
    if body.trim().is_empty() {
        return Err(CoreError::InvalidNote {
            message: "Write something first: a note can't be empty.".into(),
        });
    }
    Ok(body)
}
