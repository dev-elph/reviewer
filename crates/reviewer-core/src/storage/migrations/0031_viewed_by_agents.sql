-- Changes an agent marked viewed (spec: user stories 263-266; Implementation Decisions › Agents
-- over MCP). A coding agent can mark change blocks viewed over MCP, with a reason, when the user
-- asks it to (a mechanical change repeated across files). Those records say so, so the user can
-- tell what they didn't read themselves, and unmark one agent batch (one reason) at once. Local
-- only, like every applied record: never sent to GitHub.

-- Who marked the block viewed: `you` (the user, in Reviewer) or `agent` (over MCP), and the
-- agent's reason, shown with it (NULL for the user's own).
ALTER TABLE applied_blocks
    ADD COLUMN applied_by TEXT NOT NULL DEFAULT 'you' CHECK (applied_by IN ('you', 'agent'));
ALTER TABLE applied_blocks ADD COLUMN reason TEXT;

-- The same for the record a reopened block had been viewed through.
ALTER TABLE reopened_blocks
    ADD COLUMN source_applied_by TEXT NOT NULL DEFAULT 'you'
        CHECK (source_applied_by IN ('you', 'agent'));
ALTER TABLE reopened_blocks ADD COLUMN source_reason TEXT;
