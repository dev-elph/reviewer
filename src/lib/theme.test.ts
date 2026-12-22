import { describe, expect, it } from "vitest";
import { parseThemeChoice, tauriTheme } from "./theme";

describe("theme choice", () => {
  it("accepts the three choices and falls back to system", () => {
    expect(parseThemeChoice("dark")).toBe("dark");
    expect(parseThemeChoice("light")).toBe("light");
    expect(parseThemeChoice("blue")).toBe("system");
    expect(parseThemeChoice(undefined)).toBe("system");
  });

  it("maps to the window theme, system being null", () => {
    expect(tauriTheme("system")).toBeNull();
    expect(tauriTheme("light")).toBe("light");
    expect(tauriTheme("dark")).toBe("dark");
  });
});
