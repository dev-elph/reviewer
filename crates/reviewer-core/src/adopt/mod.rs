//! Moving your pending review to the pinned head (spec: user story 237; catalog operations R8,
//! R10, W5). Until 2026-12-11 (ticket 19) every pending review started on github.com was adopted
//! this way; now one is shown and continued as it is ([`crate::pending`]), and only a move
//! imports it.
//!
//! GitHub anchors a pending review's comments to the commit it was started at, so new threads
//! can't join it once the review moved to a newer revision. Adding to it then (Add to pending
//! review, or Publish) **moves** it: its comments come over as drafts, re-anchored onto the pinned
//! revision, and the publisher deletes it (W5) and sends everything in a new one at the pinned
//! head ([`crate::publisher`]). While a move waits (for triage), the review is **adopted**: its
//! imported comments are hidden from the threads, and what is added to it meanwhile is imported
//! too.
//!
//! - **Import.** Each comment that starts a thread becomes a draft marked imported
//!   ([`crate::Draft::imported`]), with the replies inside its own thread appended to it (a draft
//!   is one comment). It is anchored with `reviewer-anchor` on the commit it was written against
//!   (the review's commit): exactly on a recorded revision with that head, or on that commit's own
//!   three-dot diff when it never was a recorded revision (the PR is fetched the way sync fetches
//!   when the commit isn't in the clone), or from the comment's diff hunk when the commit can't be
//!   read (force-pushed away before Reviewer saw it). It is then re-anchored onto the pinned
//!   revision by the drafts' re-anchoring (ticket 16): carried drafts are placed at once, probable
//!   and orphaned ones wait for triage like any draft after a move.
//! - **Replies** the review adds to other people's threads become queued outbox replies (ticket
//!   18, [`crate::outbox`]), sent inside the new review (W3).
//! - **Idempotent.** The adopted review's id and every imported comment's id are stored: checking
//!   again only imports comments added since, and never brings back a draft or reply deleted here.
//! - **Gone.** When GitHub has no pending review of yours any more (deleted on the website), the
//!   adoption is released: what was imported stays, as ordinary drafts and replies. If the review
//!   was submitted there instead (R8 shows it under the same id), its comments are on GitHub now,
//!   so the copies that weren't edited here are removed rather than published twice.
//! - **Sending** ([`Core::move_pending_review`], from the publisher's R10 step): what's new is
//!   imported; if a draft waits for triage nothing is sent. Otherwise the publisher deletes the old
//!   review (W5) and the adoption is released: a send failing after that leaves the imported
//!   drafts and replies here, and its message says so.

mod store;

use std::collections::BTreeSet;

use reviewer_anchor::{Anchor, RevisionRef, RevisionView, Subject, ThreadLocation};
use reviewer_git as git;
use reviewer_github::{PendingReview, PrRef, ReviewComment, ReviewState, ReviewThread};
use serde::Serialize;

use crate::Core;
use crate::drafts::DraftId;
use crate::error::Result;
use crate::follow::{FollowedPr, RevisionInfo};
use crate::outbox::OutboxItemId;
use crate::publisher::PublishError;
use crate::registry::RepositoryId;

/// The revision number an imported draft is stored on when the commit it was written against
/// isn't a recorded revision of the PR (those count from 1). Like any draft off the pinned
/// revision, it is re-anchored onto it straight away.
const UNRECORDED: u32 = 0;

/// Your pending review on github.com, adopted on a followed PR.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AdoptedReview {
    pub repository_id: RepositoryId,
    pub number: u64,
    /// Its node id on GitHub.
    pub review_id: String,
    /// The commit it was started at.
    pub commit_oid: Option<String>,
    /// Its summary as written on github.com (usually empty): publishing replaces it, so the review
    /// dialog offers it as the summary.
    pub body: String,
    /// How many comments it holds on GitHub (as of the last check): "(N comments)".
    pub comments: u32,
    /// Drafts imported from it that are still here.
    pub drafts: u32,
    /// Queued replies imported from it that are still here.
    pub replies: u32,
    pub adopted_at: String,
    /// When GitHub was last asked about it.
    pub checked_at: String,
}

/// What one check of your pending review did ([`Core::check_pending_review`]).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingReviewCheck {
    /// Your pending review after the check, as the threads now show it.
    pub pending: Option<crate::pending::PendingReviewInfo>,
    /// Its comments had changed on GitHub (added, edited or deleted elsewhere): the threads were
    /// read again.
    pub refreshed: bool,
    /// The review being moved (story 237) after the check; `None` when no move waits.
    pub adopted: Option<AdoptedReview>,
    /// Drafts this check imported (comments starting a thread).
    pub imported_drafts: u32,
    /// Replies inside the review's own threads added since their drafts were imported: appended
    /// to those drafts.
    pub appended: u32,
    /// Queued replies this check imported (comments on existing threads).
    pub imported_replies: u32,
    /// Of the imported drafts, those waiting for triage: written on another revision, and
    /// re-anchoring couldn't carry them over on its own.
    pub needs_triage: u32,
    /// The review adopted before isn't pending on GitHub any more: what was imported from it stays
    /// as ordinary drafts and replies.
    pub released: bool,
    /// It was submitted on github.com: imported drafts and replies that weren't edited here were
    /// removed, since their comments are on GitHub now.
    pub removed: u32,
}

/// The adopted review a publish deleted (W5) to replace it.
pub(crate) struct ReplacedReview {
    comments: u32,
}

impl ReplacedReview {
    /// A publish that failed after the adopted review was deleted: its message says that what was
    /// imported from it is still here.
    pub(crate) fn note(&self, error: PublishError) -> PublishError {
        let comments = match self.comments {
            0 => String::new(),
            1 => " Its comment is".to_owned(),
            n => format!(" Its {n} comments are"),
        };
        let note = if comments.is_empty() {
            " Your old pending review was already deleted to move it to this revision; it held no comments, so nothing is lost.".to_owned()
        } else {
            format!(
                " Your old pending review was already deleted to move it to this revision.{comments} still here as drafts and queued replies, so nothing is lost."
            )
        };
        match error {
            PublishError::Failed { message, landed } => PublishError::Failed {
                message: message + &note,
                landed,
            },
            PublishError::Unconfirmed { message } => PublishError::Unconfirmed {
                message: message + &note,
            },
            other => other,
        }
    }
}

/// Something to import, as stored.
pub(super) enum Import<'a> {
    /// A comment starting a thread: a draft on revision `revision`, at `anchor`, its body
    /// followed by the review's replies inside that thread (`folded`, claimed with it).
    Draft {
        comment_id: &'a str,
        folded: Vec<&'a str>,
        revision: u32,
        anchor: Box<Anchor>,
        body: String,
    },
    /// A reply inside a thread the review starts, imported after the thread was: appended to the
    /// draft its first comment (`thread_comment_id`) became.
    Append {
        comment_id: &'a str,
        thread_comment_id: &'a str,
        body: &'a str,
    },
    /// A reply to an existing thread: a queued outbox reply.
    Reply {
        comment_id: &'a str,
        thread_id: &'a str,
        body: &'a str,
    },
}

/// What one import stored.
#[derive(Default)]
pub(super) struct Imported {
    pub drafts: Vec<DraftId>,
    pub replies: Vec<OutboxItemId>,
    /// Replies appended to drafts imported before.
    pub appended: u32,
}

impl Core {
    /// Your pending review on github.com adopted on a followed PR, as of the last check (from this
    /// machine; works offline). `None` when there's none.
    pub fn adopted_review(
        &self,
        repository_id: RepositoryId,
        number: u64,
    ) -> Result<Option<AdoptedReview>> {
        self.followed_pull_request(repository_id, number)?;
        self.store
            .with(|conn| store::load(conn, repository_id, number))
    }

    /// The ids of the pending comments a move brought over as drafts: hidden from the threads
    /// while it waits.
    pub(crate) fn moving_pending_comments(
        &self,
        repository_id: RepositoryId,
        number: u64,
    ) -> Result<std::collections::HashSet<String>> {
        self.store
            .with(|conn| store::imported_comments(conn, repository_id, number))
    }

    /// The sync's step for a changed PR: while a move of your pending review waits, R10 brings
    /// over what was added to the old review (or releases the move when it's gone). Nothing
    /// otherwise: the pending comments came with the threads.
    pub(crate) fn sync_pending_move(&self, repository_id: RepositoryId, number: u64) -> Result<()> {
        if self.adopted_review(repository_id, number)?.is_none() {
            return Ok(());
        }
        let pr = self.pr_ref(repository_id, number)?;
        let pending = self.github.pending_review(&pr).map_err(|error| {
            crate::github::github_failure("check your pending review on GitHub", &error)
        })?;
        self.continue_move(repository_id, &pr, pending.as_ref())?;
        Ok(())
    }

    /// A move waiting on PR `pr` (an adopted review) catches up with `pending` (R10's answer):
    /// what was added to the old review is imported, or the adoption is released when that review
    /// is gone. See the module docs.
    pub(crate) fn continue_move(
        &self,
        repository_id: RepositoryId,
        pr: &PrRef,
        pending: Option<&PendingReview>,
    ) -> Result<PendingReviewCheck> {
        let number = pr.number;
        let Some(adopted) = self.adopted_review(repository_id, number)? else {
            return Ok(PendingReviewCheck::default());
        };
        if pending.is_some_and(|review| review.id == adopted.review_id) {
            return self.adopt(repository_id, pr, pending);
        }
        // Gone (or another one started since): the move is over.
        let check = PendingReviewCheck {
            removed: self.release_gone(repository_id, pr, &adopted)?,
            released: true,
            ..PendingReviewCheck::default()
        };
        Ok(check)
    }

    /// The publisher's step when new comments must join `pending`, your pending review started at
    /// another commit than the pinned head (or a move already waits): its comments are imported as
    /// drafts and re-anchored onto the pinned revision. Refused, with nothing sent, while a draft
    /// waits for triage. The publisher then deletes the old review ([`Core::moved_review_deleted`]
    /// after its W5) and sends everything in a new one.
    pub(crate) fn move_pending_review(
        &self,
        repository_id: RepositoryId,
        pr: &PrRef,
        pending: &PendingReview,
    ) -> Result<PendingReviewCheck, PublishError> {
        let check = self.adopt(repository_id, pr, Some(pending))?;
        let waiting = self
            .pull_request_drafts(repository_id, pr.number)?
            .iter()
            .filter(|draft| draft.needs_triage)
            .count();
        if waiting > 0 {
            return Err(PublishError::PendingReviewChanged {
                message: moving_message(pr.number, pending, &check, waiting),
            });
        }
        Ok(check)
    }

    /// The old review of a move is gone (the publisher's W5 went through): the adoption is
    /// released, so what was imported stays as ordinary drafts and replies if the send fails, and
    /// its comments leave the cached threads.
    pub(crate) fn moved_review_deleted(
        &self,
        repository_id: RepositoryId,
        number: u64,
        review_id: &str,
    ) -> ReplacedReview {
        let comments = self
            .adopted_review(repository_id, number)
            .ok()
            .flatten()
            .map_or(0, |adopted| adopted.comments);
        // The next sync would catch up anyway, so storage failing here changes nothing.
        let _ = self
            .store
            .with(|conn| store::release(conn, repository_id, number, review_id, false));
        let _ = self.forget_review_comments(repository_id, number, review_id);
        ReplacedReview { comments }
    }

    /// Adopts `pending` (R10's answer) on PR `pr`: releases a review adopted before that isn't
    /// pending any more, then imports what's new.
    fn adopt(
        &self,
        repository_id: RepositoryId,
        pr: &PrRef,
        pending: Option<&PendingReview>,
    ) -> Result<PendingReviewCheck> {
        let number = pr.number;
        let followed = self.followed_pull_request(repository_id, number)?;
        let mut check = PendingReviewCheck::default();
        if let Some(adopted) = self.adopted_review(repository_id, number)?
            && pending.is_none_or(|review| review.id != adopted.review_id)
        {
            check.removed = self.release_gone(repository_id, pr, &adopted)?;
            check.released = true;
        }
        if let Some(pending) = pending {
            self.import(repository_id, &followed, pending, &mut check)?;
        }
        check.adopted = self.adopted_review(repository_id, number)?;
        Ok(check)
    }

    /// The adopted review isn't pending on GitHub any more. Deleted on the website: what was
    /// imported stays as ordinary drafts and replies. Submitted there (R8 still shows it, under the
    /// same id): the copies of its comments that weren't edited here are removed, since they're on
    /// GitHub now. Returns how many were removed.
    fn release_gone(
        &self,
        repository_id: RepositoryId,
        pr: &PrRef,
        adopted: &AdoptedReview,
    ) -> Result<u32> {
        // If GitHub can't say, nothing is removed: a duplicate beats a lost comment.
        let submitted = self.github.reviews(pr).is_ok_and(|reviews| {
            reviews.iter().any(|review| {
                review.id == adopted.review_id && review.state != ReviewState::Pending
            })
        });
        self.store.with(|conn| {
            store::release(
                conn,
                repository_id,
                pr.number,
                &adopted.review_id,
                submitted,
            )
        })
    }

    /// Adopts `pending` and imports its comments that weren't imported yet.
    fn import(
        &self,
        repository_id: RepositoryId,
        followed: &FollowedPr,
        pending: &PendingReview,
        check: &mut PendingReviewCheck,
    ) -> Result<()> {
        let number = followed.number;
        let comments = (pending.new_threads().count() + pending.replies().count()) as u32;
        let seen = self.store.with(|conn| {
            store::adopt(conn, repository_id, number, pending, comments)?;
            store::imported_comments(conn, repository_id, number)
        })?;
        let threads: Vec<&ReviewThread> = pending
            .new_threads()
            .filter(|thread| {
                thread
                    .comments
                    .first()
                    .is_some_and(|first| !seen.contains(&first.id))
            })
            .collect();
        // Replies inside the review's own threads join their thread's draft (a draft is one
        // comment); replies to other threads become queued replies.
        let own_thread = |thread: &ReviewThread| {
            thread
                .comments
                .first()
                .is_some_and(|first| first.review_id.as_deref() == Some(pending.id.as_str()))
        };
        let (inside, replies): (Vec<_>, Vec<_>) = pending
            .replies()
            .filter(|(_, reply)| !seen.contains(&reply.id))
            .partition(|(thread, _)| own_thread(thread));
        if threads.is_empty() && replies.is_empty() && inside.is_empty() {
            return Ok(());
        }

        let anchors = if threads.is_empty() {
            Vec::new()
        } else {
            self.source_anchors(repository_id, followed, pending, &threads)?
        };
        let mut imports = Vec::with_capacity(threads.len() + replies.len() + inside.len());
        for (thread, (revision, anchor)) in threads.iter().zip(anchors) {
            let first = &thread.comments[0];
            let mut body = body_of(first).to_owned();
            let mut folded = Vec::new();
            for (_, reply) in inside.iter().filter(|(t, _)| t.id == thread.id) {
                body.push_str("\n\n");
                body.push_str(body_of(reply));
                folded.push(reply.id.as_str());
            }
            imports.push(Import::Draft {
                comment_id: &first.id,
                folded,
                revision,
                anchor: Box::new(anchor),
                body,
            });
        }
        // Replies inside threads imported before: appended to the draft each thread became.
        for (thread, reply) in &inside {
            let first = &thread.comments[0];
            if seen.contains(&first.id) {
                imports.push(Import::Append {
                    comment_id: &reply.id,
                    thread_comment_id: &first.id,
                    body: body_of(reply),
                });
            }
        }
        for (thread, reply) in &replies {
            imports.push(Import::Reply {
                comment_id: &reply.id,
                thread_id: &thread.id,
                body: body_of(reply),
            });
        }
        let imported = self
            .store
            .with(|conn| store::insert(conn, repository_id, number, &imports))?;

        // Drafts written elsewhere than the pinned revision move onto it as after a move: carried
        // ones at once, the others wait for triage. Best effort, as after a move: whatever isn't
        // re-anchored now is when triage opens.
        let pinned = &followed.pinned_revision;
        let moving: Vec<_> = imported
            .drafts
            .iter()
            .filter_map(|id| self.draft(*id).ok())
            .filter(|draft| draft.needs_triage)
            .collect();
        if !moving.is_empty() {
            let _ = self.reanchor_drafts(repository_id, number, pinned, &moving, None);
        }
        check.imported_drafts = imported.drafts.len() as u32;
        check.appended = imported.appended;
        check.imported_replies = imported.replies.len() as u32;
        check.needs_triage = imported
            .drafts
            .iter()
            .filter(|id| self.draft(**id).is_ok_and(|draft| draft.needs_triage))
            .count() as u32;
        Ok(())
    }

    /// Where each of `threads` was written: the revision to store its draft on
    /// ([`UNRECORDED`] for a commit that isn't a recorded revision) and its anchor there.
    fn source_anchors(
        &self,
        repository_id: RepositoryId,
        followed: &FollowedPr,
        pending: &PendingReview,
        threads: &[&ReviewThread],
    ) -> Result<Vec<(u32, Anchor)>> {
        let pinned = &followed.pinned_revision;
        let locations: Vec<ThreadLocation> = threads
            .iter()
            .map(|thread| {
                let mut location = ThreadLocation::from(*thread);
                if location.original_commit.is_none() {
                    location.original_commit = pending.commit_oid.clone();
                }
                location
            })
            .collect();
        let commits: BTreeSet<String> = locations
            .iter()
            .flat_map(|location| [&location.original_commit, &location.commit])
            .flatten()
            .map(|commit| commit.to_ascii_lowercase())
            .collect();

        // The pinned revision, plus every commit the comments were written on: a recorded
        // revision with that head, or the commit's own diff.
        let repo = self.open_git_repo(repository_id)?;
        let recorded = self.pull_request_revisions(repository_id, followed.number)?;
        let mut sources = vec![pinned.clone()];
        let mut fetched = false;
        for commit in &commits {
            if pinned.head_oid.eq_ignore_ascii_case(commit) {
                continue;
            }
            if let Some(info) = recorded
                .iter()
                .rev()
                .find(|info| info.head_oid.eq_ignore_ascii_case(commit))
            {
                sources.push(info.clone());
                continue;
            }
            let Ok(oid) = git::Oid::new(commit) else {
                continue;
            };
            if !fetched && !repo.has_commit(&oid).unwrap_or(false) {
                fetched = true;
                self.fetch_for_import(&repo, followed);
            }
            if let Some(info) = unrecorded(&repo, pinned, &oid) {
                sources.push(info);
            }
        }

        let mut loaded = Vec::with_capacity(sources.len());
        for info in &sources {
            let mut revision = match self.load_revision(repository_id, info) {
                Ok(revision) => revision,
                // Its commits are gone from the clone: those comments fall back to their diff hunks.
                Err(_) if info.number != pinned.number => continue,
                Err(error) => return Err(error),
            };
            let requests: Vec<_> = locations
                .iter()
                .filter(|location| written_on(location, &info.head_oid))
                .flat_map(|location| location.texts_needed(&revision.diff.files))
                .collect();
            revision.read(&repo, requests)?;
            loaded.push(revision);
        }
        let views: Vec<RevisionView<'_>> = loaded.iter().map(|revision| revision.view()).collect();
        Ok(locations
            .iter()
            .map(|location| {
                let anchor = location
                    .source_anchor(&views)
                    .unwrap_or_else(|| file_anchor(location));
                // Captured on a recorded revision, its id is that revision's number.
                let revision = anchor.revision.id.parse().unwrap_or(UNRECORDED);
                (revision, anchor)
            })
            .collect())
    }

    /// Brings the PR's current commits into the clone the way sync fetches them (into
    /// `refs/reviewer/pr/<N>/…`), for a comment written on a commit the clone doesn't have yet.
    /// Best effort: a commit force-pushed away isn't fetched this way, and such a comment is
    /// anchored from its diff hunk instead.
    fn fetch_for_import(&self, repo: &git::Repo, followed: &FollowedPr) {
        let Ok(repository) = self.repository(followed.repository_id) else {
            return;
        };
        // Refs of one PR change with its rows, never half-way through an unfollow.
        let _guard = self.follow_guard();
        if self
            .followed_pull_request(followed.repository_id, followed.number)
            .is_err()
        {
            return;
        }
        let _ = repo.fetch_pr(
            &repository.remote_name,
            followed.number,
            &followed.base_ref_name,
        );
    }
}

/// Commit `oid`, which isn't a recorded revision, as a revision of its own: its three-dot diff
/// against the pinned revision's base (what GitHub showed when the comment was written, unless
/// the base moved since). `None` when the commit isn't in the clone.
fn unrecorded(repo: &git::Repo, pinned: &RevisionInfo, oid: &git::Oid) -> Option<RevisionInfo> {
    if !repo.has_commit(oid).ok()? {
        return None;
    }
    let base = git::Oid::new(&pinned.base_oid).ok()?;
    let merge_base = repo.merge_base(&base, oid).ok()?;
    Some(RevisionInfo {
        number: UNRECORDED,
        head_oid: oid.to_string(),
        base_oid: pinned.base_oid.clone(),
        merge_base_oid: merge_base.to_string(),
        base_ref_name: pinned.base_ref_name.clone(),
        fetched_at: String::new(),
    })
}

/// Whether a comment was written on (or GitHub positions it on) commit `head`.
fn written_on(location: &ThreadLocation, head: &str) -> bool {
    [&location.commit, &location.original_commit]
        .into_iter()
        .flatten()
        .any(|commit| commit.eq_ignore_ascii_case(head))
}

/// The whole file, when not even the diff hunk says where a comment was: re-anchoring then finds
/// the file, or orphans it for triage.
fn file_anchor(location: &ThreadLocation) -> Anchor {
    let commit = location
        .original_commit
        .clone()
        .or_else(|| location.commit.clone())
        .unwrap_or_default();
    Anchor {
        revision: RevisionRef::new(UNRECORDED.to_string(), commit),
        old_path: Some(location.path.clone()),
        new_path: Some(location.path.clone()),
        file_in_diff: true,
        subject: Subject::File,
    }
}

/// A comment's text as a draft or reply keeps it.
fn body_of(comment: &ReviewComment) -> &str {
    let body = comment.body.trim_end();
    if body.trim().is_empty() {
        &comment.body
    } else {
        body
    }
}

/// Why a send stopped while moving your pending review (story 237): drafts wait for triage,
/// among them comments of the old review that couldn't be carried over.
fn moving_message(
    number: u64,
    pending: &PendingReview,
    check: &PendingReviewCheck,
    waiting: usize,
) -> String {
    let started = pending
        .commit_oid
        .as_deref()
        .map(|commit| format!(" was started at `{}`", short(commit)))
        .unwrap_or_default();
    let mut message = format!(
        "Your pending review on #{number}{started}, before the PR moved, so new comments can't join it there: Reviewer moves it to the revision you're on."
    );
    let imported = check.imported_drafts + check.imported_replies;
    if imported > 0 {
        let comments = if imported == 1 {
            "Its comment is a draft".to_owned()
        } else {
            format!("Its {imported} comments are drafts")
        };
        message.push_str(&format!(" {comments} here until it's sent again."));
    }
    let drafts = if waiting == 1 {
        " 1 draft needs triage first: it couldn't be carried over on its own.".to_owned()
    } else {
        format!(" {waiting} drafts need triage first: they couldn't be carried over on their own.")
    };
    message.push_str(&drafts);
    message.push_str(" Nothing was sent: settle them, then send again.");
    message
}

fn short(oid: &str) -> &str {
    oid.get(..7).unwrap_or(oid)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_waiting_move_says_why() {
        let pending = PendingReview {
            id: "PRR_1".into(),
            body: String::new(),
            commit_oid: Some("abcdef0123456789".into()),
            created_at: String::new(),
            threads: Vec::new(),
        };
        let check = PendingReviewCheck {
            imported_drafts: 2,
            imported_replies: 1,
            ..PendingReviewCheck::default()
        };
        assert_eq!(
            moving_message(7, &pending, &check, 1),
            "Your pending review on #7 was started at `abcdef0`, before the PR moved, so new comments can't join it there: Reviewer moves it to the revision you're on. Its 3 comments are drafts here until it's sent again. 1 draft needs triage first: it couldn't be carried over on its own. Nothing was sent: settle them, then send again."
        );
    }
}
