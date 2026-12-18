import { IS_MAC } from "./platform";

/** The modifier state of a KeyboardEvent (pure, so tests don't need a DOM). */
export type KeyLike = { metaKey: boolean; ctrlKey: boolean; altKey: boolean; shiftKey: boolean };

/** The command modifier: ⌘ on macOS, Ctrl elsewhere. */
export function isMod(e: KeyLike, mac: boolean = IS_MAC): boolean {
  return mac ? e.metaKey : e.ctrlKey;
}

/**
 * The command key held, for trackers that style "⌘ is down" (not for shortcuts). On Windows AltGr
 * is reported as Ctrl+Alt, so a diacritic typed there (ą, ł, ś) must not count as Ctrl held.
 */
export function isModHeld(e: KeyLike, mac: boolean = IS_MAC): boolean {
  return isMod(e, mac) && (mac || !e.altKey);
}

/** The other platform's command modifier (Ctrl on macOS, ⌘ elsewhere): sites that must not fire with it held. */
export function isOtherMod(e: KeyLike, mac: boolean = IS_MAC): boolean {
  return mac ? e.ctrlKey : e.metaKey;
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

/**
 * The comment box's save chords: ⌘↵ saves, ⌥⌘↵ keeps the text as a private note. Elsewhere
 * Ctrl+Enter and Alt+Enter, as `isCommandAlt` has it; Ctrl+Alt+Enter is AltGr there and does
 * nothing. Null when the key isn't one of them.
 */
export function commentBoxSave(
  e: KeyLike & { key: string },
  mac: boolean = IS_MAC,
): "save" | "note" | null {
  if (e.key !== "Enter") return null;
  if (mac) return e.metaKey ? (e.altKey ? "note" : "save") : null;
  if (isCommandAlt(e, mac)) return "note";
  return isModHeld(e, mac) ? "save" : null;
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

/**
 * A shortcut given as one key cap per entry (["⌥", "⌘", "1–4"]) as the key caps to show. The
 * entries are one chord, so they are converted together (Alt+1–4, not Alt+Ctrl+1–4); macOS keeps
 * them as written, and so do entries with no modifier (["↑", "↓"] are two keys, not a chord).
 */
export function displayKeys(keys: string[], mac: boolean = IS_MAC): string[] {
  if (mac) return keys;
  const chordText = keys.map((key, i) => (key === "click" && i > 0 ? "-click" : key)).join("");
  if (!/[⌘⌥⌃⇧]/.test(chordText)) return keys;
  return displayShortcut(chordText, mac).split("+");
}

/** Free text with glyph chords in it ("In ⌘O's viewer: …"), converted chord by chord. */
export function displayShortcutsInText(text: string, mac: boolean = IS_MAC): string {
  return displayShortcut(text, mac);
}
