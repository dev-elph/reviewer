//! Private notes (stories 256–262), driven through the core service API against real fixture
//! repositories and the fake GitHub: writing, replying, editing and deleting; who may change what;
//! turning notes into drafts and back; following the code when the review moves; never being
//! published; and going with the PR when it's unfollowed.

mod support;

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use reviewer_core::{
    Core, CoreError, Draft, DraftTarget, NewDraft, NewNote, Note, NoteAuthor, PublishRequest,
    RepositoryId, ReviewEvent,
};
use reviewer_github::{DiffSide, PrRef};
use reviewer_testkit::{Change, delete, numbered_lines, write};
use support::review::sync_new_revision;
use support::scenario::Scenario;

use DiffSide::{Left, Right};
use NoteAuthor::{Agent, You};

const APP: &str = "src/app.py";
const EXTRA: &str = "src/extra.py";

const FETCH: [&str; 3] = [
    "def fetch(conn):",
    "    retry(conn)",
    "    return conn.read()",
];

/// `line N` for 1..=40 with some lines replaced by several (or none).
fn app(replace: &[(u32, &[&str])]) -> String {
    (1..=40)
        .flat_map(
            |n| match replace.iter().find(|(at, _)| *at == n).map(|(_, l)| *l) {
                Some(lines) => lines.iter().map(|line| format!("{line}\n")).collect(),
                None => vec![format!("line {n}\n")],
            },
        )
        .collect()
}

/// A followed PR: `src/app.py`'s line 20 becomes [`FETCH`] (new 20–22), its old lines 30–31 go,
/// and `src/extra.py` is added.
struct Review {
    s: Scenario,
    core: Core,
    id: RepositoryId,
    pr: u64,
    pr_ref: PrRef,
}

impl Review {
    fn new() -> Self {
        let s = Scenario::new();
        s.fx.commit("main", "base", vec![write(APP, app(&[]))]);
        s.fx.create_branch("feature", "main");
        s.fx.commit(
            "feature",
            "fetch with retries",
            vec![
                write(APP, app(&[(20, &FETCH), (30, &[]), (31, &[])])),
                write(EXTRA, "def extra():\n    pass\n"),
            ],
        );
        let pr = s.fx.open_pr("feature", "main");
        let pr_ref = s.publish_with(pr, |new| new.title("Fetch with retries"));
        let (core, id) = s.core_with_repository();
        core.follow_pull_request(id, pr).expect("follow the PR");
        s.github.clear_log();
        Self {
            s,
            core,
            id,
            pr,
            pr_ref,
        }
    }

    fn try_note(&self, path: &str, target: DraftTarget, body: &str) -> Result<Note, CoreError> {
        let note = NewNote {
            path: path.into(),
            target,
            body: body.into(),
        };
        self.core.create_note(self.id, self.pr, &note, You)
    }

    fn note(&self, path: &str, target: DraftTarget, body: &str) -> Note {
        self.try_note(path, target, body).expect("write the note")
    }

    fn draft(&self, target: DraftTarget, body: &str) -> Draft {
        let draft = NewDraft {
            path: APP.into(),
            target,
            body: body.into(),
        };
        self.core
            .create_draft(self.id, self.pr, &draft)
            .expect("create the draft")
    }

    fn notes(&self) -> Vec<Note> {
        self.core.pull_request_notes(self.id, self.pr).unwrap()
    }

    fn drafts(&self) -> Vec<Draft> {
        self.core.pull_request_drafts(self.id, self.pr).unwrap()
    }

    /// The author force-pushes `changes` and the review moves there.
    fn rewrite(&self, changes: Vec<Change>) {
        let head = self.s.fx.amend_pr(self.pr, changes);
        self.s.github.push(&self.pr_ref, &head);
        let revision = sync_new_revision(&self.core, self.pr);
        self.core
            .move_to_revision(self.id, self.pr, revision)
            .expect("move");
    }

    fn pinned_head(&self) -> String {
        self.core
            .followed_pull_request(self.id, self.pr)
            .unwrap()
            .pinned_revision
            .head_oid
    }
}

fn lines(side: DiffSide, start: u32, end: u32) -> DraftTarget {
    DraftTarget::Lines { side, start, end }
}

fn place(note: &Note) -> (Option<DiffSide>, Option<u32>, Option<u32>) {
    (note.side, note.start_line, note.end_line)
}

fn at(side: DiffSide, start: u32, end: u32) -> (Option<DiffSide>, Option<u32>, Option<u32>) {
    (Some(side), Some(start), Some(end))
}

fn texts(note: &Note) -> Vec<(NoteAuthor, &str)> {
    note.entries
        .iter()
        .map(|entry| (entry.author, entry.body.as_str()))
        .collect()
}

fn invalid<T: std::fmt::Debug>(result: Result<T, CoreError>) -> String {
    match result {
        Err(CoreError::InvalidNote { message }) => message,
        other => panic!("expected the note to be refused, got {other:?}"),
    }
}

#[test]
fn a_note_sits_on_the_code_and_collects_replies_from_you_and_agents() {
    let r = Review::new();
    let on_lines = r.note(
        APP,
        lines(Right, 20, 22),
        "Compare with the old client.\n\n",
    );
    assert_eq!(on_lines.path, APP);
    assert_eq!(place(&on_lines), at(Right, 20, 22));
    assert_eq!(on_lines.quote, FETCH);
    assert_eq!(on_lines.head_oid, r.pinned_head());
    assert!(on_lines.placed && !on_lines.approximate);
    assert_eq!(texts(&on_lines), [(You, "Compare with the old client.")]);

    let replied = r
        .core
        .reply_to_note(on_lines.id, "It retried three times.", Agent)
        .unwrap();
    assert_eq!(
        texts(&replied),
        [
            (You, "Compare with the old client."),
            (Agent, "It retried three times.")
        ]
    );

    // In file order, notes on whole files first, then by line.
    r.note(EXTRA, DraftTarget::File, "Used by the next PR.");
    r.note(APP, lines(Left, 30, 31), "Moved elsewhere?");
    r.note(APP, DraftTarget::File, "Read this one last.");
    let order: Vec<_> = r
        .notes()
        .iter()
        .map(|note| (note.path.clone(), note.side, note.end_line))
        .collect();
    assert_eq!(
        order,
        [
            (APP.to_owned(), None, None),
            (APP.to_owned(), Some(Right), Some(22)),
            (APP.to_owned(), Some(Left), Some(31)),
            (EXTRA.to_owned(), None, None),
        ]
    );
    let followed = r.core.followed_pull_request(r.id, r.pr).unwrap();
    assert_eq!((followed.notes, followed.drafts), (4, 0));

    let all = r.core.list_notes().unwrap();
    assert_eq!(all.len(), 1);
    assert_eq!(all[0].title, "Fetch with retries");
    assert_eq!(all[0].notes, r.notes());
}

#[test]
fn an_entry_is_edited_by_its_author_and_the_note_goes_with_its_last_one() {
    let r = Review::new();
    let note = r.note(APP, lines(Right, 21, 21), "Why retry?");
    let note = r
        .core
        .reply_to_note(note.id, "The server drops idle connections.", Agent)
        .unwrap();
    let (mine, agents) = (note.entries[0].id, note.entries[1].id);

    let edited = r
        .core
        .update_note_entry(mine, "Why retry here?", You)
        .unwrap();
    assert_eq!(edited.entries[0].body, "Why retry here?");
    assert!(
        invalid(r.core.update_note_entry(agents, "Because.", You))
            .starts_with("An agent wrote that")
    );
    assert!(invalid(r.core.update_note_entry(mine, "Because.", Agent)).starts_with("You wrote"));

    // Deleting is allowed for both; the note stays while anything is in it.
    let left = r
        .core
        .delete_note_entry(mine)
        .unwrap()
        .expect("still there");
    assert_eq!(
        texts(&left),
        [(Agent, "The server drops idle connections.")]
    );
    assert_eq!(r.core.delete_note_entry(agents).unwrap(), None);
    assert!(r.notes().is_empty());
    assert!(matches!(
        r.core.reply_to_note(note.id, "Hello?", You),
        Err(CoreError::NoteNotFound)
    ));
    // Again: nothing to do.
    assert_eq!(r.core.delete_note_entry(agents).unwrap(), None);
}

#[test]
fn notes_that_cant_be_placed_or_said_are_refused() {
    let r = Review::new();
    assert!(invalid(r.try_note(APP, DraftTarget::File, " \n")).contains("can't be empty"));
    assert!(
        invalid(r.try_note(APP, lines(Right, 400, 400), "Where?")).starts_with("Couldn't place it")
    );
    invalid(r.try_note("src/none.py", lines(Right, 1, 1), "Where?"));
    assert!(matches!(
        r.core.pull_request_notes(r.id, 99),
        Err(CoreError::NotFollowed { .. })
    ));
    assert!(r.notes().is_empty());
}

#[test]
fn a_note_becomes_a_draft_and_a_draft_a_note_where_they_stand() {
    let r = Review::new();
    let note = r.note(APP, lines(Right, 21, 21), "Ask about the backoff.");
    let note = r
        .core
        .reply_to_note(note.id, "Retry with a backoff?", Agent)
        .unwrap();

    // One entry leaves its note as a draft; the rest of the note stays.
    let draft = r.core.note_entry_to_draft(note.entries[1].id).unwrap();
    assert_eq!(draft.body, "Retry with a backoff?");
    assert_eq!(
        (draft.side, draft.start_line, draft.end_line),
        at(Right, 21, 21)
    );
    assert!(!draft.needs_triage);
    assert_eq!(texts(&r.notes()[0]), [(You, "Ask about the backoff.")]);
    assert!(matches!(
        r.core.note_entry_to_draft(note.entries[1].id),
        Err(CoreError::NoteNotFound)
    ));

    // The last entry takes its note with it.
    r.core.note_entry_to_draft(note.entries[0].id).unwrap();
    assert!(r.notes().is_empty());
    assert_eq!(r.drafts().len(), 2);

    let kept = r.core.draft_to_note(draft.id).unwrap();
    assert_eq!(texts(&kept), [(You, "Retry with a backoff?")]);
    assert_eq!(place(&kept), at(Right, 21, 21));
    assert_eq!(r.drafts().len(), 1);
    assert!(matches!(
        r.core.draft_to_note(draft.id),
        Err(CoreError::DraftNotFound { .. })
    ));

    // A suggestion on old lines is fine to note down, but GitHub wouldn't take it.
    let old = r.note(APP, lines(Left, 30, 31), "```suggestion\nkeep them\n```");
    assert!(matches!(
        r.core.note_entry_to_draft(old.entries[0].id),
        Err(CoreError::InvalidDraft { .. })
    ));
    assert_eq!(r.core.note(old.id).unwrap(), old);
}

#[test]
fn notes_follow_the_code_and_stay_behind_only_when_its_gone() {
    let r = Review::new();
    let same = r.note(APP, lines(Right, 20, 20), "Entry point.");
    let edited = r.note(APP, lines(Right, 21, 21), "How often?");
    let beside = r.note(APP, lines(Right, 22, 22), "Closes it?");
    let file = r.note(APP, DraftTarget::File, "Read last.");
    let gone = r.note(EXTRA, lines(Right, 1, 2), "Unused?");
    let first_head = r.pinned_head();

    // Two lines more above, the retry edited, the added file dropped.
    let next: [&str; 3] = [
        "def fetch(conn):",
        "    retry(conn, 3)",
        "    return conn.read()",
    ];
    r.rewrite(vec![
        write(
            APP,
            app(&[
                (2, &["line 2", "new a", "new b"]),
                (20, &next),
                (30, &[]),
                (31, &[]),
            ]),
        ),
        delete(EXTRA),
    ]);
    let note = |id| r.core.note(id).unwrap();

    let moved = note(same.id);
    assert!(moved.placed && !moved.approximate);
    assert_eq!(place(&moved), at(Right, 22, 22));
    assert_eq!(moved.head_oid, r.pinned_head());

    // Nothing to confirm: it's at the likeliest place, and says so.
    let moved = note(edited.id);
    assert!(moved.placed && moved.approximate, "{moved:#?}");
    assert_eq!(place(&moved), at(Right, 23, 23));
    assert_eq!(moved.quote, ["    retry(conn, 3)"]);
    // Only the line above this one changed.
    let moved = note(beside.id);
    assert!(moved.placed && !moved.approximate, "{moved:#?}");
    assert_eq!(place(&moved), at(Right, 24, 24));
    assert!(note(file.id).placed);

    let left = note(gone.id);
    assert!(!left.placed);
    assert_eq!(left.head_oid, first_head);
    assert_eq!(left.quote, ["def extra():", "    pass"]);
    // Notes never wait for triage.
    assert_eq!(r.core.draft_triage(r.id, r.pr).unwrap().drafts.len(), 0);

    // As a draft it has no place either, so that one does.
    let stray = r
        .core
        .reply_to_note(gone.id, "Say it's unused.", You)
        .unwrap();
    let draft = r.core.note_entry_to_draft(stray.entries[1].id).unwrap();
    assert!(draft.needs_triage);

    // The file comes back: the next move finds it.
    r.rewrite(vec![write(EXTRA, "def extra():\n    pass\n")]);
    let back = note(gone.id);
    assert!(back.placed);
    assert_eq!(place(&back), at(Right, 1, 2));
    assert!(r.s.github.writes().is_empty());
}

#[test]
fn publishing_never_sees_notes() {
    let r = Review::new();
    let note = r.note(APP, lines(Right, 21, 21), "Between us: this is odd.");
    r.core.reply_to_note(note.id, "Agreed.", Agent).unwrap();
    let request = PublishRequest {
        event: ReviewEvent::Comment,
        body: String::new(),
    };
    // Notes alone are nothing to publish.
    assert!(r.core.publish_review(r.id, r.pr, &request).is_err());
    assert!(r.s.github.writes().is_empty());

    r.draft(lines(Right, 22, 22), "Close the connection?");
    r.core
        .publish_review(r.id, r.pr, &request)
        .expect("publish the draft");
    let sent = format!("{:?}", r.s.github.writes());
    assert!(sent.contains("Close the connection?"));
    assert!(
        !sent.contains("Between us") && !sent.contains("Agreed"),
        "{sent}"
    );
    assert_eq!(r.notes().len(), 1, "notes outlive the published review");
}

#[test]
fn notes_go_with_the_pr_and_dont_hold_a_merged_one_back() {
    let r = Review::new();
    let note = r.note(APP, lines(Right, 21, 21), "Why retry?");
    r.core.unfollow_pull_request(r.id, r.pr).unwrap();
    assert!(matches!(r.core.note(note.id), Err(CoreError::NoteNotFound)));
    r.core.follow_pull_request(r.id, r.pr).unwrap();
    assert!(r.notes().is_empty());

    let note = r.note(APP, lines(Right, 21, 21), "Why retry?");
    r.s.fx.squash_merge_pr(r.pr);
    r.s.github.merge(&r.pr_ref);
    let day = |n: u64| UNIX_EPOCH + Duration::from_secs(1_767_225_600 + n * 86_400);
    let sync = |at: SystemTime| r.core.sync_followed_pull_requests_at(at).unwrap();
    assert!(sync(day(0)).unfollowed.is_empty());
    assert_eq!(r.core.note(note.id).unwrap(), note);
    assert_eq!(sync(day(2)).unfollowed.len(), 1);
    assert!(r.core.list_notes().unwrap().is_empty());
}

#[test]
fn files_a_note_links_are_kept_until_it_goes() {
    const PNG: &[u8] = b"\x89PNG\r\n\x1a\nimage";
    let r = Review::new();
    r.s.fx.create_branch("other", "main");
    let change = write("other.txt", numbered_lines("other", 1..=3));
    r.s.fx.commit("other", "other", vec![change]);
    let other = r.s.fx.open_pr("other", "main");
    r.s.publish(other);
    r.core.follow_pull_request(r.id, other).unwrap();

    // Copied from a comment box of the other PR, which is then unfollowed.
    let file = r.core.attach_file(r.id, other, "shot.png", PNG).unwrap();
    let body = format!("Looks like this: {}", file.markdown);
    r.note(APP, lines(Right, 21, 21), &body);
    let stored = || {
        let keys = std::slice::from_ref(&file.key);
        r.core.cached_attachments(keys).unwrap().len()
    };
    r.core.unfollow_pull_request(r.id, other).unwrap();
    assert_eq!(stored(), 1);

    r.core.unfollow_pull_request(r.id, r.pr).unwrap();
    assert_eq!(stored(), 0);
}
