//! The `notes` and `note_entries` tables (migration 0030): a note per place, owned by its
//! followed PR, and what it says.

use reviewer_anchor::{Anchor, Subject};
use rusqlite::{Connection, OptionalExtension, Row, named_params, params};

use super::{Note, NoteAuthor, NoteEntry, NoteEntryId, NoteId, PullRequestNotes};
use crate::drafts::{DiffSide, DraftId};
use crate::error::{CoreError, Result};
use crate::follow::PrState;
use crate::registry::RepositoryId;

/// Counts a followed PR's notes, for [`crate::FollowedPr::notes`] (`f` is the followed PR).
pub(crate) const NOTE_COUNT_SQL: &str =
    "(SELECT COUNT(*) FROM notes x WHERE x.followed_pr_id = f.id)";

/// Which notes to load.
pub(super) enum Filter {
    All,
    PullRequest(RepositoryId, u64),
    Note(NoteId),
    /// The note holding an entry.
    Entry(NoteEntryId),
}

fn author_name(author: NoteAuthor) -> &'static str {
    match author {
        NoteAuthor::You => "you",
        NoteAuthor::Agent => "agent",
    }
}

/// Stores a new note with its first entry on a followed PR and returns its id.
pub(super) fn insert(
    conn: &mut Connection,
    repository_id: RepositoryId,
    number: u64,
    revision: u32,
    anchor: &Anchor,
    author: NoteAuthor,
    body: &str,
) -> Result<NoteId> {
    let anchor = to_json(anchor)?;
    let tx = conn.transaction()?;
    let followed_pr_id: i64 = tx
        .query_row(
            "SELECT id FROM followed_pull_requests WHERE repository_id = ?1 AND number = ?2",
            params![repository_id.0, number as i64],
            |row| row.get(0),
        )
        .optional()?
        // Unfollowed while the anchor was being captured.
        .ok_or(CoreError::NotFollowed {
            repository_id,
            number,
        })?;
    tx.execute(
        "INSERT INTO notes (followed_pr_id, revision, anchor) VALUES (?1, ?2, ?3)",
        params![followed_pr_id, revision, anchor],
    )?;
    let id = NoteId(tx.last_insert_rowid());
    tx.execute(
        "INSERT INTO note_entries (note_id, author, body) VALUES (?1, ?2, ?3)",
        params![id.0, author_name(author), body],
    )?;
    tx.commit()?;
    Ok(id)
}

/// Adds an entry to a note; false if there's no such note.
pub(super) fn insert_entry(
    conn: &mut Connection,
    id: NoteId,
    author: NoteAuthor,
    body: &str,
) -> Result<bool> {
    let added = conn.execute(
        "INSERT INTO note_entries (note_id, author, body)
         SELECT id, ?2, ?3 FROM notes WHERE id = ?1",
        params![id.0, author_name(author), body],
    )?;
    Ok(added > 0)
}

/// Replaces an entry's text; false if there's no such entry.
pub(super) fn update_entry(conn: &mut Connection, id: NoteEntryId, body: &str) -> Result<bool> {
    let changed = conn.execute(
        "UPDATE note_entries
            SET body = ?2, updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
          WHERE id = ?1",
        params![id.0, body],
    )?;
    Ok(changed > 0)
}

/// Deletes an entry, and its note when it was the last one. Returns the note it was in.
pub(super) fn delete_entry(conn: &mut Connection, id: NoteEntryId) -> Result<Option<NoteId>> {
    let tx = conn.transaction()?;
    let note = remove_entry(&tx, id)?;
    tx.commit()?;
    Ok(note)
}

fn remove_entry(conn: &Connection, id: NoteEntryId) -> Result<Option<NoteId>> {
    let note: Option<i64> = conn
        .query_row(
            "DELETE FROM note_entries WHERE id = ?1 RETURNING note_id",
            [id.0],
            |row| row.get(0),
        )
        .optional()?;
    if let Some(note) = note {
        conn.execute(
            "DELETE FROM notes
              WHERE id = ?1 AND NOT EXISTS (SELECT 1 FROM note_entries WHERE note_id = ?1)",
            [note],
        )?;
    }
    Ok(note.map(NoteId))
}

/// Moves an entry out of its note into a new draft at the note's place. `None` if it's gone, or
/// no longer says what `entry` does.
pub(super) fn entry_to_draft(conn: &mut Connection, entry: &NoteEntry) -> Result<Option<DraftId>> {
    let tx = conn.transaction()?;
    let added = tx.execute(
        "INSERT INTO drafts (followed_pr_id, revision, anchor, body)
         SELECT n.followed_pr_id, n.revision, n.anchor, e.body
           FROM note_entries e JOIN notes n ON n.id = e.note_id
          WHERE e.id = ?1 AND e.updated_at = ?2",
        params![entry.id.0, entry.updated_at],
    )?;
    if added == 0 {
        return Ok(None);
    }
    let draft = DraftId(tx.last_insert_rowid());
    remove_entry(&tx, entry.id)?;
    tx.commit()?;
    Ok(Some(draft))
}

/// Replaces a draft by a note at its place, by the user. `None` if there's no such draft.
pub(super) fn draft_to_note(conn: &mut Connection, id: DraftId) -> Result<Option<NoteId>> {
    let tx = conn.transaction()?;
    let added = tx.execute(
        "INSERT INTO notes (followed_pr_id, revision, anchor)
         SELECT followed_pr_id, revision, anchor FROM drafts WHERE id = ?1",
        [id.0],
    )?;
    if added == 0 {
        return Ok(None);
    }
    let note = NoteId(tx.last_insert_rowid());
    tx.execute(
        "INSERT INTO note_entries (note_id, author, body)
         SELECT ?1, 'you', body FROM drafts WHERE id = ?2",
        params![note.0, id.0],
    )?;
    tx.execute("DELETE FROM drafts WHERE id = ?1", [id.0])?;
    tx.commit()?;
    Ok(Some(note))
}

/// Puts a note at `anchor` on revision `pinned`, if it's still where it was and the PR is still
/// pinned there, so nothing computed for one revision lands after the review moved on.
pub(super) fn set_anchor(
    conn: &Connection,
    note: &Note,
    pinned: u32,
    anchor: &Anchor,
    approximate: bool,
) -> Result<()> {
    conn.execute(
        "UPDATE notes SET anchor = :anchor, revision = :pinned, approximate = :approximate
          WHERE id = :id AND revision = :from
            AND (SELECT f.pinned_revision FROM followed_pull_requests f
                  WHERE f.id = notes.followed_pr_id) = :pinned",
        named_params! {
            ":anchor": to_json(anchor)?,
            ":pinned": pinned,
            ":approximate": approximate,
            ":id": note.id.0,
            ":from": note.revision,
        },
    )?;
    Ok(())
}

/// Notes matching `filter` with their entries: by path, notes on whole files first, then by last
/// line (old side first on the same line), then in the order they were written.
pub(super) fn load(conn: &Connection, filter: Filter) -> Result<Vec<Note>> {
    let (id, entry, repository_id, number) = match filter {
        Filter::All => (None, None, None, None),
        Filter::PullRequest(repository_id, number) => {
            (None, None, Some(repository_id.0), Some(number as i64))
        }
        Filter::Note(id) => (Some(id.0), None, None, None),
        Filter::Entry(id) => (None, Some(id.0), None, None),
    };
    let mut stmt = conn.prepare(
        "SELECT n.id, f.repository_id, f.number, n.revision, n.anchor, n.approximate,
                n.created_at, f.pinned_revision,
                e.id, e.author, e.body, e.created_at, e.updated_at
           FROM notes n
           JOIN followed_pull_requests f ON f.id = n.followed_pr_id
           JOIN note_entries e ON e.note_id = n.id
          WHERE (?1 IS NULL OR n.id = ?1)
            AND (?2 IS NULL OR n.id = (SELECT note_id FROM note_entries WHERE id = ?2))
            AND (?3 IS NULL OR (f.repository_id = ?3 AND f.number = ?4))
          ORDER BY n.id, e.id",
    )?;
    let mut notes: Vec<Note> = Vec::new();
    let mut rows = stmt.query(params![id, entry, repository_id, number])?;
    while let Some(row) = rows.next()? {
        let id = NoteId(row.get(0)?);
        if notes.last().is_none_or(|note| note.id != id) {
            notes.push(note_of(id, row)?);
        }
        if let Some(note) = notes.last_mut() {
            note.entries.push(entry_of(row)?);
        }
    }
    notes.sort_by(|a, b| {
        let key = |note: &Note| {
            let line = match &note.anchor.subject {
                Subject::File => None,
                Subject::Lines(l) => Some((l.end, l.side == DiffSide::Right, l.start)),
            };
            (note.path.clone(), line, note.id)
        };
        key(a).cmp(&key(b))
    });
    Ok(notes)
}

fn note_of(id: NoteId, row: &Row<'_>) -> rusqlite::Result<Note> {
    let anchor: String = row.get(4)?;
    let anchor: Anchor = serde_json::from_str(&anchor).map_err(|error| {
        rusqlite::Error::FromSqlConversionFailure(4, rusqlite::types::Type::Text, Box::new(error))
    })?;
    let revision: u32 = row.get(3)?;
    let pinned: u32 = row.get(7)?;
    let lines = anchor.lines();
    Ok(Note {
        id,
        repository_id: RepositoryId(row.get(1)?),
        number: row.get::<_, i64>(2)? as u64,
        path: anchor.path().to_owned(),
        side: lines.map(|l| l.side),
        start_line: lines.map(|l| l.start),
        end_line: lines.map(|l| l.end),
        quote: lines.map(|l| l.text.clone()).unwrap_or_default(),
        head_oid: anchor.revision.head.clone(),
        placed: revision == pinned,
        approximate: row.get(5)?,
        entries: Vec::new(),
        created_at: row.get(6)?,
        revision,
        anchor,
    })
}

fn entry_of(row: &Row<'_>) -> rusqlite::Result<NoteEntry> {
    let author: String = row.get(9)?;
    Ok(NoteEntry {
        id: NoteEntryId(row.get(8)?),
        author: match author.as_str() {
            "agent" => NoteAuthor::Agent,
            _ => NoteAuthor::You,
        },
        body: row.get(10)?,
        created_at: row.get(11)?,
        updated_at: row.get(12)?,
    })
}

/// Every followed PR that has notes, with what the drafts panel shows about it (notes not filled
/// in), in repository (`owner/repo`) order, then by number.
pub(super) fn pull_requests_with_notes(conn: &Connection) -> Result<Vec<PullRequestNotes>> {
    let mut stmt = conn.prepare(
        "SELECT f.repository_id, rp.owner, rp.name, f.number, d.title, d.state
           FROM followed_pull_requests f
           JOIN repositories rp ON rp.id = f.repository_id
           JOIN pull_request_details d ON d.followed_pr_id = f.id
          WHERE EXISTS (SELECT 1 FROM notes x WHERE x.followed_pr_id = f.id)
          ORDER BY rp.owner, rp.name, f.number",
    )?;
    let rows = stmt.query_map([], |row| {
        let owner: String = row.get(1)?;
        let name: String = row.get(2)?;
        let state: String = row.get(5)?;
        Ok(PullRequestNotes {
            repository_id: RepositoryId(row.get(0)?),
            repository: format!("{owner}/{name}"),
            number: row.get::<_, i64>(3)? as u64,
            title: row.get(4)?,
            state: match state.as_str() {
                "MERGED" => PrState::Merged,
                "CLOSED" => PrState::Closed,
                _ => PrState::Open,
            },
            notes: Vec::new(),
        })
    })?;
    rows.map(|row| Ok(row?)).collect()
}

fn to_json(anchor: &Anchor) -> Result<String> {
    Ok(serde_json::to_string(anchor)
        .map_err(|error| rusqlite::Error::ToSqlConversionFailure(Box::new(error)))?)
}
