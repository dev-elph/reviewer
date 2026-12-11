/**
 * "Pending" (story 235): on a comment of your pending review on GitHub, and on a thread it
 * starts. Only you see it until the review is submitted (Publish, or on github.com).
 */
import clsx from "clsx";

export const PENDING_TITLE =
  "In your pending review on GitHub: only you see it until you publish the review.";

export function PendingTag({ className }: { className?: string }) {
  return (
    <span
      className={clsx(
        "shrink-0 rounded border border-warning/50 px-1 text-2xs font-medium text-warning",
        className,
      )}
      title={PENDING_TITLE}
    >
      Pending
    </span>
  );
}
