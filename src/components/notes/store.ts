/**
 * Private notes in the UI (stories 256–262): loading a PR's notes or everyone's, and changing
 * them. Notes live in the core (SQLite) and never leave this Mac.
 *
 * Every change goes through `core`, then announces itself with a window event that carries what
 * changed, so lists on screen show it at once, and reload.
 */
import { useEffect, useMemo, useState } from "react";
import {
  core,
  errorMessage,
  type Draft,
  type NewNote,
  type Note,
  type PullRequestNotes,
  type RepositoryId,
} from "../../lib/core";
import { notifyDraftsChanged } from "../drafts/store";

const CHANGED = "reviewer:notes-changed";

/** A note as it is now, or the id of one that's gone. */
type Change = { note: Note } | { gone: number };

/** Tells every note list on screen to reload, with what changed when that's known. */
export function notifyNotesChanged(change?: Change) {
  window.dispatchEvent(new CustomEvent<Change | undefined>(CHANGED, { detail: change }));
}

/** Runs `handler` whenever notes change anywhere. */
function useNotesChanged(handler: (change?: Change) => void) {
  useEffect(() => {
    const onChange = (event: Event) =>
      handler((event as CustomEvent<Change | null>).detail ?? undefined);
    window.addEventListener(CHANGED, onChange);
    return () => window.removeEventListener(CHANGED, onChange);
  }, [handler]);
}

/** Changing notes: each call reaches the core, then every list shows it. */
export const noteActions = {
  async create(repositoryId: RepositoryId, number: number, note: NewNote): Promise<Note> {
    const created = await core.createNote(repositoryId, number, note);
    notifyNotesChanged({ note: created });
    return created;
  },
  async reply(id: number, body: string): Promise<void> {
    notifyNotesChanged({ note: await core.replyToNote(id, body) });
  },
  async updateEntry(id: number, body: string): Promise<void> {
    notifyNotesChanged({ note: await core.updateNoteEntry(id, body) });
  },
  async removeEntry(note: Note, id: number): Promise<void> {
    const left = await core.deleteNoteEntry(id);
    notifyNotesChanged(left ? { note: left } : { gone: note.id });
  },
  /** The entry becomes a draft on the same lines, to publish. */
  async toDraft(note: Note, entry: number): Promise<void> {
    await core.noteEntryToDraft(entry);
    const entries = note.entries.filter((e) => e.id !== entry);
    notifyDraftsChanged();
    notifyNotesChanged(entries.length > 0 ? { note: { ...note, entries } } : { gone: note.id });
  },
  /** The draft becomes a note on the same lines, which is never published. */
  async fromDraft(draft: Draft): Promise<void> {
    const note = await core.draftToNote(draft.id);
    notifyDraftsChanged();
    notifyNotesChanged({ note });
  },
};

/** A followed PR's notes, kept current; null until loaded. `reloadKey` reloads them when they may
 * have moved (the review went to another revision). */
export function usePrNotes(
  repositoryId: RepositoryId,
  number: number,
  reloadKey: unknown,
): Note[] | null {
  const [notes, setNotes] = useState<Note[] | null>(null);
  const [generation, setGeneration] = useState(0);
  const onChange = useMemo(
    () => (change?: Change) => {
      if (change) setNotes((current) => current && applied(current, change, repositoryId, number));
      setGeneration((n) => n + 1);
    },
    [repositoryId, number],
  );
  useNotesChanged(onChange);
  useEffect(() => {
    let cancelled = false;
    core.pullRequestNotes(repositoryId, number).then(
      (list) => !cancelled && setNotes(list),
      // Notes that can't be read (the PR was just unfollowed) are simply not shown.
      () => !cancelled && setNotes((current) => current ?? []),
    );
    return () => {
      cancelled = true;
    };
  }, [repositoryId, number, generation, reloadKey]);
  return notes;
}

/** `notes` after a change to one of them, if it's on this PR. */
function applied(notes: Note[], change: Change, repositoryId: RepositoryId, number: number) {
  if ("gone" in change) return notes.filter((note) => note.id !== change.gone);
  const { note } = change;
  if (note.repositoryId !== repositoryId || note.number !== number) return notes;
  return notes.some((n) => n.id === note.id)
    ? notes.map((n) => (n.id === note.id ? note : n))
    : [...notes, note];
}

/** Every followed PR's notes, kept current. `reloadKey` reloads them when something else may have
 * changed them (unfollowing a PR deletes its notes). */
export function useAllNotes(reloadKey?: unknown): {
  groups: PullRequestNotes[] | null;
  count: number;
  error: string | null;
} {
  const [groups, setGroups] = useState<PullRequestNotes[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [generation, setGeneration] = useState(0);
  const reload = useMemo(() => () => setGeneration((n) => n + 1), []);
  useNotesChanged(reload);
  useEffect(() => {
    let cancelled = false;
    core.listNotes().then(
      (list) => {
        if (cancelled) return;
        setGroups(list);
        setError(null);
      },
      (failure) => !cancelled && setError(errorMessage(failure)),
    );
    return () => {
      cancelled = true;
    };
  }, [generation, reloadKey]);
  const count = useMemo(
    () => (groups ?? []).reduce((sum, group) => sum + group.notes.length, 0),
    [groups],
  );
  return { groups, count, error };
}
