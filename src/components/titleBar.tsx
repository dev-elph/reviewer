/**
 * The title bar: one header across the window, above the sidebar and the view. It's 32px, so the
 * traffic lights sit centred in it, and holds the traffic lights, the sidebar toggle right after
 * them, then the shown view's header: each view sends its header here with `<TitleBarContent>`
 * (only while it's the one shown). The Drafts and triage panels keep their own headers, level with
 * it. Buttons in the title bar are compact (`.titlebar` in `index.css`).
 *
 * On Windows it is the window's title bar (there is no native one): the window controls
 * (`windowControls.tsx`) lie over the top-right corner, and the title bar keeps their width free at
 * its end while no panel sits beside it (`.titlebar-main` in `index.css`).
 */
import clsx from "clsx";
import { createContext, forwardRef, useContext, type ReactNode } from "react";
import { createPortal } from "react-dom";
import { IS_MAC } from "../lib/platform";
import { SidebarIcon } from "./diff/icons";
import { IconButton } from "./ui";

const Slot = createContext<HTMLElement | null>(null);

/** Gives views the title bar's slot for their headers. */
export const TitleBarSlot = Slot.Provider;

/**
 * Room for the traffic lights. They end about 67px in, and the title bar's items keep one gap,
 * 18px, between what you see of each: the lights, the sidebar toggle's icon, a back button's
 * chevron (`TITLE_BAR_BACK`), the title. The toggle's icon sits 6px into its 24px box
 * (79 + 6 = 67 + 18) and ends 6px before the box's end; the slot's 12px make 18 before a title.
 *
 * Windows has no lights to clear (its window controls are at the right): 6px put the toggle's icon
 * 12px from the edge (6 + 6).
 */
const TRAFFIC_LIGHTS = IS_MAC ? 79 : 6;

/** A back button first in a view's title bar header (`TitleBarContent`): its chevron, 9px into
 * its box, 18px after the toggle's icon (the button takes 9px of the slot's padding back), and
 * the header's 8px gap plus the chevron's 9.5px after it make 18 before the title. */
export const TITLE_BAR_BACK = "-ml-[9px]";

export function TitleBar({
  sidebarCollapsed,
  onToggleSidebar,
  onSlot,
}: {
  sidebarCollapsed: boolean;
  onToggleSidebar: () => void;
  /** The element views put their headers in. */
  onSlot: (slot: HTMLElement | null) => void;
}) {
  return (
    <header
      data-tauri-drag-region
      className="titlebar titlebar-main flex shrink-0 items-center border-b border-separator bg-window"
    >
      <div data-tauri-drag-region className="h-full shrink-0" style={{ width: TRAFFIC_LIGHTS }} />
      <IconButton
        label={sidebarCollapsed ? "Show sidebar (⌘⇧S)" : "Hide sidebar (⌘⇧S)"}
        onClick={onToggleSidebar}
        className="shrink-0"
      >
        <SidebarIcon />
      </IconButton>
      <div ref={onSlot} className="flex h-full min-w-0 flex-1" />
    </header>
  );
}

/**
 * A view's header, shown in the title bar after the sidebar toggle while `active` (a view kept
 * mounted while hidden passes false). Also a drag region of the window.
 */
export const TitleBarContent = forwardRef<
  HTMLDivElement,
  { active?: boolean; className?: string; children: ReactNode }
>(function TitleBarContent({ active = true, className, children }, ref) {
  const slot = useContext(Slot);
  if (!active || !slot) return null;
  return createPortal(
    <div
      ref={ref}
      data-tauri-drag-region
      className={clsx("flex h-full min-w-0 flex-1 items-center gap-2 pl-3 pr-4", className)}
    >
      {children}
    </div>,
    slot,
  );
});
