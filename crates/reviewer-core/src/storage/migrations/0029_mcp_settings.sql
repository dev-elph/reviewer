-- MCP settings (spec stories 239–249): whether the app serves coding agents over MCP.
--
-- Key/value settings: `enabled` (`1` when MCP is on; absent = off).
CREATE TABLE mcp_settings (
    key   TEXT PRIMARY KEY,
    value TEXT NOT NULL
);
