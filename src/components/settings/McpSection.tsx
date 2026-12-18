/**
 * Settings › MCP (stories 239–249): lets coding agents (Claude Code, Codex, Antigravity, any MCP
 * client) read where a review stands and leave drafts, private notes, queued replies and
 * reactions, and mark changes viewed (stories 263–266). The switch starts or stops the socket the
 * app serves; the snippets register Reviewer with each agent.
 * Nothing an agent does reaches GitHub.
 */
import { useEffect, useState } from "react";
import { core, errorMessage, type McpStatus } from "../../lib/core";
import { copyText } from "../pr/CopyChip";
import { RelativeTime } from "../RelativeTime";
import { flashTooltip } from "../Tooltips";
import { Badge, Button, RichText } from "../ui";

export function McpSection() {
  const [status, setStatus] = useState<McpStatus | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    let live = true;
    const load = () =>
      core.mcpStatus().then(
        (next) => live && setStatus(next),
        (failure) => live && setError(errorMessage(failure)),
      );
    void load();
    // The last call changes while agents work.
    const timer = window.setInterval(load, 10_000);
    return () => {
      live = false;
      window.clearInterval(timer);
    };
  }, []);

  const toggle = async (enabled: boolean) => {
    setBusy(true);
    setError(null);
    try {
      setStatus(await core.setMcpEnabled(enabled));
    } catch (failure) {
      setError(errorMessage(failure));
    } finally {
      setBusy(false);
    }
  };

  return (
    <section aria-labelledby="mcp" className="space-y-4">
      <div>
        <h2 id="mcp" className="text-lg font-semibold">
          MCP
        </h2>
        <p className="mt-1 max-w-3xl text-muted">
          <RichText text="Coding agents such as Claude Code, Codex and Antigravity can connect to Reviewer over MCP. They see the PRs you follow (with the local folder and the commits of the revision you review), what you have open, the threads, your drafts, your notes and your outbox. They can add, edit and delete drafts, draft replies and reactions, leave you private notes on the code or answer yours, and mark changes viewed when you ask them to (a rename repeated across files): those show as marked by an agent, with its reason, and you can unmark a batch at once. Nothing an agent does reaches GitHub: you publish. Agents read the code from the repository themselves." />
        </p>
      </div>

      <label className="flex items-start gap-2 text-sm">
        <input
          type="checkbox"
          className="mt-0.5 accent-[rgb(var(--accent))]"
          checked={status?.enabled ?? false}
          disabled={!status || busy}
          onChange={(event) => void toggle(event.target.checked)}
        />
        <span>
          Let coding agents connect
          <span className="block text-muted">
            Only while Reviewer is open, and only for your macOS user. Off, nothing listens.
          </span>
        </span>
      </label>

      {error && <p className="selectable text-sm text-danger">{error}</p>}
      {status && <StatusLine status={status} />}
      {status && <Snippets executable={status.executable} />}
    </section>
  );
}

function StatusLine({ status }: { status: McpStatus }) {
  if (!status.enabled) return null;
  if (status.error) return <p className="selectable text-sm text-danger">{status.error}</p>;
  return (
    <p className="flex flex-wrap items-center gap-2 text-sm">
      <Badge tone={status.listening ? "success" : "neutral"}>
        {status.listening ? "Ready" : "Starting…"}
      </Badge>
      {status.lastCall ? (
        <span className="text-muted">
          Last call: <code className="font-mono text-xs">{status.lastCall.tool}</code>
          {status.lastCall.failed && " (failed)"},{" "}
          <RelativeTime at={status.lastCall.at} />
        </span>
      ) : (
        <span className="text-muted">No agent has called yet.</span>
      )}
    </p>
  );
}

/** Quotes a path for a shell when it needs it. */
function shellQuote(path: string): string {
  return /^[\w/.@+-]+$/.test(path) ? path : `'${path.replaceAll("'", `'\\''`)}'`;
}

function Snippets({ executable }: { executable: string }) {
  const json = JSON.stringify(
    { mcpServers: { reviewer: { command: executable, args: ["--mcp"] } } },
    null,
    2,
  );
  return (
    <div className="space-y-3">
      <h3 className="text-sm font-semibold">Connect an agent</h3>
      <Snippet
        title="Claude Code"
        hint="Run once in a terminal; --scope user makes Reviewer available in every project."
        code={`claude mcp add --scope user reviewer -- ${shellQuote(executable)} --mcp`}
      />
      <Snippet
        title="Codex"
        hint="Add to ~/.codex/config.toml."
        code={`[mcp_servers.reviewer]\ncommand = ${JSON.stringify(executable)}\nargs = ["--mcp"]`}
      />
      <Snippet
        title="Antigravity and other MCP clients"
        hint="In Antigravity: the agent panel's … menu › MCP Servers › Manage MCP Servers › View raw config. Other clients take the same mcpServers entry, or the command with the --mcp argument (stdio)."
        code={json}
      />
    </div>
  );
}

function Snippet({ title, hint, code }: { title: string; hint: string; code: string }) {
  return (
    <div className="rounded-lg border border-separator">
      <div className="flex items-center gap-2 border-b border-separator px-3 py-1.5 text-sm">
        <span className="font-medium">{title}</span>
        <span className="min-w-0 flex-1 truncate text-xs text-muted" title={hint}>
          {hint}
        </span>
        <Button
          onClick={async (event) => {
            const button = event.currentTarget;
            const ok = await copyText(code);
            flashTooltip(button, ok ? "Copied" : "Couldn't copy", ok ? "success" : "danger");
          }}
        >
          Copy
        </Button>
      </div>
      <pre className="selectable overflow-x-auto whitespace-pre px-3 py-2 font-mono text-xs leading-relaxed">
        {code}
      </pre>
    </div>
  );
}
