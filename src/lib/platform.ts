/** The platform the UI runs on, read once from the webview's user agent (WKWebView on macOS says "Macintosh", WebView2 says "Windows NT"). `navigator` is absent in Node (tests). */
export const IS_MAC: boolean =
  typeof navigator !== "undefined" && /Mac/i.test(navigator.userAgent);

/** `<html data-platform="mac" | "windows">`, for CSS that differs per platform. */
export function installPlatformAttribute(): void {
  document.documentElement.dataset.platform = IS_MAC ? "mac" : "windows";
}
