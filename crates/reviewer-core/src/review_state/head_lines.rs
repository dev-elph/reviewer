//! The lines of a revision's files at its head, for its reopened blocks: what a block had added
//! when it was viewed may be in the base now, so in the file beside the block instead of in it
//! (see `reviewer_git::Around`). Read when a block needs them, once per file.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use reviewer_git as git;

/// Reads the files of one diff. The default knows no file.
#[derive(Default)]
pub(crate) struct HeadLines {
    repo: Option<git::Repo>,
    files: RefCell<HashMap<String, Rc<[String]>>>,
}

impl HeadLines {
    pub fn of(repo: git::Repo) -> Self {
        HeadLines {
            repo: Some(repo),
            files: RefCell::default(),
        }
    }

    /// The lines of `file` at the head. None when the file isn't there, isn't text, or can't be
    /// read: its blocks are then compared on their own, so they show more as changed, never less.
    pub fn get(&self, file: &git::FileDiff) -> Rc<[String]> {
        let known = self.files.borrow().get(file.path()).cloned();
        known.unwrap_or_else(|| {
            let lines: Rc<[String]> = match (&self.repo, &file.new_oid) {
                (Some(repo), Some(oid)) if !file.binary && !file.noise => repo
                    .read_blob(oid)
                    .map(|bytes| git::split_lines(&bytes))
                    .unwrap_or_default()
                    .into(),
                _ => Rc::default(),
            };
            let mut files = self.files.borrow_mut();
            files.insert(file.path().to_owned(), Rc::clone(&lines));
            lines
        })
    }

    /// Whether `block` of `file` reads as it did when `previous` was viewed.
    pub fn nothing_to_reread(
        &self,
        file: &git::FileDiff,
        block: &git::ChangeBlock,
        previous: &str,
    ) -> bool {
        // The same text: no need for the file.
        previous == block.normalized || {
            let lines = self.get(file);
            let around = git::Around::of(block, &lines);
            git::nothing_to_reread(previous, &block.normalized, around)
        }
    }
}
