import type {
  AdoptedReview,
  PendingReviewInfo,
  PreviewComment,
  PublishProgress,
  ReviewEvent,
} from "../../lib/core";
import { describeLines } from "../drafts/format";

export const EVENT_LABEL: Record<ReviewEvent, string> = {
  comment: "Comment",
  approve: "Approve",
  requestChanges: "Request changes",
};

export const EVENT_HINT: Record<ReviewEvent, string> = {
  comment: "General feedback, without approving",
  approve: "Good to merge",
  requestChanges: "Must be addressed before merging",
};

/** "Posting 2/5 comments…", for the dialog's footer. */
export function progressText(progress: PublishProgress): string {
  switch (progress.step) {
    case "checking":
      return "Checking the PR on GitHub…";
    case "uploading":
      return "Uploading images and videos…";
    case "replacing":
      return "Moving your pending review to the revision you're on…";
    case "starting":
      return "Starting the review…";
    case "posting":
      return `Posting ${progress.index}/${progress.total} ${progress.total === 1 ? "comment" : "comments"}…`;
    case "replying":
      return `Posting ${progress.index}/${progress.total} ${progress.total === 1 ? "reply" : "replies"}…`;
    case "submitting":
      return "Submitting the review…";
    case "resolving":
      return `Resolving ${progress.index}/${progress.total} ${progress.total === 1 ? "thread" : "threads"}…`;
    case "commenting":
      return `Posting ${progress.index}/${progress.total} PR ${progress.total === 1 ? "comment" : "comments"}…`;
    case "reacting":
      return `Sending ${progress.index}/${progress.total} ${progress.total === 1 ? "reaction" : "reactions"}…`;
    case "rollingBack":
      return "Something failed: removing the empty review…";
  }
}

/** Where a previewed comment goes: "line 21", "old lines 30–31", "whole file". */
export function previewLocation(comment: PreviewComment): string {
  if (comment.side === null || comment.startLine === null || comment.endLine === null) {
    return "whole file";
  }
  return describeLines(comment.side, comment.startLine, comment.endLine);
}

export function plural(count: number, noun: string): string {
  return `${count} ${noun}${count === 1 ? "" : "s"}`;
}

/** "3 comments" / "2 threads and 1 reply" in your pending review. */
export function pendingContents(pending: PendingReviewInfo): string {
  if (pending.threads > 0 && pending.replies > 0) {
    return `${plural(pending.threads, "thread")} and ${pending.replies} ${pending.replies === 1 ? "reply" : "replies"}`;
  }
  return plural(pending.comments, "comment");
}

/** What the review dialog says of your pending review on GitHub (story 235). */
export function pendingNotice(pending: PendingReviewInfo): string {
  const held = `Your pending review on GitHub holds ${pendingContents(pending)}; only you see ${pending.comments === 1 ? "it" : "them"}.`;
  const moves = pending.moves
    ? ` It was started at ${pending.commitOid ? `\`${pending.commitOid.slice(0, 7)}\`` : "an earlier commit"}: adding new threads moves it to the revision you're on.`
    : "";
  return `${held} Publish submits ${pending.comments === 1 ? "it" : "them"} with this review; Add to pending review adds to it.${moves}`;
}

/** Your pending review being moved (story 237), for the dialog and tooltips. */
export function movingNotice(adopted: AdoptedReview): string {
  const parts = [
    adopted.drafts > 0 ? plural(adopted.drafts, "draft") : null,
    adopted.replies > 0
      ? `${adopted.replies} queued ${adopted.replies === 1 ? "reply" : "replies"}`
      : null,
  ].filter(Boolean);
  const here = parts.length > 0 ? ` Its comments are ${parts.join(" and ")} here until then.` : "";
  return `Your pending review is moving to the revision you're on: Reviewer deletes it and starts it again there with your next send.${here}`;
}
