// Pure helpers for latest.json (used by updater-manifest.mjs and update-e2e-windows.mjs).

/** The update asset of each platform the updater knows, by its updater target key. */
export const PLATFORM_ASSETS = {
  "darwin-aarch64": "Reviewer.app.tar.gz",
  "windows-x86_64": "Reviewer-setup.exe",
};

/**
 * The version a Windows installer was built for: `ProductVersion` in its version resource, which
 * Tauri's NSIS template sets. Null when there's none. The file's name could say anything.
 */
export function setupVersion(bytes) {
  const key = Buffer.from("ProductVersion\0", "utf16le");
  const found = bytes.indexOf(key);
  if (found < 0) return null;
  // The value follows, padded to 32 bits and ending with a NUL, in UTF-16.
  const [version] = bytes
    .subarray(found + key.length, found + key.length + 128)
    .toString("utf16le")
    .replace(/^\0+/, "")
    .split("\0");
  return version || null;
}

/**
 * The latest.json object. `signatures` maps platform -> the .sig file's text; only the platforms
 * present are written. Each URL points into this version's GitHub release.
 */
export function buildManifest({ version, notes, pubDate, repo, signatures }) {
  const platforms = {};
  for (const [platform, asset] of Object.entries(PLATFORM_ASSETS)) {
    const signature = signatures[platform];
    if (signature === undefined) continue;
    platforms[platform] = {
      signature,
      url: `https://github.com/${repo}/releases/download/v${version}/${asset}`,
    };
  }
  if (Object.keys(platforms).length === 0) throw new Error("no update archive to list");
  return { version, notes, pub_date: pubDate, platforms };
}
