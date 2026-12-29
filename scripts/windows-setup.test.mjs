import { describe, expect, it } from "vitest";
import { ciState } from "./windows-setup.mjs";

const run = (over) => ({ databaseId: 1, status: "completed", conclusion: "success", url: "u", ...over });

describe("ciState", () => {
  it("takes the installer only from a run that passed", () => {
    expect(ciState([run()])).toEqual({ state: "ready", run: run() });
    for (const conclusion of ["failure", "cancelled", "timed_out", "startup_failure"]) {
      expect(ciState([run({ conclusion })]).state).toBe("failed");
    }
  });

  it("waits for a run that's queued or going", () => {
    for (const status of ["queued", "in_progress", "waiting"]) {
      expect(ciState([run({ status, conclusion: "" })]).state).toBe("running");
    }
  });

  it("goes by the newest run", () => {
    expect(ciState([run({ databaseId: 2, conclusion: "failure" }), run()]).state).toBe("failed");
  });

  it("says when the commit has no run", () => {
    expect(ciState([])).toEqual({ state: "missing", run: null });
  });
});
