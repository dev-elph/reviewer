/**
 * "Pending (3)" (story 235): in the PR header next to "Review (N)", while you have a pending
 * review on GitHub that only you see. "Pending review moving" while a move to the revision you're
 * on waits (story 237).
 */
import clsx from "clsx";
import { MarkGithubIcon } from "@primer/octicons-react";
import { movingNotice, pendingContents } from "./format";
import type { PendingReviewState } from "./pendingReview";

export function PendingReviewMark({
  state,
  className,
}: {
  state: PendingReviewState;
  className?: string;
}) {
  const { pending, moving } = state;
  if (!pending && !moving) return null;
  const title = moving
    ? movingNotice(moving)
    : pending
      ? `Your pending review on GitHub holds ${pendingContents(pending)}. Only you see ${pending.comments === 1 ? "it" : "them"} until you publish.`
      : "";
  return (
    <span
      role="status"
      title={title}
      className={clsx(
        "inline-flex h-7 shrink-0 items-center gap-1.5 rounded-md border border-warning/40 px-2.5 text-xs font-medium text-warning",
        className,
      )}
    >
      <MarkGithubIcon size={12} />
      {moving ? (
        "Pending review moving"
      ) : (
        <>
          Pending <span className="tabular-nums">({pending?.comments ?? 0})</span>
        </>
      )}
    </span>
  );
}
