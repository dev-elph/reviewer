//! Coding agents over MCP (stories 239–249), driven through `Core::call_mcp_tool` (what the
//! app's socket hands every call to) against a real fixture repository and the fake GitHub. The
//! tests assert on what the agent reads back, on the drafts and outbox the user sees, and that
//! nothing an agent does is written to GitHub.

mod support;

use reviewer_core::{
    Core, CurrentView, DraftTarget, NewDraft, NewNote, NewOutboxItem, NoteAuthor, OutboxKind,
    RepositoryId, ThreadAction,
};
use reviewer_github::fake::NewThread;
use reviewer_github::{Author, DiffSide};
use reviewer_mcp::ToolCall;
use reviewer_testkit::{numbered_lines, write};
use serde_json::{Value, json};
use support::VIEWER;
use support::scenario::Scenario;

const APP: &str = "src/app.py";
const REPOSITORY: &str = "acme/widgets";

/// The PR's `src/app.py`: line 20 becomes three lines (new 20–22).
fn app_after() -> String {
    let mut out = String::new();
    for n in 1..=40 {
        match n {
            20 => out.push_str("def fetch(conn):\n    retry(conn)\n    return conn.read()\n"),
            _ => out.push_str(&format!("line {n}\n")),
        }
    }
    out
}

/// A followed PR with CodeRabbit's thread on line 21, a comment of the user's own pending review
/// on line 22, and bob's top-level comment.
struct Agent {
    s: Scenario,
    core: Core,
    id: RepositoryId,
    pr: u64,
    rabbit: String,
    rabbit_comment: String,
    pending_comment: String,
    bob_comment: String,
}

impl Agent {
    fn new() -> Self {
        let s = Scenario::new();
        s.fx.commit(
            "main",
            "base",
            vec![write(APP, numbered_lines("line", 1..=40))],
        );
        s.fx.create_branch("feature", "main");
        s.fx.commit("feature", "fetch", vec![write(APP, app_after())]);
        let pr = s.fx.open_pr("feature", "main");
        let pr_ref = s.publish_with(pr, |new| {
            new.title("Fetch with retries")
                .author("alice")
                .body("Retries reads.")
        });
        let rabbit = s.github.add_thread(
            &pr_ref,
            NewThread::line(APP, 21, "Consider a backoff.").by(Author::bot("coderabbitai")),
        );
        let review = s
            .github
            .start_pending_review_on_web(&pr_ref, &s.fx.pr_head(pr), "");
        let pending = s.github.add_thread(
            &pr_ref,
            NewThread::line(APP, 22, "Unsent")
                .by(VIEWER)
                .in_review(&review),
        );
        let bob_comment = s
            .github
            .add_conversation_comment(&pr_ref, "bob", "Looks good overall.");
        let (core, id) = s.core_with_repository();
        core.follow_pull_request(id, pr).expect("follow the PR");
        s.github.clear_log();
        Self {
            core,
            id,
            pr,
            rabbit: rabbit.thread_id,
            rabbit_comment: rabbit.comment_id,
            pending_comment: pending.comment_id,
            bob_comment,
            s,
        }
    }

    /// Calls a tool; its JSON answer, or the error it gave.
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

    /// `repository` and `number`, with `more`.
    fn pr_args(&self, more: Value) -> Value {
        let mut args = json!({ "repository": REPOSITORY, "number": self.pr });
        if let (Some(args), Value::Object(more)) = (args.as_object_mut(), more) {
            args.extend(more);
        }
        args
    }

    fn assert_nothing_written_to_github(&self) {
        assert_eq!(self.s.github.write_operations(), vec![]);
    }
}

#[test]
fn an_agent_finds_the_followed_pr_its_folder_and_the_pinned_revision() {
    let a = Agent::new();
    let list = a.ok("list_pull_requests", json!({}));
    let prs = list["pull_requests"].as_array().unwrap();
    assert_eq!(prs.len(), 1);
    let pr = &prs[0];
    assert_eq!(pr["repository"], REPOSITORY);
    assert_eq!(pr["number"], a.pr);
    assert_eq!(pr["title"], "Fetch with retries");
    assert_eq!(pr["head_branch"], "feature");
    assert_eq!(pr["base_branch"], "main");
    assert_eq!(pr["state"], "open");
    assert_eq!(pr["pinned_head"], a.s.fx.pr_head(a.pr));
    assert_eq!(pr["new_revision_available"], false);
    let clone = std::fs::canonicalize(a.s.fx.clone_dir()).unwrap();
    let folder = pr["local_folders"][0]["path"].as_str().unwrap();
    assert_eq!(std::fs::canonicalize(folder).unwrap(), clone);

    let details = a.ok("get_pull_request", a.pr_args(json!({})));
    let pinned = a.core.pinned_revision(a.id, a.pr).unwrap();
    let revision = &details["pinned_revision"];
    assert_eq!(revision["head"], pinned.head.to_string());
    assert_eq!(revision["merge_base"], pinned.merge_base.to_string());
    assert_eq!(details["description"], "Retries reads.");
    // The refs it names are in the clone, where the agent's git finds them.
    let pinned_ref = revision["ref"].as_str().unwrap();
    assert!(pinned_ref.starts_with("refs/reviewer/pr/"));
    assert_eq!(a.s.fx.clone_rev_parse(pinned_ref), pinned.head.to_string());
    let head_ref = details["refs"]["head"].as_str().unwrap();
    assert_eq!(a.s.fx.clone_rev_parse(head_ref), pinned.head.to_string());
    a.assert_nothing_written_to_github();
}

#[test]
fn the_current_view_is_what_the_ui_last_reported() {
    let a = Agent::new();
    assert_eq!(a.ok("get_current_view", json!({}))["open"], false);

    a.core.set_current_view(Some(CurrentView {
        repository_id: a.id,
        number: a.pr,
        tab: Some("changes".into()),
        path: Some(APP.into()),
        side: Some(DiffSide::Right),
        start_line: Some(20),
        end_line: Some(22),
    }));
    let view = a.ok("get_current_view", json!({}));
    assert_eq!(view["open"], true);
    assert_eq!(view["repository"], REPOSITORY);
    assert_eq!(view["number"], a.pr);
    assert_eq!(view["tab"], "changes");
    assert_eq!(view["path"], APP);
    assert_eq!(view["side"], "RIGHT");
    assert_eq!(
        (view["start_line"].as_u64(), view["end_line"].as_u64()),
        (Some(20), Some(22))
    );

    a.core.set_current_view(None);
    assert_eq!(a.ok("get_current_view", json!({}))["open"], false);
}

#[test]
fn threads_and_the_conversation_come_with_ids_and_pending_comments_marked() {
    let a = Agent::new();
    let threads = a.ok("list_threads", a.pr_args(json!({})));
    let list = threads["threads"].as_array().unwrap();
    let rabbit = list.iter().find(|t| t["id"] == a.rabbit.as_str()).unwrap();
    assert_eq!(rabbit["on_pinned_revision"]["path"], APP);
    assert_eq!(rabbit["on_pinned_revision"]["end_line"], 21);
    assert_eq!(rabbit["comments"][0]["id"], a.rabbit_comment.as_str());
    assert_eq!(rabbit["comments"][0]["author"], "coderabbitai");
    assert_eq!(rabbit["comments"][0].get("pending"), None);
    let pending = list
        .iter()
        .find(|t| t["comments"][0]["id"] == a.pending_comment.as_str())
        .unwrap();
    assert_eq!(pending["pending"], true);
    assert_eq!(pending["comments"][0]["pending"], true);

    let conversation = a.ok("list_conversation", a.pr_args(json!({})));
    let items = conversation["items"].as_array().unwrap();
    assert_eq!(items[0]["kind"], "description");
    let bob = items
        .iter()
        .find(|item| item["id"] == a.bob_comment.as_str())
        .unwrap();
    assert_eq!(
        (&bob["author"], &bob["body"]),
        (&json!("bob"), &json!("Looks good overall."))
    );
}

#[test]
fn an_agents_drafts_are_ordinary_drafts_and_any_draft_is_edited_or_deleted_by_id() {
    let a = Agent::new();
    let created = a.ok(
        "create_draft",
        a.pr_args(
            json!({ "path": APP, "side": "RIGHT", "start_line": 21, "end_line": 22,
                          "body": "Retry with a backoff?" }),
        ),
    );
    let id = created["draft"]["id"].as_i64().unwrap();
    assert_eq!(created.get("note"), None);

    // The user's own draft, written in the UI.
    let mine = a
        .core
        .create_draft(
            a.id,
            a.pr,
            &NewDraft {
                path: APP.into(),
                target: DraftTarget::File,
                body: "Split this file?".into(),
            },
        )
        .unwrap();

    let drafts = a.core.pull_request_drafts(a.id, a.pr).unwrap();
    let agents = drafts.iter().find(|d| d.id.0 == id).unwrap();
    assert_eq!(agents.body, "Retry with a backoff?");
    assert_eq!(
        (agents.side, agents.start_line, agents.end_line),
        (Some(DiffSide::Right), Some(21), Some(22))
    );
    assert!(!agents.outside_diff && !agents.needs_triage);

    let listed = a.ok("list_drafts", a.pr_args(json!({})));
    assert_eq!(listed["drafts"].as_array().unwrap().len(), 2);

    a.ok(
        "update_draft",
        json!({ "draft_id": mine.id.0, "body": "Split into two files?" }),
    );
    assert_eq!(a.core.draft(mine.id).unwrap().body, "Split into two files?");
    a.ok("delete_draft", json!({ "draft_id": id }));
    let left: Vec<i64> = a
        .core
        .pull_request_drafts(a.id, a.pr)
        .unwrap()
        .iter()
        .map(|d| d.id.0)
        .collect();
    assert_eq!(left, vec![mine.id.0]);

    // Lines the diff doesn't show become a file comment that quotes them.
    let outside = a.ok(
        "create_draft",
        a.pr_args(json!({ "path": APP, "end_line": 5, "body": "Unrelated, but…" })),
    );
    assert_eq!(outside["draft"]["outside_diff"], true);
    assert!(
        outside["note"]
            .as_str()
            .unwrap()
            .contains("outside the diff")
    );
    a.assert_nothing_written_to_github();
}

#[test]
fn drafts_that_cant_be_placed_are_refused_with_a_reason() {
    let a = Agent::new();
    let refused = |args: Value| a.call("create_draft", a.pr_args(args)).unwrap_err();
    assert!(
        refused(json!({ "path": APP, "start_line": 9, "end_line": 3, "body": "x" }))
            .contains("after end_line")
    );
    assert!(!refused(json!({ "path": APP, "end_line": 500, "body": "x" })).is_empty());
    assert!(!refused(json!({ "path": "src/missing.py", "body": "x" })).is_empty());
    assert!(refused(json!({ "path": APP, "side": "RIGHT", "body": "x" })).contains("end_line"));
    assert!(
        refused(json!({ "path": APP, "side": "UP", "end_line": 3, "body": "x" }))
            .contains("RIGHT or LEFT")
    );
    assert!(refused(json!({ "path": APP, "end_line": 21, "body": "  " })).contains("empty"));

    assert!(
        a.call("update_draft", json!({ "draft_id": 999, "body": "x" }))
            .unwrap_err()
            .contains("doesn't exist")
    );
    assert!(
        a.call("delete_draft", json!({ "draft_id": 999 }))
            .unwrap_err()
            .contains("doesn't exist")
    );
    assert_eq!(a.core.pull_request_drafts(a.id, a.pr).unwrap(), vec![]);
}

#[test]
fn an_agent_explains_code_in_private_notes_and_answers_the_users() {
    let a = Agent::new();
    let mine = a
        .core
        .create_note(
            a.id,
            a.pr,
            &NewNote {
                path: APP.into(),
                target: DraftTarget::Lines {
                    side: DiffSide::Right,
                    start: 22,
                    end: 22,
                },
                body: "Who closes the connection?".into(),
            },
            NoteAuthor::You,
        )
        .unwrap();

    let created = a.ok(
        "create_note",
        a.pr_args(json!({
            "path": APP, "start_line": 20, "end_line": 21, "body": "Every read now goes through here."
        })),
    );
    let created = &created["note"];
    assert_eq!(
        (
            &created["side"],
            &created["start_line"],
            &created["end_line"]
        ),
        (&json!("RIGHT"), &json!(20), &json!(21))
    );
    assert_eq!(created["entries"][0]["author"], "agent");
    a.ok(
        "create_note",
        a.pr_args(json!({ "path": APP, "body": "Read this file first." })),
    );

    a.ok(
        "reply_to_note",
        json!({ "note_id": mine.id.0, "body": "The pool does." }),
    );
    let listed = a.ok("list_notes", a.pr_args(json!({})));
    assert_eq!(listed["pinned_head"], a.s.fx.pr_head(a.pr));
    let notes = listed["notes"].as_array().unwrap();
    assert_eq!(notes.len(), 3);
    assert_eq!(notes[0]["end_line"], Value::Null, "the whole file's first");
    let entries = notes[2]["entries"].as_array().unwrap();
    assert_eq!(
        (&entries[0]["author"], &entries[1]["author"]),
        (&json!("user"), &json!("agent"))
    );
    assert_eq!(entries[1]["body"], "The pool does.");
    assert!(notes[2].get("not_placed").is_none());

    // It changes and deletes what agents wrote, never the user's words.
    let (users, agents) = (&entries[0]["id"], &entries[1]["id"]);
    a.ok(
        "update_note",
        json!({ "entry_id": agents, "body": "The pool does, in close()." }),
    );
    for (tool, args) in [
        ("update_note", json!({ "entry_id": users, "body": "x" })),
        ("delete_note", json!({ "entry_id": users })),
    ] {
        let refused = a.call(tool, args).unwrap_err();
        assert!(refused.contains("wrote that"), "{refused}");
    }
    let note = a.core.note(mine.id).unwrap();
    assert_eq!(note.entries[0].body, "Who closes the connection?");
    assert_eq!(note.entries[1].body, "The pool does, in close().");

    let left = a.ok("delete_note", json!({ "entry_id": agents }));
    assert_eq!(left["note"]["entries"].as_array().unwrap().len(), 1);
    let emptied = a.ok(
        "delete_note",
        json!({ "entry_id": created["entries"][0]["id"] }),
    );
    assert_eq!(emptied["note"], Value::Null);
    assert_eq!(a.core.pull_request_notes(a.id, a.pr).unwrap().len(), 2);

    // Notes are no drafts, and nothing to send.
    let pr = a.ok("get_pull_request", a.pr_args(json!({})));
    assert_eq!((&pr["notes"], &pr["drafts"]), (&json!(2), &json!(0)));
    assert!(a.core.pull_request_drafts(a.id, a.pr).unwrap().is_empty());
    a.assert_nothing_written_to_github();
}

#[test]
fn replies_and_reactions_wait_in_the_outbox_and_are_edited_or_removed_by_id() {
    let a = Agent::new();
    let queued = a.ok(
        "queue_reply",
        a.pr_args(json!({ "thread_id": a.rabbit, "body": "Good idea, will add one." })),
    );
    let reply = queued["item"]["id"].as_i64().unwrap();
    assert_eq!(queued["item"]["kind"], "reply");

    a.ok(
        "update_queued_reply",
        json!({ "item_id": reply, "body": "Added a backoff." }),
    );
    let reaction = a.ok(
        "queue_reaction",
        a.pr_args(json!({ "subject_id": a.rabbit_comment, "content": "thumbs_up" })),
    );
    let reaction_item = reaction["item"]["id"].as_i64().unwrap();
    assert!(
        reaction["reactions"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["content"] == "THUMBS_UP" && r["mine"] == true && r["queued"] == true)
    );
    a.ok(
        "queue_reaction",
        a.pr_args(json!({ "subject_id": a.bob_comment, "content": "HEART" })),
    );

    // What the user sees in the outbox.
    let outbox = a.core.pull_request_outbox(a.id, a.pr).unwrap();
    let kinds: Vec<OutboxKind> = outbox.iter().map(|item| item.kind).collect();
    assert_eq!(
        kinds,
        vec![
            OutboxKind::Reply,
            OutboxKind::Reaction,
            OutboxKind::Reaction
        ]
    );
    assert_eq!(outbox[0].body.as_deref(), Some("Added a backoff."));
    assert_eq!(outbox[0].action, None);

    let listed = a.ok("list_outbox", a.pr_args(json!({})));
    assert_eq!(listed["items"].as_array().unwrap().len(), 3);
    assert_eq!(listed["items"][0]["thread_id"], a.rabbit.as_str());

    a.ok("delete_queued_item", json!({ "item_id": reply }));
    a.ok("delete_queued_item", json!({ "item_id": reaction_item }));
    assert_eq!(a.core.pull_request_outbox(a.id, a.pr).unwrap().len(), 1);
    a.assert_nothing_written_to_github();
}

#[test]
fn what_agents_may_not_queue_or_change_is_refused() {
    let a = Agent::new();
    // A pending comment takes no reactions: only the user sees it.
    let pending = a
        .call(
            "queue_reaction",
            a.pr_args(json!({ "subject_id": a.pending_comment, "content": "EYES" })),
        )
        .unwrap_err();
    assert!(pending.contains("pending review"), "{pending}");
    assert!(
        a.call(
            "queue_reaction",
            a.pr_args(json!({ "subject_id": a.rabbit_comment, "content": "SHRUG" }))
        )
        .unwrap_err()
        .contains("THUMBS_UP")
    );
    assert!(
        !a.call(
            "queue_reply",
            a.pr_args(json!({ "thread_id": "PRRT_nope", "body": "Hi" }))
        )
        .unwrap_err()
        .is_empty()
    );

    // The user's resolve action stays theirs.
    let resolve = a
        .core
        .queue_outbox_item(
            a.id,
            a.pr,
            &NewOutboxItem::ResolveAction {
                thread_id: a.rabbit.clone(),
                action: ThreadAction::Resolve,
            },
        )
        .unwrap();
    let refused = a
        .call("delete_queued_item", json!({ "item_id": resolve.id.0 }))
        .unwrap_err();
    assert!(refused.contains("resolve action"), "{refused}");
    let refused = a
        .call(
            "update_queued_reply",
            json!({ "item_id": resolve.id.0, "body": "x" }),
        )
        .unwrap_err();
    assert!(refused.contains("not a draft reply"), "{refused}");
    assert_eq!(a.core.pull_request_outbox(a.id, a.pr).unwrap().len(), 1);
    a.assert_nothing_written_to_github();
}

#[test]
fn unknown_repositories_prs_and_tools_are_explained() {
    let a = Agent::new();
    let unknown = a
        .call(
            "list_drafts",
            json!({ "repository": "acme/nope", "number": a.pr }),
        )
        .unwrap_err();
    assert!(unknown.contains("no repository acme/nope"), "{unknown}");
    let unfollowed = a
        .call(
            "list_threads",
            json!({ "repository": REPOSITORY, "number": 999 }),
        )
        .unwrap_err();
    assert!(
        unfollowed.contains("doesn't follow acme/widgets#999"),
        "{unfollowed}"
    );
    let missing = a
        .call("list_threads", json!({ "repository": REPOSITORY }))
        .unwrap_err();
    assert!(missing.contains("number"), "{missing}");
    let tool = a.call("publish_review", json!({})).unwrap_err();
    assert!(tool.contains("no tool named publish_review"), "{tool}");
}

#[test]
fn mcp_is_off_until_turned_on_and_the_last_call_is_remembered() {
    let a = Agent::new();
    assert!(!a.core.mcp_enabled().unwrap());
    a.core.set_mcp_enabled(true).unwrap();
    assert!(a.core.mcp_enabled().unwrap());
    a.core.set_mcp_enabled(false).unwrap();
    assert!(!a.core.mcp_enabled().unwrap());

    assert_eq!(a.core.last_mcp_call(), None);
    a.ok("list_pull_requests", json!({}));
    let last = a.core.last_mcp_call().unwrap();
    assert_eq!(
        (last.tool.as_str(), last.failed),
        ("list_pull_requests", false)
    );
    let _ = a.call("delete_draft", json!({ "draft_id": 1 }));
    assert!(a.core.last_mcp_call().unwrap().failed);
}
