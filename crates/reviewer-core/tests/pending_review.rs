//! Your pending review on GitHub (stories 234–238), driven through the core service API against
//! real fixture repositories and the fake GitHub: Add to pending review (threads and replies go,
//! nothing is submitted, the rest stays queued), one model wherever the review was started (its
//! comments show as pending comments, never as drafts), continuing it and submitting it with
//! Publish, comments changed elsewhere, editing and deleting pending comments (W12, W13), moving
//! the review when new threads must join it on a newer commit (with triage), and a send that
//! stops part-way keeping what landed. Nothing here reaches the real GitHub.

mod support;

use std::sync::Arc;

use reviewer_core::{
    AddedToPendingReview, Core, CoreError, Draft, DraftTarget, NewDraft, NewOutboxItem, OutboxItem,
    OutboxKind, PendingReviewInfo, PublishError, PublishFailure, PublishProgress, PublishRequest,
    PublishedReview, RepositoryId, ReviewEvent, Thread, ThreadAction, TriageAction, TriageOutcome,
};
use reviewer_github::fake::{FakeGitHub, NewPullRequest, NewThread};
use reviewer_github::{
    DeleteReview, DiffSide, Error as GitHubError, GitHub, OperationId, PrRef, ReviewState,
    SubmitReview, ThreadAnchor, WriteOutcome, WriteRequest,
};
use reviewer_testkit::{delete, write};
use support::scenario::Scenario;

use DiffSide::Right;
use OperationId::{R5, R7, R10, W1, W2, W3, W4, W5, W8, W12, W13};

const APP: &str = "src/app.py";
const NOTES: &str = "docs/notes.md";
/// Added by the PR's first commit, deleted by its second.
const EXTRA: &str = "src/extra.py";

const FETCH: [&str; 3] = [
    "def fetch(conn):",
    "    retry(conn)",
    "    return conn.read()",
];

/// `line N` for 1..=40, with some lines replaced by several (or none).
fn app(replace: &[(u32, &[&str])]) -> String {
    let mut out = String::new();
    for n in 1..=40 {
        match replace.iter().find(|(at, _)| *at == n) {
            Some((_, lines)) => lines.iter().for_each(|line| {
                out.push_str(line);
                out.push('\n');
            }),
            None => out.push_str(&format!("line {n}\n")),
        }
    }
    out
}

/// The PR's `src/app.py`: line 20 becomes [`FETCH`] (new 20–22), old lines 30–31 go.
fn pr_app() -> String {
    app(&[(20, &FETCH), (30, &[]), (31, &[])])
}

/// The first commit of the PR.
fn first_commit() -> Vec<reviewer_testkit::Change> {
    vec![
        write(APP, pr_app()),
        write(NOTES, "# Notes\n\nBetter notes.\n"),
        write(EXTRA, "def extra():\n    pass\n"),
    ]
}

/// The second commit: the notes change again and the extra file goes.
fn second_commit() -> Vec<reviewer_testkit::Change> {
    vec![
        write(NOTES, "# Notes\n\nEven better notes.\n"),
        delete(EXTRA),
    ]
}

/// A followed PR with alice's thread on it (cached when following).
struct Web {
    s: Scenario,
    core: Core,
    id: RepositoryId,
    pr: u64,
    pr_ref: PrRef,
    /// Alice's thread, which your pending review may reply to.
    alice: String,
}

impl Web {
    /// The PR as one commit ([`first_commit`]).
    fn new() -> Self {
        Self::build(false)
    }

    /// The PR as two commits: `first` is the first one's id; the PR is followed at the second.
    fn two_commits() -> (Self, String) {
        let web = Self::build(true);
        let first = web.s.fx.rev_parse("refs/heads/feature^");
        (web, first)
    }

    fn build(two_commits: bool) -> Self {
        let s = Scenario::new();
        s.fx.commit(
            "main",
            "base files",
            vec![
                write(APP, app(&[])),
                write(NOTES, "# Notes\n\nSome notes.\n"),
            ],
        );
        s.fx.create_branch("feature", "main");
        s.fx.commit("feature", "fetch with retries", first_commit());
        if two_commits {
            s.fx.commit("feature", "tidy up", second_commit());
        }
        let pr = s.fx.open_pr("feature", "main");
        let pr_ref = s.publish_with(pr, |new: NewPullRequest| new.title("Fetch with retries"));
        let alice = s
            .github
            .add_thread(&pr_ref, NewThread::line(APP, 21, "Why retry?").by("alice"));
        let (core, id) = s.core_with_repository();
        core.follow_pull_request(id, pr).expect("follow the PR");
        s.github.clear_log();
        Self {
            s,
            core,
            id,
            pr,
            pr_ref,
            alice: alice.thread_id,
        }
    }

    fn head(&self) -> String {
        self.core
            .followed_pull_request(self.id, self.pr)
            .unwrap()
            .pinned_revision
            .head_oid
    }

    /// You start a pending review on github.com (or a tool does, as you) at `commit`; returns
    /// its id.
    fn start_on_web(&self, commit: &str) -> String {
        self.s
            .github
            .start_pending_review_on_web(&self.pr_ref, commit, "")
    }

    /// A comment starting a thread, added to your pending review elsewhere; returns its id.
    fn comment_on_web(&self, review: &str, thread: NewThread) -> String {
        self.s
            .github
            .add_thread(&self.pr_ref, thread.in_review(review))
            .comment_id
    }

    /// A reply to alice's thread, added to your pending review elsewhere.
    fn reply_on_web(&self, review: &str, body: &str) -> String {
        self.s.github.add_reply_in_review(review, &self.alice, body)
    }

    /// Something done on github.com through the API (deleting or submitting the review): not in
    /// Reviewer's audit log, nor in the fake's log.
    fn on_the_web<T>(&self, act: impl FnOnce(&FakeGitHub) -> T) -> T {
        self.s
            .github
            .set_write_observer(Arc::new(|_: &WriteRequest, _: WriteOutcome<'_>| {}));
        let out = act(&self.s.github);
        self.s.github.set_write_observer(self.core.audit_observer());
        self.s.github.clear_log();
        out
    }

    fn drafts(&self) -> Vec<Draft> {
        self.core.pull_request_drafts(self.id, self.pr).unwrap()
    }

    fn draft(&self, body_start: &str) -> Draft {
        self.drafts()
            .into_iter()
            .find(|draft| draft.body.starts_with(body_start))
            .unwrap_or_else(|| panic!("no draft {body_start:?}: {:#?}", self.drafts()))
    }

    fn outbox(&self) -> Vec<OutboxItem> {
        self.core.pull_request_outbox(self.id, self.pr).unwrap()
    }

    fn local_draft(&self, path: &str, target: DraftTarget, body: &str) -> Draft {
        self.core
            .create_draft(
                self.id,
                self.pr,
                &NewDraft {
                    path: path.into(),
                    target,
                    body: body.into(),
                },
            )
            .expect("create the draft")
    }

    fn queue(&self, item: NewOutboxItem) -> OutboxItem {
        self.core
            .queue_outbox_item(self.id, self.pr, &item)
            .expect("queue")
    }

    fn add(&self) -> Result<AddedToPendingReview, PublishError> {
        self.core.add_to_pending_review(self.id, self.pr)
    }

    fn publish(&self, body: &str) -> Result<PublishedReview, PublishError> {
        self.core.publish_review(self.id, self.pr, &comment(body))
    }

    /// ⌘R: the PR read in full, threads included.
    fn sync(&self) {
        let report = self
            .core
            .sync_followed_pull_request(self.id, self.pr)
            .unwrap();
        assert!(report.problems.is_empty(), "{:?}", report.problems);
    }

    fn pending(&self) -> Option<PendingReviewInfo> {
        self.core.pending_review(self.id, self.pr).unwrap()
    }

    /// Every thread as shown (placed and outdated).
    fn threads(&self) -> Vec<Thread> {
        let threads = self.core.pull_request_threads(self.id, self.pr).unwrap();
        threads.placed.into_iter().chain(threads.outdated).collect()
    }

    fn thread(&self, first_body: &str) -> Thread {
        self.threads()
            .into_iter()
            .find(|thread| thread.comments[0].body == first_body)
            .unwrap_or_else(|| panic!("no thread {first_body:?}: {:#?}", self.threads()))
    }

    fn writes(&self) -> Vec<OperationId> {
        self.s.github.write_operations()
    }

    fn reads(&self) -> Vec<OperationId> {
        self.s.github.read_operations()
    }

    /// Your pending review on GitHub.
    fn on_github(&self) -> reviewer_github::Review {
        self.s
            .github
            .pending_review_of(&self.pr_ref)
            .expect("a pending review on GitHub")
    }

    /// The comments of your pending review on GitHub, by body.
    fn pending_bodies_on_github(&self) -> Vec<String> {
        let review = self.on_github().id;
        let mut bodies: Vec<String> = self
            .s
            .github
            .threads_on(&self.pr_ref)
            .into_iter()
            .flat_map(|thread| thread.comments)
            .filter(|comment| comment.review_id.as_deref() == Some(review.as_str()))
            .map(|comment| comment.body)
            .collect();
        bodies.sort();
        bodies
    }
}

fn comment(body: &str) -> PublishRequest {
    PublishRequest {
        body: body.into(),
        event: ReviewEvent::Comment,
    }
}

fn lines(side: DiffSide, start: u32, end: u32) -> DraftTarget {
    DraftTarget::Lines { side, start, end }
}

fn line(n: u32) -> DraftTarget {
    lines(Right, n, n)
}

fn reply(thread_id: &str, body: &str, action: Option<ThreadAction>) -> NewOutboxItem {
    NewOutboxItem::Reply {
        thread_id: thread_id.into(),
        body: body.into(),
        action,
    }
}

fn sorted(bodies: &[&str]) -> Vec<String> {
    let mut bodies: Vec<String> = bodies.iter().map(|body| (*body).to_owned()).collect();
    bodies.sort();
    bodies
}

#[test]
fn adding_to_your_pending_review_sends_threads_and_replies_and_keeps_the_rest_queued() {
    let w = Web::new();
    w.local_draft(APP, line(21), "Retry how often?");
    w.local_draft(NOTES, DraftTarget::File, "Notes need a heading.");
    w.queue(reply(
        &w.alice,
        "Three times, then give up.",
        Some(ThreadAction::Resolve),
    ));
    w.queue(NewOutboxItem::Comment {
        body: "Thanks!".into(),
    });

    let preview = w.core.publish_preview(w.id, w.pr, &comment("")).unwrap();
    assert_eq!(preview.add_blocked, None);
    assert_eq!(preview.pending_review, None);

    let mut progress = Vec::new();
    let added = w
        .core
        .add_to_pending_review_with_progress(w.id, w.pr, &mut |step| progress.push(step))
        .expect("add to the pending review");

    // R5, R10, then W1, a thread per draft and the reply inside the review: no W4.
    assert_eq!(w.reads(), vec![R5, R10]);
    assert_eq!(w.writes(), vec![W1, W2, W2, W3]);
    assert_eq!(
        progress,
        vec![
            PublishProgress::Checking,
            PublishProgress::Starting,
            PublishProgress::Posting { index: 1, total: 2 },
            PublishProgress::Posting { index: 2, total: 2 },
            PublishProgress::Replying { index: 1, total: 1 },
        ]
    );
    let review = w.on_github();
    assert_eq!(review.state, ReviewState::Pending);
    assert_eq!(
        added,
        AddedToPendingReview {
            repository_id: w.id,
            number: w.pr,
            review_id: review.id.clone(),
            started: true,
            moved: false,
            threads: 2,
            replies: 1,
            drafts_deleted: 2,
            drafts_kept: 0,
            outbox_sent: 0,
        }
    );
    assert_eq!(
        w.pending_bodies_on_github(),
        sorted(&[
            "Notes need a heading.",
            "Retry how often?",
            "Three times, then give up."
        ])
    );

    // The drafts are pending comments now. The reply left the outbox; its resolve action, the
    // comment and anything else that needs others to see it waits for Publish.
    assert!(w.drafts().is_empty());
    let kinds: Vec<OutboxKind> = w.outbox().iter().map(|item| item.kind).collect();
    assert_eq!(kinds, vec![OutboxKind::ResolveAction, OutboxKind::Comment]);

    // After the sync that follows, they show where threads show, marked pending.
    w.sync();
    let retry = w.thread("Retry how often?");
    assert!(retry.pending && retry.comments[0].pending);
    assert!(!retry.viewer_can_resolve);
    assert!(w.thread("Notes need a heading.").pending);
    let alice = w.thread("Why retry?");
    assert!(!alice.pending);
    let flags: Vec<bool> = alice.comments.iter().map(|c| c.pending).collect();
    assert_eq!(flags, vec![false, true]);
    assert_eq!(
        w.pending(),
        Some(PendingReviewInfo {
            review_id: review.id,
            commit_oid: Some(w.head()),
            threads: 2,
            replies: 1,
            comments: 3,
            moves: false,
        })
    );
}

#[test]
fn adding_again_continues_the_review_and_publishing_submits_it() {
    let w = Web::new();
    w.local_draft(APP, line(21), "Retry how often?");
    let first = w.add().expect("add");
    w.sync();

    // More drafts later: they join the same review (no W1).
    w.local_draft(NOTES, DraftTarget::File, "Notes need a heading.");
    w.queue(reply(&w.alice, "Three times.", None));
    w.s.github.clear_log();
    let again = w.add().expect("add again");
    assert_eq!(w.writes(), vec![W2, W3]);
    assert!(!again.started);
    assert_eq!(again.review_id, first.review_id);
    assert_eq!((again.threads, again.replies), (1, 1));
    assert_eq!(w.on_github().id, first.review_id);
    w.sync();

    // The preview shows what's pending; nothing is left to add.
    let preview = w.core.publish_preview(w.id, w.pr, &comment("")).unwrap();
    let pending = preview.pending_review.expect("the pending review");
    assert_eq!((pending.threads, pending.replies), (2, 1));
    assert!(preview.starts_review);
    assert_eq!(preview.blocked, None);
    assert_eq!(
        preview.add_blocked.map(|blocked| blocked.code).as_deref(),
        Some("nothing_to_add")
    );

    // Publish submits it with the summary: one review holds everything.
    w.queue(NewOutboxItem::Comment {
        body: "Thanks!".into(),
    });
    w.s.github.clear_log();
    let published = w.publish("Looks good overall.").expect("publish");
    assert_eq!(w.writes(), vec![W4, W8]);
    assert_eq!(published.review_id, Some(first.review_id.clone()));
    assert_eq!(w.s.github.pending_review_of(&w.pr_ref), None);
    let mine: Vec<_> =
        w.s.github
            .reviews_on(&w.pr_ref)
            .into_iter()
            .filter(|review| review.id == first.review_id)
            .collect();
    assert_eq!(mine.len(), 1);
    assert_eq!(mine[0].state, ReviewState::Commented);
    assert_eq!(mine[0].body, "Looks good overall.");
    assert!(w.outbox().is_empty());
    w.sync();
    assert!(
        w.threads()
            .iter()
            .all(|thread| !thread.pending && thread.comments.iter().all(|c| !c.pending))
    );
    assert_eq!(w.pending(), None);
}

#[test]
fn a_pending_review_started_elsewhere_shows_as_pending_comments_and_is_continued() {
    let w = Web::new();
    // Started on github.com, or by a tool working as you through `gh`.
    let review = w.start_on_web(&w.head());
    w.comment_on_web(&review, NewThread::line(APP, 21, "Retry how often?"));
    w.comment_on_web(&review, NewThread::file(NOTES, "Notes need a heading."));
    w.reply_on_web(&review, "Three times, then give up.");
    w.sync();

    // Never imported: no drafts, nothing queued; its comments show, pending.
    assert!(w.drafts().is_empty());
    assert!(w.outbox().is_empty());
    assert!(w.thread("Retry how often?").pending);
    assert!(w.thread("Notes need a heading.").pending);
    assert!(w.thread("Why retry?").comments[1].pending);
    let pending = w.pending().expect("the pending review");
    assert_eq!(pending.review_id, review);
    assert_eq!(
        (pending.threads, pending.replies, pending.comments),
        (2, 1, 3)
    );

    // The dialog checks it: nothing changed, nothing read again.
    w.s.github.clear_log();
    let check = w.core.check_pending_review(w.id, w.pr).unwrap();
    assert_eq!(w.reads(), vec![R10]);
    assert!(!check.refreshed);
    assert_eq!(check.pending, Some(pending));
    assert_eq!(check.adopted, None);

    // A draft joins it; Publish then only submits.
    w.local_draft(APP, line(22), "Read all of it?");
    w.s.github.clear_log();
    let added = w.add().expect("add");
    assert_eq!(w.writes(), vec![W2]);
    assert_eq!(
        (added.review_id.as_str(), added.started),
        (review.as_str(), false)
    );
    w.sync();
    w.s.github.clear_log();
    w.publish("").expect("publish");
    assert_eq!(w.writes(), vec![W4]);
    assert_eq!(w.s.github.pending_review_of(&w.pr_ref), None);
}

#[test]
fn comments_added_elsewhere_show_when_checked_and_stop_a_publish_once() {
    let w = Web::new();
    let review = w.start_on_web(&w.head());
    w.comment_on_web(&review, NewThread::line(APP, 21, "Retry how often?"));
    w.sync();

    // A tool adds a comment as you: the dialog's check reads the threads again.
    w.comment_on_web(&review, NewThread::file(NOTES, "Notes need a heading."));
    w.s.github.clear_log();
    let check = w.core.check_pending_review(w.id, w.pr).unwrap();
    assert_eq!(w.reads(), vec![R10, R7]);
    assert!(check.refreshed);
    assert_eq!(check.pending.map(|pending| pending.comments), Some(2));
    assert!(w.thread("Notes need a heading.").pending);

    // Another one, unseen when Publish is pressed: nothing is sent, and it shows.
    w.reply_on_web(&review, "Three times, then give up.");
    w.s.github.clear_log();
    let error = w.publish("Looks good overall.").unwrap_err();
    let failure = PublishFailure::from(&error);
    assert_eq!(failure.code, "pending_review_changed");
    assert_eq!(
        failure.message,
        format!(
            "Your pending review on #{} has a comment added elsewhere since Reviewer last read it: it shows now. Nothing was sent: look your review over again, then publish.",
            w.pr
        )
    );
    assert!(w.writes().is_empty());
    assert!(w.thread("Why retry?").comments[1].pending);

    // Once looked at, it goes.
    w.publish("Looks good overall.").expect("publish");
    assert_eq!(w.writes(), vec![W4]);
}

#[test]
fn a_pending_review_gone_from_github_stops_a_publish_once() {
    let w = Web::new();
    let review = w.start_on_web(&w.head());
    w.comment_on_web(&review, NewThread::line(APP, 21, "Retry how often?"));
    w.sync();
    w.on_the_web(|gh| {
        gh.delete_review(&DeleteReview {
            review_id: review.clone(),
        })
        .unwrap()
    });

    let error = w.publish("Looks good overall.").unwrap_err();
    assert_eq!(PublishFailure::from(&error).code, "pending_review_changed");
    assert!(
        error.to_string().contains("isn't on GitHub any more"),
        "{error}"
    );
    assert!(w.writes().is_empty());
    assert_eq!(w.pending(), None);
    assert!(w.threads().iter().all(|thread| !thread.pending));

    // Publishing again is a review of its own.
    w.publish("Looks good overall.").expect("publish");
    assert_eq!(w.writes(), vec![W1, W4]);
}

#[test]
fn pending_comments_are_edited_and_deleted_on_github_at_once() {
    let w = Web::new();
    w.local_draft(APP, line(21), "Retry how often?");
    w.local_draft(NOTES, DraftTarget::File, "Notes need a heading.");
    w.add().expect("add");
    w.sync();
    let retry = w.thread("Retry how often?").comments[0].id.clone();
    let notes = w.thread("Notes need a heading.").comments[0].id.clone();

    // Edited: R10 confirms it's still pending, then W12; it shows at once.
    w.s.github.clear_log();
    w.core
        .edit_pending_comment(w.id, w.pr, &retry, "Retry how often, and why?\n")
        .expect("edit");
    assert_eq!(w.reads(), vec![R10]);
    assert_eq!(w.writes(), vec![W12]);
    assert_eq!(w.thread("Retry how often, and why?").comments[0].id, retry);
    assert!(
        w.pending_bodies_on_github()
            .contains(&"Retry how often, and why?".to_owned())
    );

    // Deleted: W13; its thread goes with it.
    w.s.github.clear_log();
    w.core
        .delete_pending_comment(w.id, w.pr, &notes)
        .expect("delete");
    assert_eq!(w.writes(), vec![W13]);
    assert!(
        w.threads()
            .iter()
            .all(|thread| thread.comments[0].body != "Notes need a heading.")
    );
    assert_eq!(
        w.pending_bodies_on_github(),
        sorted(&["Retry how often, and why?"])
    );
    assert_eq!(w.pending().map(|pending| pending.comments), Some(1));

    // Both are in the audit log, on the PR.
    let log = w.core.audit_log(2).unwrap();
    let ops: Vec<(&str, Option<u64>)> = log
        .iter()
        .map(|entry| (entry.operation.as_str(), entry.number))
        .collect();
    assert_eq!(ops, vec![("W13", Some(w.pr)), ("W12", Some(w.pr))]);

    // Text is needed; others' comments aren't yours to change; nothing reaches GitHub.
    w.s.github.clear_log();
    let empty = w.core.edit_pending_comment(w.id, w.pr, &retry, "  ");
    assert!(
        matches!(empty, Err(CoreError::InvalidDraft { .. })),
        "{empty:?}"
    );
    let alice = w.thread("Why retry?").comments[0].id.clone();
    let others = w.core.edit_pending_comment(w.id, w.pr, &alice, "Mine now");
    assert!(
        matches!(others, Err(CoreError::PendingCommentNotFound { .. })),
        "{others:?}"
    );
    assert!(w.reads().is_empty() && w.writes().is_empty());

    // Submitted on github.com meanwhile: never changed; the threads show where it is now.
    let review = w.on_github().id;
    w.on_the_web(|gh| {
        gh.submit_review(&SubmitReview {
            review_id: review,
            event: reviewer_github::ReviewEvent::Comment,
            body: String::new(),
        })
        .unwrap()
    });
    let error = w
        .core
        .edit_pending_comment(w.id, w.pr, &retry, "Too late")
        .unwrap_err();
    assert!(
        matches!(error, CoreError::PendingCommentNotFound { .. }),
        "{error:?}"
    );
    assert!(w.writes().is_empty());
    assert!(!w.thread("Retry how often, and why?").pending);
    assert_eq!(w.pending(), None);
}

#[test]
fn a_pending_review_on_an_older_commit_moves_when_new_threads_join_it() {
    let (w, first) = Web::two_commits();
    let review = w.start_on_web(&first);
    w.comment_on_web(&review, NewThread::line(APP, 21, "Retry how often?"));
    w.reply_on_web(&review, "Three times, then give up.");
    w.sync();
    assert!(w.pending().expect("the pending review").moves);

    // A reply alone joins it where it is.
    w.queue(reply(&w.alice, "Or four.", None));
    w.s.github.clear_log();
    let added = w.add().expect("add the reply");
    assert_eq!(w.writes(), vec![W3]);
    assert!(!added.moved);
    assert_eq!(w.on_github().id, review);
    w.sync();

    // A new thread can't: the review moves to the pinned head. Its comments come back as
    // drafts and queued replies (re-anchored), the old review goes (W5), and a new one holds
    // everything.
    w.local_draft(APP, line(22), "Read all of it?");
    w.s.github.clear_log();
    let mut progress = Vec::new();
    let added = w
        .core
        .add_to_pending_review_with_progress(w.id, w.pr, &mut |step| progress.push(step))
        .expect("add the thread");
    assert_eq!(w.writes(), vec![W5, W1, W2, W2, W3, W3]);
    assert_eq!(
        progress[..3],
        [
            PublishProgress::Checking,
            PublishProgress::Replacing,
            PublishProgress::Starting
        ]
    );
    assert!(added.moved && added.started);
    assert_eq!((added.threads, added.replies), (2, 2));
    assert_ne!(added.review_id, review);
    let moved = w.on_github();
    assert_eq!(moved.id, added.review_id);
    assert_eq!(moved.commit_oid.as_deref(), Some(w.head().as_str()));
    assert_eq!(
        w.pending_bodies_on_github(),
        sorted(&[
            "Or four.",
            "Read all of it?",
            "Retry how often?",
            "Three times, then give up."
        ])
    );
    assert!(w.drafts().is_empty());
    assert!(w.outbox().is_empty());
    assert_eq!(w.core.adopted_review(w.id, w.pr).unwrap(), None);

    // The audit log names the deletion first, on the PR.
    let log = w.core.audit_log(6).unwrap();
    let ops: Vec<&str> = log.iter().rev().map(|e| e.operation.as_str()).collect();
    assert_eq!(ops, vec!["W5", "W1", "W2", "W2", "W3", "W3"]);
    let deleted = log.last().unwrap();
    assert_eq!(deleted.operation, "W5");
    assert_eq!(deleted.summary, format!("delete pending review {review}"));
    assert_eq!(deleted.number, Some(w.pr));

    w.sync();
    let pending = w.pending().expect("the moved review");
    assert!(!pending.moves);
    assert_eq!((pending.threads, pending.replies), (2, 2));
}

#[test]
fn a_move_waits_for_triage_of_comments_that_dont_carry_over() {
    let (w, first) = Web::two_commits();
    let review = w.start_on_web(&first);
    w.comment_on_web(&review, NewThread::line(APP, 21, "Retry how often?"));
    // The second commit deletes this file.
    w.comment_on_web(&review, NewThread::line(EXTRA, 1, "Is this used?"));
    w.sync();
    w.local_draft(APP, line(22), "Read all of it?");

    // Moving needs the orphan triaged first: nothing is sent, and the old review stays.
    w.s.github.clear_log();
    let error = w.add().unwrap_err();
    let failure = PublishFailure::from(&error);
    assert_eq!(failure.code, "pending_review_changed");
    assert!(
        failure.message.contains(&format!(
            "Your pending review on #{} was started at `{}`, before the PR moved, so new comments can't join it there",
            w.pr,
            &first[..7]
        )),
        "{}",
        failure.message
    );
    assert!(
        failure.message.contains("1 draft needs triage first"),
        "{}",
        failure.message
    );
    assert!(w.writes().is_empty());
    assert_eq!(w.on_github().id, review);

    // Its comments are drafts here while the move waits (the threads don't show them twice).
    let carried = w.draft("Retry how often?");
    assert!(carried.imported && !carried.needs_triage);
    let orphan = w.draft("Is this used?");
    assert!(orphan.imported && orphan.needs_triage);
    let triage = w.core.draft_triage(w.id, w.pr).unwrap();
    assert!(matches!(triage.drafts[0].outcome, TriageOutcome::Orphaned));
    assert!(w.threads().iter().all(|thread| !thread.pending));
    assert_eq!(w.pending(), None);
    let preview = w.core.publish_preview(w.id, w.pr, &comment("")).unwrap();
    assert_eq!(
        preview.add_blocked.map(|blocked| blocked.code).as_deref(),
        Some("drafts_need_triage")
    );
    assert!(preview.adopted_review.is_some());

    // Added to the old review meanwhile: brought over by the next sync.
    w.comment_on_web(&review, NewThread::file(NOTES, "Notes need a heading."));
    w.sync();
    assert!(w.draft("Notes need a heading.").imported);

    // Once triaged, the move goes through.
    w.core
        .resolve_draft(orphan.id, &TriageAction::Dismiss)
        .unwrap();
    w.s.github.clear_log();
    let added = w.add().expect("add");
    assert_eq!(w.writes(), vec![W5, W1, W2, W2, W2]);
    assert!(added.moved);
    assert_eq!(
        w.pending_bodies_on_github(),
        sorted(&[
            "Notes need a heading.",
            "Read all of it?",
            "Retry how often?"
        ])
    );
    assert!(w.drafts().is_empty());
}

#[test]
fn a_move_released_when_the_old_review_goes_leaves_ordinary_drafts() {
    let (w, first) = Web::two_commits();
    let review = w.start_on_web(&first);
    w.comment_on_web(&review, NewThread::line(APP, 21, "Retry how often?"));
    w.comment_on_web(&review, NewThread::line(EXTRA, 1, "Is this used?"));
    w.sync();
    w.local_draft(APP, line(22), "Read all of it?");
    assert!(w.add().is_err());

    // Discarded on github.com while the move waits: what came over stays, as ordinary drafts.
    w.on_the_web(|gh| {
        gh.delete_review(&DeleteReview {
            review_id: review.clone(),
        })
        .unwrap()
    });
    let check = w.core.check_pending_review(w.id, w.pr).unwrap();
    assert!(check.released);
    assert_eq!(w.core.adopted_review(w.id, w.pr).unwrap(), None);
    let drafts = w.drafts();
    assert_eq!(drafts.len(), 3);
    assert!(drafts.iter().all(|draft| !draft.imported));
}

#[test]
fn a_comment_on_a_commit_not_yet_fetched_is_fetched_and_re_anchored_when_moving() {
    let (w, _) = Web::two_commits();
    // A push the app hasn't synced yet: three lines on top of the file.
    let pushed = w.s.fx.push_to_pr(
        w.pr,
        "imports",
        vec![write(
            APP,
            format!("import a\nimport b\nimport c\n{}", pr_app()),
        )],
    );
    let review = w.start_on_web(&pushed);
    w.comment_on_web(&review, NewThread::line(APP, 24, "Retry how often?"));
    w.local_draft(APP, line(22), "Read all of it?");

    w.add().expect("add");
    assert_eq!(w.writes(), vec![W5, W1, W2, W2]);
    // Written three lines lower on the pushed commit; sent at its place on the pinned revision.
    let anchors: Vec<(String, ThreadAnchor)> =
        w.s.github
            .successful_writes()
            .into_iter()
            .filter_map(|write| match write {
                WriteRequest::AddReviewThread(thread) => Some((thread.body, thread.anchor)),
                _ => None,
            })
            .collect();
    let retry = anchors
        .iter()
        .find(|(body, _)| body == "Retry how often?")
        .expect("the moved comment");
    assert_eq!(
        retry.1,
        ThreadAnchor::Line {
            line: 21,
            side: Right,
            start: None
        }
    );
}

#[test]
fn adding_part_way_keeps_what_landed() {
    let w = Web::new();
    w.local_draft(APP, line(21), "Retry how often?");
    w.local_draft(APP, line(22), "Read all of it?");
    w.local_draft(NOTES, DraftTarget::File, "Notes need a heading.");
    // W1 and the first thread go through; the second is refused.
    w.s.github.fail_nth_write(
        3,
        GitHubError::unprocessable("line must be part of the diff"),
    );

    let error = w.add().unwrap_err();
    assert!(
        matches!(error, PublishError::Failed { landed: true, .. }),
        "{error:?}"
    );
    assert!(
        error.to_string().contains(
            "Couldn't add to your pending review on #"
        ) && error.to_string().contains(
            "1 of 3 comments are in your pending review on GitHub now, seen only by you; the rest are still here: try again to add them."
        ),
        "{error}"
    );
    assert_eq!(w.writes(), vec![W1, W2, W2]);
    // What landed left the drafts and shows, pending.
    assert_eq!(w.drafts().len(), 2);
    let pending: Vec<Thread> = w.threads().into_iter().filter(|t| t.pending).collect();
    assert_eq!(pending.len(), 1);
    assert!(
        w.drafts()
            .iter()
            .all(|draft| draft.body != pending[0].comments[0].body)
    );

    // Trying again adds the rest to the same review.
    w.s.github.clear_log();
    let added = w.add().expect("add again");
    assert_eq!(w.writes(), vec![W2, W2]);
    assert!(!added.started);
    assert!(w.drafts().is_empty());
    assert_eq!(w.pending_bodies_on_github().len(), 3);
}

#[test]
fn nothing_to_add_is_refused_before_github_is_asked() {
    let w = Web::new();
    w.queue(NewOutboxItem::Comment {
        body: "Thanks!".into(),
    });
    let error = w.add().unwrap_err();
    assert!(matches!(error, PublishError::NothingToAdd), "{error:?}");
    assert!(w.reads().is_empty() && w.writes().is_empty());
    let preview = w.core.publish_preview(w.id, w.pr, &comment("")).unwrap();
    assert_eq!(
        preview.add_blocked.map(|blocked| blocked.code).as_deref(),
        Some("nothing_to_add")
    );
    assert_eq!(w.outbox().len(), 1);
}

#[test]
fn a_pending_review_filled_elsewhere_while_a_start_fails_is_never_deleted() {
    let w = Web::new();
    w.local_draft(APP, line(21), "Retry how often?");
    // While Reviewer's W1 is refused, a tool working as you starts a review and comments in it.
    let github = w.s.github.clone();
    let pr_ref = w.pr_ref.clone();
    let head = w.head();
    let observer = w.core.audit_observer();
    let once = Arc::new(std::sync::atomic::AtomicBool::new(false));
    w.s.github.set_write_observer(Arc::new(
        move |request: &WriteRequest, outcome: WriteOutcome<'_>| {
            observer.on_write(request, outcome);
            if request.operation() == W1 && !once.swap(true, std::sync::atomic::Ordering::SeqCst) {
                let review = github.start_pending_review_on_web(&pr_ref, &head, "");
                github.add_thread(
                    &pr_ref,
                    NewThread::line(APP, 22, "Read all of it?").in_review(&review),
                );
            }
        },
    ));
    w.s.github.fail_nth_write(
        1,
        GitHubError::unprocessable("User can only have one pending review per pull request"),
    );

    let error = w.add().unwrap_err();
    assert!(
        matches!(error, PublishError::Failed { landed: false, .. }),
        "{error:?}"
    );
    // No W5: the review holds a comment, and it isn't Reviewer's to delete.
    assert_eq!(w.writes(), vec![W1]);
    assert_eq!(w.pending_bodies_on_github(), sorted(&["Read all of it?"]));
    assert_eq!(w.drafts().len(), 1);

    // The next try adds to it.
    w.s.github.clear_log();
    w.add().expect("add");
    assert_eq!(w.writes(), vec![W2]);
    assert_eq!(
        w.pending_bodies_on_github(),
        sorted(&["Read all of it?", "Retry how often?"])
    );
}
