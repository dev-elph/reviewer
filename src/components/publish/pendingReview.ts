/**
 * Your pending review on GitHub (stories 234–238): its comments show with the threads, tagged
 * "Pending"; Publish submits it with whatever it holds, and Add to pending review adds to it.
 * When new threads must join a review started at an earlier commit, it is moved to the revision
 * you're on: its comments are drafts and queued replies here until the next send re-creates it.
 *
 * The core keeps it with the threads (every sync of the PR reads them). The review dialog asks
 * GitHub as it opens (`checkPendingReview`): comments added, edited or deleted elsewhere (a tool
 * working as you through `gh`, or github.com) make it read the threads again.
 */
import { useCallback, useEffect, useState } from "react";
import {
  core,
  onSyncProgress,
  type AdoptedReview,
  type PendingReviewCheck,
  type PendingReviewInfo,
  type RepositoryId,
} from "../../lib/core";
import { notifyDraftsChanged, useDraftsChanged } from "../drafts/store";
import { notifyOutboxChanged } from "../outbox/store";
import { notifyThreadsChanged, useThreadsChanged } from "../threads/store";

let listening = false;

/** Once: after every finished sync, draft and outbox lists reload (a waiting move may have
 * brought comments over). */
function reloadAfterSyncs() {
  if (listening) return;
  listening = true;
  onSyncProgress((progress) => {
    if (progress.syncing) return;
    notifyDraftsChanged();
    notifyOutboxChanged();
  }).catch(() => {
    listening = false;
  });
}

/** Asks GitHub for your pending review on the PR; what changed reloads. */
export async function checkPendingReview(
  repositoryId: RepositoryId,
  number: number,
): Promise<PendingReviewCheck> {
  const check = await core.checkPendingReview(repositoryId, number);
  const moved = check.importedDrafts + check.appended > 0 || check.released || check.removed > 0;
  if (moved) notifyDraftsChanged();
  if (check.importedReplies > 0 || check.released || check.removed > 0) notifyOutboxChanged();
  if (check.refreshed) notifyThreadsChanged();
  return check;
}

export interface PendingReviewState {
  /** Your pending review as the threads last showed it; null when there's none. */
  pending: PendingReviewInfo | null;
  /** A move of it waiting (its comments are drafts here); null when none. */
  moving: AdoptedReview | null;
}

/** The PR's pending review, kept current (threads, drafts and syncs reload it). */
export function usePendingReview(repositoryId: RepositoryId, number: number): PendingReviewState {
  const [state, setState] = useState<PendingReviewState>({ pending: null, moving: null });
  const [generation, setGeneration] = useState(0);
  const reload = useCallback(() => setGeneration((n) => n + 1), []);
  useDraftsChanged(reload);
  useThreadsChanged(reload);
  useEffect(reloadAfterSyncs, []);
  useEffect(() => {
    let cancelled = false;
    Promise.all([
      core.pendingReview(repositoryId, number),
      core.adoptedReview(repositoryId, number),
    ]).then(
      ([pending, moving]) => !cancelled && setState({ pending, moving }),
      () => {},
    );
    return () => {
      cancelled = true;
    };
  }, [repositoryId, number, generation]);
  return state;
}
