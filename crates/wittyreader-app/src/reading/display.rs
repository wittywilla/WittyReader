// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 WittyWilla and contributors

//! What the person chooses about how a book is shown: the layout, the fit of pictures, the side it is read
//! from, the colours of the page and its light. Also the light itself, over the page.

use super::{Around, Asks, Reading};
use crate::parts::{Draw, How as Looks};
use witty_scene::{Fill, Paint, Rect, Rgba, Role, Scene};
use wittyreader::choices::{self, Fit, Layout, Paper, Side};

const LAYOUTS: [(&str, &str, Layout); 4] = [
    ("auto", "Automatic", Layout::Auto),
    ("one", "One page", Layout::One),
    ("two", "Two pages", Layout::Two),
    ("scroll", "Scrolling", Layout::Scroll),
];
const FITS: [(&str, &str, Fit); 3] = [("page", "Whole page", Fit::Page), ("width", "Width", Fit::Width), ("height", "Height", Fit::Height)];
const SIDES: [(&str, &str, Side); 3] =
    [("book", "As the book says", Side::Book), ("left", "Left to right", Side::Left), ("right", "Right to left", Side::Right)];
const PAPERS: [(&str, &str, Paper); 5] = [
    ("theme", "Like the app", Paper::Theme),
    ("white", "White", Paper::White),
    ("sepia", "Sepia", Paper::Sepia),
    ("night", "Night", Paper::Night),
    ("black", "Black", Paper::Black),
];
const LETTERS: [(&str, &str); 5] =
    [("serif", "Serif"), ("plain", "Plain"), ("narrow", "Narrow"), ("even", "Typewriter"), ("own", "Book's own")];
/// How much a step of the light is.
const STEP: f32 = 0.1;

impl Reading {
    pub(super) fn paper_name(&self) -> &'static str {
        PAPERS.iter().find(|(.., p)| *p == self.light.paper).map_or("theme", |(n, ..)| n)
    }

    /// The name of the layout that was chosen.
    pub(super) fn layout_name(&self) -> &'static str {
        LAYOUTS.iter().find(|(.., l)| *l == self.how.layout).map_or("auto", |(n, ..)| n)
    }

    /// The colour of the page where no page is.
    pub(super) fn ground(&self, a: &Around<'_>) -> Rgba {
        match self.light.paper.colours() {
            Some([[r, g, b], ..]) => Rgba([r, g, b, 255]),
            None => a.skin.window.background,
        }
    }

    /// The look and the theme words are drawn with, in the colours of the page that was chosen.
    pub(super) fn papered(&self, a: &Around<'_>) -> (witty_app::Look, std::sync::Arc<witty_screens::scene::Theme>) {
        let mut look = a.look.clone();
        let mut theme = a.theme.clone();
        if let Some([bg, fg, faint]) = self.light.paper.colours() {
            // A colour is red, green, blue and how much it covers, in one number.
            let colour = |[r, g, b]: [u8; 3]| witty_screens::scene::Colour(u32::from_be_bytes([r, g, b, 255]));
            for (token, value) in [("bg", bg), ("bg2", bg), ("bg3", bg), ("fg", fg), ("fg2", faint), ("fg3", faint)] {
                theme.colours.insert(token.into(), colour(value));
            }
            theme.colours.insert("accentText".into(), colour(if self.light.paper.dark() { [126, 182, 255] } else { [0, 88, 208] }));
            look.dark = self.light.paper.dark();
        }
        let theme = std::sync::Arc::new(theme);
        look.wears = Some(theme.clone());
        (look, theme)
    }

    /// The light over the page: it lies on the pages only, never on what is around them.
    pub(super) fn veil(&self, scene: &mut Scene, over: Rect) {
        for (n, [r, g, b, a]) in self.light.veils().into_iter().enumerate() {
            scene.push(
                &format!("read/veil/{n}"),
                over,
                None,
                Paint::Box { fill: Fill::Solid(Rgba([r, g, b, a])), radius: 0.0, border: None },
            );
        }
    }

    /// The panel of choices.
    pub(super) fn display(&mut self, d: &mut Draw<'_>, r: Rect, y: f32, before: Option<&Scene>) {
        let (size, edge) = (d.size, d.size);
        d.scrolls("panel/list", Rect::new(r.x, y, r.w, (r.bottom() - y).max(1.0)), before);
        let mut at = 0.0;
        let width = r.w - edge * 2.0;
        let group = |d: &mut Draw<'_>, at: &mut f32, name: &str, all: Vec<(String, &str, bool)>| {
            let style = d.theme.strong(size * 0.9, d.theme.text_secondary);
            *at += d.words(&format!("choice/{name}"), Rect::new(edge, *at, width, 0.0), name, style, Role::Heading) + size * 0.3;
            let mut x = edge;
            for (part, label, on) in all {
                let wide = d.wide(label);
                if x + wide > edge + width && x > edge {
                    (x, *at) = (edge, *at + d.tall(2.9) + size * 0.4);
                }
                d.button(&part, name, Rect::new(x, *at, wide, d.tall(2.9)), label, Looks { on: Some(on), ..Looks::default() });
                x += wide + size * 0.4;
            }
            *at += d.tall(2.9) + size * 0.9;
        };
        let pictures = self.pictures();
        // A narrow window of words has no room for two pages beside each other.
        let wide = pictures || self.wide;
        let layouts = LAYOUTS.iter().filter(|(.., v)| wide || *v != Layout::Two);
        let layouts = layouts.map(|(n, l, v)| (format!("layout/{n}"), *l, self.how.layout == *v)).collect();
        group(d, &mut at, "Pages", layouts);
        if pictures {
            let fits = FITS.iter().map(|(n, l, v)| (format!("fit/{n}"), *l, self.how.fit == *v)).collect();
            group(d, &mut at, "Fit", fits);
            let sides = SIDES.iter().map(|(n, l, v)| (format!("side/{n}"), *l, self.how.side == *v)).collect();
            group(d, &mut at, "Read", sides);
        }
        let papers = PAPERS.iter().map(|(n, l, v)| (format!("paper/{n}"), *l, self.light.paper == *v)).collect();
        group(d, &mut at, if self.comic { "Color around the pages" } else { "Page colors" }, papers);
        if !pictures {
            let now = serde_json::to_value(self.letters.letters).ok().and_then(|v| v.as_str().map(str::to_owned)).unwrap_or_default();
            // The book's own are there to choose where it brings some. Another book is set as a printed one then.
            let own = self.book.own_letters();
            let offered = LETTERS.iter().filter(|(n, _)| own || *n != "own");
            let letters =
                offered.map(|(n, l)| (format!("letters/{n}"), *l, now == *n || (!own && now == "own" && *n == "serif"))).collect();
            group(d, &mut at, "Letters", letters);
        }
        for (name, part, value) in [("Brightness", "bright", self.light.brightness), ("Warmth", "warm", self.light.warmth)] {
            let style = d.theme.strong(size * 0.9, d.theme.text_secondary);
            let words = format!("{name}: {}%", (value * 100.0).round() as i32);
            at += d.words(&format!("choice/{part}"), Rect::new(edge, at, width, 0.0), &words, style, Role::Status) + size * 0.3;
            let less = d.wide("Less");
            d.button(&format!("{part}/less"), part, Rect::new(edge, at, less, d.tall(2.9)), "Less", Looks::default());
            d.called(&format!("{part}/less"), &format!("Less {}", name.to_lowercase()));
            let more = d.wide("More");
            d.button(&format!("{part}/more"), part, Rect::new(edge + less + size * 0.4, at, more, d.tall(2.9)), "More", Looks::default());
            d.called(&format!("{part}/more"), &format!("More {}", name.to_lowercase()));
            at += d.tall(2.9) + size * 0.9;
        }
        d.ends(at + edge);
    }

    /// A choice was made in the panel. None: the part isn't one of its.
    pub(super) fn choose(&mut self, name: &str, which: &str) -> Option<Asks> {
        let step = |v: f32, up: bool, least: f32| (((v + if up { STEP } else { -STEP }) * 10.0).round() / 10.0).clamp(least, 1.0);
        match name {
            "layout" => {
                self.how.layout = LAYOUTS.iter().find(|(n, ..)| *n == which)?.2;
                (self.zoom, self.jump, self.paired, self.paired_for) = (1.0, true, false, None);
                self.pan = (0.0, 0.0);
                self.own_how = true;
            }
            "fit" => {
                self.how.fit = FITS.iter().find(|(n, ..)| *n == which)?.2;
                (self.zoom, self.jump, self.own_how) = (1.0, true, true);
            }
            "side" => {
                self.how.side = SIDES.iter().find(|(n, ..)| *n == which)?.2;
                (self.jump, self.own_how) = (true, true);
            }
            "paper" => self.light.paper = PAPERS.iter().find(|(n, ..)| *n == which)?.2,
            "bright" => self.light.brightness = step(self.light.brightness, which == "more", choices::DIMMEST),
            "warm" => self.light.warmth = step(self.light.warmth, which == "more", 0.0),
            "letters" => return Some(Asks::Letters(which.to_owned())),
            _ => return None,
        }
        Some(Asks::Keep)
    }
}
