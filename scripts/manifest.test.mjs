import { describe, expect, it } from "vitest";
import { PLATFORM_ASSETS, buildManifest, releaseRepository, setupVersion } from "./manifest.mjs";

const base = { version: "0.1.8", notes: "Notes", pubDate: "2026-01-01T00:00:00Z", repo: "o/r" };

describe("buildManifest", () => {
  it("writes only the macOS entry when only macOS is signed", () => {
    const m = buildManifest({ ...base, signatures: { "darwin-aarch64": "SIGMAC" } });
    expect(Object.keys(m.platforms)).toEqual(["darwin-aarch64"]);
    expect(m).toEqual({
      version: "0.1.8",
      notes: "Notes",
      pub_date: "2026-01-01T00:00:00Z",
      platforms: {
        "darwin-aarch64": {
          signature: "SIGMAC",
          url: "https://github.com/o/r/releases/download/v0.1.8/Reviewer.app.tar.gz",
        },
      },
    });
  });

  it("writes both entries when both are signed", () => {
    const m = buildManifest({
      ...base,
      signatures: { "darwin-aarch64": "A", "windows-x86_64": "B" },
    });
    expect(Object.keys(m.platforms).sort()).toEqual(["darwin-aarch64", "windows-x86_64"]);
    expect(m.platforms["windows-x86_64"]).toEqual({
      signature: "B",
      url: "https://github.com/o/r/releases/download/v0.1.8/Reviewer-setup.exe",
    });
  });

  it("throws when no platform has a signature", () => {
    expect(() => buildManifest({ ...base, signatures: {} })).toThrow("no update archive");
  });

  it("names the assets", () => {
    expect(PLATFORM_ASSETS).toEqual({
      "darwin-aarch64": "Reviewer.app.tar.gz",
      "windows-x86_64": "Reviewer-setup.exe",
    });
  });
});

describe("releaseRepository", () => {
  const config = (...endpoints) => ({ plugins: { updater: { endpoints } } });

  it("reads owner/repo from the app's update endpoint", () => {
    expect(releaseRepository(config("https://github.com/o/r/releases/latest/download/latest.json"))).toBe("o/r");
  });

  it("is null for anything else", () => {
    expect(releaseRepository(config("http://127.0.0.1:8787/latest.json"))).toBeNull();
    expect(releaseRepository(config())).toBeNull();
    expect(releaseRepository({})).toBeNull();
  });
});

describe("setupVersion", () => {
  /** A version resource's string, as an exe holds it: key, padding to 32 bits, value (UTF-16). */
  const exe = (key, value) =>
    Buffer.concat([
      Buffer.from("MZ\0\0installer\0"),
      Buffer.from(`${key}\0`, "utf16le"),
      Buffer.from(`${value}\0D\0`, "utf16le"),
    ]);

  it("reads the version the installer was built for", () => {
    expect(setupVersion(exe("ProductVersion", "0.1.9"))).toBe("0.1.9");
  });

  it("skips the padding before the value", () => {
    expect(setupVersion(exe("ProductVersion", "\u00000.1.9"))).toBe("0.1.9");
  });

  it("is null for a file without one", () => {
    expect(setupVersion(exe("FileDescription", "Reviewer"))).toBeNull();
    expect(setupVersion(Buffer.from("not an installer"))).toBeNull();
  });
});
