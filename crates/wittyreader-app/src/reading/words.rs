// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 WittyWilla and contributors

//! The words of a page that is a picture, as its module says them: they are chosen and highlighted on the page,
//! copied, looked up and read aloud a sentence at a time. A page whose words aren't said stays a picture.

use super::{Aloud, Reading, Said};
use crate::{
    voice,
    work::{Done, Work, said},
};
use witty_app::{After, Mark, Word};
use witty_scene::{Fill, Paint, Rect, Rgba, Scene};

/// The most letters of one selection.
const MOST: usize = 4000;
/// The most pages whose words are kept.
const PAGES: usize = 24;

/// The words that are chosen: a page, and the first and last of them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Picked {
    pub page: usize,
    pub from: usize,
    pub to: usize,
}

/// The words of some of a page, joined as they are read.
pub fn text(words: &[Word]) -> String {
    let mut out = String::new();
    for w in words {
        out.push_str(&w.text);
        match w.after {
            After::Nothing => {}
            After::Space | After::Line => out.push(' '),
            After::Paragraph => out.push('\n'),
        }
    }
    out.trim().chars().take(MOST).collect()
}

/// Where each line of some words is.
pub fn lines(words: &[Word]) -> Vec<(f32, f32, f32, f32)> {
    let mut out: Vec<(f32, f32, f32, f32)> = Vec::new();
    let mut new = true;
    for w in words {
        let (x, y, r, b) = (w.at.x, w.at.y, w.at.x + w.at.w, w.at.y + w.at.h);
        match out.last_mut().filter(|_| !new) {
            Some(line) => *line = (line.0.min(x), line.1.min(y), line.2.max(r), line.3.max(b)),
            None => out.push((x, y, r, b)),
        }
        new = matches!(w.after, After::Line | After::Paragraph);
    }
    out
}

/// The sentences of a page: the first and the word after the last of each.
pub fn sentences(words: &[Word]) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut from = 0;
    for (n, w) in words.iter().enumerate() {
        let ends = w.text.trim_end_matches(['"', '\'', '”', '’', ')', ']']).ends_with(['.', '!', '?', '…', '。', '！', '？']);
        if ends || w.after == After::Paragraph || n + 1 == words.len() {
            out.push((from, n + 1));
            from = n + 1;
        }
    }
    out
}

/// The word at a place of a page, or the nearest one on the same line.
fn word_at(words: &[Word], x: f32, y: f32, near: bool) -> Option<usize> {
    let gap = |w: &Word| {
        let dx = (w.at.x - x).max(x - w.at.x - w.at.w).max(0.0);
        let dy = (w.at.y - y).max(y - w.at.y - w.at.h).max(0.0);
        (dy, dx)
    };
    let best = words.iter().enumerate().min_by(|a, b| gap(a.1).partial_cmp(&gap(b.1)).unwrap_or(std::cmp::Ordering::Equal))?;
    let (dy, dx) = gap(best.1);
    (near || (dx <= 2.0 && dy <= 2.0)).then_some(best.0)
}

impl Reading {
    /// Asks for the words of the pages that are seen.
    pub(super) fn ask_words(&mut self, pages: impl Iterator<Item = usize>, work: &Work) {
        if self.sizes.is_empty() {
            return;
        }
        for page in pages {
            if self.words.contains_key(&page) {
                continue;
            }
            if self.words.len() >= PAGES {
                self.words.retain(|p, _| p.abs_diff(page) < PAGES / 2);
            }
            self.words.insert(page, None);
            let (book, item) = (self.book.clone(), self.item.clone());
            work.start(async move { Done::Words(item, page, book.words(page).await.map_err(|p| said(&p))) });
        }
    }

    /// The words of a page came.
    pub fn words_came(&mut self, page: usize, words: Result<Vec<Word>, String>, work: &Work) -> super::Asks {
        let words = words.unwrap_or_else(|e| {
            log::warn!("The words of a page can't be read: {e}");
            Vec::new()
        });
        self.words.insert(page, Some(words));
        // The voice waits for the page it goes on to.
        match self.aloud.as_ref().filter(|a| !a.paused && a.now.is_none() && self.speaking == Some((page, usize::MAX))) {
            Some(_) => self.say_from(page, 0, work),
            None => super::Asks::Nothing,
        }
    }

    /// Where a page is in the window, and how large one of its units is there.
    fn page_at(&self, page: usize) -> Option<(f32, f32, f32)> {
        let l = self.arranged.leaves.iter().find(|l| l.page == page)?;
        let (w, _) = self.sizes.get(page)?;
        Some((self.area.x + self.pan.0 + l.x, self.area.y + self.pan.1 + l.y, l.w / w))
    }

    /// The middle of every word of the page that shows, in the window.
    #[cfg(test)]
    pub(super) fn word_places(&self) -> Vec<(f32, f32)> {
        let Some((x, y, scale)) = self.page_at(self.page) else { return Vec::new() };
        let middle = |w: &Word| (x + (w.at.x + w.at.w / 2.0) * scale, y + (w.at.y + w.at.h / 2.0) * scale);
        self.page_words(self.page).iter().map(middle).collect()
    }

    /// The words that are chosen: on a picture of a page, or in words that are laid out.
    pub(super) fn selected(&self) -> Option<String> {
        if self.pictures() { self.picked_text() } else { self.book.selected() }
    }

    pub(super) fn unselect(&mut self) {
        self.picked = None;
        self.book.unselect();
    }

    /// Whether this book can be read aloud: a page of pictures, once its words are known.
    pub(super) fn can_hear(&self) -> bool {
        if self.pictures() { self.has_words() } else { self.book.reads_aloud() }
    }

    fn page_words(&self, page: usize) -> &[Word] {
        self.words.get(&page).and_then(Option::as_deref).unwrap_or_default()
    }

    /// Whether any page that is seen has words.
    pub(super) fn has_words(&self) -> bool {
        self.arranged.leaves.iter().any(|l| !self.page_words(l.page).is_empty())
    }

    /// A place of the window in the units of the page under it.
    fn spot(&self, x: f32, y: f32) -> Option<(usize, f32, f32)> {
        let (leaf, fx, fy) = self.on_page(x, y)?;
        let (w, h) = self.sizes.get(leaf.page)?;
        Some((leaf.page, fx * w, fy * h))
    }

    /// Whether a word is under a place of the window: a pull from there chooses words.
    pub(super) fn on_word(&self, x: f32, y: f32) -> bool {
        self.spot(x, y).is_some_and(|(page, x, y)| word_at(self.page_words(page), x, y, false).is_some())
    }

    /// Chooses the words from one place of the window to another, on the page of the first.
    pub(super) fn pick(&mut self, from: (f32, f32), to: (f32, f32)) {
        self.picked = None;
        let Some((page, x, y)) = self.spot(from.0, from.1) else { return };
        let words = self.page_words(page);
        let Some(a) = word_at(words, x, y, false) else { return };
        let end = self.spot(to.0, to.1).filter(|(p, ..)| *p == page).and_then(|(_, x, y)| word_at(words, x, y, true));
        let b = end.unwrap_or(a);
        self.picked = Some(Picked { page, from: a.min(b), to: a.max(b) });
    }

    fn picked_words(&self) -> &[Word] {
        let Some(p) = self.picked else { return &[] };
        self.page_words(p.page).get(p.from..=p.to).unwrap_or_default()
    }

    pub(super) fn picked_text(&self) -> Option<String> {
        Some(text(self.picked_words())).filter(|t| !t.is_empty())
    }

    /// The highlight the chosen words make.
    pub(super) fn picked_mark(&self, color: &str, note: &str) -> Option<Mark> {
        let p = self.picked?;
        let (w, h) = self.sizes.get(p.page).copied()?;
        let found = lines(self.picked_words());
        let first = found.first()?;
        let data: Vec<[f32; 5]> = found.iter().map(|l| [p.page as f32, l.0 / w, l.1 / h, (l.2 - l.0) / w, (l.3 - l.1) / h]).collect();
        Some(Mark {
            kind: "highlight".into(),
            chapter: p.page,
            pos: p.page as f64 + f64::from((first.1 / h).clamp(0.0, 0.999)),
            quote: self.picked_text()?,
            color: color.into(),
            note: note.into(),
            data: serde_json::to_string(&data).ok()?,
            ..Mark::default()
        })
    }

    /// What is chosen and what is said, marked on the pages.
    pub(super) fn mark_words(&self, scene: &mut Scene) {
        let chosen = self.picked.map(|p| (p.page, p.from, p.to + 1, [10, 132, 255, 90]));
        let spoken = self.speaking.filter(|_| self.aloud.is_some()).and_then(|(page, n)| {
            let (from, to) = *sentences(self.page_words(page)).get(n)?;
            Some((page, from, to, [255, 159, 10, 80]))
        });
        for (name, (page, from, to, [r, g, b, a])) in [("chosen", chosen), ("said", spoken)].into_iter().filter_map(|(n, v)| Some((n, v?)))
        {
            let (Some((x, y, scale)), Some(words)) = (self.page_at(page), self.page_words(page).get(from..to)) else { continue };
            for (n, l) in lines(words).into_iter().enumerate() {
                let at = Rect::new(x + l.0 * scale, y + l.1 * scale, (l.2 - l.0) * scale, (l.3 - l.1) * scale);
                let paint = Paint::Box { fill: Fill::Solid(Rgba([r, g, b, a])), radius: 2.0, border: None };
                scene.push(&format!("read/{name}/{page}/{n}"), at, None, paint);
            }
        }
    }

    /// Says a sentence of a page, going on to later pages when it has no such one.
    fn say_from(&mut self, page: usize, n: usize, work: &Work) -> super::Asks {
        let number = voice::number();
        let Some(words) = self.words.get(&page).and_then(Option::as_deref) else {
            // It goes on when the words of that page came.
            self.speaking = Some((page, usize::MAX));
            self.aloud = Some(Aloud { n: number, now: None, paused: false });
            self.ask_words(std::iter::once(page), work);
            return super::Asks::Nothing;
        };
        let found = sentences(words);
        match found.get(n) {
            Some((from, to)) => {
                let now = Said { text: text(&words[*from..*to]), language: self.book.language(), sentence: None };
                self.speaking = Some((page, n));
                if !self.arranged.leaves.iter().any(|l| l.page == page) {
                    self.turn_to_page(page, work);
                }
                self.aloud = Some(Aloud { n: number, now: Some(now.clone()), paused: false });
                super::Asks::Speak(number, now.text, now.language)
            }
            None if page + 1 < self.book.len() => self.say_from(page + 1, 0, work),
            None => {
                self.end(work);
                super::Asks::Say("There is nothing more to read aloud.".into(), false)
            }
        }
    }

    /// Reads pages of pictures aloud from the chosen words, or from the page that shows.
    pub(super) fn begin_pages(&mut self, work: &Work) -> super::Asks {
        let (page, n) = match self.picked.take() {
            Some(p) => (p.page, sentences(self.page_words(p.page)).iter().position(|(_, to)| p.from < *to).unwrap_or(0)),
            None => (self.page, 0),
        };
        self.say_from(page, n, work)
    }

    /// The sentence after the one that is said, or before it.
    pub(super) fn beside_pages(&mut self, after: bool, work: &Work) -> super::Asks {
        let Some((page, n)) = self.speaking else { return self.begin_pages(work) };
        if n == usize::MAX {
            return super::Asks::Nothing;
        }
        if after {
            return self.say_from(page, n + 1, work);
        }
        match (n.checked_sub(1), page.checked_sub(1)) {
            (Some(n), _) => self.say_from(page, n, work),
            (None, Some(before)) => {
                let last = sentences(self.page_words(before)).len().saturating_sub(1);
                self.say_from(before, last, work)
            }
            (None, None) => self.say_from(page, 0, work),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn word(text: &str, x: f32, y: f32, after: After) -> Word {
        Word { text: text.into(), at: witty_screens::scene::Rect::new(x, y, 30.0, 10.0), after }
    }

    #[test]
    fn words_are_sentences_and_lines() {
        let words = [
            word("A", 0.0, 0.0, After::Space),
            word("lamp.", 40.0, 0.0, After::Line),
            word("It", 0.0, 12.0, After::Space),
            word("burns", 40.0, 12.0, After::Paragraph),
            word("Low", 0.0, 40.0, After::Nothing),
        ];
        assert_eq!(sentences(&words), [(0, 2), (2, 4), (4, 5)]);
        assert_eq!(text(&words), "A lamp. It burns\nLow");
        assert_eq!(lines(&words), [(0.0, 0.0, 70.0, 10.0), (0.0, 12.0, 70.0, 22.0), (0.0, 40.0, 30.0, 50.0)]);
        assert_eq!(word_at(&words, 41.0, 13.0, false), Some(3));
        assert_eq!(word_at(&words, 300.0, 300.0, false), None);
        assert_eq!(word_at(&words, 300.0, 12.0, true), Some(3));
    }
}
