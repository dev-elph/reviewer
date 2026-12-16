import React from "react";
import ReactDOM from "react-dom/client";
import App from "./App";
import { ErrorBoundary } from "./components/ErrorBoundary";
import { installContextMenuGuard } from "./components/contextMenuGuard";
import { installModifierTracking } from "./components/modifierKeys";
import { installKeycast } from "./lib/keycast";
import { installPlatformAttribute } from "./lib/platform";
import { applyThemeChoice, storedThemeChoice } from "./lib/theme";
import "./index.css";

// Demo builds only (`VITE_KEYCAST=1`, the showcase video); the regular build leaves it out.
// First, so its key listener runs before any other.
if (import.meta.env.VITE_KEYCAST === "1") installKeycast();
installContextMenuGuard();
installModifierTracking();
installPlatformAttribute();
// Not awaited: a failure must not hold the first render.
void applyThemeChoice(storedThemeChoice());

ReactDOM.createRoot(document.getElementById("root")!).render(
  <React.StrictMode>
    <ErrorBoundary>
      <App />
    </ErrorBoundary>
  </React.StrictMode>,
);
