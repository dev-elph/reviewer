/** The platform the UI runs on, read once from the webview's user agent (WKWebView on macOS says "Macintosh", WebView2 says "Windows NT"). `navigator` is absent in Node (tests). */
export const IS_MAC: boolean =
  typeof navigator !== "undefined" && /Mac/i.test(navigator.userAgent);

/** One window control's width on Windows (`windowControls.tsx`): Windows 11's caption buttons.
 * The CSS takes it from `--window-controls-width` (`.window-control` in `index.css`). */
export const WINDOW_CONTROL_WIDTH = 46;

/**
 * The room the window controls take at the window's top-right corner: minimize, maximize and close
 * on Windows, which has no native title bar; none on macOS, whose traffic lights sit at the left.
 */
export function windowControlsWidth(mac: boolean = IS_MAC): number {
  return mac ? 0 : 3 * WINDOW_CONTROL_WIDTH;
}

/**
 * `<html data-platform="mac" | "windows">`, for CSS that differs per platform, and
 * `--window-controls-width`: the header that reaches the top-right corner keeps that much free on
 * its right (`index.css`).
 */
export function installPlatformAttribute(): void {
  const root = document.documentElement;
  root.dataset.platform = IS_MAC ? "mac" : "windows";
  root.style.setProperty("--window-controls-width", `${windowControlsWidth()}px`);
}
