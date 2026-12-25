// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 WittyWilla and contributors

//! Where pages that are pictures stand: one, two as a book lies open, or all under each other; as wide, as
//! high or as whole as the person asked. Only numbers, so it is the same for every window.

use crate::choices::{Fit, Layout};

/// A page in the window: which, and where, from the top left of the room for pages before it is scrolled.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Leaf {
    /// The page, from 0.
    pub page: usize,
    /// Across.
    pub x: f32,
    /// Down.
    pub y: f32,
    /// Its width.
    pub w: f32,
    /// Its height.
    pub h: f32,
}

/// The pages that are laid out, and how far they go.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Arranged {
    /// The pages.
    pub leaves: Vec<Leaf>,
    /// How wide and high it all is. Larger than the room: it is moved about or scrolled.
    pub size: (f32, f32),
}

/// The room between two pages that are under each other.
pub const GAP: f32 = 8.0;
/// The shape of a page whose own isn't known yet: that of most paper.
pub const USUAL: f32 = 0.707;

/// Which layout a window has: `Auto` is two pages when it is wide, else one.
pub fn chosen(layout: Layout, w: f32, h: f32) -> Layout {
    match layout {
        Layout::Auto if w >= 840.0 && w >= h * 1.2 => Layout::Two,
        Layout::Auto => Layout::One,
        other => other,
    }
}

/// The first page of the pair a page is in. The cover stands alone, and pairs follow it.
pub fn pair(page: usize) -> usize {
    if page == 0 { 0 } else { page - (page - 1) % 2 }
}

/// The pages that are shown beside `page`, in reading order.
pub fn spread(page: usize, pages: usize) -> Vec<usize> {
    let first = pair(page);
    let count = if first == 0 { 1 } else { 2 };
    (first..(first + count).min(pages)).collect()
}

/// The page one turn on or back from `page`, or none when there is none.
pub fn turned(layout: Layout, page: usize, pages: usize, on: bool) -> Option<usize> {
    if pages == 0 {
        return None;
    }
    if layout == Layout::Two {
        let first = pair(page);
        if on {
            let next = if first == 0 { 1 } else { first + 2 };
            (next < pages).then_some(next)
        } else {
            (first > 0).then(|| pair(first - 1))
        }
    } else if on {
        (page + 1 < pages).then_some(page + 1)
    } else {
        page.checked_sub(1)
    }
}

/// The size a page of a shape has in a room.
fn fitted(aspect: f32, room: (f32, f32), fit: Fit) -> (f32, f32) {
    let aspect = if aspect.is_finite() && aspect > 0.01 && aspect < 100.0 { aspect } else { USUAL };
    let (w, h) = (room.0.max(1.0), room.1.max(1.0));
    let width = match fit {
        Fit::Page => w.min(h * aspect),
        Fit::Width => w,
        Fit::Height => h * aspect,
    };
    (width, width / aspect)
}

/// Lays out one page, or the two of a spread. `aspect` says a page's width over its height, and
/// `right_to_left` puts the first page of a pair on the right.
pub fn pages(
    layout: Layout,
    fit: Fit,
    page: usize,
    total: usize,
    room: (f32, f32),
    right_to_left: bool,
    aspect: impl Fn(usize) -> f32,
) -> Arranged {
    if total == 0 {
        return Arranged::default();
    }
    let page = page.min(total - 1);
    let mut shown = if layout == Layout::Two { spread(page, total) } else { vec![page] };
    if right_to_left {
        shown.reverse();
    }
    let each = (room.0 / shown.len() as f32, room.1);
    let sizes: Vec<(f32, f32)> = shown.iter().map(|p| fitted(aspect(*p), each, fit)).collect();
    let wide: f32 = sizes.iter().map(|s| s.0).sum();
    let high = sizes.iter().map(|s| s.1).fold(0.0, f32::max);
    let size = (wide.max(room.0), high.max(room.1));
    let mut x = (size.0 - wide) / 2.0;
    let leaves = shown
        .iter()
        .zip(&sizes)
        .map(|(p, (w, h))| {
            let leaf = Leaf { page: *p, x, y: (size.1 - h) / 2.0, w: *w, h: *h };
            x += w;
            leaf
        })
        .collect();
    Arranged { leaves, size }
}

/// All pages under each other. Width is what a strip is read with, so `Page` is as `Width` but never wider
/// than a page is comfortable.
pub fn strip(fit: Fit, total: usize, room: (f32, f32), aspect: impl Fn(usize) -> f32) -> Arranged {
    let widest = match fit {
        Fit::Width => room.0,
        Fit::Page => room.0.min(900.0),
        Fit::Height => room.0.min(room.1 * USUAL),
    };
    let mut y = 0.0;
    let leaves: Vec<Leaf> = (0..total)
        .map(|page| {
            let a = aspect(page);
            let a = if a.is_finite() && a > 0.01 { a } else { USUAL };
            let leaf = Leaf { page, x: (room.0 - widest) / 2.0, y, w: widest, h: widest / a };
            y += leaf.h + GAP;
            leaf
        })
        .collect();
    Arranged { size: (room.0, (y - GAP).max(room.1)), leaves }
}

/// The page that has the middle of the upper part of the window, when a strip is scrolled this far.
pub fn at(strip: &Arranged, scrolled: f32, high: f32) -> usize {
    let line = scrolled + high / 3.0;
    let past = strip.leaves.partition_point(|l| l.y <= line);
    strip.leaves.get(past.saturating_sub(1)).map_or(0, |l| l.page)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cover_is_alone_and_pairs_follow() {
        assert_eq!((spread(0, 6), spread(2, 6), spread(5, 6)), (vec![0], vec![1, 2], vec![5]));
        assert_eq!(turned(Layout::Two, 0, 6, true), Some(1));
        assert_eq!(turned(Layout::Two, 2, 6, true), Some(3));
        assert_eq!(turned(Layout::Two, 3, 6, false), Some(1));
        assert_eq!(turned(Layout::Two, 1, 6, false), Some(0));
        assert_eq!(turned(Layout::Two, 5, 6, true), None);
        assert_eq!(turned(Layout::One, 0, 1, true), None);
    }

    #[test]
    fn a_pair_read_from_the_right_has_its_first_page_there() {
        let a = pages(Layout::Two, Fit::Page, 1, 4, (1000.0, 600.0), true, |_| 0.5);
        assert_eq!(a.leaves.iter().map(|l| l.page).collect::<Vec<_>>(), [2, 1]);
        assert_eq!((a.leaves[0].w, a.leaves[0].h, a.size), (300.0, 600.0, (1000.0, 600.0)));
        assert_eq!(a.leaves[1].x, 500.0);
    }

    #[test]
    fn a_page_as_wide_as_the_window_is_scrolled_and_a_strip_knows_its_page() {
        let a = pages(Layout::One, Fit::Width, 0, 1, (600.0, 400.0), false, |_| 0.5);
        assert_eq!(a.size, (600.0, 1200.0));
        let s = strip(Fit::Width, 3, (500.0, 400.0), |_| 1.0);
        assert_eq!((s.size.1, at(&s, 0.0, 400.0), at(&s, 508.0, 400.0), at(&s, 9999.0, 400.0)), (1516.0, 0, 1, 2));
    }
}
