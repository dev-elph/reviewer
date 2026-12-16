//! What changed in a reopened block since it was viewed (spec: user story 210), as a plain diff of
//! code: the block's region as the reviewer saw it, then as it is now.
//!
//! A block reopens when the author reworked a change the reviewer had viewed. Both versions are
//! kept as normalized texts (removed lines `-…`, then added lines `+…`). The region **as seen** is
//! the block's removed lines now (what it replaces in the current base) with the viewed change
//! applied: the block's removed lines that the viewed change removed too (matched line by line)
//! give way to the previously added lines, and the others stay. When none match (the base around
//! the change moved too), the region as seen is the previously added lines alone. The region
//! **now** is the block's added lines. The diff from one to the other is what changed since: lines
//! only in the version seen are removed, lines only in the current one added, the rest unchanged.
//! The base itself never shows: it is what ⌥ shows, the PR's own diff.
//!
//! **Lines the base took over** ([`Around`]): a line viewed as added that isn't in the block any
//! more may still be in the file, right above or below the block: the base has it now (the PR
//! below in the stack took it over, or the base was rewritten the same way), so the PR doesn't
//! change it any more. It reads as it did, as the code beside the block, so it isn't removed and
//! doesn't show. Only lines *added* when viewed can be (the others are what the block removes),
//! only beside the block (blank lines aside), and never a run without a letter or a digit: a lone
//! bracket beside the block is as likely another one's. The match is by text: of two identical
//! lines next to each other, one going reads as still there. When the block removes nothing the
//! viewed change removed and what that added is beside it, the block is another change than the
//! one viewed: the lines it removes are news, and show.
//!
//! **Nothing to re-read** ([`nothing_to_reread`], story 212): when the only lines that changed are
//! blank, the block reads as it did. That's typically a deletion between blank lines whose blank
//! line git attributes to the other side after a rebase: another text, the same code.

use serde::{Deserialize, Serialize};
use similar::{Algorithm, DiffTag, capture_diff_slices};

use crate::blocks::{BlockKind, ChangeBlock};

/// How a line of a reopened block relates the version seen to the version now.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SinceChange {
    /// In both: unchanged since it was viewed.
    Unchanged,
    /// Only in the version seen.
    Removed,
    /// Only in the version now.
    Added,
}

/// One line of what changed in a block since it was viewed: code, without a `-`/`+` prefix.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SinceLine {
    pub change: SinceChange,
    pub text: String,
    /// For a line of the version now (unchanged or added): its index among the block's added
    /// lines, so the caller can number it.
    pub index: Option<u32>,
}

/// The file's lines now above and below a block, in file order: where lines viewed as added may
/// still be (see the module docs). Empty when they aren't known.
#[derive(Clone, Copy, Debug, Default)]
pub struct Around<'a> {
    pub above: &'a [String],
    pub below: &'a [String],
}

impl<'a> Around<'a> {
    /// What is around `block` in `lines`, the whole file at the head (see
    /// [`split_lines`](crate::split_lines)). Nothing for a whole-file block.
    pub fn of(block: &ChangeBlock, lines: &'a [String]) -> Self {
        if block.kind != BlockKind::Text {
            return Self::default();
        }
        // Without added lines, `new_start` is the line that follows the block.
        let start = (block.new_start as usize)
            .saturating_sub(1)
            .min(lines.len());
        let end = (start + block.new_lines as usize).min(lines.len());
        Around {
            above: &lines[..start],
            below: &lines[end..],
        }
    }
}

/// The removed and added lines of a normalized block (git's `\ No newline` markers left out).
fn sides(normalized: &str) -> (Vec<&str>, Vec<&str>) {
    let mut removed = Vec::new();
    let mut added = Vec::new();
    // Not `lines()`: a CRLF file's `\r` stays part of the line, as in the diff.
    for line in normalized.split_terminator('\n') {
        if let Some(text) = line.strip_prefix('-') {
            removed.push(text);
        } else if let Some(text) = line.strip_prefix('+') {
            added.push(text);
        }
    }
    (removed, added)
}

/// A block's region as seen, line by line.
#[derive(Default)]
struct Seen<'a> {
    lines: Vec<&'a str>,
    /// Whether each line was one the viewed change added (else the block removes it now).
    added: Vec<bool>,
    /// The block removes lines, none of which the viewed change removed: they aren't in `lines`.
    unmatched: bool,
}

impl<'a> Seen<'a> {
    fn push(&mut self, lines: &[&'a str], added: bool) {
        self.lines.extend_from_slice(lines);
        self.added.resize(self.lines.len(), added);
    }
}

/// The block's region as seen: `now_removed` with the `before_removed` → `before_added` change
/// applied: the lines of `now_removed` matching `before_removed` (line by line, in order) give way
/// to `before_added`, placed where the first of them was; with no line matching, `before_added`
/// alone.
fn as_seen<'a>(
    now_removed: &[&'a str],
    before_removed: &[&'a str],
    before_added: &[&'a str],
) -> Seen<'a> {
    let mut seen = Seen::default();
    if before_removed.is_empty() {
        // An insertion: where it went among the lines the block removes now isn't known; before
        // them reads naturally.
        seen.push(before_added, true);
        seen.push(now_removed, false);
        return seen;
    }
    let mut matched = vec![false; now_removed.len()];
    for op in capture_diff_slices(Algorithm::Myers, before_removed, now_removed) {
        let (tag, _, news) = op.as_tag_tuple();
        if tag == DiffTag::Equal {
            matched[news].fill(true);
        }
    }
    let Some(first) = matched.iter().position(|&m| m) else {
        seen.push(before_added, true);
        seen.unmatched = !now_removed.is_empty();
        return seen;
    };
    for (index, line) in now_removed.iter().enumerate() {
        if index == first {
            seen.push(before_added, true);
        }
        if !matched[index] {
            seen.push(&[*line], false);
        }
    }
    seen
}

fn blank(line: &str) -> bool {
    line.trim().is_empty()
}

/// Which lines of `run` (gone from a block's edge since it was viewed) still stand beside that
/// edge. `beside` is the file from the edge on, and both read away from the block: downwards
/// below it, upwards above it. `added`: see [`Seen::added`].
fn still_beside<'a>(
    run: &[&str],
    added: &[bool],
    beside: impl Iterator<Item = &'a str>,
) -> Vec<bool> {
    let mut still = vec![false; run.len()];
    // As far as the run can reach, with as much again written in between since.
    let beside: Vec<&str> = beside
        .skip_while(|line| blank(line))
        .take(run.len() * 2)
        .collect();
    let says_something = |lines: &[&str]| {
        lines
            .iter()
            .any(|line| line.contains(char::is_alphanumeric))
    };
    // The part of the run that goes on right at the edge: what ties the two together.
    let touching = (0..run.len())
        .map(|start| {
            let len = (start..run.len())
                .zip(&beside)
                .take_while(|&(index, line)| added[index] && run[index] == *line)
                .count();
            (len, start)
        })
        .filter(|&(len, start)| says_something(&run[start..start + len]))
        .max();
    let Some((len, start)) = touching else {
        return still;
    };
    still[start..start + len].fill(true);
    // Then the rest of it, around lines that changed since.
    let rest = start + len;
    for op in capture_diff_slices(Algorithm::Myers, &run[rest..], &beside[len..]) {
        let (tag, olds, _) = op.as_tag_tuple();
        if tag == DiffTag::Equal && says_something(&run[rest..][olds.clone()]) {
            for index in olds {
                still[rest + index] = added[rest + index];
            }
        }
    }
    still
}

/// Which lines of `gone`, a run of the region as seen that isn't in the block any more, are still
/// in the file beside it. `top` and `bottom`: the edges of the block the run was at.
fn still_there(
    gone: &[&str],
    added: &[bool],
    around: Around,
    top: bool,
    bottom: bool,
) -> Vec<bool> {
    let mut still = vec![false; gone.len()];
    let mut rest = 0;
    if top {
        let upwards: Vec<&str> = gone.iter().rev().copied().collect();
        let added: Vec<bool> = added.iter().rev().copied().collect();
        let above = around.above.iter().rev().map(String::as_str);
        still = still_beside(&upwards, &added, above);
        still.reverse();
        // What is above the block comes before what is below it.
        rest = still.iter().rposition(|&s| s).map_or(0, |last| last + 1);
    }
    if bottom {
        let below = around.below.iter().map(String::as_str);
        let found = still_beside(&gone[rest..], &added[rest..], below);
        still[rest..].copy_from_slice(&found);
    }
    still
}

/// What changed in a block since it was viewed: `previous` is the normalized text viewed,
/// `current` the block's normalized text now, `around` the file's lines beside it now. See the
/// module docs.
pub fn since_viewed(previous: &str, current: &str, around: Around) -> Vec<SinceLine> {
    let (before_removed, before_added) = sides(previous);
    let (now_removed, now_added) = sides(current);
    let seen = as_seen(&now_removed, &before_removed, &before_added);
    let removed = |line: &&str| SinceLine {
        change: SinceChange::Removed,
        text: (*line).to_owned(),
        index: None,
    };
    let mut out = Vec::with_capacity(seen.lines.len() + now_added.len());
    let mut any_still = false;
    for op in capture_diff_slices(Algorithm::Myers, &seen.lines, &now_added) {
        let (tag, olds, news) = op.as_tag_tuple();
        if tag == DiffTag::Equal {
            out.extend(news.map(|index| SinceLine {
                change: SinceChange::Unchanged,
                text: now_added[index].to_owned(),
                index: Some(index as u32),
            }));
            continue;
        }
        // Blank lines between the run and the block's edge don't keep them apart.
        let top = now_added[..news.start].iter().all(|line| blank(line));
        let bottom = now_added[news.end..].iter().all(|line| blank(line));
        let gone = &seen.lines[olds.clone()];
        let still = still_there(gone, &seen.added[olds], around, top, bottom);
        any_still |= still.contains(&true);
        out.extend(
            gone.iter()
                .zip(still)
                .filter(|(_, still)| !still)
                .map(|(line, _)| removed(line)),
        );
        out.extend(news.map(|index| SinceLine {
            change: SinceChange::Added,
            text: now_added[index].to_owned(),
            index: Some(index as u32),
        }));
    }
    if seen.unmatched && any_still {
        // Another change than the one viewed, which is beside it.
        out.splice(0..0, now_removed.iter().map(removed));
    }
    out
}

/// Whether a reopened block reads as it did when it was viewed: the same text, or only blank lines
/// changed, or what went from it is still beside it (see the module docs). Such a block counts as
/// viewed.
pub fn nothing_to_reread(previous: &str, current: &str, around: Around) -> bool {
    previous == current
        || since_viewed(previous, current, around)
            .iter()
            .all(|line| line.change == SinceChange::Unchanged || blank(&line.text))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shown(lines: &[SinceLine]) -> Vec<(SinceChange, &str, Option<u32>)> {
        lines
            .iter()
            .map(|line| (line.change, line.text.as_str(), line.index))
            .collect()
    }

    use SinceChange::{Added, Removed, Unchanged};

    /// With nothing known around the block.
    fn since_viewed(previous: &str, current: &str) -> Vec<SinceLine> {
        super::since_viewed(previous, current, Around::default())
    }

    fn nothing_to_reread(previous: &str, current: &str) -> bool {
        super::nothing_to_reread(previous, current, Around::default())
    }

    fn lines(text: &str) -> Vec<String> {
        text.lines().map(str::to_owned).collect()
    }

    fn removed(lines: &[&str]) -> Vec<(SinceChange, String)> {
        lines
            .iter()
            .map(|line| (Removed, (*line).to_owned()))
            .collect()
    }

    /// Between the lines of `above` and `below`.
    fn between(
        previous: &str,
        current: &str,
        above: &str,
        below: &str,
    ) -> Vec<(SinceChange, String)> {
        let (above, below) = (lines(above), lines(below));
        let around = Around {
            above: &above,
            below: &below,
        };
        let since = super::since_viewed(previous, current, around);
        assert_eq!(
            super::nothing_to_reread(previous, current, around),
            since
                .iter()
                .all(|line| line.change == Unchanged || line.text.trim().is_empty())
        );
        since
            .into_iter()
            .map(|line| (line.change, line.text))
            .collect()
    }

    #[test]
    fn lines_the_base_took_over_beside_the_block_are_not_removed() {
        // The constant went and the function under it was rewritten; the base has the new
        // function now.
        let viewed = "-const CORNERS = [];\n-\n-const isRound = old;\n\
                      +const isRound = shape =>\n+  ROUND.has(shape);\n";
        let now = "-const CORNERS = [];\n-\n";
        let function = "const isRound = shape =>\n  ROUND.has(shape);\n\nconst next = 1;\n";
        assert_eq!(between(viewed, now, "const a = 1;\n\n", function), []);
        // git may leave a blank line between them.
        assert_eq!(
            between(viewed, now, "const a = 1;\n", &format!("\n{function}")),
            []
        );
        // Above the block: an import.
        assert_eq!(
            between(
                "+  SHAPES,\n+  SIZES,\n",
                "+  SIZES,\n",
                "  All,\n  SHAPES,\n",
                "  z,\n"
            ),
            [(Unchanged, "  SIZES,".to_owned())]
        );
        // The middle of what was added, in the base now: the two ends are blocks of their own.
        let viewed = "+one\n+two\n+three\n";
        assert_eq!(
            between(viewed, "+one\n", "zero\n", "two\nthree\nfour\n"),
            [(Unchanged, "one".to_owned())]
        );
        assert_eq!(
            between(viewed, "+three\n", "zero\none\ntwo\n", "four\n"),
            [(Unchanged, "three".to_owned())]
        );
        // On both sides of it.
        let viewed = "-old\n+one\n+two\n+three\n";
        assert_eq!(between(viewed, "-old\n", "zero\none\n", "two\nthree\n"), []);
    }

    #[test]
    fn what_is_gone_still_shows_next_to_what_the_base_took_over() {
        let viewed = "-old\n+check();\n+first();\n+second();\n+third();\n";
        assert_eq!(
            between(viewed, "-old\n", "top\n", "first();\nsecond();\nthird();\n"),
            removed(&["check();"])
        );
        // Taken over with a line reworked: only how that line was viewed shows.
        assert_eq!(
            between(
                viewed,
                "-old\n",
                "top\n",
                "check();\nfirst(1);\nsecond();\nthird();\n"
            ),
            removed(&["first();"])
        );
    }

    #[test]
    fn code_that_only_looks_alike_beside_the_block_is_not_what_was_viewed() {
        // The bracket below is another statement's.
        let viewed = "-old\n+if (a) {\n+  go();\n+}\n";
        assert_eq!(
            between(viewed, "-old\n", "", "}\nrest();\n"),
            removed(&["if (a) {", "  go();", "}"])
        );
        // `expect(x)` is in the next test too, but not right beside the block.
        let viewed = "-old\n+it('a');\n+expect(x);\n";
        assert_eq!(
            between(viewed, "-old\n", "", "it('b');\nexpect(x);\n"),
            removed(&["it('a');", "expect(x);"])
        );
        // A line the block removes now and didn't when it was viewed is news, whatever is
        // beside it.
        assert_eq!(
            between("-a\n+A\n", "-a\n-b\n+A\n", "", "b\n"),
            [(Unchanged, "A".to_owned()), (Removed, "b".to_owned())]
        );
        // So are the lines of another change, right beside what was viewed.
        for viewed in ["-a\n+A\n", "+A\n"] {
            assert_eq!(between(viewed, "-b\n", "A\n", "c\n"), removed(&["b"]));
        }
    }

    #[test]
    fn a_reworked_line_reads_as_what_was_seen_then_what_is_there_now() {
        let since = since_viewed("-line 40\n+line forty\n", "-line 40\n+line FORTY\n");
        assert_eq!(
            shown(&since),
            [
                (Removed, "line forty", None),
                (Added, "line FORTY", Some(0))
            ],
            "the base's `line 40` doesn't show: it's in neither version"
        );
    }

    #[test]
    fn a_change_that_grew_over_a_base_line_shows_that_line_changing() {
        // The viewed change replaced line 11; the block now replaces lines 10 and 11.
        let since = since_viewed(
            "-line 11\n+line eleven\n",
            "-line 10\n-line 11\n+line ten\n+line eleven\n",
        );
        assert_eq!(
            shown(&since),
            [
                (Removed, "line 10", None),
                (Added, "line ten", Some(0)),
                (Unchanged, "line eleven", Some(1)),
            ]
        );
    }

    #[test]
    fn a_deletion_whose_blank_line_slid_to_the_other_side_has_nothing_to_reread() {
        // The same function deleted, with git putting the blank line between it and its
        // neighbour above it, then (after a rebase) below it.
        let before = "-\n-def due():\n-    return None\n-\n";
        let after = "-def due():\n-    return None\n-\n-\n";
        assert!(nothing_to_reread(before, after));
        assert!(nothing_to_reread(after, after));
        // A line the base changed inside the deleted code is new to the reviewer: it shows.
        let changed = "-def due():\n-    return 0\n-\n";
        assert!(!nothing_to_reread(
            "-def due():\n-    return None\n-\n",
            changed
        ));
        assert_eq!(
            shown(&since_viewed("-def due():\n-    return None\n-\n", changed)),
            [(Removed, "    return 0", None)]
        );
        // Re-indenting a line is a change, a blank line isn't.
        assert!(!nothing_to_reread(
            "+    if ready:\n+        go()\n",
            "+    if ready:\n+      go()\n"
        ));
        assert!(nothing_to_reread(
            "+def f():\n+    pass\n",
            "+def f():\n+    pass\n+\n"
        ));
    }

    #[test]
    fn insertions_and_unfound_bases_fall_back_to_what_was_added() {
        let since = since_viewed("+one\n+two\n", "+one\n+2\n+three\n");
        assert_eq!(
            shown(&since),
            [
                (Unchanged, "one", Some(0)),
                (Removed, "two", None),
                (Added, "2", Some(1)),
                (Added, "three", Some(2)),
            ]
        );
        // The base lines the viewed change replaced are gone from the block now.
        let since = since_viewed("-old\n+new\n", "-other\n+newer\n");
        assert_eq!(
            shown(&since),
            [(Removed, "new", None), (Added, "newer", Some(0))]
        );
        // A block that now only removes: everything seen goes.
        let since = since_viewed("-a\n+A\n", "-a\n\\ No newline at end of file\n");
        assert_eq!(shown(&since), [(Removed, "A", None)]);
    }
}
