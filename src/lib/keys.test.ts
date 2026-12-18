import { describe, expect, it } from "vitest";
import {
  commentBoxSave,
  displayKeys,
  displayShortcut,
  displayShortcutsInText,
  isCommand,
  isCommandAlt,
  isCommandShift,
  isMod,
  isModHeld,
  isOtherMod,
} from "./keys";

const key = (o: Partial<{ metaKey: boolean; ctrlKey: boolean; altKey: boolean; shiftKey: boolean }>) => ({
  metaKey: false,
  ctrlKey: false,
  altKey: false,
  shiftKey: false,
  ...o,
});

describe("displayShortcut", () => {
  it("writes chords as words on Windows", () => {
    expect(displayShortcut("⌘⇧S", false)).toBe("Ctrl+Shift+S");
    expect(displayShortcut("⌥⌘1", false)).toBe("Alt+1");
    expect(displayShortcut("⌘-click", false)).toBe("Ctrl+click");
    expect(displayShortcut("⌘↵", false)).toBe("Ctrl+Enter");
    expect(displayShortcut("⌘⌫", false)).toBe("Ctrl+Backspace");
    expect(displayShortcut("↵", false)).toBe("↵");
    expect(displayShortcut("⌘⇧S", true)).toBe("⌘⇧S");
  });

  it("handles every key form the app uses", () => {
    expect(displayShortcut("⌥⌘1–4", false)).toBe("Alt+1–4");
    expect(displayShortcut("⌘1–9", false)).toBe("Ctrl+1–9");
    expect(displayShortcut("⌘↑", false)).toBe("Ctrl+↑");
    expect(displayShortcut("⌘←", false)).toBe("Ctrl+←");
    expect(displayShortcut("⌘.", false)).toBe("Ctrl+.");
    expect(displayShortcut("⌘,", false)).toBe("Ctrl+,");
    expect(displayShortcut("⌘⇧↵", false)).toBe("Ctrl+Shift+Enter");
    expect(displayShortcut("⇧↵", false)).toBe("Shift+Enter");
    expect(displayShortcut("⌘", false)).toBe("Ctrl");
    expect(displayShortcut("⌥", false)).toBe("Alt");
    expect(displayShortcut("⇧", false)).toBe("Shift");
    expect(displayShortcut("⌃⌘O", false)).toBe("Ctrl+O");
    for (const plain of ["Esc", "Space", "Tab", "↑ / ↓", "← / →", "1–4", "click", "j", "@"]) {
      expect(displayShortcut(plain, false)).toBe(plain);
    }
  });
});

describe("displayShortcutsInText", () => {
  it("converts chords inside free text", () => {
    expect(displayShortcutsInText("In ⌘O's viewer: find (↵ / ⌘G next)", false)).toBe(
      "In Ctrl+O's viewer: find (↵ / Ctrl+G next)",
    );
    expect(displayShortcutsInText("Hide sidebar (⌘⇧S)", false)).toBe("Hide sidebar (Ctrl+Shift+S)");
    expect(displayShortcutsInText("hold ⌘ to see their numbers", false)).toBe("hold Ctrl to see their numbers");
    expect(displayShortcutsInText("Settings (⌘,)", false)).toBe("Settings (Ctrl+,)");
    expect(displayShortcutsInText("⇧↵ / ⌘⇧G previous", false)).toBe("Shift+Enter / Ctrl+Shift+G previous");
    expect(displayShortcutsInText("In ⌘O's viewer", true)).toBe("In ⌘O's viewer");
  });
});

describe("modifier checks", () => {
  it("uses Ctrl on Windows and ⌘ on macOS", () => {
    expect(isCommand(key({ ctrlKey: true }), false)).toBe(true);
    expect(isCommand(key({ metaKey: true }), false)).toBe(false);
    expect(isCommand(key({ metaKey: true }), true)).toBe(true);
    expect(isCommand(key({ ctrlKey: true, shiftKey: true }), false)).toBe(false);
    expect(isMod(key({ ctrlKey: true }), false)).toBe(true);
    expect(isCommandShift(key({ ctrlKey: true, shiftKey: true }), false)).toBe(true);
    expect(isCommandShift(key({ ctrlKey: true }), false)).toBe(false);
  });

  it("uses Alt alone for the ⌥⌘ chord off macOS (Ctrl+Alt is AltGr)", () => {
    expect(isCommandAlt(key({ altKey: true }), false)).toBe(true);
    expect(isCommandAlt(key({ ctrlKey: true, altKey: true }), false)).toBe(false);
    expect(isCommandAlt(key({ metaKey: true, altKey: true }), true)).toBe(true);
    expect(isCommandAlt(key({ altKey: true }), true)).toBe(false);
  });
});

describe("isOtherMod", () => {
  it("is the modifier the other platform uses as its command key", () => {
    expect(isOtherMod(key({ ctrlKey: true }), true)).toBe(true);
    expect(isOtherMod(key({ metaKey: true }), true)).toBe(false);
    expect(isOtherMod(key({ metaKey: true }), false)).toBe(true);
    expect(isOtherMod(key({ ctrlKey: true }), false)).toBe(false);
  });
});

describe("displayKeys", () => {
  it("keeps the key caps on macOS", () => {
    expect(displayKeys(["⌥", "⌘", "1–4"], true)).toEqual(["⌥", "⌘", "1–4"]);
  });

  it("converts the entries as one chord on Windows", () => {
    expect(displayKeys(["⌥", "⌘", "1–4"], false)).toEqual(["Alt", "1–4"]);
    expect(displayKeys(["⌘", "⇧", "R"], false)).toEqual(["Ctrl", "Shift", "R"]);
    expect(displayKeys(["⌘", "↵"], false)).toEqual(["Ctrl", "Enter"]);
    expect(displayKeys(["⌘", ","], false)).toEqual(["Ctrl", ","]);
    expect(displayKeys(["⌘", "click"], false)).toEqual(["Ctrl", "click"]);
    expect(displayKeys(["⌘", "↑ / ↓"], false)).toEqual(["Ctrl", "↑ / ↓"]);
    expect(displayKeys(["⌥"], false)).toEqual(["Alt"]);
  });

  it("leaves entries without a modifier alone", () => {
    expect(displayKeys(["↑", "↓"], false)).toEqual(["↑", "↓"]);
    expect(displayKeys(["Esc"], false)).toEqual(["Esc"]);
  });
});

describe("commentBoxSave", () => {
  const enter = (o: Parameters<typeof key>[0]) => ({ ...key(o), key: "Enter" });

  it("saves with ⌘↵ and keeps a note with ⌥⌘↵ on macOS", () => {
    expect(commentBoxSave(enter({ metaKey: true }), true)).toBe("save");
    expect(commentBoxSave(enter({ metaKey: true, altKey: true }), true)).toBe("note");
    expect(commentBoxSave(enter({ ctrlKey: true }), true)).toBeNull();
    expect(commentBoxSave(enter({ altKey: true }), true)).toBeNull();
  });

  it("saves with Ctrl+Enter and keeps a note with Alt+Enter on Windows", () => {
    expect(commentBoxSave(enter({ ctrlKey: true }), false)).toBe("save");
    expect(commentBoxSave(enter({ altKey: true }), false)).toBe("note");
    expect(commentBoxSave(enter({ metaKey: true }), false)).toBeNull();
  });

  it("ignores AltGr+Enter (Ctrl+Alt) on Windows", () => {
    expect(commentBoxSave(enter({ ctrlKey: true, altKey: true }), false)).toBeNull();
  });

  it("ignores Enter alone and other keys", () => {
    expect(commentBoxSave(enter({}), true)).toBeNull();
    expect(commentBoxSave(enter({}), false)).toBeNull();
    expect(commentBoxSave({ ...key({ ctrlKey: true }), key: "s" }, false)).toBeNull();
  });
});

describe("isModHeld", () => {
  it("counts ⌘ on macOS even with ⌥", () => {
    expect(isModHeld(key({ metaKey: true }), true)).toBe(true);
    expect(isModHeld(key({ metaKey: true, altKey: true }), true)).toBe(true);
    expect(isModHeld(key({}), true)).toBe(false);
  });

  it("counts Ctrl on Windows but not AltGr (Ctrl+Alt)", () => {
    expect(isModHeld(key({ ctrlKey: true }), false)).toBe(true);
    expect(isModHeld(key({ ctrlKey: true, shiftKey: true }), false)).toBe(true);
    expect(isModHeld(key({ ctrlKey: true, altKey: true }), false)).toBe(false);
    expect(isModHeld(key({ altKey: true }), false)).toBe(false);
  });
});
