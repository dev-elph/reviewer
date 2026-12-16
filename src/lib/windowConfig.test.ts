import { describe, expect, it } from "vitest";
import base from "../../src-tauri/tauri.conf.json";
import windows from "../../src-tauri/tauri.windows.conf.json";

// Tauri merges `tauri.windows.conf.json` into `tauri.conf.json` as a JSON Merge Patch, which
// replaces `app.windows` whole: the Windows file restates the main window, and must follow every
// change to the base one.
describe("the Windows window configuration", () => {
  it("is the base main window without macOS's title bar, undecorated with a shadow", () => {
    expect(base.app.windows).toHaveLength(1);
    const { titleBarStyle, hiddenTitle, ...shared } = base.app.windows[0];
    expect(titleBarStyle).toBe("Overlay");
    expect(hiddenTitle).toBe(true);
    expect(windows.app.windows).toStrictEqual([{ ...shared, decorations: false, shadow: true }]);
  });
});
