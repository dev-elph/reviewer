import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import { setDownloads } from "./page-downloads.mjs";

const PAGE = readFileSync(new URL("../docs/index.html", import.meta.url), "utf8");
const release = { version: "9.8.7", repo: "o/r" };
const all = (html, pattern) => [...html.matchAll(pattern)].map((match) => match[1]);
const macVersions = (html) => all(html, /<span data-version>([^<]*)</g);
const macLinks = (html) => all(html, /href="([^"]*Reviewer\.dmg)"/g);
const windowsVersions = (html) => all(html, /<small data-windows-version>([^<]*)</g);
const windowsLinks = (html) => all(html, /data-windows-download[^>]*href="([^"]*)"/g);

describe("setDownloads, on the page itself", () => {
  it("puts a release for both platforms on every button", () => {
    const page = setDownloads(PAGE, { ...release, windows: true });
    expect(new Set(macVersions(page))).toEqual(new Set(["9.8.7"]));
    expect(new Set(windowsVersions(page))).toEqual(new Set(["Version 9.8.7"]));
    expect(new Set(windowsLinks(page))).toEqual(
      new Set(["https://github.com/o/r/releases/download/v9.8.7/Reviewer-setup.exe"]),
    );
    // One Windows button beside each macOS one, each with its version.
    expect(windowsLinks(page)).toHaveLength(macLinks(page).length);
    expect(windowsVersions(page)).toHaveLength(windowsLinks(page).length);
    expect(macLinks(page)).toEqual(macLinks(PAGE));
  });

  it("keeps the last Windows version after a macOS-only release", () => {
    const both = setDownloads(PAGE, { ...release, windows: true });
    const page = setDownloads(both, { ...release, version: "9.8.8", windows: false });
    expect(new Set(macVersions(page))).toEqual(new Set(["9.8.8"]));
    expect(windowsLinks(page)).toEqual(windowsLinks(both));
    expect(windowsVersions(page)).toEqual(windowsVersions(both));
  });

  it("changes nothing but the buttons", () => {
    const blank = (html) =>
      html
        .replace(/<span data-version>[^<]*</g, "")
        .replace(/<small data-windows-version>[^<]*</g, "")
        .replace(/(data-windows-download[^>]*href=")[^"]*/g, "$1");
    expect(blank(setDownloads(PAGE, { ...release, windows: true }))).toBe(blank(PAGE));
  });

  it("fails on a page without the buttons", () => {
    expect(() => setDownloads("<p></p>", { ...release, windows: true })).toThrow("data-version");
    expect(() => setDownloads("<span data-version></span>", { ...release, windows: true })).toThrow(
      "data-windows-download",
    );
  });
});
