/**
 * Shows a change of the PR in Changes: the file at a line of its pinned head (null: its first
 * change), as ⌘O's Jump to change does. The PR view provides it; outside one (a commit) there is
 * nothing to show.
 */
import { createContext } from "react";

export const RevealChange = createContext<((path: string, line: number | null) => void) | null>(
  null,
);
