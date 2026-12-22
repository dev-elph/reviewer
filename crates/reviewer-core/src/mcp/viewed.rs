//! Viewed changes over MCP (stories 263–266): an agent lists a PR's change blocks with what is
//! viewed, and marks blocks viewed when the user asks it to (a mechanical change repeated across
//! files), with a reason. Its marks are recorded as an agent's ([`AppliedBy::Agent`]); it unmarks
//! only those, never the user's own.
//!
//! Blocks are named by their identity (`path@hash#occurrence`, [`BlockId`]'s display): the hash
//! is of the block's removed and added lines, so an id names the same lines in any revision, and
//! one the pinned revision doesn't have is simply not found. Pages run in diff order; a cursor
//! carries the pinned head, so paging across a move to another revision starts again.
//!
//! Tests are what Guided calls tests ([`reviewer_structure::TestMatcher`]: the built-in globs and
//! the repository's own), so "mark the tests viewed" chooses the same files Tests last puts at the
//! end. `set_viewed` can choose blocks that way (tests, a path) instead of by id.

use std::collections::{HashMap, HashSet};

use reviewer_git as git;
use reviewer_git::{BlockId, BlockKind};
use serde_json::{Value, json};

use reviewer_structure::TestMatcher;

use super::tools::{Args, Outcome, core_error};
use crate::Core;
use crate::registry::RepositoryId;
use crate::review_state::{AppliedBy, AppliedSource, ReviewProgress};

/// Blocks with more lines than this come without their text.
const TEXT_LINES: usize = 40;
/// Most blocks in a page, unless the agent asks for another limit.
const PAGE_BLOCKS: usize = 200;
const MAX_PAGE_BLOCKS: u64 = 500;
/// A page ends before its JSON gets longer than this (in bytes), so it fits an agent's tool
/// result.
const PAGE_BYTES: usize = 40_000;
/// The longest reason: it is a label, not an explanation.
const REASON_CHARS: usize = 120;
/// The shortest hash prefix an id may carry.
const HASH_PREFIX: usize = 8;
/// The most ids `set_viewed` lists back (the user's own blocks it left alone).
const LISTED_IDS: usize = 50;

/// Which files the arguments choose: under a path, tests or not.
struct Files<'a> {
    path: Option<&'a str>,
    tests: Option<bool>,
    matcher: Option<TestMatcher>,
}

impl Files<'_> {
    fn is_test(&self, path: &str) -> bool {
        self.matcher
            .as_ref()
            .is_some_and(|matcher| matcher.is_test(path))
    }

    fn choose(&self, file: &git::FileDiff) -> bool {
        let path = file.path();
        self.path.is_none_or(|prefix| path.starts_with(prefix))
            && self.tests.is_none_or(|tests| tests == self.is_test(path))
    }
}

impl Core {
    pub(super) fn tool_list_change_blocks(&self, args: &Args) -> Outcome {
        let (repository, followed) = self.named_pr(args)?;
        let number = followed.number;
        let head = followed.pinned_revision.head_oid.clone();
        let files = self.files(repository.id, args)?;
        let only = args.optional_bool("viewed")?;
        let limit = args
            .optional_count("limit", MAX_PAGE_BLOCKS)?
            .map_or(PAGE_BLOCKS, |limit| limit as usize);
        let start = match args.optional_string("cursor")? {
            Some(cursor) => parse_cursor(cursor, &head)?,
            None => 0,
        };

        let revision = self
            .pinned_revision(repository.id, number)
            .map_err(core_error)?;
        let diff = self
            .revision_diff(repository.id, &revision)
            .map_err(core_error)?;
        let state = self
            .review_state_at(repository.id, number, &revision)
            .map_err(core_error)?;
        let viewed: HashMap<&BlockId, &AppliedSource> = state
            .applied
            .iter()
            .map(|block| (&block.id, &block.source))
            .collect();
        let reopened: HashSet<&BlockId> = state.reopened.iter().map(|block| &block.id).collect();

        let mut blocks = Vec::new();
        let mut bytes = 0;
        let mut next = None;
        let all = diff
            .files
            .iter()
            .flat_map(|file| file.blocks.iter().map(move |block| (file, block)));
        for (index, (file, block)) in all.enumerate().skip(start) {
            if !files.choose(file) {
                continue;
            }
            let source = viewed.get(&block.id).copied();
            if only.is_some_and(|only| only != source.is_some()) {
                continue;
            }
            let mut value = block_value(file, block, number, source, reopened.contains(&block.id));
            if files.is_test(file.path()) {
                value["test"] = json!(true);
            }
            let size = value.to_string().len();
            if !blocks.is_empty() && (blocks.len() >= limit || bytes + size > PAGE_BYTES) {
                next = Some(cursor(&head, index));
                break;
            }
            bytes += size;
            blocks.push(value);
        }
        let mut answer = json!({
            "pinned_head": head,
            "progress": progress(&state.progress),
            "blocks": blocks,
        });
        if let Some(next) = next {
            answer["next_cursor"] = json!(next);
        }
        Ok(answer)
    }

    pub(super) fn tool_set_viewed(&self, args: &Args) -> Outcome {
        let (repository, followed) = self.named_pr(args)?;
        let number = followed.number;
        let ids = match args.optional_strings("blocks")? {
            Some(_) if args.optional_string("path")?.is_some() || args.field("tests").is_some() => {
                return Err(
                    "Give blocks (ids), or tests and path to choose them, not both.".to_owned(),
                );
            }
            Some(ids) => Some(ids),
            None if args.optional_string("path")?.is_none() && args.field("tests").is_none() => {
                return Err(
                    "Give blocks (ids from list_change_blocks), or tests: true and/or a \
                            path to choose every block of those files."
                        .to_owned(),
                );
            }
            None => None,
        };
        let files = self.files(repository.id, args)?;
        let viewed = args.bool("viewed")?;
        let reason = args.optional_string("reason")?.map(str::trim);
        if viewed {
            match reason {
                None => {
                    return Err(
                        "Give a reason to mark blocks viewed: a few words the user will \
                                recognise (\"GenesisError → DomainError\"). Reviewer shows it \
                                with them."
                            .to_owned(),
                    );
                }
                Some(reason) if reason.chars().count() > REASON_CHARS => {
                    return Err(format!(
                        "The reason is a label shown with the blocks: keep it under \
                         {REASON_CHARS} characters."
                    ));
                }
                Some(_) => {}
            }
        }

        let revision = self
            .pinned_revision(repository.id, number)
            .map_err(core_error)?;
        let diff = self
            .revision_diff(repository.id, &revision)
            .map_err(core_error)?;
        let state = self
            .review_state_at(repository.id, number, &revision)
            .map_err(core_error)?;
        let sources: HashMap<&BlockId, &AppliedSource> = state
            .applied
            .iter()
            .map(|block| (&block.id, &block.source))
            .collect();

        let mut found: Vec<BlockId> = Vec::new();
        let mut not_found: Vec<&str> = Vec::new();
        match &ids {
            Some(ids) => {
                for id in ids {
                    match resolve(&diff, id) {
                        Some(block) if !found.contains(block) => found.push(block.clone()),
                        Some(_) => {}
                        None => not_found.push(id),
                    }
                }
            }
            None => {
                found = diff
                    .files
                    .iter()
                    .filter(|file| files.choose(file))
                    .flat_map(|file| file.blocks.iter().map(|block| block.id.clone()))
                    .collect();
            }
        }
        let chosen = found.len();

        let mut answer = if viewed {
            let (already, marked): (Vec<BlockId>, Vec<BlockId>) =
                found.into_iter().partition(|id| sources.contains_key(id));
            let after = if marked.is_empty() {
                state.progress
            } else {
                self.apply_blocks_as(repository.id, number, &marked, AppliedBy::Agent, reason)
                    .map_err(core_error)?
                    .progress
            };
            json!({
                "chosen": chosen,
                "marked": marked.len(),
                "already_viewed": already.len(),
                "progress": progress(&after),
            })
        } else {
            let mut unmarked = Vec::new();
            let mut not_viewed = 0;
            let mut users = Vec::new();
            for id in found {
                match sources.get(&id).map(|source| source.by) {
                    None => not_viewed += 1,
                    Some(AppliedBy::You) => users.push(id.to_string()),
                    Some(AppliedBy::Agent) => unmarked.push(id),
                }
            }
            let after = if unmarked.is_empty() {
                state.progress
            } else {
                self.unapply_blocks(repository.id, number, &unmarked)
                    .map_err(core_error)?
                    .progress
            };
            let mut answer = json!({
                "chosen": chosen,
                "unmarked": unmarked.len(),
                "not_viewed": not_viewed,
                "progress": progress(&after),
            });
            if !users.is_empty() {
                answer["left_viewed_by_user"] = json!(users.len());
                users.truncate(LISTED_IDS);
                answer["viewed_by_user"] = json!(users);
                answer["note"] = json!(
                    "The user marked the blocks in viewed_by_user viewed themselves (left_viewed_by_user in all): only they unmark them."
                );
            }
            answer
        };
        if !not_found.is_empty() {
            answer["not_found"] = json!(not_found);
            if answer.get("note").is_none() {
                answer["note"] = json!(
                    "The pinned revision has no blocks with the ids in not_found: list_change_blocks gives the current ones."
                );
            }
        }
        Ok(answer)
    }

    /// The files `path` and `tests` choose. Tests are recognised as Guided does.
    fn files<'a>(&self, repository_id: RepositoryId, args: &'a Args) -> Result<Files<'a>, String> {
        let path = args.optional_string("path")?;
        let tests = args.optional_bool("tests")?;
        let globs = self.test_globs(repository_id).map_err(core_error)?;
        // A glob the settings refused never gets saved; without a matcher nothing is a test.
        let matcher = TestMatcher::new(&globs).ok();
        Ok(Files {
            path,
            tests,
            matcher,
        })
    }
}

/// One block as an agent reads it.
fn block_value(
    file: &git::FileDiff,
    block: &git::ChangeBlock,
    number: u64,
    source: Option<&AppliedSource>,
    reopened: bool,
) -> Value {
    let mut value = json!({
        "id": block.id.to_string(),
        "path": file.path(),
    });
    let put = |value: &mut Value, key: &str, field: Value| {
        if let Some(object) = value.as_object_mut() {
            object.insert(key.to_owned(), field);
        }
    };
    if let (Some(old), true) = (&file.old_path, file.new_path.is_some())
        && old != file.path()
    {
        put(&mut value, "old_path", json!(old));
    }
    let lines = block
        .normalized
        .lines()
        .filter(|line| !line.starts_with('\\'));
    let (removed, added) = lines.fold((0, 0), |(removed, added), line| {
        match line.as_bytes().first() {
            Some(b'-') => (removed + 1, added),
            Some(b'+') => (removed, added + 1),
            _ => (removed, added),
        }
    });
    match block.kind {
        BlockKind::Text => {
            if let Some(hunk) = block.hunk.filter(|_| !file.noise) {
                put(&mut value, "hunk", json!(hunk + 1));
            }
            put(&mut value, "old_start", json!(block.old_start));
            put(&mut value, "old_lines", json!(block.old_lines));
            put(&mut value, "new_start", json!(block.new_start));
            put(&mut value, "new_lines", json!(block.new_lines));
            if removed + added > TEXT_LINES {
                put(&mut value, "truncated", json!(true));
                put(&mut value, "removed", json!(removed));
                put(&mut value, "added", json!(added));
            } else {
                put(&mut value, "text", json!(block.normalized));
            }
        }
        kind => {
            put(&mut value, "whole_file", json!(whole_file(kind)));
            put(&mut value, "truncated", json!(true));
        }
    }
    put(&mut value, "viewed", json!(source.is_some()));
    if let Some(source) = source {
        put(
            &mut value,
            "viewed_by",
            json!(match source.by {
                AppliedBy::You => "user",
                AppliedBy::Agent => "agent",
            }),
        );
        if let Some(reason) = &source.reason {
            put(&mut value, "reason", json!(reason));
        }
        if source.number != number {
            put(&mut value, "viewed_in_pr", json!(source.number));
        }
    }
    if reopened {
        // Viewed before the user moved to this revision, and changed since.
        put(&mut value, "reopened", json!(true));
    }
    value
}

fn whole_file(kind: BlockKind) -> &'static str {
    match kind {
        BlockKind::Text => "text",
        BlockKind::Binary => "binary",
        BlockKind::PureRename => "renamed",
        BlockKind::Metadata => "mode or empty file",
        BlockKind::Noise => "generated",
    }
}

fn progress(progress: &ReviewProgress) -> Value {
    json!({
        "viewed_hunks": progress.applied_hunks,
        "total_hunks": progress.total_hunks,
        "viewed_blocks": progress.applied_blocks,
        "total_blocks": progress.total_blocks,
        "viewed_files": progress.applied_files,
        "total_files": progress.total_files,
        "hunks_with_agent_marks": progress.agent_hunks,
        "blocks_marked_by_agents": progress.agent_blocks,
    })
}

/// `head12:index`: where the next page starts, on which pinned revision.
fn cursor(head: &str, index: usize) -> String {
    format!("{}:{index}", &head[..12.min(head.len())])
}

fn parse_cursor(cursor: &str, head: &str) -> Result<usize, String> {
    let (at, index) = cursor
        .split_once(':')
        .ok_or_else(|| format!("{cursor} isn't a cursor from list_change_blocks."))?;
    let index = index
        .parse()
        .map_err(|_| format!("{cursor} isn't a cursor from list_change_blocks."))?;
    if at.is_empty() || !head.starts_with(at) {
        return Err(
            "The user moved to another revision since that page: list again without a \
                    cursor."
                .to_owned(),
        );
    }
    Ok(index)
}

/// The block of `diff` an id names (`path@hash#occurrence`, the hash shortened to at least
/// `HASH_PREFIX` characters).
fn resolve<'a>(diff: &'a git::Diff, id: &str) -> Option<&'a BlockId> {
    let (rest, occurrence) = id.rsplit_once('#')?;
    let occurrence: u32 = occurrence.parse().ok()?;
    let (path, hash) = rest.rsplit_once('@')?;
    if hash.len() < HASH_PREFIX || !hash.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let hash = hash.to_ascii_lowercase();
    let mut matching = diff.file(path)?.blocks.iter().filter(|block| {
        block.id.occurrence == occurrence && block.id.hash.starts_with(hash.as_str())
    });
    let block = matching.next()?;
    // Two blocks sharing the prefix: the id doesn't say which.
    matching.next().is_none().then_some(&block.id)
}
