/**
 * Every private note on every followed PR, at the end of the drafts panel (story 258), so one
 * whose code or file is gone from the diff can still be found. Nothing shows without notes.
 */
import { LockIcon } from "@primer/octicons-react";
import { useRef, useState } from "react";
import type { FollowedPr, Note, PullRequestNotes, RepositoryId } from "../../lib/core";
import { requestNoteReveal } from "../drafts/store";
import { CurrentPr } from "../pr/currentPr";
import { NoteCard, type NoteBox } from "./NoteCard";
import { useAllNotes } from "./store";

export function NotesSection({
  followed,
  onOpenPr,
}: {
  /** Reloads the list when PRs are unfollowed (their notes go with them). */
  followed: FollowedPr[] | null;
  onOpenPr: (pr: { repositoryId: RepositoryId; number: number }) => void;
}) {
  const { groups, count, error } = useAllNotes(followed);
  const [box, setBox] = useState<NoteBox | null>(null);
  const texts = useRef(new Map<string, string>()).current;
  if (!error && count === 0) return null;

  const row = (note: Note) => (
    <li key={note.id}>
      <p className="mb-1 truncate font-mono text-xs text-muted" title={note.path}>
        {note.path}
      </p>
      <NoteCard
        note={note}
        compact
        box={box}
        onBox={setBox}
        texts={texts}
        extra={
          <button
            type="button"
            className="h-6 rounded px-1.5 text-xs font-medium text-accent hover:bg-accent/10"
            title="Show it in the PR's diff"
            onClick={() => {
              onOpenPr({ repositoryId: note.repositoryId, number: note.number });
              requestNoteReveal(note);
            }}
          >
            Show
          </button>
        }
      />
    </li>
  );

  return (
    <section aria-label="Notes">
      <header className="flex items-center gap-2 border-b border-separator bg-surface/60 px-4 py-2">
        <LockIcon size={14} className="text-muted" />
        <h3 className="text-sm font-semibold">Notes</h3>
        <span className="text-sm tabular-nums text-muted">{count}</span>
        <span className="ml-auto text-xs text-subtle">Only you see them</span>
      </header>
      {error && <p className="selectable px-4 py-3 text-sm text-danger">{error}</p>}
      {(groups ?? []).map((group) => (
        <Group
          key={`${group.repositoryId}#${group.number}`}
          group={group}
          onOpen={() => onOpenPr({ repositoryId: group.repositoryId, number: group.number })}
        >
          {row}
        </Group>
      ))}
    </section>
  );
}

function Group({
  group,
  onOpen,
  children,
}: {
  group: PullRequestNotes;
  onOpen: () => void;
  children: (note: Note) => JSX.Element;
}) {
  return (
    <div className="border-b border-separator px-3 py-3">
      <button
        type="button"
        onClick={onOpen}
        className="block w-full truncate text-left text-sm font-semibold hover:underline"
        title={`Open #${group.number} · ${group.title} (${group.repository})`}
      >
        {group.title} <span className="font-normal text-muted">#{group.number}</span>
      </button>
      {/* Outside the PR's view: its boxes still say which PR (attachments). */}
      <CurrentPr.Provider value={{ repositoryId: group.repositoryId, number: group.number }}>
        <ul className="mt-2 space-y-2">{group.notes.map(children)}</ul>
      </CurrentPr.Provider>
    </div>
  );
}
