#!/usr/bin/env node
// Checks that `reviewer --mcp` serves MCP over stdio (what a coding agent launches).
//
//   node scripts/mcp-smoke.mjs <path to reviewer / reviewer.exe>
//       initialize + tools/list, then one tools/call of a read tool. With Reviewer not running
//       that call must come back as a tool error saying so: it proves the bridge's forward path.
//   node scripts/mcp-smoke.mjs <exe> --call <tool> [--args '<json>']
//       with Reviewer open and MCP on (Settings > MCP): calls <tool> and prints its answer;
//       fails if the tool reports an error.
//
// Node built-ins only. Exits non-zero with a message on any failure (5 s timeout per answer).
import { spawn } from "node:child_process";
import { createInterface } from "node:readline";

const TIMEOUT_MS = 5000;
const NOT_RUNNING = "Reviewer isn't running";

let child;
function fail(message) {
  child?.kill();
  console.error(`FAIL: ${message}`);
  process.exit(1);
}

const argv = process.argv.slice(2);
const exe = argv.find((a, i) => !a.startsWith("--") && argv[i - 1] !== "--call" && argv[i - 1] !== "--args");
const flag = (name) => {
  const i = argv.indexOf(name);
  return i >= 0 ? argv[i + 1] : undefined;
};
if (!exe) fail("usage: node scripts/mcp-smoke.mjs <reviewer executable> [--call <tool>] [--args '<json>']");
const callTool = flag("--call");
let callArgs = {};
if (flag("--args") !== undefined) {
  try {
    callArgs = JSON.parse(flag("--args"));
  } catch {
    fail("--args isn't valid JSON");
  }
}

child = spawn(exe, ["--mcp"], { stdio: ["pipe", "pipe", "pipe"], windowsHide: true });
child.on("error", (e) => fail(`couldn't start ${exe}: ${e.message}`));
let stderr = "";
child.stderr.on("data", (d) => (stderr += d));

const pending = new Map();
createInterface({ input: child.stdout }).on("line", (line) => {
  let message;
  try {
    message = JSON.parse(line);
  } catch {
    fail(`stdout isn't JSON-RPC: ${line.slice(0, 200)}`);
  }
  const waiter = pending.get(message.id);
  if (waiter) {
    pending.delete(message.id);
    waiter(message);
  }
});
child.on("exit", (code) => {
  if (pending.size > 0) fail(`reviewer exited (${code}) before answering. stderr: ${stderr.trim()}`);
});

let nextId = 1;
function request(method, params) {
  const id = nextId++;
  return new Promise((resolve) => {
    const timer = setTimeout(
      () => fail(`no answer to ${method} within ${TIMEOUT_MS / 1000} s. stderr: ${stderr.trim()}`),
      TIMEOUT_MS,
    );
    pending.set(id, (message) => {
      clearTimeout(timer);
      resolve(message);
    });
    child.stdin.write(JSON.stringify({ jsonrpc: "2.0", id, method, params }) + "\n");
  });
}

const textOf = (result) => (result.content ?? []).map((c) => c.text ?? "").join("\n");

const init = await request("initialize", {
  protocolVersion: "2025-06-18",
  capabilities: {},
  clientInfo: { name: "mcp-smoke", version: "0" },
});
if (init.jsonrpc !== "2.0" || !init.result) fail(`initialize: ${JSON.stringify(init)}`);
console.log(`initialize ok: ${init.result.serverInfo?.name ?? "?"} ${init.result.serverInfo?.version ?? ""}`);

const list = await request("tools/list", {});
const tools = list.result?.tools;
if (list.jsonrpc !== "2.0" || !Array.isArray(tools) || tools.length === 0) {
  fail(`tools/list: ${JSON.stringify(list).slice(0, 300)}`);
}
console.log(`tools/list ok: ${tools.length} tools (${tools.map((t) => t.name).join(", ")})`);

const name = callTool ?? "list_pull_requests";
if (!tools.some((t) => t.name === name)) fail(`the server lists no tool named ${name}`);
const call = await request("tools/call", { name, arguments: callArgs });
if (call.jsonrpc !== "2.0" || !call.result) fail(`tools/call ${name}: ${JSON.stringify(call).slice(0, 300)}`);
const text = textOf(call.result);
if (callTool) {
  console.log(text);
  if (call.result.isError) fail(`${name} reported an error (is Reviewer open, with MCP on?)`);
  console.log(`tools/call ${name} ok`);
} else {
  if (call.result.isError !== true || !text.includes(NOT_RUNNING)) {
    fail(`expected a "${NOT_RUNNING}" tool error (close Reviewer first), got: ${JSON.stringify(call.result).slice(0, 300)}`);
  }
  console.log(`tools/call ${name} ok: answered "${text.slice(0, 60)}..." (isError)`);
}
child.stdin.end();
child.kill();
console.log("PASS");
setTimeout(() => process.exit(0), 50);
