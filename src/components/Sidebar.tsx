/**
 * The sidebar: Home and Repositories, followed PRs (as stack trees), and the footer (sync, a newer
 * version of Reviewer when there is one, drafts, settings).
 * Repositories are managed on the Repositories page (⌘0; ⌘1–⌘9 open one, and holding ⌘ shows
 * their numbers on the groups of followed PRs). Its width is dragged at its right edge and
 * remembered on this Mac (double-click the edge for the default). It collapses (its toggle, or ⌘⇧S)
 * to a narrow rail of icons, to leave the review more room; that's remembered too.
 * The title bar runs across the window above it: its share over the sidebar holds the traffic
 * lights (and the toggle at its end), then the view's header carries on. Folded, the traffic
 * lights reach over the start of the view's header, which makes room for them through
 * `--titlebar-inset` (see `.titlebar-start`).
 */
import clsx from "clsx";
import { useEffect, useRef, useState } from "react";
import type { PointerEvent, ReactNode } from "react";
import type { FollowedPr, GitHubStatus, Repository, SyncProgress } from "../lib/core";
import { DraftsFooterButton } from "./drafts/DraftsButtons";
import { FollowedPrsSection, type PrKey } from "./prs/FollowedPrsSection";
import { SyncFooter, SyncRailButton } from "./prs/sync";
import { UpdateFooterButton } from "./updates/UpdateButton";
import { GearIcon, HomeIcon, RepoIcon } from "@primer/octicons-react";
import { SidebarIcon } from "./diff/icons";
import { usePreference } from "./diff/preferences";
import { IconButton, Kbd, focusRing } from "./ui";
import { useWindowWidth } from "./useWidth";

export function Sidebar({
  repositories,
  homeOpen,
  onOpenHome,
  repositoriesOpen,
  onOpenRepositories,
  settingsOpen,
  onOpenSettings,
  followed,
  selectedPr,
  onSelectPr,
  onFollowPr,
  sync,
  githubStatus,
  onSyncNow,
}: {
  repositories: Repository[] | null;
  /** The home screen is showing. */
  homeOpen: boolean;
  onOpenHome: () => void;
  /** The Repositories page is showing. */
  repositoriesOpen: boolean;
  onOpenRepositories: () => void;
  settingsOpen: boolean;
  onOpenSettings: () => void;
  followed: FollowedPr[] | null;
  selectedPr: PrKey | null;
  onSelectPr: (pr: PrKey) => void;
  onFollowPr?: (pr: PrKey) => Promise<void>;
  /** The background sync of followed PRs, shown in the footer. */
  sync: SyncProgress | null;
  githubStatus: GitHubStatus | null;
  onSyncNow: () => void;
}) {
  const [collapsedPreference, setCollapsedPreference] = usePreference(SIDEBAR_COLLAPSED, false);
  // In a narrow window the sidebar folds to its rail on its own, leaving the review room; opening
  // it there lasts until the window is wide again, and the preference stays as it was.
  const narrow = useWindowWidth() < NARROW_BELOW;
  const [openWhileNarrow, setOpenWhileNarrow] = useState(false);
  useEffect(() => {
    if (!narrow) setOpenWhileNarrow(false);
  }, [narrow]);
  const collapsed = narrow ? !openWhileNarrow : collapsedPreference;
  const setCollapsed = (value: boolean) =>
    narrow ? setOpenWhileNarrow(!value) : setCollapsedPreference(value);
  const [savedWidth, setSavedWidth] = usePreference(SIDEBAR_WIDTH, DEFAULT_WIDTH);
  /** While dragging the edge: the width shown, saved on release. */
  const [dragWidth, setDragWidth] = useState<number | null>(null);
  const width = clampWidth(dragWidth ?? savedWidth);

  // ⌘⇧S: show or hide the sidebar (with ⌘⇧D for the drafts panel and ⌘⇧L for the outline).
  useEffect(() => {
    const onKeyDown = (event: globalThis.KeyboardEvent) => {
      if (event.defaultPrevented || event.isComposing) return;
      if (event.metaKey && event.shiftKey && !event.ctrlKey && !event.altKey && event.key.toLowerCase() === "s") {
        event.preventDefault();
        setCollapsed(!collapsed);
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
    // `setCollapsed` follows `narrow`.
  }, [collapsed, narrow, setCollapsedPreference]);

  // Folded, the traffic lights reach over the start of the view's header: it leaves them room.
  useEffect(() => {
    document.documentElement.style.setProperty(
      "--titlebar-inset",
      // Over the header's own 1rem of padding.
      collapsed ? `${TRAFFIC_LIGHTS_END - RAIL_WIDTH - 16}px` : "0px",
    );
  }, [collapsed]);

  if (collapsed) {
    return (
      <aside className="relative z-20 flex h-full shrink-0 flex-col" style={{ width: RAIL_WIDTH }}>
        {/* The title bar's start (the traffic lights), as the view's header; drags the window. */}
        <div data-tauri-drag-region className="titlebar shrink-0 border-b border-separator bg-window" />
        <div className="flex min-h-0 flex-1 flex-col items-center border-r border-separator bg-sidebar">
          <div className="flex flex-col items-center gap-1 pt-2">
            <RailButton label="Home (⌘⇧H)" current={homeOpen} onClick={onOpenHome}>
              <HomeIcon size={16} />
            </RailButton>
            <RailButton
              label="Repositories (⌘0)"
              current={repositoriesOpen}
              onClick={onOpenRepositories}
            >
              <RepoIcon size={16} />
            </RailButton>
            <IconButton
              label="Show sidebar (⌘⇧S)"
              onClick={() => setCollapsed(false)}
              className="h-8 w-8"
            >
              <SidebarIcon width={16} height={16} />
            </IconButton>
          </div>
          <div data-tauri-drag-region className="w-full flex-1" />
          <div className="flex flex-col items-center gap-1 pb-3">
            <SyncRailButton progress={sync} githubStatus={githubStatus} onSyncNow={onSyncNow} />
            <UpdateFooterButton compact />
            <DraftsFooterButton followed={followed} compact />
            <RailButton label="Settings (⌘,)" current={settingsOpen} onClick={onOpenSettings}>
              <GearIcon size={16} />
            </RailButton>
          </div>
        </div>
      </aside>
    );
  }

  return (
    <aside className="relative z-20 flex h-full shrink-0 flex-col" style={{ width }}>
      {/* The title bar's share over the sidebar: the traffic lights, and the toggle at its end. It
          carries on as the view's header; drags the window. */}
      <div
        data-tauri-drag-region
        className="titlebar flex shrink-0 items-center justify-end border-b border-separator bg-window pr-2"
      >
        <IconButton label="Hide sidebar (⌘⇧S)" onClick={() => setCollapsed(true)}>
          <SidebarIcon />
        </IconButton>
      </div>
      <div className="flex min-h-0 flex-1 flex-col border-r border-separator bg-sidebar">
        <div className="px-2 pb-1 pt-2">
          <NavRow
            label="Home"
            shortcut="⌘⇧H"
            icon={<HomeIcon size={14} />}
            current={homeOpen}
            onClick={onOpenHome}
          />
          <NavRow
            label="Repositories"
            shortcut="⌘0"
            icon={<RepoIcon size={14} />}
            current={repositoriesOpen}
            onClick={onOpenRepositories}
          />
        </div>

        <nav className="flex-1 overflow-y-auto px-2 pb-3 pt-2" aria-label="Sidebar">
          <SidebarSection title="Followed PRs">
            <FollowedPrsSection
              followed={followed}
              repositories={repositories}
              selected={settingsOpen || homeOpen || repositoriesOpen ? null : selectedPr}
              onSelect={onSelectPr}
              onFollow={onFollowPr}
            />
          </SidebarSection>
        </nav>

        <div className="border-t border-separator p-2">
          <SyncFooter progress={sync} githubStatus={githubStatus} onSyncNow={onSyncNow} />
          <UpdateFooterButton />
          <DraftsFooterButton followed={followed} />
          <NavRow
            label="Settings"
            shortcut="⌘,"
            icon={<GearIcon size={14} />}
            current={settingsOpen}
            onClick={onOpenSettings}
          />
        </div>
      </div>
      <ResizeEdge
        width={width}
        onDrag={setDragWidth}
        onDone={(final) => {
          setSavedWidth(clampWidth(final));
          setDragWidth(null);
        }}
      />
    </aside>
  );
}

const SIDEBAR_COLLAPSED = "sidebar.collapsed";
/** The folded rail: its icons and a margin either side. */
const RAIL_WIDTH = 48;
/** Where the view's header can start its content, clear of the traffic lights. */
const TRAFFIC_LIGHTS_END = 84;
/** Below this window width the sidebar folds to its rail on its own. */
const NARROW_BELOW = 1100;
const SIDEBAR_WIDTH = "sidebar.width";
const DEFAULT_WIDTH = 256;
const MIN_WIDTH = 200;
const MAX_WIDTH = 560;

function clampWidth(width: number): number {
  return Math.round(Math.min(MAX_WIDTH, Math.max(MIN_WIDTH, width)));
}

/** The sidebar's right edge: drag to resize, double-click for the default width. */
function ResizeEdge({
  width,
  onDrag,
  onDone,
}: {
  width: number;
  onDrag: (width: number) => void;
  onDone: (width: number) => void;
}) {
  const start = useRef<{ x: number; width: number } | null>(null);
  const last = useRef(width);
  const onPointerDown = (event: PointerEvent<HTMLDivElement>) => {
    if (event.button !== 0) return;
    event.preventDefault();
    event.currentTarget.setPointerCapture(event.pointerId);
    start.current = { x: event.clientX, width };
    last.current = width;
  };
  const onPointerMove = (event: PointerEvent<HTMLDivElement>) => {
    if (!start.current) return;
    last.current = clampWidth(start.current.width + event.clientX - start.current.x);
    onDrag(last.current);
  };
  const end = () => {
    if (!start.current) return;
    start.current = null;
    onDone(last.current);
  };
  return (
    <div
      role="separator"
      aria-orientation="vertical"
      aria-label="Resize the sidebar"
      title="Drag to resize; double-click for the default width"
      className="absolute -right-[3px] top-0 z-10 h-full w-[6px] cursor-col-resize transition-colors hover:bg-accent/30"
      onPointerDown={onPointerDown}
      onPointerMove={onPointerMove}
      onPointerUp={end}
      onPointerCancel={end}
      onDoubleClick={() => onDone(DEFAULT_WIDTH)}
    />
  );
}

/** A place to go, as a row of the sidebar: Home, Repositories, Settings. */
function NavRow({
  label,
  shortcut,
  icon,
  current,
  onClick,
}: {
  label: string;
  shortcut: string;
  icon: ReactNode;
  current: boolean;
  onClick: () => void;
}) {
  return (
    <button
      type="button"
      onClick={onClick}
      title={`${label} (${shortcut})`}
      aria-current={current ? "page" : undefined}
      className={clsx(
        "flex h-7 w-full items-center gap-2 rounded-md px-2 text-left",
        current ? "bg-accent/20" : "hover:bg-fg/[0.08]",
        focusRing,
      )}
    >
      <span className={clsx("flex w-3.5 justify-center", current ? "text-accent" : "text-muted")}>
        {icon}
      </span>
      <span className="flex-1">{label}</span>
      <Kbd>{shortcut}</Kbd>
    </button>
  );
}

/** An icon button of the collapsed sidebar's rail. */
function RailButton({
  label,
  current,
  onClick,
  children,
}: {
  label: string;
  current: boolean;
  onClick: () => void;
  children: ReactNode;
}) {
  return (
    <IconButton
      label={label}
      aria-current={current ? "page" : undefined}
      onClick={onClick}
      className={clsx("h-8 w-8", current && "bg-accent/15 text-fg")}
    >
      {children}
    </IconButton>
  );
}

function SidebarSection({
  title,
  action,
  children,
}: {
  title: string;
  action?: ReactNode;
  children: ReactNode;
}) {
  return (
    <section className="mt-4 first:mt-0">
      <div className="flex h-6 items-center justify-between pl-2 pr-1">
        <h2 className="text-xs font-semibold text-subtle">{title}</h2>
        {action}
      </div>
      <div className="mt-0.5">{children}</div>
    </section>
  );
}


