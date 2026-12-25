// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 WittyWilla and contributors

//! Taking back what was just done to the marks of a book, and doing it again: bookmarks, highlights, notes and
//! lines that were drawn, as long as the book is open.

use super::Reading;
use crate::work::{Done, Work, said};
use witty_app::Mark;
use wittyreader::notes::same;

/// The most that can be taken back.
const MOST: usize = 200;

/// What was done to the marks in one go.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Change {
    /// The marks that came.
    pub came: Vec<Mark>,
    /// The marks that went.
    pub went: Vec<Mark>,
    /// The marks that got another colour or other words: as they were, and as they are.
    pub turned: Vec<(Mark, Mark)>,
}

/// What can be taken back and done again.
#[derive(Debug, Default)]
pub struct History {
    /// The marks as they were last seen.
    seen: Vec<Mark>,
    done: Vec<Change>,
    undone: Vec<Change>,
    /// The change that is being made now is one of these being taken back or done again.
    replaying: bool,
}

impl History {
    pub fn new(marks: Vec<Mark>) -> Self {
        Self { seen: marks, ..Self::default() }
    }

    /// The marks are these now.
    pub fn changed(&mut self, now: Vec<Mark>) {
        let change = Change {
            came: now.iter().filter(|m| !self.seen.iter().any(|s| s.id == m.id)).cloned().collect(),
            went: self.seen.iter().filter(|s| !now.iter().any(|m| m.id == s.id)).cloned().collect(),
            turned: now
                .iter()
                .filter_map(|m| Some((self.seen.iter().find(|s| s.id == m.id)?.clone(), m.clone())))
                .filter(|(was, is)| was.color != is.color || was.note != is.note)
                .collect(),
        };
        self.seen = now;
        if std::mem::take(&mut self.replaying) || change == Change::default() {
            return;
        }
        self.done.push(change);
        if self.done.len() > MOST {
            self.done.remove(0);
        }
        self.undone.clear();
    }

    pub fn can_undo(&self) -> bool {
        !self.done.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.undone.is_empty()
    }

    /// What has to happen to the marks to take back the last change, or to do one again. None: there is none.
    pub fn step(&mut self, back: bool) -> Option<Change> {
        let change = if back { self.done.pop() } else { self.undone.pop() }?;
        self.replaying = true;
        let out = if back {
            let turned = change.turned.iter().cloned().map(|(was, is)| (is, was)).collect();
            Change { came: change.went.clone(), went: change.came.clone(), turned }
        } else {
            change.clone()
        };
        if back {
            self.undone.push(change)
        } else {
            self.done.push(change)
        }
        Some(out)
    }
}

impl Reading {
    /// Takes back the last change to the marks, or does it again.
    pub(super) fn replay(&mut self, back: bool, work: &Work) {
        let Some(change) = self.history.step(back) else { return };
        let book = self.book.clone();
        work.start(async move {
            let done = async {
                for gone in &change.went {
                    // It may have another number than when it was made.
                    if let Some(m) = book.marks().into_iter().find(|m| same(m, gone)) {
                        book.remove_mark(m.id).await?;
                    }
                }
                for m in &change.came {
                    book.add_mark(m).await?;
                }
                for (was, is) in &change.turned {
                    if let Some(m) = book.marks().into_iter().find(|m| same(m, was)) {
                        book.change_mark(m.id, &is.color, &is.note).await?;
                    }
                }
                Ok(String::new())
            };
            Done::Marked(done.await.map_err(|p: witty_api::Problem| said(&p)))
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mark(id: i64) -> Mark {
        Mark { id, kind: "bookmark".into(), pos: id as f64, ..Mark::default() }
    }

    #[test]
    fn a_change_is_taken_back_and_done_again_and_a_new_one_ends_that() {
        let mut h = History::new(vec![mark(1)]);
        h.changed(vec![mark(1), mark(2)]);
        assert!(h.can_undo() && !h.can_redo());
        let back = h.step(true).unwrap();
        assert_eq!((back.came.len(), back.went[0].id), (0, 2));
        h.changed(vec![mark(1)]);
        let again = h.step(false).unwrap();
        assert_eq!((again.came[0].id, again.went.len()), (2, 0));
        h.changed(vec![mark(1), mark(3)]);
        h.changed(vec![mark(1)]);
        assert!(!h.can_redo() && h.can_undo());
    }

    #[test]
    fn other_words_and_another_colour_are_taken_back_too() {
        let was = Mark { note: "before".into(), color: "yellow".into(), ..mark(1) };
        let is = Mark { note: "after".into(), color: "blue".into(), ..mark(1) };
        let mut h = History::new(vec![was.clone()]);
        h.changed(vec![is.clone()]);
        let back = h.step(true).expect("it can be taken back");
        assert_eq!((back.came.len(), back.went.len()), (0, 0), "the mark itself stays");
        assert_eq!(back.turned, [(is.clone(), was.clone())]);
        h.changed(vec![was.clone()]);
        assert_eq!(h.step(false).expect("and done again").turned, [(was.clone(), is.clone())]);
        h.changed(vec![is.clone()]);
        h.changed(vec![is]);
        assert_eq!((h.done.len(), h.undone.len()), (1, 0), "the same marks again are no change");
    }
}
