#!/usr/bin/env node
// Puts a release on the page's download buttons (docs/index.html). scripts/release.sh runs it.
//
//   node scripts/page-downloads.mjs [--windows] [docs/index.html]
//
// The macOS buttons link to the latest release's Reviewer.dmg, so only their version changes.
// The Windows ones link to the installer of the release they name, and move only with --windows
// (a release that has Reviewer-setup.exe): after a macOS-only release they still download the
// last Windows version instead of nothing.
import { readFileSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { PLATFORM_ASSETS, releaseAssetUrl, releaseRepository } from "./manifest.mjs";

/** `html` with its download buttons at `version`; throws when it has no buttons to update. */
export function setDownloads(html, { version, repo, windows }) {
  const replace = (page, pattern, replacement, what) => {
    let count = 0;
    const result = page.replace(pattern, (...groups) => {
      count += 1;
      return replacement(...groups);
    });
    if (count === 0) throw new Error(`the page has no ${what}`);
    return result;
  };
  let page = replace(
    html,
    /(<span data-version>)[^<]*(<\/span>)/g,
    (_all, open, close) => `${open}${version}${close}`,
    "<span data-version>",
  );
  if (!windows) return page;
  const url = releaseAssetUrl({ repo, version, asset: PLATFORM_ASSETS["windows-x86_64"] });
  page = replace(
    page,
    /(<a\b[^>]*\bdata-windows-download\b[^>]*\bhref=")[^"]*(")/g,
    (_all, open, close) => `${open}${url}${close}`,
    "<a data-windows-download href>",
  );
  return replace(
    page,
    /(<small data-windows-version>)[^<]*(<\/small>)/g,
    (_all, open, close) => `${open}Version ${version}${close}`,
    "<small data-windows-version>",
  );
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const root = join(dirname(fileURLToPath(import.meta.url)), "..");
  const args = process.argv.slice(2);
  const windows = args.includes("--windows");
  const path = args.find((arg) => !arg.startsWith("--")) ?? join(root, "docs/index.html");
  const config = JSON.parse(readFileSync(join(root, "src-tauri/tauri.conf.json"), "utf8"));
  try {
    const repo = releaseRepository(config);
    if (!repo) throw new Error("tauri.conf.json's updater has no GitHub endpoint to tell the repository from");
    const { version } = config;
    writeFileSync(path, setDownloads(readFileSync(path, "utf8"), { version, repo, windows }));
    console.log(`Download buttons: ${version} for macOS${windows ? " and Windows" : "; Windows as it was"}`);
  } catch (error) {
    console.error(`error: ${error.message}`);
    process.exit(1);
  }
}
