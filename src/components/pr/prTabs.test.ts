import { describe, expect, it } from "vitest";
import { tabForShortcut } from "./prTabs";

const event = (o: Partial<{ metaKey: boolean; ctrlKey: boolean; altKey: boolean; shiftKey: boolean; code: string }>) => ({
  metaKey: false,
  ctrlKey: false,
  altKey: false,
  shiftKey: false,
  code: "Digit1",
  ...o,
});

describe("tabForShortcut", () => {
  it("is ⌥⌘1…4 on macOS, by physical key", () => {
    expect(tabForShortcut(event({ metaKey: true, altKey: true, code: "Digit3" }), true)).toBe("discussions");
    expect(tabForShortcut(event({ metaKey: true, altKey: true, code: "Digit5" }), true)).toBeNull();
    expect(tabForShortcut(event({ altKey: true }), true)).toBeNull();
    expect(tabForShortcut(event({ metaKey: true, altKey: true, shiftKey: true }), true)).toBeNull();
    expect(tabForShortcut(event({ metaKey: true, altKey: true, ctrlKey: true }), true)).toBeNull();
  });

  it("is Alt+1…4 on Windows, never with Ctrl (AltGr)", () => {
    expect(tabForShortcut(event({ altKey: true, code: "Digit4" }), false)).toBe("changes");
    expect(tabForShortcut(event({ altKey: true, ctrlKey: true }), false)).toBeNull();
    expect(tabForShortcut(event({ metaKey: true, altKey: true }), false)).toBeNull();
    expect(tabForShortcut(event({ code: "Digit1" }), false)).toBeNull();
  });
});
