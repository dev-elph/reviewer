//! Your pending review on GitHub (spec: user stories 234–238; catalog operations R7, R10, W12,
//! W13).
//!
//! GitHub keeps one pending review per person per PR: started but not submitted, and seen only by
//! its author. Reviewer shows its comments where threads show, marked pending
//! ([`crate::ThreadComment::pending`]). They are cached with the threads (R7 shows them to their
//! author), whether the review was started here (Add to pending review, [`crate::publisher`]) or
//! on github.com, and whoever wrote them as you (a tool working through `gh` too). They are never
//! imported as drafts: a **draft** is what isn't on GitHub yet.
//!
//! - [`Core::pending_review`] says what it holds, as last synced (works offline).
//! - [`Core::check_pending_review`] asks GitHub (R10) when the review dialog opens: comments
//!   added, edited or deleted elsewhere since the threads were last read make it read them again
//!   (R7). While a move waits for triage ([`crate::adopt`]), what was added to the old review is
//!   brought over too.
//! - [`Core::edit_pending_comment`] and [`Core::delete_pending_comment`] change one at once (W12,
//!   W13), after R10 confirms it's still pending (so a submitted comment is never changed): only
//!   you see it, so nothing waits in the outbox. The cache follows.
//! - Publishing adds to it and submits it; Add to pending review adds to it
//!   ([`crate::publisher`]). New comments can't join a review started at another commit than the
//!   pinned head, so then it is moved first ([`crate::adopt`]).

use std::collections::{BTreeSet, HashSet};

use reviewer_github::{
    CommentState, DeleteReviewComment, EditReviewComment, Error as GitHubError, PendingReview,
    PrRef, RepoRef, ReviewThread,
};
use serde::Serialize;

use crate::Core;
use crate::adopt::PendingReviewCheck;
use crate::audit;
use crate::error::{CoreError, Result};
use crate::github::github_failure;
use crate::registry::RepositoryId;

/// Your pending review on a followed PR, as the cached threads last showed it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingReviewInfo {
    /// Its node id on GitHub.
    pub review_id: String,
    /// The commit it was started at, as its comments say.
    pub commit_oid: Option<String>,
    /// Threads it starts (with any replies inside them).
    pub threads: u32,
    /// Replies it adds to other threads.
    pub replies: u32,
    /// Its comments, all told.
    pub comments: u32,
    /// It was started at another commit than the pinned head: new comments can't join it there,
    /// so adding some moves it to the pinned head first (story 237).
    pub moves: bool,
}

impl Core {
    /// Your pending review on a followed PR, as the threads were last read (works offline).
    /// `None` when it holds nothing Reviewer knows of. Comments a move brought over as drafts
    /// don't count: they're drafts until it's re-created.
    pub fn pending_review(
        &self,
        repository_id: RepositoryId,
        number: u64,
    ) -> Result<Option<PendingReviewInfo>> {
        let followed = self.followed_pull_request(repository_id, number)?;
        let threads = self.cached_review_threads(repository_id, number)?;
        let moving = self.moving_pending_comments(repository_id, number)?;
        Ok(summarize(
            &threads,
            &moving,
            &followed.pinned_revision.head_oid,
        ))
    }

    /// Asks GitHub for your pending review on a followed PR (R10): see the module docs. Writes
    /// nothing there.
    pub fn check_pending_review(
        &self,
        repository_id: RepositoryId,
        number: u64,
    ) -> Result<PendingReviewCheck> {
        let pr = self.pr_ref(repository_id, number)?;
        let pending = self
            .github
            .pending_review(&pr)
            .map_err(|error| github_failure("check your pending review on GitHub", &error))?;
        self.follow_pending_review(repository_id, &pr, pending.as_ref())
    }

    /// Brings what this machine knows of your pending review in line with `pending` (R10's
    /// answer): a move waiting for triage takes in what was added to the old review (or is
    /// released when that review is gone), and the threads are read again when the pending
    /// comments differ from the cached ones.
    pub(crate) fn follow_pending_review(
        &self,
        repository_id: RepositoryId,
        pr: &PrRef,
        pending: Option<&PendingReview>,
    ) -> Result<PendingReviewCheck> {
        let number = pr.number;
        let mut check = if self.adopted_review(repository_id, number)?.is_some() {
            self.continue_move(repository_id, pr, pending)?
        } else {
            PendingReviewCheck::default()
        };
        let cached = self.cached_review_threads(repository_id, number)?;
        if cached_pending(&cached) != remote_pending(pending) {
            let threads = self.fetch_threads(pr)?;
            let now = crate::sync::rfc3339(std::time::SystemTime::now());
            self.save_threads(repository_id, number, &threads, &now)?;
            check.refreshed = true;
        }
        check.pending = self.pending_review(repository_id, number)?;
        Ok(check)
    }

    /// Edits a comment of your pending review on GitHub (W12), then here. Images and videos put
    /// into the text go up first (W11). Needs GitHub.
    pub fn edit_pending_comment(
        &self,
        repository_id: RepositoryId,
        number: u64,
        comment_id: &str,
        body: &str,
    ) -> Result<()> {
        self.ensure_writable()?;
        if body.trim().is_empty() {
            return Err(CoreError::InvalidDraft {
                message: "A comment needs some text: delete it instead.".to_owned(),
            });
        }
        self.confirm_pending_comment(repository_id, number, comment_id)?;
        let repository = self.repository(repository_id)?;
        let mut body = body.trim_end().to_owned();
        self.upload_local_attachments(&repository, &mut [&mut body])?;
        let _audit = audit::scope(&repository.full_name, number);
        let edited = self
            .github
            .edit_review_comment(&EditReviewComment {
                comment_id: comment_id.to_owned(),
                body,
            })
            .map_err(|error| changing_failed("edit your pending comment", comment_id, &error))?;
        self.change_cached_comment(repository_id, number, comment_id, |thread, index| {
            let comment = &mut thread.comments[index];
            comment.body = edited.body;
            comment.updated_at = edited.updated_at;
        })?;
        Ok(())
    }

    /// Deletes a comment of your pending review on GitHub (W13), then here. Deleting the only
    /// comment of a thread deletes the thread. Needs GitHub.
    pub fn delete_pending_comment(
        &self,
        repository_id: RepositoryId,
        number: u64,
        comment_id: &str,
    ) -> Result<()> {
        self.ensure_writable()?;
        self.confirm_pending_comment(repository_id, number, comment_id)?;
        let repository = self.repository(repository_id)?;
        let _audit = audit::scope(&repository.full_name, number);
        match self.github.delete_review_comment(&DeleteReviewComment {
            comment_id: comment_id.to_owned(),
        }) {
            // Gone already: deleted elsewhere since R10 answered.
            Ok(()) | Err(GitHubError::NotFound { .. }) => {}
            Err(error) => {
                return Err(changing_failed(
                    "delete your pending comment",
                    comment_id,
                    &error,
                ));
            }
        }
        self.change_cached_comment(repository_id, number, comment_id, |thread, index| {
            thread.comments.remove(index);
        })?;
        Ok(())
    }

    /// R10 before W12 or W13: the comment must still be one of your pending review's, so that a
    /// review submitted on github.com in the meantime is never changed. When it isn't, the
    /// threads are read again so the PR shows where it is now.
    fn confirm_pending_comment(
        &self,
        repository_id: RepositoryId,
        number: u64,
        comment_id: &str,
    ) -> Result<()> {
        let cached = self.cached_review_threads(repository_id, number)?;
        let known = cached
            .iter()
            .flat_map(|thread| &thread.comments)
            .any(|comment| comment.id == comment_id && comment.state == CommentState::Pending);
        if !known {
            return Err(CoreError::PendingCommentNotFound {
                id: comment_id.to_owned(),
            });
        }
        let pr = self.pr_ref(repository_id, number)?;
        let pending = self
            .github
            .pending_review(&pr)
            .map_err(|error| github_failure("check your pending review on GitHub", &error))?;
        if remote_pending(pending.as_ref())
            .iter()
            .any(|(id, _)| id == comment_id)
        {
            return Ok(());
        }
        // Best effort: the refusal says to refresh anyway.
        let _ = self.follow_pending_review(repository_id, &pr, pending.as_ref());
        Err(CoreError::PendingCommentNotFound {
            id: comment_id.to_owned(),
        })
    }

    pub(crate) fn pr_ref(&self, repository_id: RepositoryId, number: u64) -> Result<PrRef> {
        let repository = self.repository(repository_id)?;
        Ok(RepoRef::new(&repository.owner, &repository.name).pr(number))
    }
}

/// What `threads` (cached R7) say of your pending review, leaving out the comments in `hidden`.
pub(crate) fn summarize(
    threads: &[ReviewThread],
    hidden: &HashSet<String>,
    pinned_head: &str,
) -> Option<PendingReviewInfo> {
    let mut review_id = None;
    let mut commit_oid = None;
    let (mut started, mut replies, mut comments) = (0, 0, 0);
    for thread in threads {
        let own_thread = thread
            .comments
            .first()
            .is_some_and(|comment| comment.state == CommentState::Pending);
        for (index, comment) in thread.comments.iter().enumerate() {
            if comment.state != CommentState::Pending || hidden.contains(&comment.id) {
                continue;
            }
            comments += 1;
            if index == 0 {
                started += 1;
            } else if !own_thread {
                replies += 1;
            }
            if review_id.is_none() {
                review_id = comment.review_id.clone();
            }
            if commit_oid.is_none() {
                commit_oid = comment
                    .original_commit_oid
                    .clone()
                    .or_else(|| comment.commit_oid.clone());
            }
        }
    }
    if comments == 0 {
        return None;
    }
    let moves = commit_oid
        .as_deref()
        .is_some_and(|commit| !commit.eq_ignore_ascii_case(pinned_head));
    Some(PendingReviewInfo {
        review_id: review_id.unwrap_or_default(),
        commit_oid,
        threads: started,
        replies,
        comments,
        moves,
    })
}

/// The pending comments the cached threads hold: (id, last edited).
fn cached_pending(threads: &[ReviewThread]) -> BTreeSet<(String, String)> {
    threads
        .iter()
        .flat_map(|thread| &thread.comments)
        .filter(|comment| comment.state == CommentState::Pending)
        .map(|comment| (comment.id.clone(), comment.updated_at.clone()))
        .collect()
}

/// The comments of `pending` (R10): (id, last edited).
fn remote_pending(pending: Option<&PendingReview>) -> BTreeSet<(String, String)> {
    let Some(pending) = pending else {
        return BTreeSet::new();
    };
    pending
        .threads
        .iter()
        .flat_map(|thread| &thread.comments)
        .filter(|comment| comment.review_id.as_deref() == Some(pending.id.as_str()))
        .map(|comment| (comment.id.clone(), comment.updated_at.clone()))
        .collect()
}

/// W12 or W13 failed: a comment GitHub doesn't know any more is one that's gone.
fn changing_failed(action: &str, comment_id: &str, error: &GitHubError) -> CoreError {
    match error {
        GitHubError::NotFound { .. } => CoreError::PendingCommentNotFound {
            id: comment_id.to_owned(),
        },
        error => github_failure(action, error),
    }
}
