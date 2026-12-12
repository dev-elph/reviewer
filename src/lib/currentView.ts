/**
 * What the user has open, for coding agents over MCP (story 241): the PR and its tab (from the PR
 * view) and the focused file and lines (from the review stream). Reported to the core only when
 * it changes, debounced, and never on scroll: focus moves on a click, j/k, n/p or the file tree.
 * The core keeps it in memory only.
 */
import { core, type CurrentView, type DiffFile, type DiffSide, type RepositoryId } from "./core";

export interface OpenPr {
  repositoryId: RepositoryId;
  number: number;
  tab: string | null;
}

export interface FocusedPlace {
  path: string | null;
  side: DiffSide | null;
  startLine: number | null;
  endLine: number | null;
}

const NOWHERE: FocusedPlace = { path: null, side: null, startLine: null, endLine: null };
const DEBOUNCE_MS = 400;

let openPr: OpenPr | null = null;
/** The last PR reported, kept while none is. */
let lastPr: string | null = null;
let place: FocusedPlace = NOWHERE;
let sent = "null";
let timer: number | undefined;

function schedule() {
  window.clearTimeout(timer);
  timer = window.setTimeout(() => {
    const view: CurrentView | null = openPr ? { ...openPr, ...place } : null;
    const key = JSON.stringify(view);
    if (key === sent) return;
    sent = key;
    // Reported again on the next change if this one fails (the core still opening).
    core.setCurrentView(view).catch(() => {
      sent = "";
    });
  }, DEBOUNCE_MS);
}

/** The PR view shown (null: none). Another PR forgets the focused place; switching tabs (the
 * view reports null, then the PR again, after its stream reported its focus) doesn't. */
export function reportOpenPr(next: OpenPr | null) {
  if (next) {
    const key = `${next.repositoryId}#${next.number}`;
    if (key !== lastPr) place = NOWHERE;
    lastPr = key;
  }
  openPr = next;
  schedule();
}

/** The review stream's focused place (NOWHERE when it hides). */
export function reportFocus(next: FocusedPlace) {
  place = next;
  schedule();
}

export { NOWHERE };

/** The place a stream's focus is on: a file, and a hunk's lines when a hunk is focused (its new
 * lines, or its old ones when it only removes). */
export function focusedPlace(file: DiffFile | undefined, hunk: number | null): FocusedPlace {
  if (!file) return NOWHERE;
  const shown = hunk === null ? undefined : file.hunks[hunk];
  if (!shown) return { ...NOWHERE, path: file.path };
  if (shown.newLines > 0) {
    return {
      path: file.path,
      side: "RIGHT",
      startLine: shown.newStart,
      endLine: shown.newStart + shown.newLines - 1,
    };
  }
  return {
    path: file.path,
    side: "LEFT",
    startLine: shown.oldStart,
    endLine: shown.oldStart + Math.max(shown.oldLines, 1) - 1,
  };
}
