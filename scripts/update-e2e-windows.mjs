#!/usr/bin/env node
// Local end-to-end test of the Windows update, with a throwaway key and a localhost server.
// Windows only. Run it from the repository root:  node scripts/update-e2e-windows.mjs
//
// What it does (all in a fresh temp folder, never in the repository):
//   1. generates a throwaway minisign key (the real update key is never read or written);
//   2. builds two NSIS installers, an "old" 0.1.7 and a "new" 0.1.8, each with the test key's
//      public half and http://127.0.0.1:8787/latest.json as the updater's endpoint (overrides
//      go through `tauri build --config`; no tracked file changes);
//   3. signs the new installer with the test key (for 0.1.8) and writes latest.json for it;
//   4. serves latest.json and the new installer on 127.0.0.1:8787 (UPDATE_E2E_PORT=n changes it) until Ctrl+C, and prints the
//      steps to follow by hand. It installs and launches nothing.
// Network: localhost, plus whatever npm and cargo need to build.
import { spawnSync } from "node:child_process";
import { copyFileSync, createReadStream, mkdirSync, mkdtempSync, readdirSync, readFileSync, statSync, writeFileSync } from "node:fs";
import { createServer } from "node:http";
import { tmpdir } from "node:os";
import { basename, dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { buildManifest } from "./manifest.mjs";

const ROOT = join(dirname(fileURLToPath(import.meta.url)), "..");
const PORT = Number(process.env.UPDATE_E2E_PORT ?? 8787);
const BASE = `http://127.0.0.1:${PORT}`;
const OLD = "0.1.7";
const NEW = "0.1.8";

if (process.platform !== "win32") {
  console.error("error: this kit builds and updates the Windows app; run it on Windows");
  process.exit(1);
}

const tmp = mkdtempSync(join(tmpdir(), "reviewer-update-e2e-"));
const serveDir = join(tmp, "serve");
mkdirSync(serveDir);
const keyFile = join(tmp, "test.key");
console.log(`Working folder: ${tmp}`);

/** Runs a command to completion with the real update key's variables removed; stops the kit on failure. */
function run(command, args, env = {}) {
  const clean = { ...process.env };
  delete clean.TAURI_SIGNING_PRIVATE_KEY;
  delete clean.TAURI_SIGNING_PRIVATE_KEY_PASSWORD;
  const result = spawnSync(command, args, {
    cwd: ROOT,
    env: { ...clean, ...env },
    stdio: "inherit",
    shell: true,
  });
  if (result.status !== 0) {
    console.error(`error: \`${command} ${args.join(" ")}\` failed`);
    process.exit(1);
  }
}

console.log("\n==> Generating the throwaway key");
run("npx", ["--no-install", "tauri", "signer", "generate", "--ci", "-p", '""', "-w", `"${keyFile}"`]);
const pubkey = readFileSync(`${keyFile}.pub`, "utf8").trim();

/** Builds the NSIS installer for `version` and copies it to `<tmp>/<name>`. */
function build(version, name) {
  console.log(`\n==> Building the ${version} installer (a release build: takes minutes)`);
  const override = join(tmp, `config-${version}.json`);
  writeFileSync(
    override,
    JSON.stringify({
      version,
      plugins: {
        updater: {
          pubkey,
          endpoints: [`${BASE}/latest.json`],
          dangerousInsecureTransportProtocol: true,
        },
      },
    }),
  );
  run("npx", ["--no-install", "tauri", "build", "--bundles", "nsis", "--config", `"${override}"`]);
  const dir = join(ROOT, "target", "release", "bundle", "nsis");
  const found = readdirSync(dir).filter((f) => f.includes(`_${version}_`) && f.endsWith("-setup.exe"));
  if (found.length !== 1) {
    console.error(`error: expected one ${version} installer in ${dir}, found ${found.length}`);
    process.exit(1);
  }
  const target = join(tmp, name);
  copyFileSync(join(dir, found[0]), target);
  return target;
}

const oldInstaller = build(OLD, `Reviewer-old-${OLD}-setup.exe`);
const newInstaller = build(NEW, `Reviewer-new-${NEW}-setup.exe`);

console.log(`\n==> Signing the ${NEW} installer with the test key`);
const served = join(serveDir, "Reviewer-setup.exe");
copyFileSync(newInstaller, served);
run("npx", ["--no-install", "tauri", "signer", "sign", "--app-version", NEW, "-f", `"${keyFile}"`, "-p", '""', `"${served}"`]);
const signature = readFileSync(`${served}.sig`, "utf8").trim();

const manifest = buildManifest({
  version: NEW,
  notes: "Local update test.",
  pubDate: new Date().toISOString().replace(/\.\d{3}Z$/, "Z"),
  repo: "local/test",
  signatures: { "windows-x86_64": signature },
});
manifest.platforms["windows-x86_64"].url = `${BASE}/Reviewer-setup.exe`;
const manifestFile = join(serveDir, "latest.json");
writeFileSync(manifestFile, `${JSON.stringify(manifest, null, 2)}\n`);

const files = { "/latest.json": [manifestFile, "application/json"], "/Reviewer-setup.exe": [served, "application/octet-stream"] };
const server = createServer((request, response) => {
  const entry = files[(request.url ?? "").split("?")[0]];
  console.log(`${request.method} ${request.url} -> ${entry ? 200 : 404}`);
  if (!entry) {
    response.writeHead(404).end();
    return;
  }
  response.writeHead(200, { "content-type": entry[1], "content-length": statSync(entry[0]).size });
  createReadStream(entry[0]).pipe(response);
});
server.on("error", (error) => {
  console.error(`error: ${error.message}`);
  process.exit(1);
});
server.listen(PORT, "127.0.0.1", () => {
  console.log(`
==> Serving ${BASE}/latest.json (and /Reviewer-setup.exe, ${NEW}) until Ctrl+C

Old installer (${OLD}):  ${oldInstaller}
New installer (${NEW}):  ${newInstaller}
latest.json:             ${manifestFile}

By hand:
  1. Run the old installer (${basename(oldInstaller)}) and start Reviewer.
  2. Settings > About > Check for Updates: it offers ${NEW}.
  3. Choose Install: the app closes, the installer runs, and Reviewer comes back as ${NEW}
     (Settings > About shows the version).
  4. Afterwards install a normal build over it: this one trusts only the test key and
     checks ${BASE}, so it can't update from the real releases.
`);
});
process.on("SIGINT", () => {
  server.close();
  console.log("\nStopped. The folder above stays; delete it when done.");
  process.exit(0);
});
