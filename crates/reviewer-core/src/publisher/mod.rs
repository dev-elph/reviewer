//! The publisher (spec: user stories 74–80, 234–238; Implementation Decisions › Publisher,
//! Drafts and outbox; catalog operations R5, R10, W1–W5; tickets 17, 19): your drafts go to
//! GitHub inside **your pending review**, and Publish submits it as **one** review with a summary
//! and Comment, Approve or Request changes. **Add to pending review** does the same without the
//! submit (story 234): the comments wait there, seen only by you, until the review is submitted
//! here or on github.com.
//!
//! **What is sent** ([`Core::publish_preview`] shows exactly this, offline):
//! - line, range and suggestion drafts inside the diff become line threads at
//!   [`reviewer_anchor::Anchor::thread_anchor`];
//! - file-level drafts become file-level threads;
//! - drafts on lines outside the diff become file-level threads whose body starts with a link
//!   to the lines at the pinned head (old lines: at the merge base) and a quote of them;
//! - drafts on a file that isn't part of the diff can't hold a thread at all: they are appended
//!   to the review summary with the same link and quote;
//! - drafts turned into general PR comments during triage ([`Draft::general`], ticket 16) are
//!   appended to the summary too, quoted and linked at the revision they were written on.
//!
//! The summary only exists when submitting, so Add to pending review leaves those last two kinds
//! as drafts.
//!
//! **Before anything is written** ([`Core::publish_review`], [`Core::add_to_pending_review`])
//! the send is refused, with a [`PublishError`] saying why, when:
//! - drafts wait for triage ([`Draft::needs_triage`]): the review moved to another revision and
//!   re-anchoring couldn't carry them over on its own (ticket 16). The UI offers triage;
//! - there's nothing to send (Publish: no comment, no summary and no pending comments, except for
//!   an approval; Add to pending review: no thread and no queued reply);
//! - Approve or Request changes is asked for on your own PR (GitHub refuses those);
//! - GitHub can't be reached;
//! - the PR moved on GitHub (one R5 poll): its head, its base branch, or its base when that
//!   changes the merge base (or can't be told apart locally) differs from the pinned revision.
//!   The error names where it is now and the recorded revision to move to, if a sync already
//!   fetched it. Moving there ([`Core::move_to_revision`]) re-anchors the drafts; those it can't
//!   carry over need triage before publishing;
//! - Publish only: your pending review on GitHub (R10) holds comments the preview didn't show
//!   (added elsewhere since the threads were read), or it's gone (submitted or discarded on
//!   github.com). The threads are read again, so the preview shows what would go.
//!
//! **Your pending review** (R10; GitHub allows one per person per PR; [`crate::pending`]) is
//! continued, wherever it was started: threads and replies are added to it. With none, W1 starts
//! one at the pinned head. New threads can't join a review started at another commit, so then it
//! is **moved** first (story 237, [`crate::adopt`]): its comments are imported as drafts and
//! re-anchored (nothing is sent while some wait for triage), it is deleted (W5), and everything
//! goes into a new one. Should the send fail after that, they are still here, as drafts and
//! replies.
//!
//! **The staged flow**: [W5, W1 when moving, or W1 when there's none], then W2 for each thread,
//! W3 for each queued reply, and W4 to submit (Publish only). Every write is recorded in the audit
//! log ([`crate::audit`]) by the GitHub client's write observer, scoped to the PR.
//!
//! **Failures** (story 238). A step that fails with a retryable error (offline, timeout, rate
//! limit, 5xx) is retried once, after checking with R10 that the first attempt didn't land with
//! its answer lost (so a retry never duplicates a comment, and never takes one the review held
//! before for its own). There is no rollback: pending comments are seen only by you, so what got
//! there stays there, and its drafts and replies leave this machine; the rest stays for another
//! try, which adds it to the same review. Only a review the attempt itself started and left empty
//! is deleted (W5). A W4 that fails leaves the review pending with everything in it; one whose
//! answer was lost is confirmed through R10 and R8 rather than retried blindly.
//!
//! **Success** deletes the drafts sent (a draft edited while sending is kept), and the caller
//! syncs the PR so the new threads and pending comments show (the app wakes its background sync).
//!
//! **The outbox** (ticket 18, [`crate::outbox`], `outbox.rs` here) goes out with the review:
//! queued replies inside it with W3 after the threads (so the order is W1, W2…, W3…, W4), then
//! queued resolve actions with W7, top-level comments with W8 and reactions with W10 (story 209)
//! once it's submitted. Queued replies make a review even without drafts or a summary; resolve
//! actions, comments and reactions alone go out without one (no W1/W4, no revision check). A W7,
//! W8 or W10 failing after W4 can't take the review back: [`PublishedReview::partial`] says so,
//! and those items stay queued. Add to pending review sends only the replies: GitHub has no
//! pending form of the rest, so they wait for Publish, and a reply's resolve action stays queued
//! without its reply. Drafts that need triage refuse the whole send, outbox included.

mod outbox;
mod plan;

use std::collections::HashSet;

pub use outbox::PreviewResolution;

use reviewer_github::{
    AddReviewThread, DeleteReview, Error as GitHubError, GitHub, PendingReview, PrRef, PrSnapshot,
    RepoRef, ReviewState as GitHubReviewState, StartReview, SubmitReview, ThreadAnchor,
    ThreadSubject,
};
use serde::{Deserialize, Serialize};

use crate::Core;
use crate::adopt::AdoptedReview;
use crate::attachments::LOCAL_LINK;
use crate::audit;
use crate::drafts::{DiffSide, Draft, DraftId, DraftKind};
use crate::error::{CoreError, ErrorMessage};
use crate::follow::{FollowedPr, RevisionInfo};
use crate::outbox::{OutboxItem, OutboxItemId};
use crate::pending::PendingReviewInfo;
use crate::registry::{Repository, RepositoryId};

use plan::Plan;

/// What the review says overall.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ReviewEvent {
    Comment,
    Approve,
    RequestChanges,
}

impl From<ReviewEvent> for reviewer_github::ReviewEvent {
    fn from(event: ReviewEvent) -> Self {
        match event {
            ReviewEvent::Comment => reviewer_github::ReviewEvent::Comment,
            ReviewEvent::Approve => reviewer_github::ReviewEvent::Approve,
            ReviewEvent::RequestChanges => reviewer_github::ReviewEvent::RequestChanges,
        }
    }
}

/// A review to publish: the summary (markdown, may be empty) and the event.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PublishRequest {
    pub body: String,
    pub event: ReviewEvent,
}

/// How a draft is sent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum PreviewPlacement {
    /// A line thread (W2, `subjectType: LINE`) on `start_line..=end_line` of `side`.
    Line,
    /// A file-level thread (W2, `subjectType: FILE`); for a draft outside the diff, its body
    /// starts with a link to the lines and a quote of them.
    File,
    /// Part of the review summary (W4): the file isn't in the diff, so it can't hold a thread.
    /// Add to pending review leaves it a draft until Publish.
    Summary,
}

/// One draft exactly as it will be sent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PreviewComment {
    pub draft_id: DraftId,
    pub kind: DraftKind,
    pub placement: PreviewPlacement,
    pub path: String,
    /// The draft's lines (`None` for a file-level draft). A [`PreviewPlacement::Line`] thread is
    /// sent on exactly these; for the other placements they're quoted in the body.
    pub side: Option<DiffSide>,
    pub start_line: Option<u32>,
    pub end_line: Option<u32>,
    /// The lines are outside the diff, so it goes out as a file comment with a quote and link.
    pub outside_diff: bool,
    /// Turned into a general PR comment in triage (ticket 16): it goes into the summary.
    pub general: bool,
    /// The markdown sent, quote and permalink included.
    pub body: String,
}

/// Exactly what publishing would send now, worked out from this machine only (works offline).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PublishPreview {
    pub repository_id: RepositoryId,
    pub number: u64,
    pub event: ReviewEvent,
    /// The commit the review is started at (W1): the pinned head.
    pub commit_oid: String,
    /// The review summary as it will be sent (W4): yours, then any drafts that can only be
    /// general comments.
    pub body: String,
    /// Every draft, in the order it is sent: threads (W2), then those in the summary.
    pub comments: Vec<PreviewComment>,
    /// The PR is yours (by the login R1 last reported): Approve and Request changes aren't
    /// offered.
    pub own_pull_request: bool,
    /// Why publishing would be refused, as far as this machine can tell (drafts waiting for
    /// triage, nothing to send, approving your own PR). GitHub is checked when publishing.
    pub blocked: Option<PublishFailure>,
    /// Why Add to pending review would be refused, likewise (drafts waiting for triage, no
    /// thread or reply to add).
    pub add_blocked: Option<PublishFailure>,
    /// A review is submitted (W4, after W1 or into your pending review). False when only queued
    /// resolve actions and top-level comments go out.
    pub starts_review: bool,
    /// Queued replies, sent inside the review after its threads (W3), oldest first.
    pub replies: Vec<OutboxItem>,
    /// Queued resolve and unresolve actions, applied once the review is submitted (W7).
    pub resolutions: Vec<PreviewResolution>,
    /// Queued top-level comments, posted once the review is submitted (W8).
    pub top_level_comments: Vec<OutboxItem>,
    /// Queued reactions, sent once the review is submitted (W10).
    pub reactions: Vec<OutboxItem>,
    /// Your pending review on GitHub as the threads last showed it (story 235): what's in it is
    /// submitted with the rest. When it [`PendingReviewInfo::moves`], new threads move it first.
    pub pending_review: Option<PendingReviewInfo>,
    /// A move of your pending review waiting to be sent (story 237): its comments are drafts
    /// here, and the old review is deleted (W5) before the new one starts.
    pub adopted_review: Option<AdoptedReview>,
}

/// What Add to pending review did (story 234).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AddedToPendingReview {
    pub repository_id: RepositoryId,
    pub number: u64,
    /// Your pending review on GitHub.
    pub review_id: String,
    /// This send started it (W1): there was none, or it was moved.
    pub started: bool,
    /// It was moved to the pinned head first (story 237).
    pub moved: bool,
    /// Threads added (W2).
    pub threads: usize,
    /// Queued replies added (W3).
    pub replies: usize,
    /// Drafts deleted because they're pending comments now.
    pub drafts_deleted: usize,
    /// Drafts sent but kept here: edited while sending, or local storage failed to delete them.
    pub drafts_kept: usize,
    /// Outbox items that left the outbox because they were sent.
    pub outbox_sent: usize,
}

/// A published review.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PublishedReview {
    pub repository_id: RepositoryId,
    pub number: u64,
    /// The submitted review; `None` when only queued resolve actions and comments went out.
    pub review_id: Option<String>,
    /// The review on GitHub, when GitHub said where (without a review: the last comment posted).
    pub url: Option<String>,
    pub event: ReviewEvent,
    /// Threads posted (W2).
    pub threads: usize,
    /// Drafts deleted because they were published.
    pub drafts_deleted: usize,
    /// Published drafts kept on this machine: edited while publishing (what they say now wasn't
    /// sent), or local storage failed to delete them.
    pub drafts_kept: usize,
    /// Queued replies sent inside the review (W3).
    pub replies: usize,
    /// Queued resolve actions applied (W7), top-level comments posted (W8) and reactions sent
    /// (W10) after it.
    pub resolutions: usize,
    pub top_level_comments: usize,
    pub reactions: usize,
    /// Outbox items that left the outbox because they were sent.
    pub outbox_sent: usize,
    /// What couldn't be sent after the review was submitted (W7, W8), for the user; those items
    /// stay in the outbox.
    pub partial: Option<String>,
}

/// Where a publish is, for "Posting 2/5 comments…".
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(tag = "step", rename_all = "camelCase")]
pub enum PublishProgress {
    /// Checking the PR on GitHub (R5, R10).
    Checking,
    /// Uploading the images and videos pasted into what's sent (R2, W11; story 194).
    Uploading,
    /// Starting the pending review (W1).
    Starting,
    /// Deleting your old pending review to move it to the pinned head (W5, story 237).
    Replacing,
    /// Posting comment `index` of `total` (W2), 1-based.
    Posting { index: usize, total: usize },
    /// Posting queued reply `index` of `total` inside the review (W3), 1-based.
    Replying { index: usize, total: usize },
    /// Submitting the review (W4).
    Submitting,
    /// Applying queued resolve action `index` of `total` (W7), 1-based.
    Resolving { index: usize, total: usize },
    /// Posting queued top-level comment `index` of `total` (W8), 1-based.
    Commenting { index: usize, total: usize },
    /// Sending queued reaction `index` of `total` (W10), 1-based.
    Reacting { index: usize, total: usize },
    /// Deleting the empty pending review a failed attempt started (W5).
    RollingBack,
}

/// Where a PR is on GitHub after it moved away from the pinned revision.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MovedTo {
    pub head_oid: String,
    pub base_oid: String,
    pub base_ref_name: String,
    /// The head moved (otherwise the base did).
    pub head_moved: bool,
    /// What the UI calls it: its short head commit, with its base when only the base moved.
    pub name: String,
    /// The recorded revision to move to; `None` until a sync fetches it.
    pub revision: Option<u32>,
}

/// Why a publish didn't happen (or didn't finish). The `Display` text is for the user.
#[derive(Debug, thiserror::Error)]
pub enum PublishError {
    #[error("{}", moved_message(*number, moved_to))]
    RevisionMoved { number: u64, moved_to: MovedTo },

    /// Drafts wait for triage after the review moved (ticket 16): the UI offers "Triage".
    #[error("{}", needs_triage_message(*count, pinned))]
    DraftsNeedTriage {
        count: usize,
        /// Short head commit of the pinned revision.
        pinned: String,
    },

    #[error(
        "You can't approve or request changes on your own PR: GitHub doesn't allow it. Publish your review as a comment instead."
    )]
    OwnPullRequest,

    #[error("There's nothing to publish: write a summary or add a comment first.")]
    EmptyReview,

    #[error(
        "There's nothing to add to your pending review: write a comment or queue a reply first."
    )]
    NothingToAdd,

    /// Your pending review on GitHub isn't what the preview showed (comments added elsewhere, or
    /// it's gone), or moving it waits for triage (story 237). Nothing was sent; the preview needs
    /// another look.
    #[error("{message}")]
    PendingReviewChanged { message: String },

    #[error("You're offline. Drafts stay saved; publish once you're back online.")]
    Offline,

    /// A step failed. `landed`: part of it is in your pending review on GitHub (seen only by
    /// you), and its drafts and replies left this machine; the rest is kept for another try.
    #[error("{message}")]
    Failed { message: String, landed: bool },

    /// The submit (W4) may or may not have gone through, and GitHub couldn't be asked which.
    #[error("{message}")]
    Unconfirmed { message: String },

    #[error(transparent)]
    Core(#[from] CoreError),
}

impl PublishError {
    /// A stable, machine-readable kind the UI can branch on.
    pub fn code(&self) -> &'static str {
        match self {
            Self::RevisionMoved { .. } => "revision_moved",
            Self::DraftsNeedTriage { .. } => "drafts_need_triage",
            Self::OwnPullRequest => "own_pull_request",
            Self::EmptyReview => "empty_review",
            Self::NothingToAdd => "nothing_to_add",
            Self::PendingReviewChanged { .. } => "pending_review_changed",
            Self::Offline => "offline",
            Self::Failed { .. } => "publish_failed",
            Self::Unconfirmed { .. } => "publish_unconfirmed",
            Self::Core(error) => error.code(),
        }
    }
}

/// A [`PublishError`] as the UI receives it: an [`ErrorMessage`] (`code`, `message`) with the
/// details the dialog acts on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PublishFailure {
    pub code: String,
    pub message: String,
    /// Set for `revision_moved`: where the PR is now, for "Move to `f00ba12`".
    pub moved_to: Option<Box<MovedTo>>,
    /// Part of what was sent is in your pending review on GitHub (seen only by you): refresh the
    /// PR to show it.
    pub in_pending_review: bool,
}

impl From<&PublishError> for PublishFailure {
    fn from(error: &PublishError) -> Self {
        PublishFailure {
            code: error.code().to_owned(),
            message: error.to_string(),
            moved_to: match error {
                PublishError::RevisionMoved { moved_to, .. } => Some(Box::new(moved_to.clone())),
                _ => None,
            },
            in_pending_review: matches!(error, PublishError::Failed { landed: true, .. }),
        }
    }
}

impl From<PublishError> for PublishFailure {
    fn from(error: PublishError) -> Self {
        PublishFailure::from(&error)
    }
}

impl From<ErrorMessage> for PublishFailure {
    fn from(error: ErrorMessage) -> Self {
        PublishFailure {
            code: error.code,
            message: error.message,
            moved_to: None,
            in_pending_review: false,
        }
    }
}

type Result<T, E = PublishError> = std::result::Result<T, E>;

/// A followed PR with what publishing needs.
struct Target {
    repository: Repository,
    pr: FollowedPr,
    drafts: Vec<Draft>,
    /// Every recorded revision: general comments link the one they were written on.
    revisions: Vec<RevisionInfo>,
    /// Queued replies, resolve actions, comments and reactions (ticket 18, story 209).
    outbox: Vec<OutboxItem>,
}

impl Target {
    fn repo(&self) -> RepoRef {
        RepoRef::new(&self.repository.owner, &self.repository.name)
    }

    fn pr_ref(&self) -> PrRef {
        self.repo().pr(self.pr.number)
    }

    fn plan(&self, request: &PublishRequest) -> Plan {
        plan::plan(
            &self.repo(),
            &self.pr.pinned_revision,
            &self.revisions,
            self.drafts.clone(),
            self.outbox.clone(),
            request,
        )
    }

    fn is_own(&self, viewer_login: Option<&str>) -> bool {
        match (viewer_login, &self.pr.author) {
            (Some(login), Some(author)) => login.eq_ignore_ascii_case(&author.login),
            _ => false,
        }
    }
}

impl Core {
    /// Exactly what [`Core::publish_review`] would send for `request` now (and, apart from the
    /// summary, what [`Core::add_to_pending_review`] would): the threads with their anchors and
    /// bodies, the summary and the event, your pending review, and what would stop either as far
    /// as this machine can tell. Works offline; nothing reaches GitHub.
    pub fn publish_preview(
        &self,
        repository_id: RepositoryId,
        number: u64,
        request: &PublishRequest,
    ) -> crate::Result<PublishPreview> {
        let target = self.publish_target(repository_id, number)?;
        let plan = target.plan(request);
        let own_pull_request = target.is_own(self.viewer_login()?.as_deref());
        let pending_review = self.pending_review(repository_id, number)?;
        let read_only = self
            .ensure_writable()
            .err()
            .map(|error| PublishFailure::from(&PublishError::Core(error)));
        let blocked = read_only.clone().or_else(|| {
            local_refusal(
                &target,
                &plan,
                request,
                own_pull_request,
                pending_review.as_ref(),
            )
            .map(|error| PublishFailure::from(&error))
        });
        let add_blocked = read_only
            .or_else(|| add_refusal(&target, &plan).map(|error| PublishFailure::from(&error)));
        Ok(PublishPreview {
            repository_id,
            number,
            event: request.event,
            commit_oid: plan.commit_oid,
            body: plan.body,
            comments: plan.comments,
            own_pull_request,
            blocked,
            add_blocked,
            starts_review: plan.review || pending_review.is_some(),
            replies: plan.outbox.replies,
            resolutions: plan.outbox.resolutions,
            top_level_comments: plan.outbox.comments,
            reactions: plan.outbox.reactions,
            pending_review,
            adopted_review: self.adopted_review(repository_id, number)?,
        })
    }

    /// Publishes every draft of a followed PR as one review, in your pending review with
    /// whatever it holds: see the module docs. The caller syncs the PR afterwards so the new
    /// threads show.
    pub fn publish_review(
        &self,
        repository_id: RepositoryId,
        number: u64,
        request: &PublishRequest,
    ) -> Result<PublishedReview> {
        self.publish_review_with_progress(repository_id, number, request, &mut |_| {})
    }

    /// [`Core::publish_review`], reporting each step to `progress` as it starts.
    pub fn publish_review_with_progress(
        &self,
        repository_id: RepositoryId,
        number: u64,
        request: &PublishRequest,
        progress: &mut dyn FnMut(PublishProgress),
    ) -> Result<PublishedReview> {
        // Read-only credentials can't write: refuse before anything is sent (ticket 31).
        self.ensure_writable()?;
        // One send at a time: a second "Publish" waits, then finds the drafts gone.
        let _publishing = self
            .publish_lock
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let target = self.publish_target(repository_id, number)?;
        let plan = target.plan(request);
        let stored_login = self.viewer_login()?;
        let pending_here = self.pending_review(repository_id, number)?;
        if let Some(refusal) = local_refusal(
            &target,
            &plan,
            request,
            target.is_own(stored_login.as_deref()),
            pending_here.as_ref(),
        ) {
            return Err(refusal);
        }

        let pr = target.pr_ref();
        let _audit = audit::scope(&target.repository.full_name, number);
        progress(PublishProgress::Checking);
        let snapshot = self.remote_snapshot(&pr)?;

        // Only queued resolve actions and comments, and no pending review to submit: no review,
        // so neither the pinned revision nor a pending review matters.
        let (plan, sent) = if plan.review || pending_here.is_some() {
            if stored_login.is_none() && request.event != ReviewEvent::Comment {
                // Never asked yet (R1): ask now, since GitHub refuses these on your own PR.
                let viewer = self
                    .github
                    .viewer()
                    .map_err(|error| refused("check your GitHub login", &error))?;
                let _ = self.remember_viewer_login(&viewer.login);
                if target.is_own(Some(&viewer.login)) {
                    return Err(PublishError::OwnPullRequest);
                }
            }
            let mut sent = self.send(
                target,
                plan,
                Finish::Submit(request),
                pending_here.as_ref(),
                &pr,
                &snapshot,
                &mut *progress,
            )?;
            let plan = std::mem::replace(&mut sent.plan, Plan::empty());
            (plan, Some(sent))
        } else {
            let mut plan = plan;
            // Images and videos pasted into what's sent go up first (story 194).
            self.upload_plan_attachments(&target.repository, &mut plan, true, &mut *progress)?;
            (plan, None)
        };

        // What can only follow the review: queued resolve actions (W7), comments (W8) and
        // reactions (W10).
        let mut sender = self.outbox_sender(repository_id, number, &pr)?;
        let after = outbox::send_after_review(&mut sender, &snapshot.id, &plan.outbox, progress);
        // What GitHub says the reacted comments carry now shows at once (best effort: the next
        // sync catches up anyway).
        for reactions in &after.reacted {
            let _ = self.save_reactions(repository_id, number, reactions);
        }
        if sent.is_none()
            && let Some(message) = outbox::nothing_sent(number, &after)
        {
            return Err(PublishError::Failed {
                message,
                landed: false,
            });
        }
        let outbox_sent = self
            .settle_outbox(&outbox::settled(&plan.outbox, &after))
            .unwrap_or(0);
        let review = sent.is_some();
        let (review_id, url, threads, drafts_deleted, drafts_kept) = match sent {
            Some(sent) => {
                let submitted = sent.submitted;
                (
                    submitted.as_ref().map(|s| s.review_id.clone()),
                    submitted.and_then(|s| s.url),
                    sent.threads,
                    sent.drafts_deleted,
                    sent.drafts_kept,
                )
            }
            None => (None, after.url.clone(), 0, 0, 0),
        };
        Ok(PublishedReview {
            repository_id,
            number,
            review_id,
            url,
            event: request.event,
            threads,
            drafts_deleted,
            drafts_kept,
            replies: if review { plan.outbox.replies.len() } else { 0 },
            resolutions: after.resolved,
            top_level_comments: after.commented,
            reactions: after.reacted.len(),
            outbox_sent,
            partial: outbox::partial(review, &after),
        })
    }

    /// Adds every draft that can be a thread, and every queued reply, to your pending review on a
    /// followed PR without submitting it (story 234): see the module docs. The caller syncs the PR
    /// afterwards so they show as pending comments.
    pub fn add_to_pending_review(
        &self,
        repository_id: RepositoryId,
        number: u64,
    ) -> Result<AddedToPendingReview> {
        self.add_to_pending_review_with_progress(repository_id, number, &mut |_| {})
    }

    /// [`Core::add_to_pending_review`], reporting each step to `progress` as it starts.
    pub fn add_to_pending_review_with_progress(
        &self,
        repository_id: RepositoryId,
        number: u64,
        progress: &mut dyn FnMut(PublishProgress),
    ) -> Result<AddedToPendingReview> {
        self.ensure_writable()?;
        let _publishing = self
            .publish_lock
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let target = self.publish_target(repository_id, number)?;
        let plan = target.plan(&Finish::Pending.request());
        if let Some(refusal) = add_refusal(&target, &plan) {
            return Err(refusal);
        }
        let pr = target.pr_ref();
        let _audit = audit::scope(&target.repository.full_name, number);
        progress(PublishProgress::Checking);
        let snapshot = self.remote_snapshot(&pr)?;
        let pending_here = self.pending_review(repository_id, number)?;
        let sent = self.send(
            target,
            plan,
            Finish::Pending,
            pending_here.as_ref(),
            &pr,
            &snapshot,
            progress,
        )?;
        let outbox_sent = self
            .settle_outbox(&outbox::landed(&sent.plan.outbox, &sent.landed_replies))
            .unwrap_or(0);
        Ok(AddedToPendingReview {
            repository_id,
            number,
            review_id: sent.review_id.unwrap_or_default(),
            started: sent.started,
            moved: sent.moved,
            threads: sent.threads,
            replies: sent.replies,
            drafts_deleted: sent.drafts_deleted,
            drafts_kept: sent.drafts_kept,
            outbox_sent,
        })
    }

    /// The review part of a send (see the module docs): the revision check, R10, a move if one
    /// is needed, the uploads, then W1 (unless continuing), W2…, W3… and, for Publish, W4.
    /// `pending_here` is your pending review as the threads last showed it. On failure, what got
    /// into the pending review leaves this machine (drafts deleted, replies settled) before the
    /// error returns; on success that is the caller's (for Publish, after the outbox's writes).
    #[allow(clippy::too_many_arguments)]
    fn send(
        &self,
        target: Target,
        plan: Plan,
        finish: Finish<'_>,
        pending_here: Option<&PendingReviewInfo>,
        pr: &PrRef,
        snapshot: &PrSnapshot,
        progress: &mut dyn FnMut(PublishProgress),
    ) -> Result<Sent> {
        let repository_id = target.pr.repository_id;
        let number = pr.number;
        self.check_revision(&target, snapshot)?;
        let destination = self.destination(&target, &plan, finish, pending_here, pr)?;
        // A move turned the old review's comments into drafts: they go out with the rest.
        let (target, mut plan) = match &destination {
            Destination::Moved { .. } => {
                let target = self.publish_target(repository_id, number)?;
                let plan = target.plan(&finish.request());
                (target, plan)
            }
            _ => (target, plan),
        };
        // Images and videos pasted into what's sent go up first (story 194): nothing else is
        // written until GitHub has them.
        self.upload_plan_attachments(&target.repository, &mut plan, finish.submits(), progress)?;
        let replaced = match &destination {
            Destination::Moved { review_id } => {
                progress(PublishProgress::Replacing);
                delete_pending(self.github.as_ref(), pr, review_id).map_err(|error| {
                    PublishError::Failed {
                        message: format!(
                            "Couldn't move your pending review on #{number} to the revision you're on ({error}). Nothing new was sent, and its comments are drafts here: try again in a moment."
                        ),
                        landed: false,
                    }
                })?;
                Some(self.moved_review_deleted(repository_id, number, review_id))
            }
            _ => None,
        };

        let (existing, threads_before, replies_before) = match destination {
            Destination::Existing {
                review_id,
                threads,
                replies,
            } => (Some(review_id), threads, replies),
            _ => (None, Vec::new(), Vec::new()),
        };
        let mut run = Run {
            github: self.github.as_ref(),
            pr,
            review_id: None,
            started: false,
            threads_posted: threads_before,
            replies_posted: replies_before,
            landed_drafts: Vec::new(),
            landed_replies: Vec::new(),
            progress,
        };
        let staged = match run.stage(&snapshot.id, &plan, finish, existing) {
            Ok(submitted) => Ok(submitted),
            Err(Staged::Failed(failure)) => Err(run.failed(*failure, finish, &plan)),
            Err(Staged::Unconfirmed(message)) => Err(PublishError::Unconfirmed { message }),
        };
        let Run {
            review_id,
            started,
            landed_drafts,
            landed_replies,
            ..
        } = run;
        match staged {
            Ok(submitted) => {
                // Publish sends every draft (some in the summary); Add to pending review, those
                // that became threads.
                let sent: Vec<&Draft> = plan
                    .drafts
                    .iter()
                    .filter(|draft| finish.submits() || landed_drafts.contains(&draft.id))
                    .collect();
                let drafts_deleted = self.delete_published_drafts(&sent).unwrap_or(0);
                Ok(Sent {
                    review_id,
                    started,
                    moved: replaced.is_some(),
                    submitted,
                    threads: plan.threads.len(),
                    replies: plan.outbox.replies.len(),
                    drafts_deleted,
                    drafts_kept: sent.len() - drafts_deleted,
                    landed_replies,
                    plan,
                })
            }
            Err(error) => {
                // What got there is a pending comment now, seen only by you: it leaves here, and
                // shows with the threads (read again; best effort, the next sync catches up).
                let landed: Vec<&Draft> = plan
                    .drafts
                    .iter()
                    .filter(|draft| landed_drafts.contains(&draft.id))
                    .collect();
                let _ = self.delete_published_drafts(&landed);
                let _ = self.settle_outbox(&outbox::landed(&plan.outbox, &landed_replies));
                if matches!(error, PublishError::Failed { landed: true, .. }) {
                    let now = crate::sync::rfc3339(std::time::SystemTime::now());
                    let _ = self.fetch_threads(pr).and_then(|threads| {
                        self.save_threads(repository_id, number, &threads, &now)
                    });
                }
                Err(match &replaced {
                    Some(replaced) => replaced.note(error),
                    None => error,
                })
            }
        }
    }

    /// R10, then where the send writes: a new review, your pending review continued, or your
    /// pending review moved to the pinned head (its comments imported as drafts first; story
    /// 237). For Publish, a pending review that isn't what the preview showed stops the send
    /// (nothing written) after the threads are read again.
    fn destination(
        &self,
        target: &Target,
        plan: &Plan,
        finish: Finish<'_>,
        pending_here: Option<&PendingReviewInfo>,
        pr: &PrRef,
    ) -> Result<Destination> {
        let repository_id = target.pr.repository_id;
        let number = pr.number;
        let pending = self
            .github
            .pending_review(pr)
            .map_err(|error| refused("check for your pending review on GitHub", &error))?;
        // A move waiting for triage catches up first: what was added to the old review comes
        // over, or the move is released when that review is gone.
        if self.adopted_review(repository_id, number)?.is_some() {
            self.continue_move(repository_id, pr, pending.as_ref())?;
        }
        let moving = self.adopted_review(repository_id, number)?.is_some();
        let Some(pending) = pending else {
            if finish.submits() && pending_here.is_some() {
                let _ = self.follow_pending_review(repository_id, pr, None);
                return Err(PublishError::PendingReviewChanged {
                    message: format!(
                        "Your pending review on #{number} isn't on GitHub any more: it was submitted or discarded there. Nothing was sent: look your review over again, then publish."
                    ),
                });
            }
            return Ok(Destination::New);
        };
        // GitHub anchors a pending review's threads to the commit it was started at.
        let elsewhere = pending
            .commit_oid
            .as_deref()
            .is_some_and(|commit| !commit.eq_ignore_ascii_case(&plan.commit_oid));
        if moving || (elsewhere && !plan.threads.is_empty()) {
            self.move_pending_review(repository_id, pr, &pending)?;
            return Ok(Destination::Moved {
                review_id: pending.id,
            });
        }
        if finish.submits() {
            let known: HashSet<String> = self
                .cached_review_threads(repository_id, number)?
                .into_iter()
                .flat_map(|thread| thread.comments)
                .map(|comment| comment.id)
                .collect();
            let unseen = pending
                .threads
                .iter()
                .flat_map(|thread| &thread.comments)
                .filter(|comment| comment.review_id.as_deref() == Some(pending.id.as_str()))
                .filter(|comment| !known.contains(&comment.id))
                .count();
            if unseen > 0 {
                let _ = self.follow_pending_review(repository_id, pr, Some(&pending));
                let comments = if unseen == 1 {
                    "a comment added elsewhere since Reviewer last read it: it shows now".to_owned()
                } else {
                    format!(
                        "{unseen} comments added elsewhere since Reviewer last read it: they show now"
                    )
                };
                return Err(PublishError::PendingReviewChanged {
                    message: format!(
                        "Your pending review on #{number} has {comments}. Nothing was sent: look your review over again, then publish."
                    ),
                });
            }
        }
        Ok(Destination::Existing {
            threads: pending
                .new_threads()
                .map(|thread| thread.id.clone())
                .collect(),
            replies: pending
                .replies()
                .map(|(_, comment)| comment.id.clone())
                .collect(),
            review_id: pending.id,
        })
    }

    /// Uploads the files waiting on this Mac that the plan's bodies link, and links GitHub's
    /// copies instead ([`Core::upload_local_attachments`]).
    /// Only the threads and replies when the review isn't submitted (`submits` false): nothing
    /// else is sent then.
    fn upload_plan_attachments(
        &self,
        repository: &Repository,
        plan: &mut Plan,
        submits: bool,
        progress: &mut dyn FnMut(PublishProgress),
    ) -> crate::Result<()> {
        let mut bodies: Vec<&mut String> = Vec::new();
        if submits {
            bodies.push(&mut plan.body);
        }
        bodies.extend(plan.threads.iter_mut().map(|thread| &mut thread.body));
        let comments: &mut [OutboxItem] = if submits {
            &mut plan.outbox.comments
        } else {
            &mut []
        };
        bodies.extend(
            plan.outbox
                .replies
                .iter_mut()
                .chain(comments.iter_mut())
                .filter_map(|item| item.body.as_mut()),
        );
        if bodies.iter().any(|body| body.contains(LOCAL_LINK)) {
            progress(PublishProgress::Uploading);
        }
        self.upload_local_attachments(repository, &mut bodies)?;
        Ok(())
    }

    fn publish_target(&self, repository_id: RepositoryId, number: u64) -> crate::Result<Target> {
        let pr = self.followed_pull_request(repository_id, number)?;
        let repository = self.repository(repository_id)?;
        let drafts = self.pull_request_drafts(repository_id, number)?;
        let revisions = self.pull_request_revisions(repository_id, number)?;
        let outbox = self.pull_request_outbox(repository_id, number)?;
        Ok(Target {
            repository,
            pr,
            drafts,
            revisions,
            outbox,
        })
    }

    /// R5 for one PR.
    fn remote_snapshot(&self, pr: &PrRef) -> Result<PrSnapshot> {
        let polls = self
            .github
            .poll_pull_requests(std::slice::from_ref(pr))
            .map_err(|error| refused("check the PR on GitHub", &error))?;
        polls
            .into_iter()
            .next()
            .and_then(|poll| poll.snapshot)
            .ok_or_else(|| {
                PublishError::Core(CoreError::GitHub {
                    message: format!(
                        "GitHub doesn't show PR #{} of {} any more: it was deleted, or your `gh` login lost access to it. Your drafts are kept.",
                        pr.number, pr.repo
                    ),
                })
            })
    }

    /// Refuses when the PR on GitHub isn't at the pinned revision any more.
    fn check_revision(&self, target: &Target, remote: &PrSnapshot) -> Result<()> {
        let pinned = &target.pr.pinned_revision;
        let head_moved = !remote.head_ref_oid.eq_ignore_ascii_case(&pinned.head_oid);
        let retargeted = remote.base_ref_name != pinned.base_ref_name;
        let base_moved = !head_moved
            && !retargeted
            && !remote.base_ref_oid.eq_ignore_ascii_case(&pinned.base_oid)
            && !self.same_merge_base(target, &remote.base_ref_oid);
        if !(head_moved || retargeted || base_moved) {
            return Ok(());
        }
        let revisions = self.pull_request_revisions(target.pr.repository_id, target.pr.number)?;
        // The newest recorded revision that is where the PR is now (a sync may have fetched it).
        let recorded = revisions.iter().rev().find(|revision| {
            revision.number != pinned.number
                && revision.head_oid.eq_ignore_ascii_case(&remote.head_ref_oid)
                && revision.base_ref_name == remote.base_ref_name
                && (head_moved || revision.merge_base_oid != pinned.merge_base_oid || retargeted)
        });
        let name = if head_moved {
            short(&remote.head_ref_oid).to_owned()
        } else {
            let base = recorded.map_or(remote.base_ref_oid.as_str(), |r| r.merge_base_oid.as_str());
            format!("{} · base {}", short(&remote.head_ref_oid), short(base))
        };
        Err(PublishError::RevisionMoved {
            number: target.pr.number,
            moved_to: MovedTo {
                head_oid: remote.head_ref_oid.clone(),
                base_oid: remote.base_ref_oid.clone(),
                base_ref_name: remote.base_ref_name.clone(),
                head_moved,
                name,
                revision: recorded.map(|revision| revision.number),
            },
        })
    }

    /// Whether the PR's base moving to `base` left the merge base (and so the diff) as pinned.
    /// False when that can't be told locally (the commit isn't in the clone yet).
    fn same_merge_base(&self, target: &Target, base: &str) -> bool {
        let pinned = &target.pr.pinned_revision;
        let check = || -> Option<bool> {
            let repo = self.open_git_repo_of(&target.repository).ok()?;
            let base = reviewer_git::Oid::new(base).ok()?;
            let head = reviewer_git::Oid::new(&pinned.head_oid).ok()?;
            if !repo.has_commit(&base).ok()? {
                return None;
            }
            let merge_base = repo.merge_base(&base, &head).ok()?;
            Some(
                merge_base
                    .as_str()
                    .eq_ignore_ascii_case(&pinned.merge_base_oid),
            )
        };
        check().unwrap_or(false)
    }
}

/// Drafts wait for triage: every draft that isn't on the pinned revision (and isn't a general
/// comment) does, since moving re-anchors the rest.
fn triage_refusal(target: &Target) -> Option<PublishError> {
    let waiting = target
        .drafts
        .iter()
        .filter(|draft| draft.needs_triage)
        .count();
    (waiting > 0).then(|| PublishError::DraftsNeedTriage {
        count: waiting,
        pinned: short(&target.pr.pinned_revision.head_oid).to_owned(),
    })
}

/// Refusals of Publish this machine can tell on its own (the preview shows them too).
/// `pending`: your pending review as the threads last showed it.
fn local_refusal(
    target: &Target,
    plan: &Plan,
    request: &PublishRequest,
    own_pull_request: bool,
    pending: Option<&PendingReviewInfo>,
) -> Option<PublishError> {
    if let Some(refusal) = triage_refusal(target) {
        return Some(refusal);
    }
    if own_pull_request && request.event != ReviewEvent::Comment {
        return Some(PublishError::OwnPullRequest);
    }
    // A review needs something in it unless it approves; without one, queued resolve actions
    // and comments still go out on their own (but Request changes needs a review).
    let review_content = !plan.threads.is_empty()
        || !plan.outbox.replies.is_empty()
        || !plan.body.trim().is_empty()
        || pending.is_some();
    if !review_content
        && request.event != ReviewEvent::Approve
        && (request.event == ReviewEvent::RequestChanges || !plan.outbox.after_review())
    {
        return Some(PublishError::EmptyReview);
    }
    None
}

/// Refusals of Add to pending review this machine can tell on its own.
fn add_refusal(target: &Target, plan: &Plan) -> Option<PublishError> {
    if let Some(refusal) = triage_refusal(target) {
        return Some(refusal);
    }
    if plan.threads.is_empty() && plan.outbox.replies.is_empty() {
        return Some(PublishError::NothingToAdd);
    }
    None
}

/// What a send does with the review once its threads and replies are in.
#[derive(Clone, Copy)]
enum Finish<'r> {
    /// Publish: submit it (W4) with this summary and event.
    Submit(&'r PublishRequest),
    /// Add to pending review: leave it pending (story 234).
    Pending,
}

impl Finish<'_> {
    fn submits(&self) -> bool {
        matches!(self, Finish::Submit(_))
    }

    /// The request the plan is worked out for (Add to pending review has no summary).
    fn request(&self) -> PublishRequest {
        match self {
            Finish::Submit(request) => (*request).clone(),
            Finish::Pending => PublishRequest {
                body: String::new(),
                event: ReviewEvent::Comment,
            },
        }
    }

    /// "Couldn't {doing} on #7…".
    fn doing(&self) -> &'static str {
        match self {
            Finish::Submit(_) => "publish your review",
            Finish::Pending => "add to your pending review",
        }
    }

    /// "…: {again} to add them."
    fn again(&self) -> &'static str {
        match self {
            Finish::Submit(_) => "publish again",
            Finish::Pending => "try again",
        }
    }
}

/// The review a send writes into.
enum Destination {
    /// None on GitHub: W1 starts one at the pinned head.
    New,
    /// Your pending review, continued. `threads` and `replies` are what it held before (thread
    /// and comment ids), never taken for a write whose answer was lost.
    Existing {
        review_id: String,
        threads: Vec<String>,
        replies: Vec<String>,
    },
    /// Your pending review, moved (story 237): its comments are drafts now; W5 deletes it, then
    /// W1 starts a new one.
    Moved { review_id: String },
}

/// What the review part of a send did.
struct Sent {
    /// What was sent; the outbox's writes after the review use it.
    plan: Plan,
    /// The review written into.
    review_id: Option<String>,
    /// W1 started it.
    started: bool,
    /// The old pending review was moved (W5 before W1).
    moved: bool,
    /// W4's answer, for Publish.
    submitted: Option<Submitted>,
    threads: usize,
    replies: usize,
    drafts_deleted: usize,
    drafts_kept: usize,
    /// Queued replies that went into the review (W3).
    landed_replies: Vec<OutboxItemId>,
}

/// The staged writes of one send, and what got into the pending review so far.
struct Run<'a> {
    github: &'a (dyn GitHub + Send + Sync),
    pr: &'a PrRef,
    /// The pending review, once W1 answered (or R10 found it).
    review_id: Option<String>,
    /// W1 of this send started it.
    started: bool,
    /// Threads of the review (there before, or created so far), so a reconciliation never takes
    /// one for another.
    threads_posted: Vec<String>,
    /// Replies of the review (there before, or posted so far), likewise.
    replies_posted: Vec<String>,
    /// Drafts whose threads are in the review now.
    landed_drafts: Vec<DraftId>,
    /// Queued replies in the review now.
    landed_replies: Vec<OutboxItemId>,
    progress: &'a mut dyn FnMut(PublishProgress),
}

/// A step that failed: what it was doing, and GitHub's answer.
struct StepFailure {
    step: String,
    error: GitHubError,
    /// It was W4, whose answer may have been lost after the review went through.
    submitting: bool,
}

/// What W4 gave back.
struct Submitted {
    review_id: String,
    url: Option<String>,
}

impl Run<'_> {
    /// W1 (unless continuing `existing`), W2 for each thread, W3 for each queued reply, then W4
    /// for Publish.
    fn stage(
        &mut self,
        pull_request_id: &str,
        plan: &Plan,
        finish: Finish<'_>,
        existing: Option<String>,
    ) -> Result<Option<Submitted>, Staged> {
        let review_id = match existing {
            Some(review_id) => {
                self.review_id = Some(review_id.clone());
                review_id
            }
            None => {
                (self.progress)(PublishProgress::Starting);
                self.start(pull_request_id, &plan.commit_oid)?
            }
        };

        let total = plan.threads.len();
        for (index, thread) in plan.threads.iter().enumerate() {
            (self.progress)(PublishProgress::Posting {
                index: index + 1,
                total,
            });
            let input = AddReviewThread {
                review_id: review_id.clone(),
                path: thread.path.clone(),
                body: thread.body.clone(),
                anchor: thread.anchor.clone(),
            };
            let step = format!("posting comment {} of {total}", index + 1);
            let thread_id = self.add_thread(&input, &step)?;
            self.threads_posted.push(thread_id);
            self.landed_drafts.push(thread.draft);
        }

        // Queued replies (ticket 18), inside the review after its threads.
        self.add_replies(&review_id, &plan.outbox.replies)?;

        match finish {
            Finish::Pending => Ok(None),
            Finish::Submit(request) => {
                (self.progress)(PublishProgress::Submitting);
                self.submit(&SubmitReview {
                    review_id,
                    event: request.event.into(),
                    body: plan.body.clone(),
                })
                .map(Some)
            }
        }
    }

    /// W1, retried once on a retryable failure unless R10 shows the first attempt landed.
    fn start(&mut self, pull_request_id: &str, commit_oid: &str) -> Result<String, Staged> {
        let step = "starting the review";
        let input = StartReview {
            pull_request_id: pull_request_id.to_owned(),
            commit_oid: commit_oid.to_owned(),
        };
        let started = match self.github.start_review(&input) {
            Ok(started) => Ok(started.review_id),
            Err(error) if error.is_retryable() => match self.github.pending_review(self.pr) {
                // There was none before W1, so this one is ours: the answer was lost.
                Ok(Some(pending)) => Ok(pending.id),
                Ok(None) => self
                    .github
                    .start_review(&input)
                    .map(|started| started.review_id),
                Err(_) => Err(error),
            },
            Err(error) => Err(error),
        };
        match started {
            Ok(review_id) => {
                self.review_id = Some(review_id.clone());
                self.started = true;
                Ok(review_id)
            }
            Err(error) => Err(Staged::failed(step, error)),
        }
    }

    /// W2, retried once on a retryable failure unless R10 shows the first attempt landed.
    fn add_thread(&mut self, input: &AddReviewThread, step: &str) -> Result<String, Staged> {
        let error = match self.github.add_review_thread(input) {
            Ok(created) => return Ok(created.thread_id),
            Err(error) if error.is_retryable() => error,
            Err(error) => return Err(Staged::failed(step, error)),
        };
        match self.github.pending_review(self.pr) {
            Ok(Some(pending)) if pending.id == input.review_id => {
                if let Some(thread_id) = self.landed_thread(&pending, input) {
                    return Ok(thread_id);
                }
                self.github
                    .add_review_thread(input)
                    .map(|created| created.thread_id)
                    .map_err(|error| Staged::failed(step, error))
            }
            // The review is gone, or GitHub can't be asked: don't risk a duplicate.
            _ => Err(Staged::failed(step, error)),
        }
    }

    /// A thread of the pending review that matches `input` and isn't one posted before: the
    /// first attempt landed and only its answer was lost.
    fn landed_thread(&self, pending: &PendingReview, input: &AddReviewThread) -> Option<String> {
        let (subject, line) = match input.anchor.normalized() {
            ThreadAnchor::Line { line, .. } => (ThreadSubject::Line, Some(line)),
            ThreadAnchor::File => (ThreadSubject::File, None),
        };
        pending
            .new_threads()
            .find(|thread| {
                !self.threads_posted.contains(&thread.id)
                    && thread.path == input.path
                    && thread.subject == subject
                    && (line.is_none() || thread.line == line || thread.original_line == line)
                    && thread
                        .comments
                        .first()
                        .is_some_and(|c| c.body.trim() == input.body.trim())
            })
            .map(|thread| thread.id.clone())
    }

    /// W4. A retryable failure is checked first: if the review is no longer pending it went
    /// through (R8 confirms it); if it still is, W4 is retried once.
    fn submit(&mut self, input: &SubmitReview) -> Result<Submitted, Staged> {
        let error = match self.github.submit_review(input) {
            Ok(submitted) => {
                return Ok(Submitted {
                    review_id: submitted.review_id,
                    url: submitted.url,
                });
            }
            Err(error) if error.is_retryable() => error,
            Err(error) => return Err(Staged::submit_failed(error)),
        };
        match self.github.pending_review(self.pr) {
            Ok(Some(pending)) if pending.id == input.review_id => self
                .github
                .submit_review(input)
                .map(|submitted| Submitted {
                    review_id: submitted.review_id,
                    url: submitted.url,
                })
                .map_err(Staged::submit_failed),
            Ok(_) => {
                // Not pending any more: submitted with its answer lost, or deleted on GitHub.
                let submitted = self.github.reviews(self.pr).ok().and_then(|reviews| {
                    reviews.into_iter().find(|review| {
                        review.id == input.review_id && review.state != GitHubReviewState::Pending
                    })
                });
                match submitted {
                    Some(review) => Ok(Submitted {
                        review_id: review.id,
                        url: Some(review.url),
                    }),
                    None => Err(Staged::Unconfirmed(format!(
                        "GitHub stopped answering while submitting your review on #{} ({error}), and Reviewer couldn't confirm whether it went through. Check the PR on GitHub before publishing again: your comments are in that review, submitted or still pending.",
                        self.pr.number
                    ))),
                }
            }
            // Can't tell: deleting the pending review either works (it wasn't submitted) or
            // fails (it was, or GitHub is still unreachable).
            Err(_) => Err(Staged::submit_failed(error)),
        }
    }

    /// The error for a failed step. Nothing is rolled back (story 238): what got into the pending
    /// review stays there. Only a review this send started and left empty is deleted (W5).
    fn failed(&mut self, failure: StepFailure, finish: Finish<'_>, plan: &Plan) -> PublishError {
        let number = self.pr.number;
        let what = format!(
            "Couldn't {} on #{number}: {} failed ({}).",
            finish.doing(),
            failure.step,
            failure.error
        );
        if failure.submitting {
            return PublishError::Failed {
                message: format!(
                    "{what} Everything is in your pending review on GitHub, which only you see: publish again to submit it, or submit it on github.com."
                ),
                landed: true,
            };
        }
        let landed = self.landed_drafts.len() + self.landed_replies.len();
        if landed > 0 {
            let total = plan.threads.len() + plan.outbox.replies.len();
            let comments = if total == 1 { "comment" } else { "comments" };
            return PublishError::Failed {
                message: format!(
                    "{what} {landed} of {total} {comments} are in your pending review on GitHub now, seen only by you; the rest are still here: {} to add them.",
                    finish.again()
                ),
                landed: true,
            };
        }
        // Nothing got in. A review this send started is left empty: it goes. When W1 failed, an
        // attempt may still have landed with its answer lost. Either way R10 must show it
        // holding nothing: a pending review someone else (a tool working as you) filled
        // meanwhile is never deleted.
        let mut note = String::new();
        if self.started || self.review_id.is_none() {
            const LEFT: &str = " An empty pending review may be left on GitHub; only you see it, and your next try adds to it.";
            match self.github.pending_review(self.pr) {
                Ok(Some(pending))
                    if self
                        .review_id
                        .as_ref()
                        .is_none_or(|review_id| *review_id == pending.id)
                        && !holds_comments(&pending) =>
                {
                    (self.progress)(PublishProgress::RollingBack);
                    if delete_pending(self.github, self.pr, &pending.id).is_err() {
                        note = LEFT.to_owned();
                    }
                }
                Ok(_) => {}
                Err(_) if self.started => note = LEFT.to_owned(),
                Err(_) => {}
            }
        }
        PublishError::Failed {
            message: format!(
                "{what} Nothing was added to GitHub, and your drafts are kept: {} when you're ready.{note}",
                finish.again()
            ),
            landed: false,
        }
    }
}

/// How the staged writes ended, short of success.
enum Staged {
    /// A step failed. (Boxed: a GitHub error can carry a JSON value, which makes it large.)
    Failed(Box<StepFailure>),
    /// W4's outcome is unknown and GitHub says the review isn't pending: don't touch it.
    Unconfirmed(String),
}

impl Staged {
    fn failed(step: &str, error: GitHubError) -> Self {
        Staged::Failed(Box::new(StepFailure {
            step: step.to_owned(),
            error,
            submitting: false,
        }))
    }

    fn submit_failed(error: GitHubError) -> Self {
        Staged::Failed(Box::new(StepFailure {
            step: "submitting the review".to_owned(),
            error,
            submitting: true,
        }))
    }
}

/// Whether a pending review holds any comment of its own.
fn holds_comments(pending: &PendingReview) -> bool {
    pending
        .threads
        .iter()
        .flat_map(|thread| &thread.comments)
        .any(|comment| comment.review_id.as_deref() == Some(pending.id.as_str()))
}

/// W5 for a pending review, retried once. When GitHub's answer is an error, R10 tells whether
/// the review is gone anyway (an answer lost after the delete went through).
pub(crate) fn delete_pending(
    github: &(dyn GitHub + Send + Sync),
    pr: &PrRef,
    review_id: &str,
) -> reviewer_github::Result<()> {
    let input = DeleteReview {
        review_id: review_id.to_owned(),
    };
    let error = match retry_once(|| github.delete_review(&input)) {
        Ok(()) => return Ok(()),
        Err(error) => error,
    };
    match github.pending_review(pr) {
        Ok(pending)
            if pending
                .as_ref()
                .is_none_or(|pending| pending.id != review_id) =>
        {
            Ok(())
        }
        _ => Err(error),
    }
}

/// A write, retried once when GitHub's failure is retryable (only for writes that are safe to
/// repeat, like W5).
fn retry_once<T>(write: impl Fn() -> reviewer_github::Result<T>) -> reviewer_github::Result<T> {
    match write() {
        Err(error) if error.is_retryable() => write(),
        other => other,
    }
}

/// A read before any write failed: offline, or a reason for the user.
fn refused(action: &str, error: &GitHubError) -> PublishError {
    if error.is_offline() {
        PublishError::Offline
    } else {
        PublishError::Core(crate::github::github_failure(action, error))
    }
}

fn short(oid: &str) -> &str {
    oid.get(..7).unwrap_or(oid)
}

fn moved_message(number: u64, moved_to: &MovedTo) -> String {
    let fetched = if moved_to.revision.is_some() {
        ""
    } else {
        " Sync to fetch it first."
    };
    if moved_to.head_moved {
        format!(
            "#{number} moved to `{}` since you drafted. Move to it first.{fetched}",
            moved_to.name
        )
    } else {
        // The base branch's tip moved in a way that changes the diff, or the PR was retargeted.
        format!(
            "The base of #{number} (`{}`) moved since you drafted: it's revision `{}` now. Move to it first.{fetched}",
            moved_to.base_ref_name, moved_to.name
        )
    }
}

fn needs_triage_message(count: usize, pinned: &str) -> String {
    let (drafts, they, their, them) = if count == 1 {
        ("1 draft needs".to_owned(), "it", "its", "it")
    } else {
        (format!("{count} drafts need"), "they", "their", "them")
    };
    format!(
        "{drafts} triage: {they} couldn't be carried over to revision `{pinned}` on {their} own. Confirm, move, dismiss or turn {them} into a PR comment first, then publish."
    )
}
