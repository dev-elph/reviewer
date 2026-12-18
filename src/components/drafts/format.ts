import type { DiffSide, Draft, DraftTarget } from "../../lib/core";

/** "line 21", "lines 30–31 (old)", "the file". */
export function describeTarget(target: DraftTarget): string {
  if (target.kind === "file") return "the file";
  return describeLines(target.side, target.start, target.end);
}

export function describeLines(side: DiffSide, start: number, end: number): string {
  const lines = start === end ? `line ${end}` : `lines ${start}–${end}`;
  return side === "LEFT" ? `old ${lines}` : lines;
}

/** Where a draft sits, as its card's title: "Line 21", "Old lines 30–31", "File comment". */
export function draftLocation(draft: Draft): string {
  return placeName(draft.side, draft.startLine, draft.endLine, "File comment");
}

/** A place as a card's title: "Line 21", "Old lines 30–31", or `file` for a whole file. */
export function placeName(
  side: DiffSide | null,
  start: number | null,
  end: number | null,
  file: string,
): string {
  if (side === null || start === null || end === null) return file;
  const text = describeLines(side, start, end);
  return text.charAt(0).toUpperCase() + text.slice(1);
}

/** A revision's name in the UI: its short head commit. */
export function shortHead(oid: string): string {
  return oid.slice(0, 7);
}
