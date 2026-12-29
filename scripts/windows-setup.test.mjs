import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import { WINDOWS_JOBS, ciState } from "./windows-setup.mjs";

const [TEST, INSTALLER] = WINDOWS_JOBS;
const MAC = "test (macos-15)";
const done = (name, conclusion = "success") => ({ name, status: "completed", conclusion, steps: [{}] });
const going = (name) => ({ name, status: "in_progress", conclusion: "", steps: [{}] });
const queued = (name) => ({ name, status: "queued", conclusion: "", steps: [] });
/** As GitHub leaves a job that no runner took: over, without a step. */
const noRunner = (name, conclusion) => ({ name, status: "completed", conclusion, steps: [] });
const run = (status, ...jobs) => ({ status, jobs });

describe("ciState", () => {
  it("is ready once every job passed", () => {
    expect(ciState(run("completed", done(TEST), done(MAC), done(INSTALLER)))).toEqual({ state: "ready", jobs: [] });
  });

  it("needs both Windows jobs to have passed", () => {
    for (const name of WINDOWS_JOBS) {
      const other = WINDOWS_JOBS.find((job) => job !== name);
      for (const job of [done(name, "failure"), done(name, "cancelled"), noRunner(name, "failure")]) {
        expect(ciState(run("completed", job, done(other), done(MAC)))).toEqual({ state: "failed", jobs: [name] });
      }
      for (const job of [going(name), queued(name)]) {
        expect(ciState(run("in_progress", job, done(other), done(MAC)))).toEqual({ state: "running", jobs: [name] });
      }
    }
  });

  it("goes on without macOS tests that no runner took, and names them", () => {
    for (const mac of [noRunner(MAC, "failure"), noRunner(MAC, "cancelled")]) {
      expect(ciState(run("completed", done(TEST), done(INSTALLER), mac))).toEqual({ state: "ready", jobs: [MAC] });
    }
    // Not even waiting for them.
    expect(ciState(run("in_progress", done(TEST), done(INSTALLER), queued(MAC)))).toEqual({
      state: "ready",
      jobs: [MAC],
    });
  });

  it("stops for macOS tests that ran and failed, and waits for ones at work", () => {
    expect(ciState(run("completed", done(TEST), done(INSTALLER), done(MAC, "failure")))).toEqual({
      state: "failed",
      jobs: [MAC],
    });
    expect(ciState(run("in_progress", done(TEST), done(INSTALLER), going(MAC)))).toEqual({
      state: "running",
      jobs: [MAC],
    });
  });

  it("waits for a run whose jobs aren't listed yet, and refuses one that never had them", () => {
    expect(ciState(run("queued"))).toEqual({ state: "running", jobs: WINDOWS_JOBS });
    expect(ciState(run("completed", done(TEST), done(MAC)))).toEqual({ state: "failed", jobs: [INSTALLER] });
  });

  it("says when the commit has no run", () => {
    expect(ciState(null)).toEqual({ state: "missing", jobs: [] });
  });
});

it("knows the Windows jobs by the names ci.yml gives them", () => {
  const ci = readFileSync(new URL("../.github/workflows/ci.yml", import.meta.url), "utf8");
  expect(ci).toContain("name: test (${{ matrix.os }})");
  expect(ci).toMatch(/os: \[[^\]]*\bwindows-latest\b[^\]]*\]/);
  expect(ci).toContain(`name: ${INSTALLER}`);
  expect(TEST).toBe("test (windows-latest)");
});
