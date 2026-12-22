/**
 * The theme setting: follow the system, or force light or dark. It is applied to the window
 * (`setTheme`), so the webview reports that scheme and the `prefers-color-scheme` CSS follows by
 * itself; `null` returns to following the OS. The choice is a UI preference in `localStorage`.
 */
import { getCurrentWindow } from "@tauri-apps/api/window";
import { useCallback } from "react";
import { readPreference, usePreference } from "../components/diff/preferences";

export type ThemeChoice = "system" | "light" | "dark";

/** Preference key of the theme choice. */
export const THEME_CHOICE = "appearance.theme";

/** Anything but a known choice means "system". */
export function parseThemeChoice(raw: unknown): ThemeChoice {
  return raw === "light" || raw === "dark" ? raw : "system";
}

/** The window theme for a choice; `null` makes the window follow the OS. */
export function tauriTheme(choice: ThemeChoice): "light" | "dark" | null {
  return choice === "system" ? null : choice;
}

/** Sets the window theme. A failure (no window API, e.g. in tests) is logged, never thrown. */
export async function applyThemeChoice(choice: ThemeChoice): Promise<void> {
  try {
    await getCurrentWindow().setTheme(tauriTheme(choice));
  } catch (error) {
    console.error("could not apply the theme", error);
  }
}

/** The stored choice, read outside React (at startup). */
export function storedThemeChoice(): ThemeChoice {
  return parseThemeChoice(readPreference(THEME_CHOICE, "system"));
}

/** The choice and its setter: persists it and applies it at once. */
export function useThemeChoice(): [ThemeChoice, (choice: ThemeChoice) => void] {
  const [raw, setRaw] = usePreference(THEME_CHOICE, "system");
  const set = useCallback(
    (choice: ThemeChoice) => {
      setRaw(choice);
      void applyThemeChoice(choice);
    },
    [setRaw],
  );
  return [parseThemeChoice(raw), set];
}
