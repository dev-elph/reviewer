import { describe, expect, it } from "vitest";
import { shellQuote } from "./shellQuote";

describe("shellQuote", () => {
  it("leaves a plain path bare and single-quotes the rest on macOS", () => {
    expect(shellQuote("/Applications/Reviewer.app/Contents/MacOS/reviewer", true)).toBe(
      "/Applications/Reviewer.app/Contents/MacOS/reviewer",
    );
    expect(shellQuote("/Users/Ł N/Apps/Reviewer.app/Contents/MacOS/reviewer", true)).toBe(
      "'/Users/Ł N/Apps/Reviewer.app/Contents/MacOS/reviewer'",
    );
    expect(shellQuote("/Users/o'neil/reviewer", true)).toBe("'/Users/o'\\''neil/reviewer'");
  });

  it("double-quotes a Windows path, which cmd, PowerShell and Git Bash all read", () => {
    expect(shellQuote("C:\\Users\\Ł N\\AppData\\Local\\Reviewer\\reviewer.exe", false)).toBe(
      '"C:\\Users\\Ł N\\AppData\\Local\\Reviewer\\reviewer.exe"',
    );
    expect(shellQuote("D:\\Apps\\o'neil\\reviewer.exe", false)).toBe(
      '"D:\\Apps\\o\'neil\\reviewer.exe"',
    );
    expect(shellQuote("reviewer.exe", false)).toBe("reviewer.exe");
  });
});
