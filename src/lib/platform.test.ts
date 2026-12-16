import { describe, expect, it } from "vitest";
import { WINDOW_CONTROL_WIDTH, windowControlsWidth } from "./platform";

describe("window controls width", () => {
  it("is three 46px buttons on Windows", () => {
    expect(WINDOW_CONTROL_WIDTH).toBe(46);
    expect(windowControlsWidth(false)).toBe(138);
  });

  it("is nothing on macOS, whose traffic lights sit at the left", () => {
    expect(windowControlsWidth(true)).toBe(0);
  });
});
