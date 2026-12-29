#!/usr/bin/env node
// Fetches the Windows installer CI built for a commit, for scripts/release.sh (README: "Releasing").
//
//   node scripts/windows-setup.mjs <directory>      for HEAD; prints the installer's path
//
// Every push to main runs CI (.github/workflows/ci.yml), whose `installer` job uploads the NSIS
// setup as an artifact. This takes the one from the run of the very commit being released, waits
// for that run if it's still going, and refuses it unless the whole run passed. Only a push to
// main counts: a pull request's run builds code nobody has merged.
//
// Needs `gh`, logged in. Progress goes to stderr; stdout is the path alone.
import { execFileSync } from "node:child_process";
import { mkdirSync, readFileSync, readdirSync, rmSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { releaseRepository } from "./manifest.mjs";

const WORKFLOW = "ci.yml";
const ARTIFACT = "reviewer-windows-setup";
/** A push takes a few seconds to get its run: how many times to look, and how long between. */
const APPEAR_TRIES = 6;
const APPEAR_WAIT_MS = 10_000;
const RUNNING_WAIT_MS = 30_000;

/**
 * What the newest of `runs` (`gh run list --json …`, newest first) says about the installer:
 * "missing" (no run yet), "running", "failed" or "ready", and the run itself.
 */
export function ciState(runs) {
  const [run] = runs;
  if (!run) return { state: "missing", run: null };
  if (run.status !== "completed") return { state: "running", run };
  return { state: run.conclusion === "success" ? "ready" : "failed", run };
}

function fail(message) {
  console.error(`error: ${message}`);
  process.exit(1);
}

const wait = (ms) => new Promise((done) => setTimeout(done, ms));

async function main(directory) {
  const root = join(dirname(fileURLToPath(import.meta.url)), "..");
  const run = (program, args) =>
    execFileSync(program, args, { cwd: root, encoding: "utf8", stdio: ["ignore", "pipe", "inherit"] });
  const config = JSON.parse(readFileSync(join(root, "src-tauri/tauri.conf.json"), "utf8"));
  const repo = releaseRepository(config);
  if (!repo) fail("tauri.conf.json's updater has no GitHub endpoint to tell the repository from");
  const commit = run("git", ["rev-parse", "HEAD"]).trim();
  const short = commit.slice(0, 7);
  const ci = () =>
    ciState(
      JSON.parse(
        run("gh", [
          "run", "list", "--repo", repo, "--workflow", WORKFLOW, "--commit", commit,
          "--branch", "main", "--event", "push", "--json", "databaseId,status,conclusion,url",
        ]),
      ),
    );

  let found = ci();
  for (let tries = 1; found.state === "missing" && tries < APPEAR_TRIES; tries += 1) {
    if (tries === 1) console.error(`No CI run for ${short} on main yet, looking again…`);
    await wait(APPEAR_WAIT_MS);
    found = ci();
  }
  if (found.state === "missing") {
    fail(`CI hasn't run for ${short} on main: push the commit first, since CI builds the Windows installer from it`);
  }
  if (found.state === "running") console.error(`Waiting for CI to finish: ${found.run.url}`);
  while (found.state === "running") {
    await wait(RUNNING_WAIT_MS);
    found = ci();
  }
  if (found.state !== "ready") {
    fail(
      `CI didn't pass for ${short} (${found.run?.conclusion ?? "no run"}): ${found.run?.url ?? ""}\n` +
        `If a runner was the problem: gh run rerun ${found.run?.databaseId ?? "<id>"} --failed`,
    );
  }

  // Emptied first: `gh run download` refuses to write over a file that's there.
  const out = resolve(directory);
  rmSync(out, { recursive: true, force: true });
  mkdirSync(out, { recursive: true });
  run("gh", [
    "run", "download", String(found.run.databaseId), "--repo", repo, "--name", ARTIFACT, "--dir", out,
  ]);
  const setups = readdirSync(out).filter((name) => name.endsWith("-setup.exe"));
  if (setups.length !== 1) fail(`expected one *-setup.exe in CI's ${ARTIFACT}, found ${setups.length}`);
  console.error(`The Windows installer CI built from ${short}: ${setups[0]}`);
  console.log(join(out, setups[0]));
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const directory = process.argv[2];
  if (!directory) fail("usage: windows-setup.mjs <directory>");
  try {
    await main(directory);
  } catch (error) {
    fail(`couldn't get the Windows installer from CI: ${error.message}`);
  }
}
