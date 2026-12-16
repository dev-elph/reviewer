import React from "react";
import ReactDOM from "react-dom/client";
import App from "./App";
import { ErrorBoundary } from "./components/ErrorBoundary";
import { installContextMenuGuard } from "./components/contextMenuGuard";
import { installModifierTracking } from "./components/modifierKeys";
import { installKeycast } from "./lib/keycast";
import { IS_MAC, installPlatformAttribute } from "./lib/platform";
import "./index.css";

// Demo builds only (`VITE_KEYCAST=1`, the showcase video); the regular build leaves it out.
// First, so its key listener runs before any other.
if (import.meta.env.VITE_KEYCAST === "1") installKeycast();
installContextMenuGuard();
installModifierTracking();
installPlatformAttribute();
if (!IS_MAC) installAcceleratorGuard();

/**
 * WebView2's browser accelerators (reload, print, history, its own find bar, ...) would act on
 * the page. None of these combinations edits text, so cancel the default; the event still
 * reaches the app's own handlers (never `stopPropagation`). Ctrl+0..9 stay free: Tauri leaves
 * zoom hotkeys off by default.
 */
function installAcceleratorGuard() {
  const ctrlKeys = new Set(["r", "p", "j", "h", "u", "s", "g", "o", "l", "f"]);
  window.addEventListener(
    "keydown",
    (e) => {
      const k = e.key.toLowerCase();
      const plainCtrl = e.ctrlKey && !e.altKey && !e.metaKey;
      if (e.key === "F5" || (plainCtrl && ctrlKeys.has(k) && (!e.shiftKey || k === "r" || k === "g"))) {
        e.preventDefault();
      }
    },
    true,
  );
}

ReactDOM.createRoot(document.getElementById("root")!).render(
  <React.StrictMode>
    <ErrorBoundary>
      <App />
    </ErrorBoundary>
  </React.StrictMode>,
);
