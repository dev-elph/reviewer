import { describe, expect, it } from "vitest";
import shell from "../../src-tauri/src/lib.rs?raw";
import { MAXIMIZE_BUTTON_ID, maximizeButton } from "./windowControls";

describe("window controls", () => {
  it("offers Maximize with its glyph while the window isn't maximized", () => {
    expect(maximizeButton(false)).toEqual({ label: "Maximize", glyph: "" });
  });

  it("offers Restore with its glyph while the window is maximized", () => {
    expect(maximizeButton(true)).toEqual({ label: "Restore", glyph: "" });
  });

  it("gives the maximize button the id the Snap Layouts plugin is told to follow", () => {
    expect(shell).toContain(`const MAXIMIZE_BUTTON_ID: &str = "${MAXIMIZE_BUTTON_ID}";`);
  });
});
