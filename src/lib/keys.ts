import { IS_MAC } from "./platform";

/** The modifier state of a KeyboardEvent (pure, so tests don't need a DOM). */
export type KeyLike = { metaKey: boolean; ctrlKey: boolean; altKey: boolean; shiftKey: boolean };

/** The command modifier: ⌘ on macOS, Ctrl elsewhere. */
export function isMod(e: KeyLike, mac: boolean = IS_MAC): boolean {
  return mac ? e.metaKey : e.ctrlKey;
}

/** The command modifier alone. */
export function isCommand(e: KeyLike, mac: boolean = IS_MAC): boolean {
  return isMod(e, mac) && !(mac ? e.ctrlKey : e.metaKey) && !e.altKey && !e.shiftKey;
}

/** The command modifier and Shift, nothing else. */
export function isCommandShift(e: KeyLike, mac: boolean = IS_MAC): boolean {
  return isMod(e, mac) && !(mac ? e.ctrlKey : e.metaKey) && !e.altKey && e.shiftKey;
}

/**
 * ⌥⌘ on macOS; elsewhere Alt alone (Ctrl+Alt is AltGr on Polish and other keyboards, so a
 * Ctrl+Alt chord would fire while typing characters).
 */
export function isCommandAlt(e: KeyLike, mac: boolean = IS_MAC): boolean {
  if (mac) return e.metaKey && e.altKey && !e.ctrlKey && !e.shiftKey;
  return e.altKey && !e.ctrlKey && !e.metaKey && !e.shiftKey;
}

// A run of macOS modifier glyphs, then (optionally) the key it is held with.
const CHORD =
  /([⌘⌥⌃⇧]+)(-click(?![A-Za-z])|↵|⌫|[←→↑↓]|(?:Esc|Space|Tab)(?![A-Za-z])|[A-Za-z0-9](?![A-Za-z])|\.|,(?=\)|\s*$))?/g;

const KEY_WORDS: Record<string, string> = { "↵": "Enter", "⌫": "Backspace" };

function chord(modifiers: string, key: string | undefined): string {
  const has = (glyph: string) => modifiers.includes(glyph);
  const parts: string[] = [];
  // ⌥⌘ is the macOS pair for "Alt" (see isCommandAlt); ⌘ alone and ⌃ are Ctrl.
  if (has("⌥") && has("⌘")) parts.push("Alt");
  else {
    if (has("⌘") || has("⌃")) parts.push("Ctrl");
    if (has("⌥")) parts.push("Alt");
  }
  if (has("⇧")) parts.push("Shift");
  const head = parts.join("+");
  if (!key) return head;
  if (key === "-click") return `${head}+click`;
  return `${head}+${KEY_WORDS[key] ?? key}`;
}

/** A shortcut as shown: macOS keeps the glyphs; elsewhere "⌘⇧S" reads "Ctrl+Shift+S". */
export function displayShortcut(keys: string, mac: boolean = IS_MAC): string {
  if (mac) return keys;
  return keys.replace(CHORD, (_m, modifiers: string, key: string | undefined) => chord(modifiers, key));
}

/** Free text with glyph chords in it ("In ⌘O's viewer: …"), converted chord by chord. */
export function displayShortcutsInText(text: string, mac: boolean = IS_MAC): string {
  return displayShortcut(text, mac);
}
