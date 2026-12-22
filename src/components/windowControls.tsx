/**
 * The window controls on Windows: minimize, maximize or restore, and close, at the window's
 * top-right corner. The window has no native title bar there (`tauri.windows.conf.json`), so the
 * page draws them, with Windows 11's sizes, glyphs and colours (`.window-control` in `index.css`).
 * They lie over whichever header reaches the corner (the title bar, a panel's, the symbol
 * viewer's), which keeps `--window-controls-width` free on its right. macOS keeps its traffic
 * lights and renders none of this.
 *
 * On Windows 11 a transparent native window covers the maximize button (`tauri-plugin-snap-layout`,
 * registered in `src-tauri/src/lib.rs`) so that hovering it offers Snap Layouts. That window takes
 * the button's clicks (it maximizes and restores the window itself) and marks the button
 * `.is-hovered` while the pointer is over it, since the page sees no hover there; it shows no
 * pressed state. On Windows 10 the plugin does nothing and the button works as a plain button.
 *
 * Mounted outside the app's error boundary (`main.tsx`), so a page that failed to draw can still
 * be closed. Like Windows' own, the buttons aren't in the tab order and don't take focus.
 */
import { getCurrentWindow } from "@tauri-apps/api/window";
import { useEffect, useState, type ReactNode } from "react";

/** The maximize button's `id`: the Snap Layouts overlay follows it (`MAXIMIZE_BUTTON_ID` in
 * `src-tauri/src/lib.rs`). */
export const MAXIMIZE_BUTTON_ID = "window-maximize";

/** Glyphs of the "Segoe Fluent Icons" font (Windows 11), the same code points as
 * "Segoe MDL2 Assets" (Windows 10). */
const MINIMIZE_GLYPH = "\uE921";
const MAXIMIZE_GLYPH = "\uE922";
const RESTORE_GLYPH = "\uE923";
const CLOSE_GLYPH = "\uE8BB";

/**
 * Whether a press landed on the window controls. Panels that close on a press outside them (the
 * Drafts panel over the content, the viewer's panel over the code) ignore these: minimizing or
 * closing the window isn't a press in the page. Menus and click popovers still close, as Windows'
 * own do when a caption button is pressed (they also close as the window loses focus or resizes).
 */
export function isWindowControl(target: EventTarget | null): boolean {
  return Boolean((target as Element | null)?.closest?.("[data-window-controls]"));
}

/** The middle button: maximize, or restore while the window is maximized. */
export function maximizeButton(maximized: boolean): { label: string; glyph: string } {
  return maximized
    ? { label: "Restore", glyph: RESTORE_GLYPH }
    : { label: "Maximize", glyph: MAXIMIZE_GLYPH };
}

export function WindowControls() {
  const [maximized, setMaximized] = useState(false);
  // Windows dims the glyphs of a window that isn't the active one.
  const [focused, setFocused] = useState(() => document.hasFocus());

  useEffect(() => {
    const appWindow = getCurrentWindow();
    let live = true;
    const readMaximized = () =>
      appWindow.isMaximized().then(
        (value) => live && setMaximized(value),
        () => {},
      );
    void readMaximized();
    // Maximizing, restoring and snapping all resize the window. A live resize sends a stream of
    // events: one read per frame is enough.
    let frame: number | null = null;
    const onResized = () => {
      if (frame !== null) return;
      frame = requestAnimationFrame(() => {
        frame = null;
        void readMaximized();
      });
    };
    const listeners = [
      appWindow.onResized(onResized),
      appWindow.onFocusChanged(({ payload }) => live && setFocused(payload)),
      // The Snap Layouts overlay is placed in physical pixels from the button's place in the
      // page, which it measures again on `resize`. Moving to a screen with another scale keeps
      // the page's size, so the page may see no resize: send one.
      appWindow.onScaleChanged(() => window.dispatchEvent(new Event("resize"))),
    ];
    return () => {
      live = false;
      if (frame !== null) cancelAnimationFrame(frame);
      for (const listener of listeners) {
        void listener.then(
          (unlisten) => unlisten(),
          () => {},
        );
      }
    };
  }, []);

  const middle = maximizeButton(maximized);
  return (
    <div className="window-controls" data-window-controls data-inactive={focused ? undefined : ""}>
      <WindowControl
        label="Minimize"
        glyph={MINIMIZE_GLYPH}
        onClick={() => getCurrentWindow().minimize()}
      />
      <WindowControl
        id={MAXIMIZE_BUTTON_ID}
        label={middle.label}
        glyph={middle.glyph}
        onClick={() => getCurrentWindow().toggleMaximize()}
      />
      <WindowControl
        label="Close"
        glyph={CLOSE_GLYPH}
        className="window-control-close"
        onClick={() => getCurrentWindow().close()}
      />
    </div>
  );
}

function WindowControl({
  id,
  label,
  glyph,
  className,
  onClick,
}: {
  id?: string;
  label: string;
  glyph: ReactNode;
  className?: string;
  onClick: () => Promise<void>;
}) {
  return (
    <button
      type="button"
      id={id}
      tabIndex={-1}
      aria-label={label}
      title={label}
      className={className ? `window-control ${className}` : "window-control"}
      // A press leaves the focus where it was (a text field keeps its caret), as on Windows.
      onMouseDown={(event) => event.preventDefault()}
      onClick={() => void onClick().catch((error) => console.error(`${label} failed`, error))}
    >
      <span aria-hidden="true">{glyph}</span>
    </button>
  );
}
