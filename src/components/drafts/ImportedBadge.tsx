import { MarkGithubIcon } from "@primer/octicons-react";

/**
 * On a draft card: a comment of your pending review, here as a draft while that review moves to
 * the revision you're on (story 237). The next send puts it back.
 */
export function ImportedBadge() {
  return (
    <span
      className="inline-flex items-center gap-1 rounded bg-fg/[0.08] px-1.5 py-px text-2xs font-medium text-muted"
      title="From your pending review on GitHub, which is moving to the revision you're on. Your next send (Add to pending review, or Publish) puts it back."
    >
      <MarkGithubIcon size={10} />
      from your pending review
    </span>
  );
}
