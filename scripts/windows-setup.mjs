// Fetches the Windows installer CI built for a commit, for scripts/release.sh (README: "Releasing").
//
//   node scripts/windows-setup.mjs <directory>      for HEAD; prints the installer's path
//
// Every push to main runs CI (.github/workflows/ci.yml), whose `installer` job uploads the NSIS
// setup as an artifact. This takes the one from the run of the very commit being released, and
// waits for its Windows jobs if they're still going: the tests and the installer must both have
// passed. The macOS tests stop it only if they ran and failed. GitHub often has no macOS runner to
// spare, and then there's a warning instead. Only a push to main counts: a pull request's run
// builds code nobody has merged.
//
// Needs `gh`, logged in. Progress goes to stderr; stdout is the path alone.
import { execFileSync } from "node:child_process";
import { mkdirSync, readFileSync, readdirSync, rmSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { releaseRepository } from "./manifest.mjs";

const WORKFLOW = "ci.yml";
const ARTIFACT = "reviewer-windows-setup";
/** The jobs of ci.yml that must have passed, by the names GitHub shows. */
export const WINDOWS_JOBS = ["test (windows-latest)", "installer (windows)"];
/** A push takes a few seconds to get its run: how many times to look, and how long between. */
const APPEAR_TRIES = 6;
const APPEAR_WAIT_MS = 10_000;
const RUNNING_WAIT_MS = 30_000;

/**
 * What `run` (`gh run view --json status,jobs`; null when there's none) says about the installer,
 * and the names of the jobs behind it:
 * - "missing": no run yet;
 * - "failed": a Windows job didn't pass (or isn't there), or another one ran and didn't pass;
 * - "running": a Windows job isn't done, or another one is at work;
 * - "ready": the Windows jobs passed. `jobs` are the others that never got to run: still queued,
 *   or given up without a single step because no runner took them.
 */
export function ciState(run) {
  if (!run) return { state: "missing", jobs: [] };
  const passed = (job) => job.status === "completed" && job.conclusion === "success";
  const windows = WINDOWS_JOBS.map(
    (name) => run.jobs.find((job) => job.name === name) ?? { name, status: run.status, steps: [] },
  );
  const others = run.jobs.filter((job) => !WINDOWS_JOBS.includes(job.name));
  const names = (jobs) => jobs.map((job) => job.name);
  const failed = [
    ...windows.filter((job) => job.status === "completed" && !passed(job)),
    ...others.filter((job) => job.status === "completed" && !passed(job) && job.steps.length > 0),
  ];
  if (failed.length > 0) return { state: "failed", jobs: names(failed) };
  const going = [
    ...windows.filter((job) => !passed(job)),
    ...others.filter((job) => job.status === "in_progress"),
  ];
  if (going.length > 0) return { state: "running", jobs: names(going) };
  return { state: "ready", jobs: names(others.filter((job) => !passed(job))) };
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
  // The commit's newest run on main, and what it says.
  const ci = () => {
    const [newest] = JSON.parse(
      run("gh", [
        "run", "list", "--repo", repo, "--workflow", WORKFLOW, "--commit", commit,
        "--branch", "main", "--event", "push", "--json", "databaseId,url",
      ]),
    );
    const details =
      newest &&
      JSON.parse(run("gh", ["run", "view", String(newest.databaseId), "--repo", repo, "--json", "status,jobs"]));
    return { ...ciState(details ?? null), id: newest?.databaseId, url: newest?.url };
  };

  let found = ci();
  for (let tries = 1; found.state === "missing" && tries < APPEAR_TRIES; tries += 1) {
    if (tries === 1) console.error(`No CI run for ${short} on main yet, looking again…`);
    await wait(APPEAR_WAIT_MS);
    found = ci();
  }
  if (found.state === "missing") {
    fail(`CI hasn't run for ${short} on main: push the commit first, since CI builds the Windows installer from it`);
  }
  if (found.state === "running") console.error(`Waiting for CI (${found.jobs.join(", ")}): ${found.url}`);
  while (found.state === "running") {
    await wait(RUNNING_WAIT_MS);
    found = ci();
  }
  if (found.state !== "ready") {
    fail(
      `CI didn't pass for ${short} (${found.jobs.join(", ") || "no run"}): ${found.url ?? ""}\n` +
        `If a runner was the problem: gh run rerun ${found.id ?? "<id>"} --failed`,
    );
  }
  if (found.jobs.length > 0) {
    console.error(
      `warning: ${found.jobs.join(", ")} hasn't run in CI for ${short}, GitHub had no runner for it: ${found.url}\n` +
        "The release goes on without it. To have the macOS tests, run `cargo test --workspace` here.",
    );
  }

  // Emptied first: `gh run download` refuses to write over a file that's there.
  const out = resolve(directory);
  rmSync(out, { recursive: true, force: true });
  mkdirSync(out, { recursive: true });
  run("gh", [
    "run", "download", String(found.id), "--repo", repo, "--name", ARTIFACT, "--dir", out,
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
