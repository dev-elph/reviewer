//! Viewed changes over MCP (stories 263–266): an agent lists a PR's change blocks and marks the
//! mechanical ones viewed with a reason, driven through `Core::call_mcp_tool` against a real
//! fixture repository. The tests assert on what the agent reads back, on the review state the user
//! sees (who marked what, and why), and that nothing reaches GitHub.

mod support;

use reviewer_core::{AppliedBy, AppliedState, BlockId, Core, RepositoryId, ReviewState};
use reviewer_mcp::ToolCall;
use reviewer_testkit::{Change, write};
use serde_json::{Value, json};
use support::scenario::Scenario;

const REPOSITORY: &str = "acme/widgets";
const REASON: &str = "GenesisError → DomainError";

/// An error module: its import, its class on `base` (with a `code` once migrated), then a body
/// far enough below to be a hunk of its own; `changed` rewrites a line of the body.
fn errors_module(class: &str, base: &str, code: Option<&str>, changed: bool) -> String {
    let mut out = format!("from genesis.errors import {base}\n\n\nclass {class}({base}):\n");
    if let Some(code) = code {
        out.push_str(&format!("    code = \"{code}\"\n"));
    }
    out.push_str(&format!("    \"\"\"{class}.\"\"\"\n"));
    for n in 1..=30 {
        if changed && n == 20 {
            out.push_str("    retries = 3\n");
        } else {
            out.push_str(&format!("    step_{n} = {n}\n"));
        }
    }
    out
}

/// A followed PR that moves three error classes from `GenesisError` to `DomainError` and gives
/// each a `code`; `errors/conflict.py` also changes a line of its body.
struct Migration {
    s: Scenario,
    core: Core,
    id: RepositoryId,
    pr: u64,
}

impl Migration {
    fn new() -> Self {
        let s = Scenario::new();
        let classes = [
            ("errors/not_found.py", "NotFound", "not_found", false),
            ("errors/forbidden.py", "Forbidden", "forbidden", false),
            ("errors/conflict.py", "Conflict", "conflict", true),
        ];
        s.fx.commit(
            "main",
            "errors",
            classes
                .iter()
                .map(|(path, class, _, _)| {
                    write(path, errors_module(class, "GenesisError", None, false))
                })
                .collect(),
        );
        s.fx.create_branch("feature", "main");
        s.fx.commit(
            "feature",
            "domain errors",
            classes
                .iter()
                .map(|(path, class, code, changed)| {
                    write(
                        path,
                        errors_module(class, "DomainError", Some(code), *changed),
                    )
                })
                .collect(),
        );
        Self::follow(s)
    }

    /// A followed PR that changes `base`'s files into `feature`'s.
    fn with(base: Vec<Change>, feature: Vec<Change>) -> Self {
        let s = Scenario::new();
        s.fx.commit("main", "base", base);
        s.fx.create_branch("feature", "main");
        s.fx.commit("feature", "feature", feature);
        Self::follow(s)
    }

    fn follow(s: Scenario) -> Self {
        let pr = s.fx.open_pr("feature", "main");
        s.publish(pr);
        let (core, id) = s.core_with_repository();
        core.follow_pull_request(id, pr).expect("follow the PR");
        s.github.clear_log();
        Self { s, core, id, pr }
    }

    fn call(&self, name: &str, arguments: Value) -> Result<Value, String> {
        let result = self.core.call_mcp_tool(&ToolCall {
            name: name.into(),
            arguments,
        });
        if result.is_error {
            Err(result.text)
        } else {
            Ok(serde_json::from_str(&result.text).expect("JSON text"))
        }
    }

    fn ok(&self, name: &str, arguments: Value) -> Value {
        self.call(name, arguments)
            .unwrap_or_else(|error| panic!("{name} failed: {error}"))
    }

    fn pr_args(&self, more: Value) -> Value {
        let mut args = json!({ "repository": REPOSITORY, "number": self.pr });
        if let (Some(args), Value::Object(more)) = (args.as_object_mut(), more) {
            args.extend(more);
        }
        args
    }

    fn blocks(&self, more: Value) -> Vec<Value> {
        self.ok("list_change_blocks", self.pr_args(more))["blocks"]
            .as_array()
            .unwrap()
            .clone()
    }

    fn state(&self) -> ReviewState {
        self.core.review_state(self.id, self.pr).unwrap()
    }
}

fn ids(blocks: &[Value]) -> Vec<String> {
    blocks
        .iter()
        .map(|block| block["id"].as_str().unwrap().to_owned())
        .collect()
}

/// What an agent would check: every changed line is the import, the class's base or its code.
fn mechanical(block: &Value) -> bool {
    block["text"].as_str().is_some_and(|text| {
        text.lines().all(|line| {
            line.starts_with("-from genesis.errors import GenesisError")
                || line.starts_with("+from genesis.errors import DomainError")
                || (line.starts_with("-class ") && line.ends_with("(GenesisError):"))
                || (line.starts_with("+class ") && line.ends_with("(DomainError):"))
                || line.starts_with("+    code = ")
        })
    })
}

fn block_id(id: &str) -> BlockId {
    let (rest, occurrence) = id.rsplit_once('#').unwrap();
    let (path, hash) = rest.rsplit_once('@').unwrap();
    BlockId {
        path: path.into(),
        hash: hash.into(),
        occurrence: occurrence.parse().unwrap(),
    }
}

/// The applied block of `state` that `id` (as an agent reads it) names.
fn applied<'a>(state: &'a ReviewState, id: &str) -> Option<&'a reviewer_core::AppliedBlock> {
    let wanted = block_id(id);
    state.applied.iter().find(|block| {
        block.id.path == wanted.path
            && block.id.occurrence == wanted.occurrence
            && block.id.hash.starts_with(&wanted.hash)
    })
}

#[test]
fn an_agent_marks_the_mechanical_changes_viewed_with_its_reason() {
    let m = Migration::new();
    let blocks = m.blocks(json!({}));
    // Per file: the import, the class with its code; conflict.py also its body.
    assert_eq!(blocks.len(), 7, "{blocks:#?}");
    let first = &blocks[0];
    assert_eq!(first["viewed"], false);
    assert_eq!(first["hunk"], 1);
    assert!(first["text"].as_str().unwrap().starts_with('-'), "{first}");
    let class = blocks
        .iter()
        .find(|block| block["path"] == "errors/not_found.py" && block["new_start"] == 4)
        .expect("the class block");
    assert_eq!(
        class["text"],
        "-class NotFound(GenesisError):\n+class NotFound(DomainError):\n+    code = \"not_found\"\n"
    );

    let (mechanical, rest): (Vec<Value>, Vec<Value>) = blocks.iter().cloned().partition(mechanical);
    assert_eq!(rest.len(), 1, "only conflict.py's body is left: {rest:#?}");
    let marked = m.ok(
        "set_viewed",
        m.pr_args(json!({ "blocks": ids(&mechanical), "viewed": true, "reason": REASON })),
    );
    assert_eq!(marked["marked"], 6);
    assert_eq!(marked["already_viewed"], 0);
    assert!(marked.get("not_found").is_none(), "{marked}");
    assert_eq!(marked["progress"]["blocks_marked_by_agents"], 6);

    // The user sees them viewed, as an agent's, with its reason; and what's left to read.
    let state = m.state();
    for id in ids(&mechanical) {
        let block = applied(&state, &id).expect("viewed");
        assert_eq!(block.source.by, AppliedBy::Agent);
        assert_eq!(block.source.reason.as_deref(), Some(REASON));
    }
    let file = |path: &str| {
        state
            .progress
            .files
            .iter()
            .find(|file| file.path == path)
            .unwrap()
    };
    assert_eq!(file("errors/not_found.py").state, AppliedState::Applied);
    assert_eq!(file("errors/not_found.py").agent_hunks, 1);
    assert_eq!(
        file("errors/conflict.py").state,
        AppliedState::PartiallyApplied
    );
    assert_eq!(state.progress.agent_blocks, 6);
    assert_eq!(state.progress.agent_hunks, 3);
    assert_eq!(state.progress.applied_hunks, 3);
    assert_eq!(state.progress.total_hunks, 4);

    // The agent reads it back the same way.
    let unviewed = m.blocks(json!({ "viewed": false }));
    assert_eq!(ids(&unviewed), ids(&rest));
    let viewed = m.blocks(json!({ "viewed": true }));
    assert_eq!(viewed.len(), 6);
    assert!(
        viewed
            .iter()
            .all(|block| block["viewed_by"] == "agent" && block["reason"] == REASON)
    );

    // Marking again changes nothing.
    let again = m.ok(
        "set_viewed",
        m.pr_args(json!({ "blocks": ids(&mechanical), "viewed": true, "reason": "other" })),
    );
    assert_eq!(
        (again["marked"].clone(), again["already_viewed"].clone()),
        (json!(0), json!(6))
    );
    assert_eq!(
        applied(&m.state(), &ids(&mechanical)[0])
            .unwrap()
            .source
            .reason
            .as_deref(),
        Some(REASON)
    );
    assert_eq!(m.s.github.write_operations(), vec![]);
}

#[test]
fn an_agent_unmarks_only_what_an_agent_marked() {
    let m = Migration::new();
    let blocks = m.blocks(json!({}));
    let (mechanical, rest): (Vec<Value>, Vec<Value>) = blocks.iter().cloned().partition(mechanical);
    m.ok(
        "set_viewed",
        m.pr_args(json!({ "blocks": ids(&mechanical), "viewed": true, "reason": REASON })),
    );
    // The user reads conflict.py's body themselves.
    let body = block_id(&ids(&rest)[0]);
    let revision = m.core.pinned_revision(m.id, m.pr).unwrap();
    let view = m.core.diff_revision(m.id, &revision).unwrap();
    let full = view
        .files
        .iter()
        .flat_map(|file| file.blocks.iter().map(|block| block.id.clone()))
        .find(|id| id.path == body.path && id.hash.starts_with(&body.hash))
        .unwrap();
    m.core.apply_blocks(m.id, m.pr, &[full]).unwrap();
    assert_eq!(
        applied(&m.state(), &ids(&rest)[0]).unwrap().source.by,
        AppliedBy::You
    );

    let wanted = vec![
        ids(&mechanical)[0].clone(),
        ids(&rest)[0].clone(),
        "errors/not_found.py@0123456789ab#0".to_owned(),
    ];
    let unmarked = m.ok(
        "set_viewed",
        m.pr_args(json!({ "blocks": wanted, "viewed": false })),
    );
    assert_eq!(unmarked["unmarked"], 1);
    assert_eq!(unmarked["viewed_by_user"], json!([ids(&rest)[0]]));
    assert_eq!(
        unmarked["not_found"],
        json!(["errors/not_found.py@0123456789ab#0"])
    );
    let state = m.state();
    assert!(applied(&state, &ids(&mechanical)[0]).is_none());
    assert!(
        applied(&state, &ids(&rest)[0]).is_some(),
        "the user's stays"
    );
    assert_eq!(state.progress.agent_blocks, 5);
    assert_eq!(m.s.github.write_operations(), vec![]);
}

#[test]
fn blocks_come_in_pages_and_by_path() {
    let m = Migration::new();
    let all = ids(&m.blocks(json!({})));

    let mut paged = Vec::new();
    let mut cursor: Option<String> = None;
    loop {
        let mut args = json!({ "limit": 3 });
        if let Some(cursor) = &cursor {
            args["cursor"] = json!(cursor);
        }
        let page = m.ok("list_change_blocks", m.pr_args(args));
        let blocks = page["blocks"].as_array().unwrap();
        assert!(blocks.len() <= 3);
        paged.extend(ids(blocks));
        match page["next_cursor"].as_str() {
            Some(next) => cursor = Some(next.to_owned()),
            None => break,
        }
    }
    assert_eq!(paged, all);

    let in_file = m.blocks(json!({ "path": "errors/conflict.py" }));
    assert_eq!(in_file.len(), 3);
    assert!(
        in_file
            .iter()
            .all(|block| block["path"] == "errors/conflict.py")
    );
    assert_eq!(m.blocks(json!({ "path": "errors/" })).len(), 7);

    let stale = m
        .call(
            "list_change_blocks",
            m.pr_args(json!({ "cursor": "0000000000ff:3" })),
        )
        .unwrap_err();
    assert!(stale.contains("another revision"), "{stale}");
}

#[test]
fn marking_viewed_needs_a_short_reason() {
    let m = Migration::new();
    let first = ids(&m.blocks(json!({})))[0].clone();
    let missing = m
        .call(
            "set_viewed",
            m.pr_args(json!({ "blocks": [first.clone()], "viewed": true })),
        )
        .unwrap_err();
    assert!(missing.contains("reason"), "{missing}");
    let long = m
        .call(
            "set_viewed",
            m.pr_args(json!({ "blocks": [first], "viewed": true, "reason": "x".repeat(200) })),
        )
        .unwrap_err();
    assert!(long.contains("120 characters"), "{long}");
    let empty = m
        .call(
            "set_viewed",
            m.pr_args(json!({ "blocks": [], "viewed": true, "reason": REASON })),
        )
        .unwrap_err();
    assert!(empty.contains("blocks is empty"), "{empty}");
    assert!(m.state().applied.is_empty());
}

#[test]
fn the_tests_are_what_guided_calls_tests_and_marked_in_one_call() {
    let files = |change: &str| {
        vec![
            write(
                "errors/not_found.py",
                format!("class NotFound:\n    code = {change}\n"),
            ),
            write(
                "tests/test_errors.py",
                format!("def test_code():\n    assert {change}\n"),
            ),
            // A test file only by this repository's own glob.
            write("seed/users.py", format!("USERS = {change}\n")),
        ]
    };
    let m = Migration::with(files("1"), files("2"));
    m.core
        .set_test_settings(m.id, vec!["seed/**".to_owned()])
        .unwrap();

    let tests = m.blocks(json!({ "tests": true }));
    let paths: Vec<&str> = tests
        .iter()
        .map(|block| block["path"].as_str().unwrap())
        .collect();
    assert_eq!(paths, ["seed/users.py", "tests/test_errors.py"]);
    assert!(tests.iter().all(|block| block["test"] == true));
    let code = m.blocks(json!({ "tests": false }));
    assert_eq!(code.len(), 1);
    assert!(code[0].get("test").is_none(), "{}", code[0]);

    // "Mark the tests viewed": one call, no ids.
    let marked = m.ok(
        "set_viewed",
        m.pr_args(json!({ "tests": true, "viewed": true, "reason": "Tests" })),
    );
    assert_eq!(
        (marked["chosen"].clone(), marked["marked"].clone()),
        (json!(2), json!(2))
    );
    let state = m.state();
    assert_eq!(state.applied.len(), 2);
    assert!(
        state
            .applied
            .iter()
            .all(|block| block.source.by == AppliedBy::Agent
                && block.source.reason.as_deref() == Some("Tests")
                && block.id.path != "errors/not_found.py")
    );

    // Chosen by path, and taken back the same way.
    let unmarked = m.ok(
        "set_viewed",
        m.pr_args(json!({ "path": "seed/", "viewed": false })),
    );
    assert_eq!(
        (unmarked["chosen"].clone(), unmarked["unmarked"].clone()),
        (json!(1), json!(1))
    );
    assert_eq!(m.state().applied.len(), 1);

    let both = m
        .call(
            "set_viewed",
            m.pr_args(
                json!({ "blocks": [ids(&code)[0]], "tests": true, "viewed": true, "reason": "x" }),
            ),
        )
        .unwrap_err();
    assert!(both.contains("not both"), "{both}");
    let neither = m
        .call(
            "set_viewed",
            m.pr_args(json!({ "viewed": true, "reason": "x" })),
        )
        .unwrap_err();
    assert!(neither.contains("tests: true"), "{neither}");
    assert_eq!(m.s.github.write_operations(), vec![]);
}
