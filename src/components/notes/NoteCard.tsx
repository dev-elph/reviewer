/**
 * A private note (stories 256–262): what you or a coding agent wrote on the code, and the replies
 * under it. It never goes to GitHub, so it reads quieter than a draft: a plain grey card with a
 * lock. Each entry says who wrote it; you edit your own, and delete or publish (as a draft) any.
 */
import clsx from "clsx";
import { LockIcon } from "@primer/octicons-react";
import { useEffect, useState, type ReactNode } from "react";
import { errorMessage, type Note, type NoteEntry } from "../../lib/core";
import { Markdown } from "../conversation/Markdown";
import { RelativeTime } from "../RelativeTime";
import { CardButton } from "../drafts/CardButton";
import { Composer } from "../drafts/Composer";
import { placeName, shortHead } from "../drafts/format";
import { noteActions } from "./store";

/** The box open in a note: a reply under it, or one entry being edited. Kept by whoever lists the
 * notes, since a card may leave the (virtualized) screen meanwhile. */
export type NoteBox = { kind: "reply"; note: number } | { kind: "edit"; entry: number };

/** The keys a note's boxes keep their unsaved text under. */
function boxKey(box: NoteBox): string {
  return box.kind === "reply" ? `note-reply:${box.note}` : `note-edit:${box.entry}`;
}

const PLACEHOLDER = "Only you see it (markdown; paste or drop images and videos).";

export function NoteCard({
  note,
  box,
  onBox,
  texts,
  stale = !note.placed,
  flash = false,
  compact = false,
  extra,
}: {
  note: Note;
  box: NoteBox | null;
  onBox: (box: NoteBox | null) => void;
  /** Unsaved text of boxes, by key. */
  texts: Map<string, string>;
  /** It isn't on the lines shown: its code wasn't found when the review moved. */
  stale?: boolean;
  flash?: boolean;
  /** In the drafts panel: its code is quoted and long entries are clamped. */
  compact?: boolean;
  extra?: ReactNode;
}) {
  const close = (which: NoteBox) => {
    texts.delete(boxKey(which));
    onBox(null);
  };
  const replying = box?.kind === "reply" && box.note === note.id ? box : null;
  return (
    <div
      data-note-id={note.id}
      className={clsx(
        "rounded-md border border-separator bg-fg/[0.03] transition-shadow",
        flash && "ring-2 ring-accent/70",
      )}
    >
      <div className="flex min-h-7 flex-wrap items-center gap-x-2 gap-y-1 px-2 py-1 text-xs">
        <span
          className="inline-flex items-center gap-1 text-2xs font-semibold uppercase tracking-wide text-muted"
          title="A private note: only you see it, and it's never published."
        >
          <LockIcon size={11} />
          Note
        </span>
        <span className="font-medium text-muted">
          {placeName(note.side, note.startLine, note.endLine, "Whole file")}
        </span>
        {stale ? (
          <Place title="The review moved and this code wasn't found on the revision you're reviewing. Lines are those of the revision the note is on.">
            On {shortHead(note.headOid)}
          </Place>
        ) : (
          note.approximate && (
            <Place title="This code changed since the note was written: this is the closest match.">
              Code changed
            </Place>
          )
        )}
        {extra}
        {!replying && (
          <span className="ml-auto">
            <CardButton onClick={() => onBox({ kind: "reply", note: note.id })}>Reply</CardButton>
          </span>
        )}
      </div>
      {(compact || stale) && note.quote.length > 0 && (
        <pre className="selectable mx-2 mb-1 overflow-hidden rounded bg-fg/[0.04] px-2 py-1 font-mono text-[11px] leading-4 text-muted">
          {note.quote.slice(0, 3).join("\n")}
          {note.quote.length > 3 ? "\n…" : ""}
        </pre>
      )}
      <ul>
        {note.entries.map((entry) => (
          <li key={entry.id}>
            {box?.kind === "edit" && box.entry === entry.id ? (
              <div className="px-2 pb-2">
                <Composer
                  title="Edit note"
                  textKey={boxKey(box)}
                  texts={texts}
                  initial={entry.body}
                  placeholder={PLACEHOLDER}
                  saveLabel="Update note"
                  onSave={async (body) => {
                    await noteActions.updateEntry(entry.id, body);
                    close(box);
                  }}
                  onCancel={() => close(box)}
                />
              </div>
            ) : (
              <Entry
                note={note}
                entry={entry}
                compact={compact}
                onEdit={() => onBox({ kind: "edit", entry: entry.id })}
              />
            )}
          </li>
        ))}
      </ul>
      {replying && (
        <div className="px-2 pb-2">
          <Composer
            title="Reply in this note"
            textKey={boxKey(replying)}
            texts={texts}
            placeholder={PLACEHOLDER}
            saveLabel="Reply"
            onSave={async (body) => {
              await noteActions.reply(note.id, body);
              close(replying);
            }}
            onCancel={() => close(replying)}
          />
        </div>
      )}
    </div>
  );
}

function Place({ title, children }: { title: string; children: ReactNode }) {
  return (
    <span className="rounded bg-fg/[0.07] px-1.5 py-px text-2xs font-medium text-muted" title={title}>
      {children}
    </span>
  );
}

/** One text of a note. Its actions show on hover and focus, so a long exchange stays readable. */
function Entry({
  note,
  entry,
  compact,
  onEdit,
}: {
  note: Note;
  entry: NoteEntry;
  compact: boolean;
  onEdit: () => void;
}) {
  const [confirming, setConfirming] = useState(false);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    if (!confirming) return;
    const timer = window.setTimeout(() => setConfirming(false), 3000);
    return () => window.clearTimeout(timer);
  }, [confirming]);

  const run = (action: Promise<void>) => {
    setError(null);
    action.catch((failure) => setError(errorMessage(failure)));
  };
  const remove = () => {
    setConfirming(!confirming);
    if (confirming) run(noteActions.removeEntry(note, entry.id));
  };

  return (
    <div className="group/entry px-3 pb-2">
      <div className="flex min-h-6 items-center gap-1.5 text-xs text-subtle">
        <span className={clsx("font-medium", entry.author === "agent" ? "text-fg" : "text-muted")}>
          {entry.author === "agent" ? "Agent" : "You"}
        </span>
        <RelativeTime at={entry.createdAt} />
        {entry.updatedAt !== entry.createdAt && <span>· edited</span>}
        <span
          className={clsx(
            "ml-auto flex shrink-0 items-center gap-0.5 transition-opacity",
            !confirming && "opacity-0 focus-within:opacity-100 group-hover/entry:opacity-100",
          )}
        >
          <CardButton
            title="Turn it into a draft on the same lines, to publish with your review"
            onClick={() => run(noteActions.toDraft(note, entry.id))}
          >
            To draft
          </CardButton>
          {entry.author === "you" && <CardButton onClick={onEdit}>Edit</CardButton>}
          <CardButton destructive danger={confirming} onClick={remove}>
            {confirming ? "Delete?" : "Delete"}
          </CardButton>
        </span>
      </div>
      <div className={clsx("text-sm", compact && "max-h-40 overflow-hidden")}>
        <Markdown>{entry.body}</Markdown>
      </div>
      {error && <p className="selectable pt-1 text-xs text-danger">{error}</p>}
    </div>
  );
}
