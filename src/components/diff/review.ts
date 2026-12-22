/**
 * Applied state in the viewer: which change blocks of a followed PR are applied, and the hunk,
 * file and PR state that follows from them, and which of them a coding agent marked (with its
 * reason, stories 263–266).
 *
 * The core keys applied state on block identity; the viewer keeps the applied identities as a set
 * and derives everything else locally with the core's rules (a hunk or file is applied when all
 * its blocks are, partially applied when some are; a file shown as a single item counts as one
 * hunk). Changes are optimistic: the set changes at once, the core calls run one after another in
 * the order they were made, and once the last one settles the set is replaced by what the core
 * reports, or reloaded from it after a failure.
 *
 * Alongside the applied set it keeps where each applied block came from (another PR or revision:
 * the "applied in #4 · a1b2c3d" badge) and the blocks that reopened after a revision move (shown
 * with what changed since they were viewed until applied again). Applying a block clears its reopened state at
 * once; the core's answer settles both.
 */
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  core,
  errorMessage,
  type AppliedSource,
  type AppliedState,
  type BlockId,
  type DiffFile,
  type ReopenedBlock,
  type RepositoryId,
  type ReviewState,
} from "../../lib/core";
import type { LineCounts } from "./linesLeft";

const REVIEW_STATE_CHANGED = "reviewer:review-state-changed";

/** Applied state changed outside the viewer (an agent over MCP): open reviews reload it. */
export function notifyReviewStateChanged() {
  window.dispatchEvent(new Event(REVIEW_STATE_CHANGED));
}

/** The followed PR whose applied state the viewer shows and changes. */
export interface ReviewTarget {
  number: number;
}

/** Per file of the view, per change block: applied or not. */
export type AppliedFlags = boolean[][];

/** A change block of the view: indexes into its files, and into that file's blocks. */
export interface BlockAt {
  file: number;
  block: number;
}

export interface Progress {
  applied: number;
  total: number;
}

export function blockKey(id: BlockId): string {
  return `${id.occurrence}:${id.hash}:${id.path}`;
}

function keysOf(state: ReviewState): Set<string> {
  return new Set(state.applied.map((block) => blockKey(block.id)));
}

function sourcesOf(state: ReviewState): Map<string, AppliedSource> {
  return new Map(state.applied.map((block) => [blockKey(block.id), block.source]));
}

function reopenedOf(state: ReviewState): Map<string, ReopenedBlock> {
  return new Map(state.reopened.map((block) => [blockKey(block.id), block]));
}

/** Per file, per block: a value for blocks that have one, null for the others. */
export type PerBlock<T> = (T | null)[][];

function perBlock<T>(files: DiffFile[], values: ReadonlyMap<string, T>): PerBlock<T> {
  return files.map((file) => file.blocks.map((block) => values.get(blockKey(block.id)) ?? null));
}

export function appliedFlags(files: DiffFile[], applied: ReadonlySet<string>): AppliedFlags {
  return files.map((file) => file.blocks.map((block) => applied.has(blockKey(block.id))));
}

/** The state of a group of blocks (indexes into a file's blocks). */
export function stateOf(flags: boolean[], blocks: readonly number[]): AppliedState {
  let applied = 0;
  for (const block of blocks) if (flags[block]) applied++;
  if (applied === 0) return "unapplied";
  return applied === blocks.length ? "applied" : "partiallyApplied";
}

export function fileState(flags: boolean[]): AppliedState {
  return stateOf(
    flags,
    flags.map((_, index) => index),
  );
}

/** A file shown as a single item (binary, pure rename, noise, content-less) counts as one hunk.
 * `file` is the file as the view listed it (a noise file's hunks are left out). */
export function isSingleItem(file: DiffFile): boolean {
  return file.noise || file.hunks.length === 0;
}

/** Hunks applied in one file, of its total. */
export function fileProgress(file: DiffFile, flags: boolean[]): Progress {
  if (isSingleItem(file)) {
    return { applied: fileState(flags) === "applied" ? 1 : 0, total: 1 };
  }
  let applied = 0;
  let total = 0;
  for (const hunk of file.hunks) {
    // With whitespace hidden, a hunk whose lines the diffs aligned differently has no blocks:
    // there is nothing in it to apply, so it doesn't count.
    if (hunk.blocks.length === 0) continue;
    total++;
    if (stateOf(flags, hunk.blocks) === "applied") applied++;
  }
  return { applied, total };
}

export interface ReviewProgressSummary {
  hunks: Progress;
  /** Of the applied hunks, those with a block a coding agent marked viewed. */
  agentHunks?: number;
  /** What agents marked viewed, by reason, to step through or unmark (stories 263–266). */
  agent?: AgentMarks;
  files: Progress;
  /** Lines of the blocks not applied yet ("+A −B left"), and whether every block is applied. */
  left?: LineCounts & { done: boolean };
  /** Blocks that reopened after a revision move and aren't applied again yet. */
  reopened?: number;
  /** Noise files (generated, lockfiles): each counts as one hunk, however many it has. */
  noiseFiles?: number;
}

export function reviewProgress(
  files: DiffFile[],
  flags: AppliedFlags,
  agent?: PerBlock<AppliedSource> | null,
): ReviewProgressSummary {
  const hunks = { applied: 0, total: 0 };
  const done = { applied: 0, total: files.length };
  let agentHunks = 0;
  files.forEach((file, index) => {
    const progress = fileProgress(file, flags[index]);
    hunks.applied += progress.applied;
    hunks.total += progress.total;
    if (fileState(flags[index]) === "applied") done.applied++;
    const marked = agent?.[index];
    if (!marked?.some(Boolean)) return;
    if (isSingleItem(file)) {
      if (fileState(flags[index]) === "applied") agentHunks++;
      return;
    }
    for (const hunk of file.hunks) {
      if (hunk.blocks.length === 0 || stateOf(flags[index], hunk.blocks) !== "applied") continue;
      if (hunk.blocks.some((block) => marked[block])) agentHunks++;
    }
  });
  return {
    hunks,
    files: done,
    noiseFiles: files.filter((file) => file.noise).length,
    agentHunks,
  };
}

/** One agent batch: the blocks an agent marked viewed for one reason. */
export interface AgentBatch {
  reason: string;
  blocks: number;
  /** Its files, in diff order, with the first of its lines there (null: a whole-file change). */
  files: { path: string; blocks: number; line: number | null }[];
}

export interface AgentMarks {
  /** Most blocks first. */
  batches: AgentBatch[];
  /** Unmarks a batch: its blocks read as not viewed again. */
  unmark: (reason: string) => void;
}

/** Agents' marks grouped by reason (`agent`: per file, per block, as `files` lists them). */
export function agentBatches(files: DiffFile[], agent: PerBlock<AppliedSource>): AgentBatch[] {
  const batches = new Map<string, AgentBatch>();
  files.forEach((file, index) => {
    file.blocks.forEach((_, blockIndex) => {
      const source = agent[index]?.[blockIndex];
      if (!source) return;
      const reason = source.reason ?? "";
      let batch = batches.get(reason);
      if (!batch) {
        batch = { reason, blocks: 0, files: [] };
        batches.set(reason, batch);
      }
      batch.blocks++;
      const last = batch.files[batch.files.length - 1];
      if (last?.path === file.path) last.blocks++;
      else batch.files.push({ path: file.path, blocks: 1, line: blockLine(file, blockIndex) });
    });
  });
  return [...batches.values()].sort((a, b) => b.blocks - a.blocks);
}

/** Where a text block is on the head side: its first line there, else its hunk's (a block that
 * only removes lines); null for a file shown as a single item. */
function blockLine(file: DiffFile, block: number): number | null {
  if (isSingleItem(file)) return null;
  const hunk = file.hunks.find((hunk) => hunk.blocks.includes(block));
  if (!hunk) return null;
  const line = hunk.lines.find((line) => line.block === block && line.newLine !== null);
  return line?.newLine ?? hunk.newStart;
}

/** The blocks of `files` that agents marked viewed for `reason`. */
export function batchBlocks(agent: PerBlock<AppliedSource>, reason: string): BlockAt[] {
  return agent.flatMap((blocks, file) =>
    blocks.flatMap((source, block) =>
      source && (source.reason ?? "") === reason ? [{ file, block }] : [],
    ),
  );
}

export interface Review {
  /** Per file, per block, as the view lists them. */
  flags: AppliedFlags;
  /**
   * Per file, per block: where an applied block's state came from when that is another PR or
   * another revision (the source badge); null for blocks applied right here, or not applied.
   */
  inherited: PerBlock<AppliedSource>;
  /**
   * Per file, per block: the mark of an applied block a coding agent marked viewed (with its
   * reason, wherever it was marked); null for the others. Such blocks have no inherited badge.
   */
  agent: PerBlock<AppliedSource>;
  /** Per file, per block: the block reopened after a revision move, until applied again. */
  reopened: PerBlock<ReopenedBlock>;
  /** Applies (or un-applies) blocks of a file: indexes into the file's blocks. */
  setApplied: (file: number, blocks: readonly number[], applied: boolean) => void;
  /** Applies (or un-applies) blocks of any files at once, in one call to the core (a section). */
  setBlocksApplied: (blocks: readonly BlockAt[], applied: boolean) => void;
  /** The last failure, until dismissed. */
  error: string | null;
  dismissError: () => void;
}

/**
 * Applied state of a followed PR, for the files of `files` (the view's, in order), starting from
 * `initial` (loaded with the diff). `head` is the head commit of the revision shown: blocks
 * applied at another one are inherited. Null without a target: the diff isn't a review.
 */
export function useReview(
  repositoryId: RepositoryId,
  target: ReviewTarget | null,
  files: DiffFile[],
  initial: ReviewState | null,
  head: string,
): Review | null {
  const [applied, setAppliedKeys] = useState<ReadonlySet<string>>(() =>
    initial ? keysOf(initial) : new Set(),
  );
  const [sources, setSources] = useState<ReadonlyMap<string, AppliedSource>>(() =>
    initial ? sourcesOf(initial) : new Map(),
  );
  const [reopened, setReopened] = useState<ReadonlyMap<string, ReopenedBlock>>(() =>
    initial ? reopenedOf(initial) : new Map(),
  );
  const [error, setError] = useState<string | null>(null);
  const appliedRef = useRef(applied);
  appliedRef.current = applied;

  const queue = useRef<Promise<void>>(Promise.resolve());
  const pending = useRef(0);
  const reload = useRef(false);
  const settled = useRef<ReviewState | null>(null);
  const mounted = useRef(true);
  useEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
    };
  }, []);

  const latest = useRef({ files, repositoryId, number: target?.number ?? null });
  latest.current = { files, repositoryId, number: target?.number ?? null };

  /** One change asked for has settled: once they all have, take the core's word for what is
   * applied (reloaded after a failure, or a change made elsewhere). */
  const settle = useCallback(async (repositoryId: RepositoryId, number: number) => {
    pending.current--;
    if (pending.current > 0) return;
    let state = settled.current;
    if (reload.current) {
      reload.current = false;
      state = await core.reviewState(repositoryId, number).catch(() => null);
    }
    settled.current = null;
    if (state && mounted.current && pending.current === 0) {
      setAppliedKeys(keysOf(state));
      setSources(sourcesOf(state));
      setReopened(reopenedOf(state));
    }
  }, []);

  // An agent marked blocks viewed (or unmarked them) over MCP: reload, after what's in flight.
  const enabled = target !== null;
  useEffect(() => {
    if (!enabled) return;
    const onChange = () => {
      const { repositoryId, number } = latest.current;
      if (number === null) return;
      pending.current++;
      reload.current = true;
      queue.current = queue.current.then(() => settle(repositoryId, number));
    };
    window.addEventListener(REVIEW_STATE_CHANGED, onChange);
    return () => window.removeEventListener(REVIEW_STATE_CHANGED, onChange);
  }, [enabled, settle]);

  const setBlocksApplied = useCallback(
    (blocks: readonly BlockAt[], value: boolean) => {
      const { files, repositoryId, number } = latest.current;
      if (number === null) return;
      const ids = blocks.flatMap((at) => {
        const block = files[at.file]?.blocks[at.block];
        return block ? [block.id] : [];
      });
      if (ids.length === 0) return;

      setAppliedKeys((current) => {
        const next = new Set(current);
        for (const id of ids) {
          if (value) next.add(blockKey(id));
          else next.delete(blockKey(id));
        }
        return next;
      });
      if (value) {
        // Applied here: no longer inherited, no longer reopened. Blocks already applied keep
        // their record (an agent's stays an agent's).
        const already = appliedRef.current;
        const without = <T>(current: ReadonlyMap<string, T>) => {
          const next = new Map(current);
          for (const id of ids) if (!already.has(blockKey(id))) next.delete(blockKey(id));
          return next;
        };
        setSources(without);
        setReopened(without);
      }

      pending.current++;
      queue.current = queue.current
        .then(() =>
          value
            ? core.applyBlocks(repositoryId, number, ids)
            : core.unapplyBlocks(repositoryId, number, ids),
        )
        .then(
          (state) => {
            settled.current = state;
          },
          (failure) => {
            reload.current = true;
            if (mounted.current) setError(errorMessage(failure));
          },
        )
        .then(() => settle(repositoryId, number));
    },
    [settle],
  );
  const setApplied = useCallback(
    (file: number, blocks: readonly number[], value: boolean) =>
      setBlocksApplied(
        blocks.map((block) => ({ file, block })),
        value,
      ),
    [setBlocksApplied],
  );

  const flags = useMemo(() => appliedFlags(files, applied), [files, applied]);
  const number = target?.number ?? null;
  const inherited = useMemo(
    () =>
      perBlock(
        files,
        new Map(
          [...sources].filter(
            ([key, source]) =>
              applied.has(key) &&
              source.by !== "agent" &&
              (source.number !== number || source.headOid !== head),
          ),
        ),
      ),
    [files, sources, applied, number, head],
  );
  const agent = useMemo(
    () =>
      perBlock(
        files,
        new Map([...sources].filter(([key, source]) => applied.has(key) && source.by === "agent")),
      ),
    [files, sources, applied],
  );
  const reopenedBlocks = useMemo(
    () => perBlock(files, new Map([...reopened].filter(([key]) => !applied.has(key)))),
    [files, reopened, applied],
  );
  const dismissError = useCallback(() => setError(null), []);
  return useMemo(
    () =>
      enabled
        ? {
            flags,
            inherited,
            agent,
            reopened: reopenedBlocks,
            setApplied,
            setBlocksApplied,
            error,
            dismissError,
          }
        : null,
    [
      enabled,
      flags,
      inherited,
      agent,
      reopenedBlocks,
      setApplied,
      setBlocksApplied,
      error,
      dismissError,
    ],
  );
}
