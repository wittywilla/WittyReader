// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 WittyWilla and contributors

//! The pages that are words, laid out for the window: one page, two beside each other, or a chapter that is
//! scrolled. A footnote is shown over the page instead of going to it.

use super::{Around, Asks, Panel, Reading, translated};
use crate::work::{Done, said};
use std::sync::{Arc, Mutex};
use witty_app::{Book, Look, Turn};
use witty_page::{Measure, Space, still_scene};
use witty_paint::Text;
use witty_scene::{Paint, Rect, Scene};
use wittyreader::{arrange, chapter, choices::Layout};

/// The highest a chapter is laid out as one page to be scrolled.
const TALL: f32 = 16_000.0;

/// What a spread did: whether the right page has something on it.
pub enum Spread {
    /// Both pages are there.
    Both,
    /// Only the left one.
    Left,
}

fn stops_of(s: &witty_screens::scene::Scene<'_>, out: &mut Vec<(Rect, witty_screens::Action, String)>) {
    for stop in &s.stops {
        if let Some(action) = stop.action.as_deref() {
            let words = s.access.iter().find(|x| x.part == stop.part).map_or("Link", |x| x.label.as_str());
            let r = stop.rect;
            out.push((Rect::new(r.x, r.y, r.w, r.h), action.clone(), words.to_owned()));
        }
    }
}

/// Draws a book for a size into a scene of the app, and collects its links.
fn draw_book(
    book: &Book,
    look: &Look,
    theme: &witty_screens::scene::Theme,
    text: &mut Text,
    stops: &mut Vec<(Rect, witty_screens::Action, String)>,
) -> Scene {
    let space = Space { size: (look.width, look.height), text_scale: look.text_scale, ..Space::default() };
    let title = book.title().to_owned();
    book.draw(look, &mut Measure(text), |s| {
        stops_of(s, stops);
        still_scene(s, &title, &space, theme)
    })
}

/// Puts the second copy of a book on the page after the first one's, and gives the first one back its place.
/// `left` is the one that says where the person is.
pub(super) async fn pair(left: Book, right: Book, look: Look, text: Arc<Mutex<Text>>) -> Result<Spread, String> {
    let at = left.place().0;
    let lay = |b: &Book| {
        let mut text = text.lock().unwrap_or_else(|p| p.into_inner());
        b.draw(&look, &mut Measure(&mut *text), |_| ());
    };
    right.go(at).await.map_err(|p| said(&p))?;
    lay(&right);
    let more = right.turn(Turn::Next).await.map_err(|p| said(&p))?;
    if more {
        lay(&right);
    }
    // Turning the second copy kept its place: the first one's is where the person is.
    left.go(at).await.map_err(|p| said(&p))?;
    lay(&left);
    Ok(if more { Spread::Both } else { Spread::Left })
}

/// Turns two pages at a time.
pub(super) async fn turn_two(left: Book, right: Book, to: Turn, both: bool, look: Look, text: Arc<Mutex<Text>>) -> Result<bool, String> {
    let lay = |b: &Book| {
        let mut text = text.lock().unwrap_or_else(|p| p.into_inner());
        b.draw(&look, &mut Measure(&mut *text), |_| ());
    };
    lay(&left);
    let moved = match to {
        Turn::Next => {
            if both {
                left.go(right.place().0).await.map_err(|p| said(&p))?;
                lay(&left);
            }
            left.turn(Turn::Next).await.map_err(|p| said(&p))?
        }
        Turn::Back => {
            let one = left.turn(Turn::Back).await.map_err(|p| said(&p))?;
            if one {
                lay(&left);
                left.turn(Turn::Back).await.map_err(|p| said(&p))?;
            }
            one
        }
        other => left.turn(other).await.map_err(|p| said(&p))?,
    };
    if moved {
        pair(left, right, look, text).await?;
    }
    Ok(moved)
}

impl Reading {
    /// The layout this window has for a book of words.
    pub(super) fn flows(&self) -> Layout {
        arrange::chosen(self.how.layout, self.area.w, self.area.h)
    }

    /// Whether two pages of words are shown.
    pub(super) fn two(&self) -> bool {
        !self.pictures() && self.flows() == Layout::Two && self.second.is_some()
    }

    /// The window a page of words is laid out for.
    pub(super) fn sheet_look(&self, look: &Look) -> Look {
        let (w, h) = (self.area.w, self.area.h);
        match self.flows() {
            Layout::Two if self.second.is_some() => Look { width: (w / 2.0).floor(), height: h, ..look.clone() },
            Layout::Scroll => Look { width: w, height: TALL, ..look.clone() },
            _ => Look { width: w, height: h, ..look.clone() },
        }
    }

    /// The book that has a place of the window, and where its page starts in the window.
    pub(super) fn side(&self, x: f32) -> (&Book, (f32, f32)) {
        let half = (self.area.w / 2.0).floor();
        if let Some(second) = self.second.as_ref().filter(|_| self.two() && self.paired) {
            let on_right = x >= self.area.x + half;
            let (left, right) = if self.book.right_to_left() { (second, &self.book) } else { (&self.book, second) };
            return if on_right { (right, (self.area.x + half, self.area.y)) } else { (left, (self.area.x, self.area.y)) };
        }
        (&self.book, (self.area.x + self.pan.0, self.area.y + self.pan.1))
    }

    /// Draws the pages of words, and gives their links with where they are in the window.
    pub(super) fn words(&mut self, scene: &mut Scene, a: &mut Around<'_>, text: &mut Text) -> Vec<(Rect, witty_screens::Action, String)> {
        let (look, theme) = self.papered(a);
        let mine = self.sheet_look(&look);
        let mut all = Vec::new();
        let mut sides: Vec<(Book, f32)> = vec![(self.book.clone(), 0.0)];
        if self.two() {
            let half = (self.area.w / 2.0).floor();
            let from_right = self.book.right_to_left();
            sides[0].1 = if from_right { half } else { 0.0 };
            if let Some(second) = self.second.clone().filter(|_| self.paired) {
                sides.push((second, if from_right { 0.0 } else { half }));
            }
        }
        let scrolled = self.flows() == Layout::Scroll;
        for (n, (book, along)) in sides.into_iter().enumerate() {
            let mut stops = Vec::new();
            let still = draw_book(&book, &mine, &theme, text, &mut stops);
            if scrolled {
                let bottom = still.nodes.iter().filter(|n| matches!(n.paint, Paint::Text { .. } | Paint::Image { .. }));
                self.tall = bottom.map(|n| n.rect.bottom()).fold(0.0, f32::max) + self.area.h * 0.1;
                if std::mem::take(&mut self.to_end) {
                    self.pan.1 = f32::MIN;
                }
                if let Some(part) = self.restore.take() {
                    self.pan.1 = -part * self.tall;
                }
                self.pan = (0.0, self.pan.1.clamp((self.area.h - self.tall).min(0.0), 0.0));
            }
            let (dx, dy) = (self.area.x + along + self.pan.0, self.area.y + self.pan.1);
            translated(scene, still, (dx, dy), n, self.module);
            all.extend(stops.into_iter().map(|(r, action, words)| (Rect::new(r.x + dx, r.y + dy, r.w, r.h), action, words)));
        }
        all
    }

    /// A page of words that is to be turned. None: it is being turned; words: there is nothing further.
    pub(super) fn turn_words(&mut self, to: Turn, a: &crate::work::Work, look: &Look) -> Option<String> {
        if self.flows() == Layout::Scroll && matches!(to, Turn::Next | Turn::Back) {
            let by = self.area.h * 0.85;
            let least = (self.area.h - self.tall).min(0.0);
            let wanted = self.pan.1 + if to == Turn::Next { -by } else { by };
            let at_edge = if to == Turn::Next { self.pan.1 <= least + 1.0 } else { self.pan.1 >= -1.0 };
            if !at_edge {
                self.pan.1 = wanted.clamp(least, 0.0);
                return None;
            }
            self.pan.1 = 0.0;
            self.to_end = to == Turn::Back;
        }
        self.turning = true;
        if let Some(second) = self.second.clone().filter(|_| self.two()) {
            let (book, both, look, text) = (self.book.clone(), self.paired && self.full, self.sheet_look(look), self.measuring.clone());
            a.start_book(move || async move { Done::Turned(turn_two(book, second, to, both, look, text).await) });
            return None;
        }
        let book = self.book.clone();
        a.start_book(move || async move { Done::Turned(book.turn(to).await.map_err(|p| said(&p))) });
        None
    }

    /// Lays the right page beside the one that shows.
    pub(super) fn set_pair(&mut self, a: &crate::work::Work, look: &Look) {
        let Some(second) = self.second.clone().filter(|_| self.two()) else { return };
        let look = self.sheet_look(look);
        self.paired = false;
        self.turning = true;
        let (book, text) = (self.book.clone(), self.measuring.clone());
        self.paired_for = Some((look.width, look.height, look.text_scale));
        a.start_book(move || async move { Done::Paired(pair(book, second, look, text).await) });
    }

    /// The pair of pages is there.
    pub fn paired(&mut self, how: Result<Spread, String>) -> Asks {
        self.turning = false;
        match how {
            Ok(spread) => {
                (self.paired, self.full) = (true, matches!(spread, Spread::Both));
                Asks::Nothing
            }
            Err(e) => Asks::Say(e, true),
        }
    }

    /// The copy of the book that draws the right page.
    pub fn second(&mut self, book: Book) {
        self.second = Some(book);
        self.paired_for = None;
    }

    // Footnotes.

    /// Follows a link of the book: a note is shown over the page, and any other place is gone to.
    pub(super) fn link(&mut self, to: String, words: String, work: &crate::work::Work) {
        let (path, anchor) = to.split_once('#').unwrap_or((to.as_str(), ""));
        let here = self.spine.get(self.book.place().0 as usize);
        let path = if path.is_empty() { here.cloned().unwrap_or_default() } else { path.to_owned() };
        if anchor.is_empty() || path.is_empty() {
            return self.go(work, move |b| async move { b.follow(&to).await });
        }
        let anchor = percent_encoding::percent_decode_str(anchor).decode_utf8_lossy().into_owned();
        let (reader, module, item) = (self.reader.clone(), self.module, self.item.clone());
        work.start(async move {
            let found = reader.reader().chapter(module, &item, &path).await.ok().and_then(|html| chapter::at(&html, &anchor));
            let note = found.filter(|p| p.note || chapter::note_mark(&words));
            Done::Note(to, note.map(|p| p.words))
        });
    }

    /// A link's place was looked at.
    pub fn noted(&mut self, to: String, words: Option<String>, work: &crate::work::Work) {
        match words {
            Some(words) => {
                (self.panel, self.bars) = (Panel::Footnote { to, words }, true);
            }
            None => self.go(work, move |b| async move { b.follow(&to).await }),
        }
    }

    /// Has the letters of every chapter counted, for the time that is left.
    pub fn count(&self, work: &crate::work::Work) {
        if self.pictures() || self.spine.is_empty() {
            return;
        }
        let (reader, module, item, spine) = (self.reader.clone(), self.module, self.item.clone(), self.spine.clone());
        work.start(async move {
            let mut all = Vec::new();
            for path in spine {
                let html = reader.reader().chapter(module, &item, &path).await.unwrap_or_default();
                all.push(chapter::letters(&html));
            }
            Done::Counted(all)
        });
    }
}
