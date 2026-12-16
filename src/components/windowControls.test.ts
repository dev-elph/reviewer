import { describe, expect, it } from "vitest";
import shell from "../../src-tauri/src/lib.rs?raw";
import { MAXIMIZE_BUTTON_ID, isWindowControl, maximizeButton } from "./windowControls";

describe("window controls", () => {
  it("offers Maximize with its glyph while the window isn't maximized", () => {
    expect(maximizeButton(false)).toEqual({ label: "Maximize", glyph: "\uE922" });
  });

  it("offers Restore with its glyph while the window is maximized", () => {
    expect(maximizeButton(true)).toEqual({ label: "Restore", glyph: "\uE923" });
  });

  it("gives the maximize button the id the Snap Layouts plugin is told to follow", () => {
    expect(shell).toContain(`const MAXIMIZE_BUTTON_ID: &str = "${MAXIMIZE_BUTTON_ID}";`);
  });

  it("tells presses on the controls from presses in the page", () => {
    // `closest` as an element in the controls' group, or outside it, answers.
    const inside = { closest: (selector: string) => (selector === "[data-window-controls]" ? {} : null) };
    const outside = { closest: () => null };
    expect(isWindowControl(inside as unknown as EventTarget)).toBe(true);
    expect(isWindowControl(outside as unknown as EventTarget)).toBe(false);
    expect(isWindowControl(null)).toBe(false);
    // Not an element (the window, the document): no `closest`.
    expect(isWindowControl({} as EventTarget)).toBe(false);
  });
});
