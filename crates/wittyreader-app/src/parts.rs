// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 WittyWilla and contributors

//! The buttons, fields and lines of what the app draws itself: the bars around an open book, and what it says.
//! Everything has a name and a role, and everything can be reached with keys.

use witty_paint::Text;
use witty_scene::{
    Access, Action, Align, Axis, Checked, EVERYTHING, Fill, Focus, NodeId, Paint, Rect, Rgba, Role, Scene, Scroller, TextMeasure,
    TextStyle, Theme, When,
};

/// The node the parts of an open book's screen say they are of.
pub const READ: &str = "read";

/// What pressing a part does.
pub fn press(part: impl Into<String>) -> Action {
    Action::Control { node: READ.into(), part: part.into() }
}

/// The ID of a part.
pub fn id(part: &str) -> NodeId {
    NodeId::of(&format!("{READ}/{part}"))
}

/// How a button looks and what it says of itself.
#[derive(Clone, Copy, Default)]
pub struct How {
    /// It is on: a tool in the hand, a panel that is open.
    pub on: Option<bool>,
    /// It is the one to press.
    pub main: bool,
    /// Its words start at its left.
    pub left: bool,
    /// It does away with something.
    pub danger: bool,
}

/// Draws into a scene, in reading order.
pub struct Draw<'a> {
    /// The scene.
    pub scene: &'a mut Scene,
    /// The letters.
    pub text: &'a mut Text,
    /// The colours.
    pub theme: &'a Theme,
    /// How large words are.
    pub size: f32,
    /// What is drawn from now on is in this scroller.
    pub scroller: Option<usize>,
    order: u32,
}

impl<'a> Draw<'a> {
    /// Starts drawing.
    pub fn new(scene: &'a mut Scene, text: &'a mut Text, theme: &'a Theme, size: f32) -> Self {
        Self { scene, text, theme, size, scroller: None, order: 0 }
    }

    /// The next place in the order of focus, in a group arrows go along.
    pub fn focus(&mut self, group: &str) -> Focus {
        self.order += 1;
        Focus { order: self.order, group: (!group.is_empty()).then(|| group.to_owned()) }
    }

    fn key(part: &str) -> String {
        format!("{READ}/{part}")
    }

    /// A surface, which also keeps what is under it from being pressed by eye alone.
    pub fn surface(&mut self, part: &str, rect: Rect, corner: f32) {
        let paint = Paint::Box { fill: Fill::Solid(self.theme.card), radius: corner, border: Some((1.0, self.theme.border)) };
        self.scene.push(&Self::key(part), rect, self.scroller, paint).action = Some(press("nothing"));
    }

    /// How wide and high words are within a width.
    pub fn measure(&mut self, words: &str, style: &TextStyle, width: f32) -> (f32, f32) {
        let size = self.text.measure(words, style, width);
        (size.width, size.height)
    }

    /// Words, and how high they turned out.
    pub fn words(&mut self, part: &str, rect: Rect, words: &str, style: TextStyle, role: Role) -> f32 {
        let high = self.measure(words, &style, rect.w).1;
        let rect = Rect::new(rect.x, rect.y, rect.w, high);
        let node = self.scene.push(&Self::key(part), rect, self.scroller, Paint::Text { text: words.into(), style });
        node.access = Some(Access::new(role, words));
        high
    }

    /// How wide a button with these words is.
    pub fn wide(&mut self, label: &str) -> f32 {
        let style = TextStyle::new(self.size, self.theme.text);
        (self.measure(label, &style, 10_000.0).0 + self.size * 1.6).ceil()
    }

    /// A button.
    pub fn button(&mut self, part: &str, group: &str, rect: Rect, label: &str, how: How) {
        let on = how.on == Some(true) || how.main;
        let (ground, ink) = if on { (self.theme.accent, self.theme.on_accent) } else { (self.theme.card, self.theme.text) };
        let ink = if how.danger { self.theme.danger } else { ink };
        let border = (!on && !how.left).then_some((1.0, self.theme.border));
        let focus = self.focus(group);
        let node = self.scene.push(
            &Self::key(part),
            rect,
            self.scroller,
            Paint::Box { fill: Fill::Solid(ground), radius: self.size * 0.5, border },
        );
        (node.focus, node.action) = (Some(focus), Some(press(part)));
        let access = Access::new(Role::Button, label);
        node.access = Some(match how.on {
            Some(on) => Access::new(Role::Switch, label).checked(Checked::from(on)),
            None => access,
        });
        let over = Rgba(self.theme.text.0).with_opacity(0.08);
        let hover = self.scene.push(
            &format!("{READ}/{part}/over"),
            rect,
            self.scroller,
            Paint::Box { fill: Fill::Solid(over), radius: self.size * 0.5, border: None },
        );
        hover.when = When::Hovered(id(part));
        let mut style = TextStyle::new(self.size, ink);
        style.align = if how.left { Align::Start } else { Align::Center };
        let inset = self.size * 0.6;
        let inner = Rect::new(rect.x + inset, rect.y, rect.w - 2.0 * inset, rect.h);
        let high = self.measure(label, &style, inner.w).1;
        let place = Rect::new(inner.x, rect.y + (rect.h - high) / 2.0, inner.w, high);
        self.scene.push(&format!("{READ}/{part}/words"), place, self.scroller, Paint::Text { text: label.into(), style });
    }

    /// A row of a list: a title, and a line under it. It gives how high it is.
    pub fn row(&mut self, part: &str, rect: Rect, title: &str, under: &str, mark: Option<Rgba>) -> f32 {
        let (size, edge) = (self.size, self.size * 0.7);
        let start = rect.x + edge + if mark.is_some() { size * 0.8 } else { 0.0 };
        let wide = rect.right() - edge - start;
        let (one, two) = (TextStyle::new(size, self.theme.text).lines(3), TextStyle::new(size * 0.85, self.theme.text_secondary).lines(2));
        let first = self.measure(title, &one, wide).1;
        let second = if under.is_empty() { 0.0 } else { self.measure(under, &two, wide).1 + 2.0 };
        let high = first + second + edge * 1.4;
        let whole = Rect::new(rect.x, rect.y, rect.w, high);
        let focus = self.focus("list");
        let node = self.scene.push(&Self::key(part), whole, self.scroller, Paint::None);
        (node.focus, node.action) = (Some(focus), Some(press(part)));
        let said = if under.is_empty() { title.to_owned() } else { format!("{title}. {under}") };
        node.access = Some(Access::new(Role::Button, said));
        let over = Fill::Solid(self.theme.text.with_opacity(0.08));
        let hover = self.scene.push(
            &format!("{READ}/{part}/over"),
            whole,
            self.scroller,
            Paint::Box { fill: over, radius: size * 0.4, border: None },
        );
        hover.when = When::Hovered(id(part));
        if let Some(colour) = mark {
            let bar = Rect::new(rect.x + edge, rect.y + edge * 0.7, 4.0, first + second);
            self.scene.push(
                &format!("{READ}/{part}/mark"),
                bar,
                self.scroller,
                Paint::Box { fill: Fill::Solid(colour), radius: 2.0, border: None },
            );
        }
        let y = rect.y + edge * 0.7;
        self.scene.push(
            &format!("{READ}/{part}/title"),
            Rect::new(start, y, wide, first),
            self.scroller,
            Paint::Text { text: title.into(), style: one },
        );
        if !under.is_empty() {
            let place = Rect::new(start, y + first + 2.0, wide, second);
            self.scene.push(&format!("{READ}/{part}/under"), place, self.scroller, Paint::Text { text: under.into(), style: two });
        }
        high
    }

    /// A field words are typed into. Return does its action.
    pub fn field(&mut self, part: &str, rect: Rect, label: &str, hint: &str, value: &str, enter: &str) {
        let focus = self.focus("");
        let paint =
            Paint::Box { fill: Fill::Solid(self.theme.background), radius: self.size * 0.4, border: Some((1.0, self.theme.border)) };
        let many = rect.h > self.size * 4.0;
        let node = self.scene.push(&Self::key(part), rect, self.scroller, paint);
        (node.focus, node.action) = (Some(focus), Some(press(enter)));
        node.access = Some(Access::new(if many { Role::TextField } else { Role::SearchField }, label).value(value));
        let edge = self.size * 0.6;
        let inner = Rect::new(rect.x + edge, rect.y + edge, rect.w - 2.0 * edge, rect.h - 2.0 * edge);
        let lines = if many { (inner.h / (self.size * 1.45)).floor().max(1.0) as usize } else { 1 };
        let mut style = TextStyle::new(self.size, if value.is_empty() { self.theme.text_secondary } else { self.theme.text });
        // What is typed now is at the end, so the start goes when there is too much.
        let mut shown = value;
        style.max_lines = 1000;
        while !shown.is_empty() {
            let size = self.text.measure(shown, &style, if many { inner.w } else { 100_000.0 });
            if if many { size.lines as usize <= lines } else { size.width <= inner.w } {
                break;
            }
            let cut = shown.char_indices().nth((shown.chars().count() / 20).max(1)).map_or(shown.len(), |(i, _)| i);
            shown = &shown[cut..];
        }
        style.max_lines = lines;
        let words = if value.is_empty() { hint } else { shown };
        self.scene.push(&format!("{READ}/{part}/words"), inner, self.scroller, Paint::Text { text: words.into(), style });
        let last = shown.rsplit('\n').next().unwrap_or_default();
        let (wide, high) =
            if shown.is_empty() { (0.0, self.size * 1.3) } else { self.measure(shown, &TextStyle { max_lines: 1000, ..style }, inner.w) };
        let end = if many && high > self.size * 1.6 { self.measure(last, &style, 100_000.0).0 % inner.w } else { wide };
        let line = self.size * 1.3;
        let caret = Rect::new(inner.x + end.min(inner.w) + 1.0, inner.y + (high - line).max(0.0), 2.0, line);
        let node = self.scene.push(
            &format!("{READ}/{part}/caret"),
            caret,
            self.scroller,
            Paint::Box { fill: Fill::Solid(self.theme.accent), radius: 1.0, border: None },
        );
        node.when = When::Focused(id(part));
    }

    /// What is drawn from now on is in a list that scrolls down, until [`ends`](Self::ends).
    pub fn scrolls(&mut self, part: &str, rect: Rect, before: Option<&Scene>) {
        let this = id(part);
        let offset = before.and_then(|b| b.scrollers.iter().find(|s| s.id == this)).map_or(0.0, |s| s.offset);
        self.scene.scrollers.push(Scroller {
            id: this,
            parent: None,
            viewport: rect,
            axis: Axis::Vertical,
            content: rect.h,
            offset,
            margin: self.size * 2.0,
            reversed: false,
            covers: EVERYTHING,
        });
        self.scroller = Some(self.scene.scrollers.len() - 1);
    }

    /// The list is this high.
    pub fn ends(&mut self, high: f32) {
        if let Some(s) = self.scroller.take().and_then(|i| self.scene.scrollers.get_mut(i)) {
            s.content = high.max(s.viewport.h);
            s.offset = s.offset.clamp(0.0, s.content - s.viewport.h);
        }
    }
}

/// Something said for a moment, at the foot of the window.
pub fn toast(scene: &mut Scene, text: &mut Text, theme: &Theme, size: f32, words: &str, bad: bool) {
    let style = TextStyle::new(size, theme.text).lines(5).centered();
    let room = (scene.size.0 - 48.0).clamp(80.0, 620.0);
    let took = text.measure(words, &style, room);
    let (w, h) = (took.width.min(room) + size * 2.4, took.height + size * 1.4);
    let rect = Rect::new((scene.size.0 - w) / 2.0, scene.size.1 - h - size * 4.5, w, h);
    let edge = if bad { theme.danger } else { theme.border };
    let paint = Paint::Box { fill: Fill::Solid(theme.card), radius: size * 0.7, border: Some((1.5, edge)) };
    scene.push("toast", rect, None, paint).access = Some(Access::new(if bad { Role::Alert } else { Role::Status }, words));
    let inner = Rect::new(rect.x + size * 1.2, rect.y + size * 0.7, w - size * 2.4, took.height);
    scene.push("toast/words", inner, None, Paint::Text { text: words.into(), style });
}

/// Files are held over the window: where they go when they are let go.
pub fn drop_here(scene: &mut Scene, text: &mut Text, theme: &Theme, size: f32, files: usize) {
    let (w, h) = scene.size;
    let shade = Paint::Box { fill: Fill::Solid(theme.background.with_opacity(0.85)), radius: 0.0, border: None };
    scene.push("drop", Rect::new(0.0, 0.0, w, h), None, shade);
    let ring = Paint::Box { fill: Fill::Solid(theme.accent.with_opacity(0.08)), radius: size, border: Some((3.0, theme.accent)) };
    scene.push("drop/ring", Rect::new(16.0, 16.0, w - 32.0, h - 32.0), None, ring);
    let words = if files == 1 { "Let go to add it to your library" } else { "Let go to add them to your library" };
    let style = TextStyle::new(size * 1.6, theme.text).bold().lines(3).centered();
    let high = text.measure(words, &style, w - 80.0).height;
    let node = scene.push("drop/words", Rect::new(40.0, (h - high) / 2.0, w - 80.0, high), None, Paint::Text { text: words.into(), style });
    node.access = Some(Access::new(Role::Status, words));
}

/// A screen with nothing but words on it: the app starts, or can't.
pub fn message(size: (f32, f32), text: &mut Text, theme: &Theme, letters: f32, title: &str, words: &str) -> Scene {
    let mut scene = Scene::new(title, size, theme);
    let wide = (size.0 - 48.0).clamp(80.0, 560.0);
    let x = (size.0 - wide) / 2.0;
    let (one, two) = (
        TextStyle::new(letters * 1.7, theme.text).bold().lines(3).centered(),
        TextStyle::new(letters, theme.text_secondary).lines(20).centered(),
    );
    let (a, b) = (text.measure(title, &one, wide).height, text.measure(words, &two, wide).height);
    let y = ((size.1 - a - b - letters) / 2.0).max(24.0);
    scene.push("title", Rect::new(x, y, wide, a), None, Paint::Text { text: title.into(), style: one }).access =
        Some(Access::new(Role::Heading, title));
    if !words.is_empty() {
        let node = scene.push("words", Rect::new(x, y + a + letters, wide, b), None, Paint::Text { text: words.into(), style: two });
        node.access = Some(Access::new(Role::Status, words));
    }
    scene
}
