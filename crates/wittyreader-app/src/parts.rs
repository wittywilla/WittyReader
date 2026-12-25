// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 WittyWilla and contributors

//! The buttons, fields and lines of what the app draws itself: the bars around an open book, and what it says.
//! Everything has a name and a role, and everything can be reached with keys.

use witty_page::app_theme;
use witty_paint::Text;
use witty_scene::{
    Access, Action, Align, Axis, Checked, EVERYTHING, Fill, Focus, NodeId, Paint, Rect, Rgba, Role, Scene, Scroller, TextMeasure,
    TextStyle, Theme, When,
};
use witty_screens::scene as screens;

/// The node the parts of an open book's screen say they are of.
pub const READ: &str = "read";

/// The least a finger presses without missing, in points.
pub const FINGER: f32 = 44.0;

/// What pressing a part does.
pub fn press(part: impl Into<String>) -> Action {
    Action::Control { node: READ.into(), part: part.into() }
}

/// The ID of a part.
pub fn id(part: &str) -> NodeId {
    NodeId::of(&format!("{READ}/{part}"))
}

/// What the app's own parts are drawn with. Every colour, corner and weight is the theme's, by the roles the shared
/// components have in it, so these parts look like the pages around them in every Look and theme.
#[derive(Clone, Debug)]
pub struct Skin {
    /// The colours the window itself has.
    pub window: Theme,
    pub card: Rgba,
    pub border: Rgba,
    pub text: Rgba,
    pub text_secondary: Rgba,
    /// Accent as something filled, and what is on it.
    pub accent: Rgba,
    pub on_accent: Rgba,
    /// Accent as words.
    pub accent_text: Rgba,
    pub accent_hover: Rgba,
    /// What is chosen: its ground, its line and its words.
    pub selected: Rgba,
    pub selected_line: Rgba,
    pub danger: Rgba,
    pub danger_tint: Rgba,
    pub hover: Rgba,
    pub pressed: Rgba,
    /// The line around what can be pressed, and around what is typed into.
    pub outline: Rgba,
    pub field_line: Rgba,
    pub hint: Rgba,
    /// The empty part of a bar.
    pub track: Rgba,
    /// What is under a dialog.
    pub scrim: Rgba,
    /// Corners.
    pub button: f32,
    pub field: f32,
    pub row: f32,
    pub sheet: f32,
    pub dialog: f32,
    /// How heavy words that stand out are, and headings.
    pub strong: u16,
    pub heading: u16,
}

impl Skin {
    /// A theme's.
    pub fn of(theme: &screens::Theme) -> Self {
        let colour = |token: &str| Rgba(theme.colour(token).parts());
        let role = |component: &str, role: &str| Rgba(theme.role(component, role).parts());
        let corner = |token: &str| theme.shape.get(token).copied().unwrap_or_default();
        let weight = |name: &str, usual: u16| theme.weights.get(name).copied().unwrap_or(usual);
        Self {
            window: app_theme(theme),
            card: role("Button", "surface"),
            border: colour("border"),
            text: role("Button", "text"),
            text_secondary: role("ListItem", "secondaryText"),
            accent: role("Button", "accent"),
            on_accent: role("Button", "onAccent"),
            accent_text: colour("accentText"),
            accent_hover: role("Button", "accentHover"),
            selected: role("ListItem", "selected"),
            selected_line: colour("accentLine"),
            danger: role("Button", "danger"),
            danger_tint: role("Button", "dangerTint"),
            hover: role("Button", "hover"),
            pressed: role("Button", "pressed"),
            outline: role("Button", "outline"),
            field_line: role("SearchBox", "fieldOutline"),
            hint: role("SearchBox", "hintText"),
            track: role("ListItem", "progressTrack"),
            scrim: colour("overlay"),
            button: corner("button"),
            field: corner("field"),
            row: corner("row"),
            sheet: corner("sheet"),
            dialog: corner("dialog"),
            strong: weight("strong", 600),
            heading: weight("heading", 700),
        }
    }

    /// Words that stand out.
    pub fn strong(&self, size: f32, colour: Rgba) -> TextStyle {
        TextStyle { weight: self.strong, ..TextStyle::new(size, colour) }
    }

    /// A heading.
    pub fn title(&self, size: f32) -> TextStyle {
        TextStyle { weight: self.heading, ..TextStyle::new(size, self.text) }
    }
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
    /// It has no line around it: one of many in a bar.
    pub flat: bool,
    /// How far in its words begin, where a dot of color stands before them.
    pub dot: f32,
}

/// Draws into a scene, in reading order.
pub struct Draw<'a> {
    /// The scene.
    pub scene: &'a mut Scene,
    /// The letters.
    pub text: &'a mut Text,
    /// The colours.
    pub theme: &'a Skin,
    /// How large words are.
    pub size: f32,
    /// What is drawn from now on is in this scroller.
    pub scroller: Option<usize>,
    order: u32,
}

impl<'a> Draw<'a> {
    /// Starts drawing.
    pub fn new(scene: &'a mut Scene, text: &'a mut Text, theme: &'a Skin, size: f32) -> Self {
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
        (self.measure(label, &style, 10_000.0).0 + self.size * 1.6).ceil().max(FINGER)
    }

    /// How high something that is pressed is: this many times the size of the words, and never too low for a finger.
    pub fn tall(&self, of: f32) -> f32 {
        (self.size * of).max(FINGER)
    }

    /// What a part looks like under the pointer, and while it is pressed.
    fn states(&mut self, part: &str, rect: Rect, corner: f32, over: Rgba) {
        for (name, colour, when) in [("over", over, When::Hovered(id(part))), ("down", self.theme.pressed, When::Pressed(id(part)))] {
            let paint = Paint::Box { fill: Fill::Solid(colour), radius: corner, border: None };
            self.scene.push(&format!("{READ}/{part}/{name}"), rect, self.scroller, paint).when = when;
        }
    }

    /// A button.
    pub fn button(&mut self, part: &str, group: &str, rect: Rect, label: &str, how: How) {
        let t = self.theme;
        // What is on has the shared tint of what is chosen, and the one to press the accent.
        let (ground, ink, line) = match how {
            How { main: true, .. } => (t.accent, t.on_accent, None),
            How { on: Some(true), .. } => (t.selected, t.text, Some((1.0, t.selected_line))),
            How { flat: true, .. } => (Rgba([t.card.0[0], t.card.0[1], t.card.0[2], 0]), t.text, None),
            How { danger: true, .. } => (t.card, t.danger, Some((1.0, t.outline))),
            How { left: true, .. } => (t.card, t.text, None),
            _ => (t.card, t.text, Some((1.0, t.outline))),
        };
        let focus = self.focus(group);
        let paint = Paint::Box { fill: Fill::Solid(ground), radius: t.button, border: line };
        let node = self.scene.push(&Self::key(part), rect, self.scroller, paint);
        (node.focus, node.action) = (Some(focus), Some(press(part)));
        node.access = Some(match how.on {
            Some(on) => Access::new(Role::Switch, label).checked(Checked::from(on)),
            None => Access::new(Role::Button, label),
        });
        let over = if how.main {
            t.accent_hover
        } else if how.danger {
            t.danger_tint
        } else {
            t.hover
        };
        self.states(part, rect, t.button, over);
        // One that only has a sign is named with `called`.
        if label.is_empty() {
            return;
        }
        let mut style = TextStyle::new(self.size, ink);
        style.align = if how.left { Align::Start } else { Align::Center };
        let inset = self.size * 0.6;
        let inner = Rect::new(rect.x + inset + how.dot, rect.y, rect.w - 2.0 * inset - how.dot, rect.h);
        let high = self.measure(label, &style, inner.w).1;
        let place = Rect::new(inner.x, rect.y + (rect.h - high) / 2.0, inner.w, high);
        self.scene.push(&format!("{READ}/{part}/words"), place, self.scroller, Paint::Text { text: label.into(), style });
    }

    /// What a part is called where its own words say too little to someone who only hears them.
    pub fn called(&mut self, part: &str, name: &str) {
        let this = id(part);
        if let Some(access) = self.scene.nodes.iter_mut().find(|n| n.id == this).and_then(|n| n.access.as_mut()) {
            access.label = name.to_owned();
        }
    }

    /// The row of a list the person is at: it is marked as what is chosen is.
    pub fn row_here(&mut self, part: &str, rect: Rect, title: &str, under: &str) -> f32 {
        let from = self.scene.nodes.len();
        let high = self.row(part, rect, title, under, None);
        let paint =
            Paint::Box { fill: Fill::Solid(self.theme.selected), radius: self.theme.row, border: Some((1.0, self.theme.selected_line)) };
        let node = &mut self.scene.nodes[from];
        node.paint = paint;
        if let Some(access) = &mut node.access {
            access.selected = true;
        }
        high
    }

    /// A row of a list: a title, and a line under it. It gives how high it is.
    pub fn row(&mut self, part: &str, rect: Rect, title: &str, under: &str, mark: Option<Rgba>) -> f32 {
        let (size, edge, over) = (self.size, self.size * 0.55, self.size * 0.7);
        let start = rect.x + edge + if mark.is_some() { size * 0.8 } else { 0.0 };
        let wide = rect.right() - edge - start;
        let (one, two) =
            (self.theme.strong(size, self.theme.text).lines(3), TextStyle::new(size * 0.9, self.theme.text_secondary).lines(4));
        let first = self.measure(title, &one, wide).1;
        let second = if under.is_empty() { 0.0 } else { self.measure(under, &two, wide).1 + 2.0 };
        let high = self.tall(0.0).max(first + second + over * 2.0);
        let whole = Rect::new(rect.x, rect.y, rect.w, high);
        let focus = self.focus("list");
        let node = self.scene.push(&Self::key(part), whole, self.scroller, Paint::None);
        (node.focus, node.action) = (Some(focus), Some(press(part)));
        let said = if under.is_empty() { title.to_owned() } else { format!("{title}. {under}") };
        node.access = Some(Access::new(Role::Button, said));
        self.states(part, whole, self.theme.row, self.theme.hover);
        if let Some(colour) = mark {
            let bar = Rect::new(rect.x + edge, rect.y + over, 4.0, first + second);
            self.scene.push(
                &format!("{READ}/{part}/mark"),
                bar,
                self.scroller,
                Paint::Box { fill: Fill::Solid(colour), radius: 2.0, border: None },
            );
        }
        let y = rect.y + if under.is_empty() { (high - first) / 2.0 } else { over };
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
        let paint = Paint::Box { fill: Fill::Solid(self.theme.card), radius: self.theme.field, border: Some((1.0, self.theme.field_line)) };
        let many = rect.h > self.size * 4.0;
        let node = self.scene.push(&Self::key(part), rect, self.scroller, paint);
        (node.focus, node.action) = (Some(focus), Some(press(enter)));
        node.access = Some(Access::new(if many { Role::TextField } else { Role::SearchField }, label).value(value));
        let edge = self.size * 0.6;
        // One line of words stands in the middle of its field, many begin at its top.
        let over = if many { edge } else { ((rect.h - self.size * 1.3) / 2.0).max(0.0) };
        let inner = Rect::new(rect.x + edge, rect.y + over, rect.w - 2.0 * edge, rect.h - 2.0 * over);
        let lines = if many { (inner.h / (self.size * 1.45)).floor().max(1.0) as usize } else { 1 };
        let mut style = TextStyle::new(self.size, if value.is_empty() { self.theme.hint } else { self.theme.text });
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
pub fn toast(scene: &mut Scene, text: &mut Text, theme: &Skin, size: f32, words: &str, bad: bool) {
    let style = TextStyle::new(size, theme.text).lines(5).centered();
    let room = (scene.size.0 - 48.0).clamp(80.0, 620.0);
    let took = text.measure(words, &style, room);
    let (w, h) = (took.width.min(room) + size * 2.4, took.height + size * 1.4);
    let rect = Rect::new((scene.size.0 - w) / 2.0, scene.size.1 - h - size * 4.5, w, h);
    let edge = if bad { theme.danger } else { theme.border };
    let paint = Paint::Box { fill: Fill::Solid(theme.card), radius: theme.sheet, border: Some((1.0, edge)) };
    scene.push("toast", rect, None, paint).access = Some(Access::new(if bad { Role::Alert } else { Role::Status }, words));
    let inner = Rect::new(rect.x + size * 1.2, rect.y + size * 0.7, w - size * 2.4, took.height);
    scene.push("toast/words", inner, None, Paint::Text { text: words.into(), style });
}

/// Files are held over the window: where they go when they are let go.
pub fn drop_here(scene: &mut Scene, text: &mut Text, theme: &Skin, size: f32, files: usize) {
    let (w, h) = scene.size;
    let shade = Paint::Box { fill: Fill::Solid(theme.scrim), radius: 0.0, border: None };
    scene.push("drop", Rect::new(0.0, 0.0, w, h), None, shade);
    let ring = Paint::Box { fill: Fill::Solid(theme.card), radius: theme.dialog, border: Some((2.0, theme.accent)) };
    scene.push("drop/ring", Rect::new(16.0, 16.0, w - 32.0, h - 32.0), None, ring);
    let words = if files == 1 { "Let go to add it to your library" } else { "Let go to add them to your library" };
    let style = theme.title(size * 1.6).lines(3).centered();
    let high = text.measure(words, &style, w - 80.0).height;
    let node = scene.push("drop/words", Rect::new(40.0, (h - high) / 2.0, w - 80.0, high), None, Paint::Text { text: words.into(), style });
    node.access = Some(Access::new(Role::Status, words));
}

/// A screen with nothing but words on it: the app starts, or can't.
pub fn message(size: (f32, f32), text: &mut Text, theme: &Skin, letters: f32, title: &str, words: &str) -> Scene {
    let mut scene = Scene::new(title, size, &theme.window);
    let wide = (size.0 - 48.0).clamp(80.0, 560.0);
    let x = (size.0 - wide) / 2.0;
    let (one, two) = (theme.title(letters * 1.7).lines(3).centered(), TextStyle::new(letters, theme.text_secondary).lines(20).centered());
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_theme_has_all_that_the_parts_are_drawn_with() {
        for id in witty_screens::themes::built_in_ids() {
            let skin = Skin::of(&screens::Theme::named(id).unwrap());
            for (name, c) in [
                ("card", skin.card),
                ("text", skin.text),
                ("accent", skin.accent),
                ("on accent", skin.on_accent),
                ("accent words", skin.accent_text),
                ("chosen", skin.selected),
                ("danger", skin.danger),
                ("hover", skin.hover),
                ("pressed", skin.pressed),
                ("outline", skin.outline),
                ("field", skin.field_line),
                ("track", skin.track),
                ("scrim", skin.scrim),
            ] {
                assert_ne!(c.0[3], 0, "{id} has no colour for {name}");
            }
        }
    }
}
