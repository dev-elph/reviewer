/**
 * The title bar: one header across the window, above the sidebar and the view. It's 32px, so the
 * traffic lights sit centred in it, and holds the traffic lights, the sidebar toggle right after
 * them, then the shown view's header: each view sends its header here with `<TitleBarContent>`
 * (only while it's the one shown). The Drafts and triage panels keep their own headers, level with
 * it. Buttons in the title bar are compact (`.titlebar` in `index.css`).
 */
import clsx from "clsx";
import { createContext, forwardRef, useContext, type ReactNode } from "react";
import { createPortal } from "react-dom";
import { SidebarIcon } from "./diff/icons";
import { IconButton } from "./ui";

const Slot = createContext<HTMLElement | null>(null);

/** Gives views the title bar's slot for their headers. */
export const TitleBarSlot = Slot.Provider;

/** Room for the traffic lights (they end about 68px in). */
const TRAFFIC_LIGHTS = 74;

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
      className="titlebar flex shrink-0 items-center border-b border-separator bg-window"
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
      className={clsx("flex h-full min-w-0 flex-1 items-center gap-2 pl-2 pr-4", className)}
    >
      {children}
    </div>,
    slot,
  );
});
