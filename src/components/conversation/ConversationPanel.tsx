import clsx from "clsx";
import { RelativeTime } from "../RelativeTime";
import { useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import {
  core,
  type Conversation,
  type ConversationItem,
  type FollowedPr,
  type PullRequestThreads,
  type Thread,
} from "../../lib/core";
import { originLines } from "../threads/format";
import { PathLocation, ThreadCard } from "../threads/ThreadCard";
import { PendingTag } from "../threads/PendingTag";
import { Badge } from "../ui";
import { isCodeRabbitWalkthrough, walkthroughId, walkthroughSummary } from "./coderabbit";
import "./conversation.css";
import { Markdown } from "./Markdown";
import { AddReaction, ReactionPills, onReactionsChanged, useReactions } from "./Reactions";
import { Avatar } from "../avatar/Avatar";
import { CheckCircleFillIcon, ChecklistIcon, FileDiffIcon, HubotIcon } from "@primer/octicons-react";
import { buildTimeline, isBotEntry, type TimelineEntry } from "./timeline";
import { usePreference } from "../diff/preferences";
import { ToolbarIconButton } from "../diff/toolbarControls";
import { isEditable } from "../diff/ReviewStream";

/** Discussions' filters (`b`, `r`): preferences on this Mac, for every PR. */
const HIDE_BOTS = "conversation.hideBots";
const HIDE_RESOLVED = "conversation.hideResolved";

// "Hide bots" was once stored as "1" / "0"; preferences are JSON.
try {
  const raw = window.localStorage.getItem(`reviewer.${HIDE_BOTS}`);
  if (raw === "1" || raw === "0") {
    window.localStorage.setItem(`reviewer.${HIDE_BOTS}`, raw === "1" ? "true" : "false");
  }
} catch {
  // Storage unavailable: nothing to carry over.
}

/** The timeline with the filters applied: bots' entries out, resolved threads out. */
function filterTimeline(
  timeline: TimelineEntry[],
  hideBots: boolean,
  hideResolved: boolean,
): { shown: TimelineEntry[]; bots: number; resolved: number } {
  let bots = 0;
  let resolved = 0;
  const shown: TimelineEntry[] = [];
  for (const entry of timeline) {
    if (hideBots && isBotEntry(entry)) {
      bots += 1;
      continue;
    }
    if (!hideResolved) {
      shown.push(entry);
      continue;
    }
    const threads = entry.threads.filter((thread) => !thread.isResolved);
    resolved += entry.threads.length - threads.length;
    // A review known only by its threads goes when they all do; one with a summary or verdict stays.
    if (entry.kind === "threads" && threads.length === 0) continue;
    shown.push({ ...entry, threads });
  }
  return { shown, bots, resolved };
}

function hiddenText(bots: number, resolved: number): string | null {
  const parts = [
    bots > 0 && `${bots} bot ${bots === 1 ? "item" : "items"}`,
    resolved > 0 && `${resolved} resolved ${resolved === 1 ? "thread" : "threads"}`,
  ].filter(Boolean);
  return parts.length > 0 ? `${parts.join(" and ")} hidden` : null;
}

export type ConversationState =
  | { state: "loading" }
  | { state: "ready"; conversation: Conversation }
  | { state: "error"; message: string };

const CHANGED = "reviewer:conversation-changed";

/** The core refreshed a conversation outside a sync (a comment sent now, ticket 18). */
export function notifyConversationChanged() {
  window.dispatchEvent(new Event(CHANGED));
}

/** The cached conversation of a followed PR; reloads after a sync touched the PR. */
export function useConversation(pr: FollowedPr): ConversationState {
  const [loaded, setLoaded] = useState<ConversationState>({ state: "loading" });
  const [reloads, setReloads] = useState(0);
  useEffect(() => onReactionsChanged(() => setReloads((n) => n + 1)), []);
  useEffect(() => {
    const reload = () => setReloads((n) => n + 1);
    window.addEventListener(CHANGED, reload);
    return () => window.removeEventListener(CHANGED, reload);
  }, []);
  useEffect(() => {
    let current = true;
    core.conversation(pr.repositoryId, pr.number).then(
      (conversation) => current && setLoaded({ state: "ready", conversation }),
      (error: { message?: string }) =>
        current &&
        setLoaded({
          state: "error",
          message: error?.message ?? "Couldn't load the conversation.",
        }),
    );
    return () => {
      current = false;
    };
  }, [pr.repositoryId, pr.number, pr.lastSyncedAt, pr.updatedAt, reloads]);
  return loaded;
}

/** Reviews, comments and review threads (the description doesn't count), for the
 * Discussions tab's count. */
export function conversationCount(
  loaded: ConversationState,
  threads: PullRequestThreads | null,
): number | null {
  if (loaded.state !== "ready") return null;
  const items = loaded.conversation.items.filter((item) => item.kind !== "description").length;
  return items + (threads ? threads.placed.length + threads.outdated.length : 0);
}

function useOnline(): boolean {
  const [online, setOnline] = useState(() => navigator.onLine);
  useEffect(() => {
    const update = () => setOnline(navigator.onLine);
    window.addEventListener("online", update);
    window.addEventListener("offline", update);
    return () => {
      window.removeEventListener("online", update);
      window.removeEventListener("offline", update);
    };
  }, []);
  return online;
}

/**
 * The conversation of a followed PR as a full-height view (the Discussions tab), laid out like
 * GitHub's Conversation tab: top-level comments, review summaries and review threads in time
 * order, each thread under the review it came with and showing the code it was written on (see
 * `timeline.ts`). GitHub-flavoured markdown, bots marked, CodeRabbit's walkthrough collapsed and a
 * "Show bots" (`b`) and "Show resolved" (`r`) toggles, like the Changes toolbar's (blue while shown). The description
 * comes first unless `showDescription` is off (the Overview tab shows it). Everything comes from
 * the local cache; sync refreshes it.
 */
export function ConversationView({
  loaded,
  showDescription = true,
  threads = null,
  onReply,
  onShowInCode,
  active = false,
}: {
  loaded: ConversationState;
  /** Shown and in front: `b` and `r` toggle the filters. */
  active?: boolean;
  showDescription?: boolean;
  /** The PR's review threads (placed and outdated); null while loading. */
  threads?: Thread[] | null;
  /** Reply on a thread (the outbox). */
  onReply?: (thread: Thread) => void;
  /** Goes to a thread in the Changes tab. */
  onShowInCode?: (thread: Thread) => void;
}) {
  const [hideBots, setHideBots] = usePreference(HIDE_BOTS, false);
  const [hideResolved, setHideResolved] = usePreference(HIDE_RESOLVED, false);
  const online = useOnline();
  const conversation = loaded.state === "ready" ? loaded.conversation : null;
  const items = conversation?.items ?? [];
  const description = showDescription
    ? items.find((item) => item.kind === "description")
    : undefined;
  const walkthrough = walkthroughId(items);
  const timeline = useMemo(() => buildTimeline(items, threads ?? []), [items, threads]);
  const { shown, bots, resolved } = useMemo(
    () => filterTimeline(timeline, hideBots, hideResolved),
    [timeline, hideBots, hideResolved],
  );
  const hidden = hiddenText(bots, resolved);

  // `b`: Hide bots; `r`: Hide resolved. In the capture phase, so `r` here toggles the filter
  // rather than replying to the thread under the pointer (the Changes tab's `r`).
  const toggles = useRef({ hideBots, hideResolved, setHideBots, setHideResolved });
  toggles.current = { hideBots, hideResolved, setHideBots, setHideResolved };
  useEffect(() => {
    if (!active) return;
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.defaultPrevented || event.isComposing || isEditable(event.target)) return;
      if (event.metaKey || event.ctrlKey || event.altKey || event.shiftKey) return;
      const current = toggles.current;
      if (event.key === "b") {
        event.preventDefault();
        current.setHideBots(!current.hideBots);
      } else if (event.key === "r") {
        event.preventDefault();
        current.setHideResolved(!current.hideResolved);
      }
    };
    window.addEventListener("keydown", onKeyDown, true);
    return () => window.removeEventListener("keydown", onKeyDown, true);
  }, [active]);
  /** Threads whose folded state the reader flipped (resolved ones start folded). */
  const [flipped, setFlipped] = useState<ReadonlySet<string>>(() => new Set());
  const threadCards = (list: Thread[]) =>
    list.length > 0 && (
      <div className="space-y-2 px-4 pb-4">
        {list.map((thread) => (
          <ThreadCard
            key={thread.id}
            thread={thread}
            collapsed={thread.isResolved !== flipped.has(thread.id)}
            onToggle={() =>
              setFlipped((current) => {
                const next = new Set(current);
                if (next.has(thread.id)) next.delete(thread.id);
                else next.add(thread.id);
                return next;
              })
            }
            location={<PathLocation path={thread.origin.path} where={originLines(thread)} />}
            onReply={onReply}
            onShowInCode={onShowInCode}
            snippet
          />
        ))}
      </div>
    );

  return (
    <section aria-label="Discussions" className="flex h-full min-h-0 flex-col">
      <div className="flex h-9 shrink-0 items-center gap-2 border-b border-separator px-4 text-xs text-muted">
        {!online && <Badge tone="warning">Offline</Badge>}
        {conversation?.fetchedAt ? (
          <RelativeTime
            at={conversation.fetchedAt}
            prefix={online ? "Last synced " : "Showing the cached conversation from "}
          />
        ) : (
          <span>Not synced yet</span>
        )}
        {hidden && <span className="min-w-0 truncate">· {hidden}</span>}
        <div className="ml-auto flex shrink-0 items-center gap-1">
          <ToolbarIconButton
            label="Show resolved (r)"
            aria-pressed={!hideResolved}
            active={!hideResolved}
            onClick={() => setHideResolved(!hideResolved)}
          >
            <ChecklistIcon size={14} />
          </ToolbarIconButton>
          <ToolbarIconButton
            label="Show bots (b)"
            aria-pressed={!hideBots}
            active={!hideBots}
            onClick={() => setHideBots(!hideBots)}
          >
            <HubotIcon size={14} />
          </ToolbarIconButton>
        </div>
      </div>
      <div className="page-scroll min-h-0 flex-1">
        <div className="mx-auto max-w-3xl px-4 py-5">
          {loaded.state === "loading" && <p className="text-muted">Loading…</p>}
          {loaded.state === "error" && <p className="text-danger">{loaded.message}</p>}
          {description && (
            <div className="mb-5">
              <Entry item={description} collapsible={false} />
            </div>
          )}
          {loaded.state === "ready" && shown.length === 0 && (
            <p className="text-muted">
              {hidden ? "Nothing else to show: the rest is hidden." : "No reviews or comments yet."}
            </p>
          )}
          <ol>
          {shown.map((entry, index) => (
            <TimelineItem
              key={entry.key}
              login={(entry.kind === "item" ? entry.item.author : entry.author) ?? "ghost"}
              last={index === shown.length - 1}
            >
              {entry.kind === "item" ? (
                <Entry
                  item={entry.item}
                 
                  collapsible={
                    entry.item.id === walkthrough && isCodeRabbitWalkthrough(entry.item)
                  }
                >
                  {threadCards(entry.threads)}
                </Entry>
              ) : (
                <section className="overflow-hidden rounded-xl bg-raised ring-1 ring-fg/[0.07]">
                  <header className={clsx(HEADER, "border-b border-fg/[0.06] bg-fg/[0.025]")}>
                    <span className="font-semibold">{entry.author ?? "ghost"}</span>
                    {entry.isBot && <BotTag />}
                    <span className="text-muted">
                      {/* Your pending review (story 235): only you see it until it's published. */}
                      {entry.threads.every((thread) => thread.pending)
                        ? "started a review"
                        : "reviewed"}{" "}
                      ·{" "}
                      {entry.threads.length === 1
                        ? "1 comment"
                        : `${entry.threads.length} comments`}
                    </span>
                    {entry.threads.every((thread) => thread.pending) && <PendingTag />}
                    <RelativeTime className="text-subtle" at={entry.at} prefix="· " />
                  </header>
                  <div className="pt-3">{threadCards(entry.threads)}</div>
                </section>
              )}
            </TimelineItem>
          ))}
          </ol>
        </div>
      </div>
    </section>
  );
}

/** A card's header: who, what and when, on a strip of its own above the body. */
const HEADER = "flex min-h-10 items-center gap-1.5 px-4 py-2 text-sm";

/** Marks an author that's a bot (CodeRabbit, Dependabot…). */
function BotTag() {
  return (
    <span className="rounded-full border border-separator px-1.5 text-2xs font-medium leading-4 text-muted">
      bot
    </span>
  );
}

/** A card's frame and header tint: the description, an approval and a change request stand out. */
function toneOf(item: ConversationItem): { ring: string; header: string } {
  if (item.kind === "description") return { ring: "ring-accent/30", header: "bg-accent/[0.06]" };
  if (item.kind === "review" && item.state === "APPROVED") {
    return { ring: "ring-success/35", header: "bg-success/[0.07]" };
  }
  if (item.kind === "review" && item.state === "CHANGES_REQUESTED") {
    return { ring: "ring-danger/35", header: "bg-danger/[0.07]" };
  }
  return { ring: "ring-fg/[0.07]", header: "bg-fg/[0.025]" };
}

/** What an entry's author did, as a few words after their name. */
function verbOf(item: ConversationItem): { text: string; icon?: ReactNode } {
  if (item.kind === "description") return { text: "opened this pull request" };
  if (item.kind === "comment") return { text: "commented" };
  switch (item.state) {
    case "APPROVED":
      return {
        text: "approved",
        icon: <CheckCircleFillIcon size={14} className="shrink-0 text-success" />,
      };
    case "CHANGES_REQUESTED":
      return {
        text: "requested changes",
        icon: <FileDiffIcon size={14} className="shrink-0 text-danger" />,
      };
    case "DISMISSED":
      return { text: "reviewed (dismissed)" };
    default:
      return { text: "reviewed" };
  }
}

/** One step of the timeline: the author's avatar on the rail, then the card. */
function TimelineItem({
  login,
  last,
  children,
}: {
  login: string;
  last: boolean;
  children: ReactNode;
}) {
  return (
    <li className="relative flex gap-3 pb-5">
      {!last && (
        <span aria-hidden="true" className="absolute bottom-0 left-4 top-10 w-px bg-fg/[0.08]" />
      )}
      <Avatar login={login} size={32} title="" className="relative shrink-0" />
      <div className="min-w-0 flex-1">{children}</div>
    </li>
  );
}

function Entry({
  item,
  collapsible,
  children,
}: {
  item: ConversationItem;
  /** CodeRabbit's walkthrough: one line until expanded. */
  collapsible: boolean;
  /** Under the body: a review's threads. */
  children?: ReactNode;
}) {
  const [expanded, setExpanded] = useState(false);
  const collapsed = collapsible && !expanded;
  const body = item.body.trim();
  const verb = verbOf(item);
  const reactions = useReactions(item.id, item.reactions);
  // As on GitHub: a review is reacted to through its summary, so one without text has none.
  const reactable = item.kind === "comment" || (item.kind === "review" && body.length > 0);
  const tone = toneOf(item);
  const showsBody = collapsed || body.length > 0;
  const showsReactions = item.kind !== "description" && reactions.shown.length > 0;
  const below = showsBody || showsReactions || !!children;

  return (
    <section
      className={clsx("group/entry overflow-hidden rounded-xl bg-raised ring-1", tone.ring)}
    >
      <header className={clsx(HEADER, below && "border-b border-fg/[0.06]", tone.header)}>
        <span className="font-semibold">{item.author ?? "ghost"}</span>
        {item.isBot && <BotTag />}
        {verb.icon}
        <span className="text-muted">{verb.text}</span>
        {collapsible && <span className="text-muted">· walkthrough</span>}
        <RelativeTime className="text-subtle" at={item.at} prefix="· " />
        <span className="ml-auto flex items-center gap-1">
          {reactable && reactions.shown.length === 0 && (
            <AddReaction
              state={reactions}
              className="opacity-0 transition-opacity focus-visible:opacity-100 group-hover/entry:opacity-100"
            />
          )}
          {collapsible && (
            <button
              type="button"
              className="text-xs text-accent hover:underline"
              aria-expanded={expanded}
              onClick={() => setExpanded(!expanded)}
            >
              {expanded ? "Collapse" : "Expand"}
            </button>
          )}
        </span>
      </header>
      {collapsed ? (
        <p className="truncate px-4 py-3 text-muted">{walkthroughSummary(item.body)}</p>
      ) : body ? (
        <div className="px-4 py-3">
          <Markdown>{body}</Markdown>
        </div>
      ) : null}
      {item.kind !== "description" && (
        <ReactionPills
          state={reactions}
          className={clsx("px-4 pb-3", !showsBody && "pt-3")}
        />
      )}
      {children && (
        <div className={clsx(!showsBody && !showsReactions && "pt-3")}>{children}</div>
      )}
    </section>
  );
}
