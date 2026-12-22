/**
 * Pieces of the Changes toolbar shared by both views (`ViewerToolbar` in `ReviewStream.tsx`): the
 * progress ring on the left; the one-hunk-at-a-time switch and the view options popover on the
 * right.
 */
import clsx from "clsx";
import { CpuIcon, FocusCenterIcon, SlidersIcon } from "@primer/octicons-react";
import { useContext, useState, type ComponentProps, type ReactNode } from "react";
import { SHOW_DRAFTS, SHOW_NOTES } from "../drafts/useComments";
import { AnchoredPopover } from "../popover";
import { Button, IconButton, focusRing } from "../ui";
import { ONE_HUNK_AT_A_TIME, usePreference } from "./preferences";
import { RevealChange } from "./revealChange";
import type { AgentMarks, ReviewProgressSummary } from "./review";

/**
 * "Hide whitespace" (GitHub's `?w=1`): one global preference, remembered on this Mac. Every
 * mounted viewer follows it, so flipping it in one PR reloads the others too.
 */
export const HIDE_WHITESPACE = "viewer.hideWhitespace";

const RING_SIZE = 14;
const RING_STROKE = 2;
const RING_RADIUS = (RING_SIZE - RING_STROKE) / 2;
const RING_LENGTH = 2 * Math.PI * RING_RADIUS;

/** A ring filling with `fraction` (0–1): blue, green once `done`. */
export function ProgressRing({ fraction, done }: { fraction: number; done: boolean }) {
  const center = RING_SIZE / 2;
  return (
    <svg
      width={RING_SIZE}
      height={RING_SIZE}
      viewBox={`0 0 ${RING_SIZE} ${RING_SIZE}`}
      aria-hidden="true"
      className="-rotate-90"
    >
      <circle
        cx={center}
        cy={center}
        r={RING_RADIUS}
        fill="none"
        strokeWidth={RING_STROKE}
        className="stroke-fg/15"
      />
      <circle
        cx={center}
        cy={center}
        r={RING_RADIUS}
        fill="none"
        strokeWidth={RING_STROKE}
        strokeLinecap={fraction > 0 && !done ? "round" : "butt"}
        strokeDasharray={RING_LENGTH}
        strokeDashoffset={RING_LENGTH * (1 - fraction)}
        className={clsx(
          "transition-[stroke-dashoffset] duration-200",
          done ? "stroke-success" : "stroke-accent",
        )}
      />
    </svg>
  );
}

/**
 * The PR's progress, "4 files left ◯ 86%": the files not fully viewed yet, then a ring filling
 * with viewed (applied) hunks and their share. Hovering or focusing it shows the details: viewed
 * hunks, files left and the lines of the changes not applied yet.
 */
export function ReviewMeter({ progress }: { progress: ReviewProgressSummary }) {
  const { hunks, files, left } = progress;
  const [anchor, setAnchor] = useState<HTMLElement | null>(null);
  const done = hunks.total > 0 && hunks.applied === hunks.total;
  const filesLeft = files.total - files.applied;
  const summary = `${hunks.applied}/${hunks.total} viewed hunks`;
  return (
    <>
      <span
        tabIndex={0}
        aria-label={summary}
        className={clsx("flex shrink-0 items-center gap-1.5 rounded-full", focusRing)}
        onPointerEnter={(event) => setAnchor(event.currentTarget)}
        onPointerLeave={() => setAnchor(null)}
        onFocus={(event) => setAnchor(event.currentTarget)}
        onBlur={() => setAnchor(null)}
      >
        <span className={clsx("tabular-nums", filesLeft === 0 ? "text-success" : "text-muted")}>
          {filesLeft === 0
            ? "No files left"
            : `${filesLeft} ${filesLeft === 1 ? "file" : "files"} left`}
        </span>
        <ProgressRing fraction={hunks.total ? hunks.applied / hunks.total : 0} done={done} />
        {/* Rounded down: 100% only once every hunk is viewed. */}
        <span className={clsx("tabular-nums", done ? "text-success" : "text-muted")}>
          {hunks.total ? Math.floor((hunks.applied / hunks.total) * 100) : 0}%
        </span>
      </span>
      {anchor && (
        <AnchoredPopover
          anchor={anchor}
          label="Review progress"
          className="space-y-0.5 px-3 py-2 text-xs tabular-nums"
        >
          <p className={clsx("font-medium", done ? "text-success" : "text-fg")}>{summary}</p>
          {!!progress.agentHunks && (
            <p className="text-subtle">
              {progress.agentHunks === hunks.applied
                ? "All of them marked by a coding agent"
                : `${progress.agentHunks} of them marked by a coding agent`}
            </p>
          )}
          <p className="text-muted">
            {filesLeft === 0
              ? "No files left"
              : `${filesLeft} ${filesLeft === 1 ? "file" : "files"} left`}
          </p>
          {!!progress.noiseFiles && (
            <p className="text-subtle">
              {progress.noiseFiles === 1
                ? "The generated file counts as one hunk"
                : `${progress.noiseFiles} generated files count as one hunk each`}
            </p>
          )}
          {left && !left.done && (
            <p className="font-mono text-muted">
              <span className="text-success">+{left.additions}</span>{" "}
              <span className="text-danger">−{left.deletions}</span>{" "}
              <span className="font-sans">lines left</span>
            </p>
          )}
        </AnchoredPopover>
      )}
    </>
  );
}

const plural = (count: number, one: string, many: string) =>
  `${count} ${count === 1 ? one : many}`;

/**
 * What coding agents marked viewed in this PR, by reason (stories 263–266): a toolbar icon while
 * there is any. Its popover lists each batch with its files: open one to check what the agent
 * marked (it opens at the first change marked), or unmark the whole batch to read it yourself.
 */
export function AgentMarksButton({ marks }: { marks: AgentMarks }) {
  const reveal = useContext(RevealChange);
  const [anchor, setAnchor] = useState<HTMLElement | null>(null);
  const [confirming, setConfirming] = useState<string | null>(null);
  const total = marks.batches.reduce((sum, batch) => sum + batch.blocks, 0);
  const close = () => {
    setAnchor(null);
    setConfirming(null);
  };
  return (
    <>
      <ToolbarIconButton
        label={`Marked viewed by an agent: ${plural(total, "change", "changes")}`}
        aria-haspopup="dialog"
        aria-expanded={!!anchor}
        active
        pressed={!!anchor}
        onClick={(event) => (anchor ? close() : setAnchor(event.currentTarget))}
      >
        <CpuIcon size={14} />
      </ToolbarIconButton>
      {anchor && (
        <AnchoredPopover
          anchor={anchor}
          align="end"
          label="Marked viewed by an agent"
          onDismiss={close}
          className="max-h-[70vh] w-96 space-y-3 overflow-y-auto p-3 text-xs"
        >
          <p className="text-muted">
            A coding agent marked these changes viewed: you haven't read them. Open a few to check;
            unmark a batch to read it yourself.
          </p>
          {marks.batches.map((batch) => (
            <section key={batch.reason} className="space-y-1">
              <div className="flex items-center gap-2">
                <span className="min-w-0 flex-1">
                  <span className="block truncate font-medium text-fg" title={batch.reason}>
                    {batch.reason || "No reason given"}
                  </span>
                  <span className="block tabular-nums text-subtle">
                    {plural(batch.blocks, "change", "changes")} in{" "}
                    {plural(batch.files.length, "file", "files")}
                  </span>
                </span>
                <Button
                  variant={confirming === batch.reason ? "danger" : "secondary"}
                  className="!h-6 !px-2 !text-xs"
                  onClick={() => {
                    if (confirming !== batch.reason) {
                      setConfirming(batch.reason);
                      return;
                    }
                    marks.unmark(batch.reason);
                    setConfirming(null);
                  }}
                >
                  {confirming === batch.reason ? `Unmark ${batch.blocks}` : "Unmark"}
                </Button>
              </div>
              <ul className="max-h-48 overflow-y-auto rounded-md ring-1 ring-inset ring-separator">
                {batch.files.map((file) => {
                  const slash = file.path.lastIndexOf("/");
                  return (
                    <li key={file.path}>
                      <button
                        type="button"
                        disabled={!reveal}
                        title={file.path}
                        className="flex h-6 w-full items-center gap-2 px-2 text-left hover:bg-fg/[0.06] disabled:hover:bg-transparent"
                        onClick={() => {
                          reveal?.(file.path, file.line);
                          close();
                        }}
                      >
                        <span className="min-w-0 flex-1 truncate">
                          <span className="text-fg">{file.path.slice(slash + 1)}</span>{" "}
                          <span className="text-subtle">{file.path.slice(0, slash + 1)}</span>
                        </span>
                        <span className="shrink-0 tabular-nums text-subtle">{file.blocks}</span>
                      </button>
                    </li>
                  );
                })}
              </ul>
            </section>
          ))}
        </AnchoredPopover>
      )}
    </>
  );
}

/**
 * A standalone toolbar icon button, styled like the segmented switches next to it: always on a
 * soft background (darker while `pressed`, e.g. its popover is open), its icon blue while
 * `active`.
 */
export function ToolbarIconButton({
  active = false,
  pressed = false,
  className,
  ...props
}: ComponentProps<typeof IconButton> & { active?: boolean; pressed?: boolean }) {
  return (
    <IconButton
      className={clsx(
        pressed ? "bg-fg/[0.12]" : "bg-fg/[0.06]",
        active && "!text-accent",
        className,
      )}
      {...props}
    />
  );
}

/**
 * One hunk at a time or every hunk in one scroll: a global preference, blue while on. With it on,
 * the stream shows only the current hunk; `j`/`k`, `v` and the footer under the hunk move on.
 */
export function OneHunkToggle() {
  const [on, setOn] = usePreference(ONE_HUNK_AT_A_TIME, false);
  return (
    <ToolbarIconButton
      label="One hunk at a time"
      title="One hunk at a time (h)"
      aria-pressed={on}
      active={on}
      onClick={() => setOn(!on)}
    >
      <FocusCenterIcon size={14} />
    </ToolbarIconButton>
  );
}

/**
 * The viewer's display options, global preferences that apply to every PR: draft comments and
 * private notes inline, and hide whitespace, then the view's own (`children`). The icon turns blue (active)
 * while a choice hides something.
 */
export function ViewOptions({ children }: { children?: ReactNode }) {
  const [hideWhitespace, setHideWhitespace] = usePreference(HIDE_WHITESPACE, false);
  const [showDrafts, setShowDrafts] = usePreference(SHOW_DRAFTS, true);
  const [showNotes, setShowNotes] = usePreference(SHOW_NOTES, true);
  const [anchor, setAnchor] = useState<HTMLElement | null>(null);
  const hiding = hideWhitespace || !showDrafts || !showNotes;
  return (
    <>
      <ToolbarIconButton
        label="View options"
        aria-haspopup="dialog"
        aria-expanded={!!anchor}
        active={hiding}
        pressed={!!anchor}
        onClick={(event) => setAnchor(anchor ? null : event.currentTarget)}
      >
        <SlidersIcon size={14} />
      </ToolbarIconButton>
      {anchor && (
        <AnchoredPopover
          anchor={anchor}
          align="end"
          label="View options"
          onDismiss={() => setAnchor(null)}
          className="w-72 space-y-2.5 p-3"
        >
          <ViewOption
            checked={showDrafts}
            onChange={setShowDrafts}
            label="Draft comments"
            hint="Show your drafts inline. The comment box shows either way."
          />
          <ViewOption
            checked={showNotes}
            onChange={setShowNotes}
            label="Private notes"
            hint="Show your notes, and those coding agents left you, inline."
          />
          <ViewOption
            checked={hideWhitespace}
            onChange={setHideWhitespace}
            label="Hide whitespace"
            hint="Like GitHub's ?w=1: changes that only touch whitespace are hidden. Applying a hunk still applies its whole change block."
          />
          {children}
          <p className="text-2xs text-subtle">Applies to every PR.</p>
        </AnchoredPopover>
      )}
    </>
  );
}

/** One choice of the view options popover. */
export function ViewOption({
  checked,
  onChange,
  label,
  hint,
}: {
  checked: boolean;
  onChange: (checked: boolean) => void;
  label: string;
  hint: string;
}) {
  return (
    <label className="flex items-start gap-2">
      <input
        type="checkbox"
        className="mt-0.5 accent-[rgb(var(--accent))]"
        checked={checked}
        onChange={(event) => onChange(event.target.checked)}
      />
      <span>
        <span className="block text-fg">{label}</span>
        <span className="block text-xs text-muted">{hint}</span>
      </span>
    </label>
  );
}
