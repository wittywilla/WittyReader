// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 WittyWilla and contributors

//! The pages that are pictures, such as a PDF's: one, two or all under each other, with what was drawn and
//! highlighted on them. A page that wasn't drawn by the module is left as it is; nothing in it is run.

use super::{Around, Reading, STILL};
use crate::work::Done;
use serde::{Deserialize, Serialize};
use witty_app::{Mark, Stroke, Tool, Turn};
use witty_scene::{Access, Fill, Paint, Rect, Rgba, Role, Scene};
use wittyreader::{
    arrange::{self, Leaf},
    choices::{Layout, Side},
    library,
};

/// What handwriting on a page is kept as: the tool, how thick, how much it covers, and where it goes in the
/// page's own points. The same as the module's own pages keep.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Kept {
    t: Tool,
    w: f32,
    o: f32,
    a: usize,
    pts: Vec<f32>,
}

/// The boxes of a highlight: its page, then where from the page's left and top, and how wide and high.
fn boxes(mark: &Mark) -> Vec<[f32; 5]> {
    serde_json::from_str(&mark.data).unwrap_or_default()
}

fn fine(n: f32) -> f32 {
    (n * 1000.0).round() / 1000.0
}

impl Reading {
    /// The page a book of pictures starts or ends at, and how it is laid out in this window.
    pub(super) fn layout(&self) -> Layout {
        arrange::chosen(self.how.layout, self.area.w, self.area.h)
    }

    /// Whether its pages are read from the right.
    pub(super) fn reads_from_right(&self) -> bool {
        match self.how.side {
            Side::Book => self.book.right_to_left(),
            Side::Left => false,
            Side::Right => true,
        }
    }

    fn address(&mut self, page: usize) -> String {
        let (module, make) = (self.module, &self.addresses);
        let made = self.made_for.entry(page).or_insert_with(|| library::address(module, &make(page))).clone();
        match self.light.paper.colours() {
            // Only a paper's own pages take the colours: the art of a comic is left as it was made.
            Some(_) if !self.comic => format!("{made}#paper={}", self.paper_name()),
            _ => made,
        }
    }

    fn aspect(&self, a: &Around<'_>, page: usize) -> f32 {
        if let Some((w, h)) = self.sizes.get(page) {
            return w / h;
        }
        // A module that says no sizes in time: what was read of the page does.
        let known = self.made_for.get(&page).and_then(|url| a.art.size(url));
        known.map_or(arrange::USUAL, |(w, h)| f32::from(w) / f32::from(h).max(1.0))
    }

    /// Lays the pages out in the room there is.
    pub(super) fn arrange(&mut self, a: &Around<'_>) {
        let room = (self.area.w * self.zoom, self.area.h * self.zoom);
        let pages = self.book.len();
        let aspect = |p: usize| self.aspect(a, p);
        // What is read in a strip is a third down the window, as `arrange::at` has it: that stays there in a
        // window of another size. The very top stays the very top.
        let top = -self.pan.1;
        let line = top + self.high / 3.0;
        let held = self.arranged.leaves.iter().rev().find(|l| l.y <= line).or(self.arranged.leaves.first());
        let held = held.filter(|_| self.layout() == Layout::Scroll).map(|l| (l.page, (line - l.y) / l.h.max(1.0)));
        let before = self.arranged.size;
        self.arranged = match self.layout() {
            Layout::Scroll => arrange::strip(self.how.fit, pages, room, aspect),
            layout => arrange::pages(layout, self.how.fit, self.page, pages, room, self.reads_from_right(), aspect),
        };
        let resized = std::mem::replace(&mut self.high, self.area.h) != self.area.h;
        if std::mem::take(&mut self.jump) {
            let top = self.arranged.leaves.iter().find(|l| l.page == self.page).map_or(0.0, |l| l.y);
            self.pan = match self.layout() {
                Layout::Scroll => (0.0, -top),
                _ => (0.0, 0.0),
            };
            // A page that is read from the right starts at its right edge.
            if self.reads_from_right() {
                self.pan.0 = self.area.w - self.arranged.size.0;
            }
        } else if (resized || before != self.arranged.size)
            && let Some((page, down)) = held
            && let Some(l) = self.arranged.leaves.iter().find(|l| l.page == page)
        {
            self.pan.1 = if top > 0.5 { self.area.h / 3.0 - (l.y + down * l.h) } else { 0.0 };
        }
        self.hold_pictures();
    }

    /// Keeps what is moved about where some of it is seen.
    pub(super) fn hold_pictures(&mut self) {
        let (w, h) = self.arranged.size;
        self.pan = (self.pan.0.clamp((self.area.w - w).min(0.0), 0.0), self.pan.1.clamp((self.area.h - h).min(0.0), 0.0));
    }

    /// Where a page is in the window.
    fn rect(&self, l: &Leaf) -> Rect {
        Rect::new(self.area.x + self.pan.0 + l.x, self.area.y + self.pan.1 + l.y, l.w, l.h)
    }

    /// The pages that are seen, or nearly.
    fn near(&self) -> Vec<Leaf> {
        let (top, high) = (-self.pan.1, self.area.h);
        self.arranged.leaves.iter().filter(|l| l.y + l.h >= top - high && l.y <= top + 2.0 * high).copied().collect()
    }

    /// The page and the place in its own points under a place of the window.
    pub(super) fn on_page(&self, x: f32, y: f32) -> Option<(Leaf, f32, f32)> {
        let l = self.arranged.leaves.iter().find(|l| {
            let r = self.rect(l);
            x >= r.x && x <= r.right() && y >= r.y && y <= r.bottom()
        })?;
        let r = self.rect(l);
        Some((*l, (x - r.x) / r.w, (y - r.y) / r.h))
    }

    /// Draws the pages and what is highlighted on them.
    pub(super) fn pages(&mut self, scene: &mut Scene, a: &mut Around<'_>) {
        self.arrange(a);
        let marks = self.book.marks();
        let title = self.book.title().to_owned();
        let of = self.book.len();
        for l in self.near() {
            let url = self.address(l.page);
            let r = self.rect(&l);
            let placeholder = self.ground(a);
            let picture = Paint::Image { url, fill: false, radius: 0.0, placeholder };
            let node = scene.push(&format!("read/leaf/{}", l.page), r, None, picture);
            node.access = Some(Access::new(Role::Image, format!("{title}, page {} of {of}", l.page + 1)));
            for m in marks.iter().filter(|m| m.kind == "highlight") {
                let colour = crate::ink::colour(if m.color.is_empty() { "yellow" } else { &m.color });
                for (n, [page, x, y, w, h]) in boxes(m).into_iter().enumerate() {
                    if page as usize == l.page {
                        let at = Rect::new(r.x + x * r.w, r.y + y * r.h, w * r.w, h * r.h);
                        let Rgba([red, green, blue, _]) = colour;
                        let paint = Paint::Box { fill: Fill::Solid(Rgba([red, green, blue, 97])), radius: 2.0, border: None };
                        scene.push(&format!("read/high/{}/{n}", m.id), at, None, paint);
                    }
                }
            }
        }
        self.follow_scroll(a);
        let seen: Vec<usize> = self.near().iter().map(|l| l.page).collect();
        self.ask_words(seen.into_iter(), a.work);
        self.mark_words(scene);
    }

    /// A strip that was scrolled is at another page: it is kept.
    fn follow_scroll(&mut self, a: &Around<'_>) {
        if self.layout() != Layout::Scroll {
            return;
        }
        let now = arrange::at(&self.arranged, -self.pan.1, self.area.h);
        if now != self.page {
            self.read_on(now);
            self.page = now;
            let book = self.book.clone();
            a.work.start(async move {
                if let Err(p) = book.go(now as f64).await {
                    log::warn!("The place isn't kept: {}", crate::work::said(&p));
                }
                Done::Nothing
            });
        }
    }

    /// The handwriting on the pages that are seen, in the window's points.
    pub(super) fn drawn_on_pages(&self) -> Vec<Stroke> {
        let marks = self.book.marks();
        let mut out = Vec::new();
        for l in self.near() {
            let Some((width, _)) = self.sizes.get(l.page) else { continue };
            let r = self.rect(&l);
            let by = r.w / width;
            for m in marks.iter().filter(|m| m.kind == "ink" && m.chapter == l.page) {
                let Ok(k) = serde_json::from_str::<Kept>(&m.data) else { continue };
                out.push(Stroke {
                    id: m.id,
                    tool: k.t,
                    width: k.w * by,
                    opacity: k.o.clamp(0.0, 1.0),
                    color: m.color.clone(),
                    points: k.pts.as_chunks::<3>().0.iter().map(|p| [r.x + p[0] * by, r.y + p[1] * by, p[2]]).collect(),
                });
            }
        }
        out
    }

    /// The mark a line drawn on a page is kept as. None: it wasn't on a page whose size is known.
    pub(super) fn written_on_page(&self, s: &Stroke) -> Option<Mark> {
        let [x, y, _] = *s.points.first()?;
        let (l, _, into) = self.on_page(x, y)?;
        let (width, _) = self.sizes.get(l.page)?;
        let r = self.rect(&l);
        let by = r.w / width;
        let pts = s.points.iter().flat_map(|[px, py, p]| [fine((px - r.x) / by), fine((py - r.y) / by), fine(*p)]).collect();
        let k = Kept { t: s.tool, w: fine(s.width / by), o: s.opacity, a: 0, pts };
        let data = serde_json::to_string(&k).ok()?;
        let pos = l.page as f64 + f64::from(into.clamp(0.0, 0.999));
        let quote = format!("Page {}", l.page + 1);
        Some(Mark { kind: "ink".into(), chapter: l.page, pos, quote, color: s.color.clone(), data, ..Mark::default() })
    }

    /// The highlight at a place of the window, the newest first.
    pub(super) fn highlight_on_page(&self, x: f32, y: f32) -> Option<Mark> {
        let (l, x, y) = self.on_page(x, y)?;
        let mut marks = self.book.marks();
        marks.sort_by_key(|m| std::cmp::Reverse(m.id));
        marks
            .into_iter()
            .filter(|m| m.kind == "highlight")
            .find(|m| boxes(m).iter().any(|[p, bx, by, w, h]| *p as usize == l.page && x >= *bx && x <= bx + w && y >= *by && y <= by + h))
    }

    /// Turns a page of pictures. A strip is scrolled by most of a screen.
    pub(super) fn turn_pages(&mut self, to: Turn, a: &crate::work::Work) -> Option<String> {
        if self.layout() == Layout::Scroll && matches!(to, Turn::Next | Turn::Back) {
            let by = self.area.h * 0.85;
            let before = self.pan.1;
            self.pan.1 -= if to == Turn::Next { by } else { -by };
            self.hold_pictures();
            if (before - self.pan.1).abs() < 1.0 {
                return Some(if to == Turn::Next { "That was the last page." } else { "That is the first page." }.into());
            }
            return None;
        }
        let pages = self.book.len();
        let target = match to {
            Turn::Next => arrange::turned(self.layout(), self.page, pages, true),
            Turn::Back => arrange::turned(self.layout(), self.page, pages, false),
            Turn::First => Some(0),
            Turn::Last => pages.checked_sub(1),
        };
        match target {
            Some(p) => {
                self.turn_to_page(p, a);
                None
            }
            None => Some(if to == Turn::Next { "That was the last page." } else { "That is the first page." }.into()),
        }
    }

    /// Goes to a page and keeps it.
    pub(super) fn turn_to_page(&mut self, page: usize, work: &crate::work::Work) {
        self.read_on(page);
        (self.page, self.jump) = (page, true);
        self.go(work, move |b| async move { b.go(page as f64).await.map(|()| true) });
    }

    /// A finger or the mouse on pages of pictures: it moves an enlarged page or a strip, else a pull aside turns.
    pub(super) fn move_pictures(&mut self, dx: f32, dy: f32) -> bool {
        let (w, h) = self.arranged.size;
        if w <= self.area.w + 0.5 && h <= self.area.h + 0.5 {
            return false;
        }
        self.pan = (self.pan.0 + dx, self.pan.1 + dy);
        self.hold_pictures();
        true
    }

    /// Whether a pull by this much turns the page: it was mostly sideways, far enough, and nothing moved with it.
    pub(super) fn pulled(&self, dx: f32, dy: f32) -> Option<Turn> {
        let fits = self.arranged.size.0 <= self.area.w + 0.5;
        (fits && dx.abs() > 60.0_f32.max(STILL) && dx.abs() > dy.abs())
            .then(|| if (dx < 0.0) != self.reads_from_right() { Turn::Next } else { Turn::Back })
    }
}
