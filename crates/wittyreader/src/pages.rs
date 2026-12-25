// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 WittyWilla and contributors

//! The app's own pages: the library, series and authors, a book, every note, the folders and the settings. They
//! are SDUI pages, laid out by the renderer every Witty app shares, so they look the same on every system and
//! wear every Look and theme.

use crate::{
    library::{Shelf, Shown},
    notes::{self, Note},
    server::Step,
};
use serde_json::{Value, json};
use std::{collections::BTreeMap, path::Path, sync::OnceLock};
use witty_app::{
    BookStyle,
    server::{Known, Remote},
};
use witty_screens::{
    Action, Control, Document, Each, EnumOption, Facet, Item, ItemAction, Menu, ModuleSet, ModuleUi, NavItem, Navigation, Page, Props,
    PropsExt, RenderContext, Resolver, Section, SectionItems, SourceError, SourceRequest, SourceResult, Viewport,
    catalogue::{self, CommandSpec, SourceSpec},
    profile_for, render, render_navigation, render_section, shell_for,
};

/// What the app's own sources and commands start with.
pub const APP: &str = "wittyreader";
/// The library.
pub const LIBRARY: &str = "/page/wittyreader-library";
/// The first start.
pub const WELCOME: &str = "/page/wittyreader-welcome";
/// The settings.
pub const SETTINGS: &str = "/page/wittyreader-settings";
/// Every note.
pub const NOTES: &str = "/page/wittyreader-notes";
/// The person's server.
pub const SERVER: &str = "/page/wittyreader-server";
/// Reading aloud.
pub const VOICE: &str = "/page/wittyreader-voice";

const SOURCES: [&str; 15] = [
    "colours",
    "reading",
    "books",
    "groups",
    "notes",
    "about-book",
    "folders",
    "settings",
    "look",
    "facts",
    "credits",
    "voice",
    "server",
    "server-books",
    "about-remote",
];
const COMMANDS: [&str; 29] = [
    "exportBookFile",
    "colours",
    "addFiles",
    "addFolder",
    "removeFolder",
    "rescan",
    "remove",
    "reveal",
    "exportNotes",
    "exportBook",
    "backup",
    "importNotes",
    "importTheme",
    "set",
    "start",
    "openNote",
    "hear",
    "serverFind",
    "serverPair",
    "serverCancel",
    "serverLeave",
    "serverSync",
    "serverMore",
    "serverRead",
    "serverGet",
    "serverStop",
    "serverDrop",
    "serverAdd",
    "serverUse",
];

/// Who a page is drawn for: the window, and what the person asked of their system.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Seen {
    /// The window's size.
    pub size: (f32, f32),
    /// The form of the device: `desktop`, `tablet` or `phone`, as the window's size makes it.
    pub form: String,
    /// The language.
    pub locale: String,
    /// Nothing moves that doesn't have to.
    pub reduce_motion: bool,
}

fn unescape(s: &str) -> String {
    percent_encoding::percent_decode_str(s).decode_utf8_lossy().into_owned()
}

/// Takes an address apart: its path, and what is in its query.
pub fn split(route: &str) -> (&str, BTreeMap<String, String>) {
    let (path, query) = route.split_once('?').unwrap_or((route, ""));
    let pairs = query.split('&').filter(|p| !p.is_empty()).map(|p| p.split_once('=').unwrap_or((p, "")));
    (path, pairs.map(|(k, v)| (unescape(k), unescape(v))).collect())
}

/// An address with these values in its query.
pub fn address(path: &str, query: &[(&str, &str)]) -> String {
    let pairs: Vec<String> =
        query.iter().filter(|(_, v)| !v.is_empty()).map(|(k, v)| format!("{k}={}", witty_api::rt::escape(v))).collect();
    if pairs.is_empty() { path.into() } else { format!("{path}?{}", pairs.join("&")) }
}

/// A book's own page.
pub fn book(key: &str) -> String {
    address("/page/wittyreader-book", &[("key", key)])
}

/// A book of the server's.
pub fn remote(id: &str) -> String {
    address("/page/wittyreader-remote", &[("id", id)])
}

/// The address of a cover of the server's, for the whole app.
fn far_picture(id: &str) -> String {
    if id.is_empty() { String::new() } else { format!("/far/{}", witty_api::rt::escape(id)) }
}

/// The cover of the server's an address is of.
pub fn far_cover(address: &str) -> Option<String> {
    address.strip_prefix("/far/").map(unescape)
}

/// A book, open.
pub fn read(key: &str) -> String {
    format!("/read/{key}")
}

fn props(v: Value) -> Props {
    match v {
        Value::Object(m) => m,
        _ => Props::new(),
    }
}

fn section(id: &str, component: &str, p: Value) -> Section {
    Section { id: id.into(), component: component.into(), props: props(p), ..Section::default() }
}

fn filled(id: &str, component: &str, p: Value, source: &str) -> Section {
    Section { source: props(json!({"type": format!("{APP}.{source}")})), ..section(id, component, p) }
}

fn row(id: &str, parts: Vec<Section>) -> Section {
    Section { children: parts, ..section(id, "Stack", json!({"direction": "row", "gap": "m", "wrap": true})) }
}

fn button(id: &str, label: &str, icon: &str, op: &str, main: bool) -> Section {
    let variant = if main { "primary" } else { "secondary" };
    section(id, "Button", json!({"label": label, "icon": icon, "op": format!("{APP}:{op}"), "variant": variant}))
}

fn text(id: &str, words: &str) -> Section {
    section(id, "Text", json!({"text": words, "format": "plain"}))
}

fn command(op: &str) -> Action {
    Action::command(format!("{APP}:{op}"), "")
}

fn asked(mut action: Action, question: String) -> Action {
    action.confirm = question;
    action
}

fn line(id: &str, icon: &str, title: &str, subtitle: &str, action: Option<Action>) -> Item {
    Item {
        id: id.into(),
        kind: "view".into(),
        icon: icon.into(),
        title: title.into(),
        subtitle: subtitle.into(),
        action,
        ..Item::default()
    }
}

/// A row with a control that is kept as soon as it changes.
fn set(name: &str, title: &str, subtitle: &str, control: Control) -> Item {
    let control = Control { name: name.into(), save: Some(command("set")), ..control };
    Item { control: Some(control), ..line(name, "", title, subtitle, None) }
}

fn option(value: &str, label: &str) -> EnumOption {
    EnumOption { value: value.into(), label: label.into(), ..EnumOption::default() }
}

fn percent(b: &Shown) -> String {
    if b.done || b.reached >= 1.0 {
        "Finished".into()
    } else if b.reached > 0.0 {
        format!("{} % read", ((b.reached * 100.0).round() as i64).clamp(1, 99))
    } else {
        "Not started".into()
    }
}

fn format_name(format: &str) -> &'static str {
    match format {
        "pdf" => "PDF",
        "comic" => "Comic",
        _ => "Book",
    }
}

fn card(b: &Shown, action: Action) -> Item {
    let mut item = Item {
        id: b.key.clone(),
        kind: "book".into(),
        title: b.title.clone(),
        subtitle: if b.author.is_empty() { format_name(b.format).into() } else { b.author.clone() },
        year: b.year,
        progress: if b.reached >= 1.0 { 0.0 } else { b.reached },
        watched: b.done || b.reached >= 1.0,
        icon: if b.format == "comic" { "comic" } else { "book" }.into(),
        dim: b.missing,
        action: Some(action),
        ..Item::default()
    };
    if b.missing {
        item.trailing = "Not found".into();
    }
    // Under a title stands who wrote it: what kind of book it is is then said beside it.
    if !b.author.is_empty() {
        item.badges = vec![format_name(b.format).into()];
    }
    if !b.picture.is_empty() {
        item.images.insert("poster".into(), b.picture.clone());
    }
    item
}

/// The copies of the server in use.
fn used(shelf: &Shelf) -> impl Iterator<Item = &crate::kept::Copy> {
    let server = shelf.kept.server.as_ref().map(|k| k.id.as_str()).unwrap_or_default();
    shelf.kept.copies.iter().filter(move |c| c.server == server)
}

fn far_card(shelf: &Shelf, b: &Remote) -> Item {
    let here = used(shelf).any(|c| c.id == b.id);
    let mut item = Item {
        id: b.id.clone(),
        kind: "book".into(),
        title: b.title.clone(),
        subtitle: match shelf.far.getting.get(&b.id) {
            Some(percent) => format!("On its way, {percent} %"),
            None if here => "On this device".into(),
            None => String::new(),
        },
        year: b.year.unwrap_or_default(),
        watched: b.read,
        icon: if b.kind == "comic" { "comic" } else { "book" }.into(),
        action: Some(Action::navigate(remote(&b.id))),
        ..Item::default()
    };
    if !b.cover.is_empty() {
        item.images.insert("poster".into(), far_picture(&b.cover));
    }
    item
}

/// The page of the server, as it stands.
fn server_page(shelf: &Shelf) -> Vec<Section> {
    let far = &shelf.far;
    let mut s = Vec::new();
    if !far.problem.is_empty() {
        s.push(section("problem", "Notice", json!({"tone": "danger", "title": "That didn't work", "text": far.problem})));
    }
    let busy = |words: &str| section("busy", "Notice", json!({"tone": "info", "title": words}));
    let known = |k: &Known| format!("{} at {}", if k.name.is_empty() { "A WittyMediaServer" } else { &k.name }, k.address);
    match &far.step {
        Step::Out => {
            s.push(text(
                "lead",
                "Read the books of your own WittyMediaServer here, also when you are away from it. The app only talks to the server you name, and it never asks for your password: you approve it at the server.",
            ));
            if far.busy {
                s.push(busy("Looking for it…"));
            }
            s.push(filled("address", "List", json!({}), "server"));
            if far.adding {
                s.push(row("tools", vec![button("cancel", "Cancel", "close", "serverCancel", false)]));
            }
        }
        Step::Found(k) => {
            s.push(section("found", "Notice", json!({"tone": "success", "title": known(k), "text": "Is this your server? The short key below is shown in its settings too: the two are the same when nobody is in between."})));
            s.push(section("key", "Code", json!({"text": k.fingerprint, "label": "The server's key"})));
            if far.busy {
                s.push(busy("Asking for a code…"));
            }
            s.push(row(
                "tools",
                vec![
                    button("pair", "Connect", "plug", "serverPair", true),
                    button("cancel", "Not this one", "close", "serverCancel", false),
                ],
            ));
        }
        Step::Code(k, p) => {
            let words = format!(
                "Sign in to {} in a browser or its app, and approve this code there as a new device. This page goes on by itself.",
                known(k)
            );
            s.push(text("lead", &words));
            s.push(section("code", "Code", json!({"text": p.code, "label": "Code"})));
            if let Some(pin) = &p.pin {
                s.push(section("pin", "Code", json!({"text": pin, "label": "PIN, if you are asked for one"})));
            }
            s.push(row("tools", vec![button("cancel", "Cancel", "close", "serverCancel", false)]));
        }
        Step::Lost(k) => {
            let words = "Copies that are here can be read until they run out. Connect again to renew them, to get others and to keep your place the same.";
            s.push(section(
                "lost",
                "Notice",
                json!({"tone": "warning", "title": format!("You are signed out of {}", known(k)), "text": words}),
            ));
            if far.busy {
                s.push(busy("Asking for a code…"));
            }
            s.push(row("tools", vec![button("pair", "Connect again", "plug", "serverPair", true)]));
            s.push(filled("rows", "List", json!({}), "server"));
        }
        Step::In(_) => {
            s.push(section("search", "SearchBox", json!({"placeholder": "Title", "target": "books", "minLength": 1})));
            s.push(section("filter", "FilterBar", json!({"target": "books", "fields": ["kind"], "sorts": [], "showCount": false})));
            if far.busy && far.books.is_empty() {
                s.push(busy("Asking the server…"));
            }
            let none = if far.busy { "" } else { "The server has no book like that." };
            s.push(filled("books", "Grid", json!({"cardStyle": "book", "emptyText": none}), "server-books"));
            if far.next.is_some() {
                s.push(row("on", vec![button("more", "Show more", "plus", "serverMore", false)]));
            }
            s.push(filled("rows", "List", json!({"title": "This server"}), "server"));
        }
    }
    s
}

fn page_of(shelf: &Shelf, id: &str, params: &BTreeMap<String, String>) -> Option<Page> {
    let given = |k: &str| params.get(k).map_or("", String::as_str);
    let empty = shelf.books.is_empty() && shelf.folders.is_empty();
    let add = || {
        row(
            "add",
            vec![button("files", "Add files", "plus", "addFiles", empty), button("folder", "Add a folder", "folder", "addFolder", false)],
        )
    };
    let (title, icon, sections) = match id.strip_prefix("wittyreader-")? {
        "library" if empty => {
            let words = "Add books, PDFs and comics, or a folder of them. They stay where they are on this device, and nothing is sent anywhere. You can also drop files on this window.";
            ("Library".into(), "book", vec![text("lead", words), add()])
        }
        "library" => {
            let group = [("series", given("series")), ("author", given("author"))].into_iter().find(|(_, v)| !v.is_empty());
            let mut s = Vec::new();
            if group.is_none() && given("search").is_empty() {
                s.push(filled("reading", "Shelf", json!({"title": "Continue reading", "cardStyle": "book"}), "reading"));
                s.push(add());
            }
            s.push(section("search", "SearchBox", json!({"placeholder": "Title, author or series", "target": "books", "minLength": 1})));
            let orders = json!([
                {"value": "read", "label": "Recently read", "descFirst": true},
                {"value": "new", "label": "Recently added", "descFirst": true},
                {"value": "name", "label": "Title"},
                {"value": "writer", "label": "Author"},
                {"value": "place", "label": "Place in its series"},
            ]);
            s.push(section(
                "filter",
                "FilterBar",
                json!({"target": "books", "fields": ["format", "state"], "sorts": [], "ownSorts": orders, "showCount": false}),
            ));
            s.push(filled("books", "Grid", json!({"cardStyle": "book", "emptyText": "No book here is like that."}), "books"));
            (group.map_or("Library", |(_, name)| name).to_owned(), "book", s)
        }
        "shelf" => {
            let tab = |id: &str, label: &str, none: &str| {
                let list = Section {
                    source: props(json!({"type": format!("{APP}.groups"), "by": id})),
                    ..section(&format!("{id}-list"), "List", json!({"emptyText": none}))
                };
                Section { children: vec![list], ..section(id, "Tab", json!({"label": label})) }
            };
            let tabs = vec![
                tab("series", "Series", "None of your books says which series it is in."),
                tab("author", "Authors", "None of your books says who wrote it."),
            ];
            (
                "Series and authors".into(),
                "collection",
                vec![Section { children: tabs, ..section("by", "Tabs", json!({"default": "series"})) }],
            )
        }
        "notes" => {
            let tools = vec![
                button("export", "Export as Markdown", "share", "exportNotes", false),
                button("colours", "Colour meanings", "settings", "colours", false),
                button("backup", "Save a backup", "share", "backup", false),
                button("import", "Bring in notes", "plus", "importNotes", false),
            ];
            let s = vec![
                row("tools", tools),
                section(
                    "search",
                    "SearchBox",
                    json!({"placeholder": "Words of a quote, a note or a title", "target": "notes", "minLength": 1}),
                ),
                section(
                    "filter",
                    "FilterBar",
                    json!({"target": "notes", "fields": ["what", "colour", "written", "of"], "sorts": [], "showCount": false}),
                ),
                filled(
                    "notes",
                    "List",
                    json!({"emptyText": "Nothing is written here yet. Highlights, notes, bookmarks and drawings you make in a book are listed on this page."}),
                    "notes",
                ),
            ];
            ("Notes".into(), "list", s)
        }
        "book" => {
            let b = shelf.book(given("key"))?;
            let mut s = vec![section("header", "DetailHeader", json!({"actions": [], "facts": ["year"]}))];
            if b.missing {
                let words = format!("{} isn't there now. Plug in its drive or put the file back, and it opens again.", b.file.display());
                s.push(section("missing", "Notice", json!({"tone": "warning", "title": "The file can't be found", "text": words})));
            }
            s.push(filled("facts", "List", json!({"title": "About this file"}), "about-book"));
            if shelf.notes.iter().any(|n| n.key == b.key) {
                s.push(row(
                    "out",
                    vec![
                        button("markdown", "Export these notes as Markdown", "share", "exportBook", false),
                        button("json", "Save them as a file for another device", "share", "exportBookFile", false),
                    ],
                ));
            }
            s.push(filled("notes", "List", json!({"title": "Your notes", "emptyText": "Nothing is written in this one yet."}), "notes"));
            (b.title.clone(), "book", s)
        }
        "folders" => {
            let s = vec![
                text("lead", "The app looks through these folders, and sees new files on its own. It never moves, changes or deletes one."),
                row(
                    "tools",
                    vec![
                        button("add", "Add a folder", "plus", "addFolder", true),
                        button("again", "Look again", "history", "rescan", false),
                    ],
                ),
                filled("folders", "List", json!({"emptyText": "There is no folder yet."}), "folders"),
            ];
            ("Folders".into(), "folder", s)
        }
        "settings" => ("Settings".into(), "settings", vec![filled("rows", "List", json!({}), "settings")]),
        "look" => {
            let s = vec![
                filled("rows", "List", json!({}), "look"),
                row("tools", vec![button("bring", "Bring in a theme", "plus", "importTheme", false)]),
                text("why", "A theme is a ZIP file that sets colours, sizes and letters. Nothing in one can run."),
            ];
            ("How it looks".into(), "settings", s)
        }
        "colours" => {
            let s = vec![
                text("lead", "Say what each colour of a highlight is for. It is shown where you choose a colour, and in your notes."),
                filled("rows", "List", json!({}), "colours"),
            ];
            ("Highlight colours".into(), "settings", s)
        }
        "voice" => {
            let s = vec![
                text("lead", "Books are read aloud by the voices of this device. The app sends nothing anywhere for it."),
                filled("rows", "List", json!({}), "voice"),
                row("tools", vec![button("hear", "Hear it", "play", "hear", false)]),
            ];
            ("Reading aloud".into(), "mic", s)
        }
        "server" => ("Your server".into(), "devices", server_page(shelf)),
        "remote" => {
            let id = given("id");
            let title = Data { shelf, params }.remote()?.title;
            let mut s = vec![section("header", "DetailHeader", json!({"actions": [], "facts": ["year"]}))];
            if let Some(percent) = shelf.far.getting.get(id) {
                let words = format!("On its way, {percent} %");
                s.push(section("way", "Notice", json!({"tone": "info", "title": words, "text": "You can go on using the app."})));
            }
            s.push(filled("facts", "List", json!({"title": "About this book"}), "about-remote"));
            (title, "book", s)
        }
        "welcome" => {
            let s = vec![
                text(
                    "lead",
                    "Books, PDFs and comics from this device, with your notes in them. Everything stays here: there is no account, and nothing is sent anywhere unless you connect a server of your own.",
                ),
                filled("rows", "List", json!({"title": "How should it look?"}), "look"),
                row("start", vec![button("start", "Start", "book", "start", true)]),
            ];
            ("Welcome to WittyReader".into(), "book", s)
        }
        "about" => ("About WittyReader".into(), "info", vec![filled("rows", "List", json!({}), "facts")]),
        "credits" => {
            let none = "This build wasn't packed, so it has no list of its parts.";
            ("What it is made with".into(), "info", vec![filled("parts", "List", json!({"emptyText": none}), "credits")])
        }
        "licence" => {
            let e = shelf.credits.get(params.get("of")?.parse::<usize>().ok()?)?;
            let from = format!("{}\n{}", e.license, e.source);
            let mut s = vec![text("what", &from)];
            s.extend(e.offer.as_ref().map(|offer| text("offer", offer)));
            s.push(text("text", &e.text));
            (format!("{} {}", e.name, e.version), "info", s)
        }
        _ => return None,
    };
    Some(Page { id: id.into(), kind: "custom".into(), title, icon: icon.into(), sections, ..Page::default() })
}

/// The pages of the menu.
fn places() -> &'static [Page] {
    static PLACES: OnceLock<Vec<Page>> = OnceLock::new();
    PLACES.get_or_init(|| {
        let page = |id: &str, title: &str, icon: &str| Page {
            id: format!("{APP}-{id}"),
            kind: "custom".into(),
            title: title.into(),
            icon: icon.into(),
            ..Page::default()
        };
        vec![
            page("library", "Library", "book"),
            page("shelf", "Series and authors", "collection"),
            page("notes", "Notes", "list"),
            page("folders", "Folders", "folder"),
            page("server", "Your server", "devices"),
        ]
    })
}

fn parts() -> &'static ModuleSet {
    static PARTS: OnceLock<ModuleSet> = OnceLock::new();
    PARTS.get_or_init(|| {
        let source = |s: &&str| SourceSpec {
            kind: format!("{APP}.{s}"),
            label: (*s).into(),
            yields: vec!["view".into(), "book".into()],
            ..SourceSpec::default()
        };
        ModuleSet::new(vec![ModuleUi {
            sdui: witty_screens::VERSION,
            module: APP.into(),
            sources: SOURCES.iter().map(source).collect(),
            commands: COMMANDS
                .iter()
                .map(|c| CommandSpec { op: format!("{APP}:{c}"), label: (*c).into(), ..CommandSpec::default() })
                .collect(),
            ..ModuleUi::default()
        }])
    })
}

/// What a page is filled from.
struct Data<'a> {
    shelf: &'a Shelf,
    params: &'a BTreeMap<String, String>,
}

fn fits(words: &str, of: &[&str]) -> bool {
    let of = of.join(" ").to_lowercase();
    words.to_lowercase().split_whitespace().all(|w| of.contains(w))
}

impl Data<'_> {
    fn given(&self, k: &str) -> &str {
        self.params.get(k).map_or("", String::as_str)
    }

    fn books(&self) -> Vec<Item> {
        let (words, format, state) = (self.given("search"), self.given("format"), self.given("state"));
        let (series, author) = (self.given("series"), self.given("author"));
        let state_of = |b: &Shown| {
            if b.done || b.reached >= 1.0 {
                "finished"
            } else if b.reached > 0.0 {
                "started"
            } else {
                "new"
            }
        };
        let mut found: Vec<&Shown> = self
            .shelf
            .books
            .iter()
            .filter(|b| words.is_empty() || fits(words, &[&b.title, &b.author, &b.series]))
            .filter(|b| (format.is_empty() || b.format == format) && (state.is_empty() || state_of(b) == state))
            .filter(|b| (series.is_empty() || b.series == series) && (author.is_empty() || b.author == author))
            .collect();
        let name = |b: &Shown| (b.title.to_lowercase(), b.key.clone());
        found.sort_by_cached_key(|b| name(b));
        let usual = if series.is_empty() { "read" } else { "place" };
        let sort = Some(self.given("sort")).filter(|s| !s.is_empty()).unwrap_or(usual);
        let down = match self.given("desc") {
            "1" | "true" => true,
            "0" | "false" => false,
            _ => matches!(sort, "read" | "new"),
        };
        match sort {
            "read" => found.sort_by_key(|b| b.opened.or(b.added)),
            "new" => found.sort_by_key(|b| b.added),
            "writer" => found.sort_by_cached_key(|b| b.author.to_lowercase()),
            "place" => {
                found.sort_by(|a, b| a.series.cmp(&b.series).then(a.number.unwrap_or(f64::MAX).total_cmp(&b.number.unwrap_or(f64::MAX))))
            }
            _ => {}
        }
        if down {
            found.reverse();
        }
        found.into_iter().map(|b| card(b, Action::navigate(book(&b.key)))).collect()
    }

    fn reading(&self) -> Vec<Item> {
        let mut found: Vec<&Shown> =
            self.shelf.books.iter().filter(|b| b.opened.is_some() && !b.missing && !b.done && b.reached < 1.0).collect();
        found.sort_by_key(|b| std::cmp::Reverse(b.opened));
        found.into_iter().take(12).map(|b| Item { subtitle: percent(b), ..card(b, Action::navigate(read(&b.key))) }).collect()
    }

    fn groups(&self, by: &str) -> Vec<Item> {
        let mut found: BTreeMap<(String, &str), usize> = BTreeMap::new();
        for b in &self.shelf.books {
            let name = if by == "series" { &b.series } else { &b.author };
            if !name.is_empty() {
                *found.entry((name.to_lowercase(), name)).or_default() += 1;
            }
        }
        let count = |n: usize| if n == 1 { "1 book".to_owned() } else { format!("{n} books") };
        found
            .into_iter()
            .map(|((_, name), n)| Item {
                trailing: count(n),
                ..line(name, "collection", name, "", Some(Action::navigate(address(LIBRARY, &[(by, name)]))))
            })
            .collect()
    }

    fn notes(&self) -> Vec<Item> {
        let key = self.given("key");
        let one = |n: &Note| {
            let m = &n.mark;
            let quote = if m.quote.trim().is_empty() { notes::called(m).to_owned() } else { m.quote.trim().chars().take(300).collect() };
            let heading = if n.heading.is_empty() || n.pages { String::new() } else { format!("{}, ", n.heading) };
            let meaning = self.shelf.kept.meanings.get(n.colour()).filter(|w| !w.is_empty() && m.kind == "highlight");
            let kind = meaning.map_or_else(|| notes::called(m).to_owned(), |w| format!("{} ({w})", notes::called(m)));
            let place = format!("{kind}, {heading}{}", n.place());
            let from = if key.is_empty() { format!("{}. {place}", n.title) } else { place };
            let under = if m.note.is_empty() { from } else { format!("{}. {from}", m.note.trim()) };
            let id = format!("{}-{}", n.key, m.id);
            let mut open = command("openNote").with("key", n.key.as_str()).with("id", m.id);
            open.item.clone_from(&n.key);
            Item {
                trailing: notes::made(m).map(notes::day).unwrap_or_default(),
                ..line(&id, mark_icon(&m.kind), &quote, &under, Some(open))
            }
        };
        notes::filtered(&self.shelf.notes, self.params).into_iter().map(one).collect()
    }

    fn colours(&self) -> Vec<Item> {
        COLOURS
            .iter()
            .map(|(name, label, _)| {
                let control = Control {
                    kind: "field".into(),
                    value: Some(self.shelf.kept.meanings.get(*name).cloned().unwrap_or_default().into()),
                    placeholder: "What it means to you".into(),
                    max_length: 40,
                    ..Control::default()
                };
                set(&format!("meaning-{name}"), label, "", control)
            })
            .collect()
    }

    fn about_book(&self) -> Vec<Item> {
        let Some(b) = self.shelf.book(self.given("key")) else { return Vec::new() };
        let mut out = vec![line("format", "book", format_name(b.format), &percent(b), None)];
        if !b.series.is_empty() {
            let place = b.number.map(|n| format!("Number {n}")).unwrap_or_default();
            out.push(line("series", "collection", &b.series, &place, Some(Action::navigate(address(LIBRARY, &[("series", &b.series)])))));
        }
        if !b.author.is_empty() {
            out.push(line(
                "author",
                "collection",
                &b.author,
                "Everything by them",
                Some(Action::navigate(address(LIBRARY, &[("author", &b.author)]))),
            ));
        }
        let folder = b.file.parent().unwrap_or(Path::new("")).display().to_string();
        let name = b.file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        out.extend(self.shelf.kept.copies.iter().find(|c| c.file == b.file).map(|c| self.lasts(c)));
        let show = (!b.missing).then(|| command("reveal").with("key", b.key.as_str()));
        out.push(line("file", "folder", &name, &folder, show));
        out
    }

    /// The book of the server's the page is about: one that was listed, or a copy.
    fn remote(&self) -> Option<Remote> {
        let id = self.given("id");
        let copy = || {
            let c = used(self.shelf).find(|c| c.id == id)?;
            Some(Remote { id: c.id.clone(), title: c.title.clone(), read: c.done, ..Remote::default() })
        };
        self.shelf.far.books.iter().find(|b| b.id == id).cloned().or_else(copy)
    }

    fn about_remote(&self) -> Vec<Item> {
        let Some(b) = self.remote() else { return Vec::new() };
        let kind = if b.kind == "comic" { "Comic" } else { "Book" };
        let mut out = vec![line("kind", "book", kind, if b.read { "Finished" } else { "" }, None)];
        if let Some(c) = used(self.shelf).find(|c| c.id == b.id) {
            if !c.author.is_empty() {
                out.push(line("author", "collection", &c.author, "", None));
            }
            out.push(self.lasts(c));
        } else {
            let words = "It is brought to this device first, and can then be read without the server too.";
            out.push(line("far", "devices", "On your server", words, None));
        }
        out
    }

    /// Until when a copy can be read.
    fn lasts(&self, c: &crate::kept::Copy) -> Item {
        let now = jiff::Timestamp::now();
        let (title, words) = match c.ends.filter(|_| c.may_read(now)) {
            Some(ends) => ("A copy from your server", format!("Can be read without it until {}", notes::day(ends))),
            None => ("This copy ran out", "The server has to be asked before it opens again".into()),
        };
        line("copy", "download", title, &words, Some(Action::navigate(SERVER)))
    }

    fn server(&self) -> Vec<Item> {
        let far = &self.shelf.far;
        match &far.step {
            Step::Out => {
                let field = Control {
                    kind: "field".into(),
                    name: "address".into(),
                    value: Some("".into()),
                    placeholder: "192.168.1.20 or books.example.org".into(),
                    input: "url".into(),
                    max_length: 300,
                    save: Some(command("serverFind")),
                    ..Control::default()
                };
                vec![Item { control: Some(field), ..line("address", "", "Address of the server", "Type it and press Return", None) }]
            }
            Step::Found(_) | Step::Code(..) => Vec::new(),
            Step::In(k) | Step::Lost(k) => {
                let copies = used(self.shelf).count();
                let count = match copies {
                    0 => "No copies on this device yet".to_owned(),
                    1 => "1 copy on this device".to_owned(),
                    n => format!("{n} copies on this device"),
                };
                let question = "Sign out of this server? Its copies on this device are deleted. Your notes stay.".to_owned();
                let mut out = vec![line("who", "user", &k.person, &format!("{} at {}", k.name, k.address), None)];
                if matches!(far.step, Step::In(_)) {
                    out.push(line(
                        "copies",
                        "download",
                        &count,
                        "Renew them now, and make your places the same",
                        Some(command("serverSync")),
                    ));
                }
                out.push(line("leave", "signout", "Sign out", "", Some(asked(command("serverLeave"), question))));
                for other in &self.shelf.kept.others {
                    let title = format!("Use {}", if other.name.is_empty() { &other.address } else { &other.name });
                    let under = format!("{} at {}", other.person, other.address);
                    let to = command("serverUse").with("id", other.id.as_str());
                    out.push(line(&format!("other-{}", other.id), "devices", &title, &under, Some(to)));
                }
                if self.shelf.kept.others.len() + 1 < crate::server::MOST_SERVERS {
                    out.push(line("add", "plus", "Add another server", "", Some(command("serverAdd"))));
                }
                out
            }
        }
    }

    fn voice(&self) -> Vec<Item> {
        let kept = &self.shelf.kept.voice;
        let speed = Control {
            kind: "slider".into(),
            value: Some(json!((kept.speed * 100.0).round())),
            min: Some(50.0),
            max: Some(250.0),
            step: 10.0,
            unit: "%".into(),
            ..Control::default()
        };
        let mut out = vec![set("voiceSpeed", "Speed", "", speed)];
        // Systems have voices for dozens of languages: those of the books are asked for, and the device's own.
        let mut languages: Vec<&str> = kept.heard.iter().map(String::as_str).collect();
        if languages.is_empty() {
            languages.push("en");
        }
        for language in languages {
            let own = self.shelf.voices.iter().filter(|v| crate::library::language(&v.language) == language);
            let mut options = vec![option("", "The system's own")];
            options.extend(own.map(|v| option(&v.id, &format!("{} ({})", v.name, v.language))));
            let control = Control {
                kind: "select".into(),
                value: Some(kept.chosen.get(language).cloned().unwrap_or_default().into()),
                options,
                ..Control::default()
            };
            let title = format!("Voice for {}", crate::library::language_name(language));
            out.push(set(&format!("voice-{language}"), &title, "", control));
        }
        out
    }

    fn settings(&self) -> Vec<Item> {
        let go = |to: &str| Some(Action::navigate(to));
        let mut out = vec![
            line("folders", "folder", "Folders", "Where the app looks for books", go("/page/wittyreader-folders")),
            line("look", "settings", "How it looks", "Look and theme, and the words of books", go("/page/wittyreader-look")),
            line("voice", "mic", "Reading aloud", "The voice, and how fast", go(VOICE)),
            line("colours", "list", "Highlight colours", "What each colour means to you", go("/page/wittyreader-colours")),
            line("server", "devices", "Your server", "Read the books of a WittyMediaServer of your own", go(SERVER)),
        ];
        for (i, name) in self.shelf.modules.iter().enumerate() {
            out.push(line(&format!("module{i}"), "settings", name, "How it reads", go(&format!("/module/{i}"))));
        }
        let (copies, other) = self.shelf.storage;
        let taken = format!(
            "{} of copies from your server, {} of notes, settings and covers. Your own books stay where they are.",
            size(copies),
            size(other)
        );
        out.push(line("storage", "download", "Space this app takes", &taken, None));
        out.push(line("about", "info", "About WittyReader", "", go("/page/wittyreader-about")));
        out
    }

    fn look(&self) -> Vec<Item> {
        let kept = &self.shelf.kept;
        let select = |value: &str, options: Vec<EnumOption>| Control {
            kind: "select".into(),
            value: Some(value.into()),
            options,
            ..Control::default()
        };
        let looks = &catalogue::catalogue().experiences;
        let looks = looks.iter().map(|l| EnumOption { hint: l.tagline.clone(), ..option(&l.id, &l.name) }).collect();
        let themes =
            std::iter::once(option("", "The Look's own")).chain(self.shelf.themes.iter().map(|t| option(&t.id, &t.name))).collect();
        let size = Control {
            kind: "slider".into(),
            value: Some(json!((kept.text_size * 100.0).round())),
            min: Some(60.0),
            max: Some(250.0),
            step: 10.0,
            unit: "%".into(),
            ..Control::default()
        };
        let BookStyle { letters, margins, lines } = kept.books;
        let chosen = |v: Value| v.as_str().unwrap_or_default().to_owned();
        let of = |all: [(&str, &str); 3]| all.iter().map(|(v, l)| option(v, l)).collect::<Vec<_>>();
        let kinds = vec![
            option("serif", "With serifs"),
            option("plain", "Plain"),
            option("narrow", "Narrow"),
            option("even", "Typewriter"),
            option("own", "The book's own, where it has some"),
        ];
        vec![
            set("look", "Look", "How the pages and the menu are made", select(&kept.look, looks)),
            set("theme", "Theme", "The colours", select(&kept.theme, themes)),
            set(
                "matches",
                "Match this device",
                "Dark or light, as the system is",
                Control { kind: "switch".into(), value: Some(kept.matches.into()), ..Control::default() },
            ),
            set("textSize", "Size of the words in books", "", size),
            set("letters", "Letters of books", "", select(&chosen(json!(letters)), kinds)),
            set(
                "margins",
                "Margins of books",
                "Beside the words, and around pages that are pictures when they are wide",
                select(&chosen(json!(margins)), of([("slim", "Slim"), ("usual", "Usual"), ("wide", "Wide")])),
            ),
            set(
                "lines",
                "Space between lines",
                "",
                select(&chosen(json!(lines)), of([("close", "Close"), ("usual", "Usual"), ("open", "Open")])),
            ),
        ]
    }

    fn folders(&self) -> Vec<Item> {
        let one = |f: &crate::library::Watched| {
            let path = f.path.display().to_string();
            let n = self.shelf.books.iter().filter(|b| b.file.starts_with(&f.path)).count();
            let question = format!("Take {} out of the library? The files in it stay, and so do your notes.", f.name);
            let action = asked(command("removeFolder").with("path", path.as_str()), question);
            let trailing = if f.missing { "Not found".into() } else { format!("{n} found") };
            Item { trailing, ..line(&path, "folder", &f.name, &path, Some(action)) }
        };
        self.shelf.folders.iter().map(one).collect()
    }

    fn credits(&self) -> Vec<Item> {
        let one = |(n, e): (usize, &witty_credits::Entry)| {
            let to = address("/page/wittyreader-licence", &[("of", &n.to_string())]);
            line(&n.to_string(), "info", &format!("{} {}", e.name, e.version), &e.license, Some(Action::navigate(to)))
        };
        self.shelf.credits.iter().enumerate().map(one).collect()
    }

    fn facts(&self) -> Vec<Item> {
        let web = |url: &str| Some(Action { kind: "external".into(), url: url.into(), ..Action::default() });
        vec![
            line("version", "info", "Version", env!("CARGO_PKG_VERSION"), None),
            line("reads", "book", "Reads", &self.shelf.endings.join(", ").to_uppercase(), None),
            line("modules", "collection", "Made with", &self.shelf.modules.join(", "), None),
            line("licence", "info", "Free software", "GPL-3.0-or-later", None),
            line(
                "credits",
                "collection",
                "What it is made with",
                "Every part, and its licence",
                Some(Action::navigate("/page/wittyreader-credits")),
            ),
            line("source", "share", "Source code", env!("CARGO_PKG_REPOSITORY"), web(env!("CARGO_PKG_REPOSITORY"))),
        ]
    }
}

/// A number of bytes as people read it.
fn size(bytes: u64) -> String {
    match bytes {
        0 => "nothing".into(),
        b if b < 1_000_000 => format!("{} KB", b.div_ceil(1000)),
        b if b < 1_000_000_000 => format!("{:.1} MB", b as f64 / 1e6),
        b => format!("{:.1} GB", b as f64 / 1e9),
    }
}

fn mark_icon(kind: &str) -> &'static str {
    match kind {
        "bookmark" => "star",
        "ink" => "share",
        _ => "list",
    }
}

impl Resolver for Data<'_> {
    fn items(&self, req: &SourceRequest) -> Result<SourceResult, SourceError> {
        let kind = req.source.text("type").strip_prefix("wittyreader.").unwrap_or_default();
        let items = match kind {
            "reading" => self.reading(),
            "books" => self.books(),
            "groups" => self.groups(req.source.text("by")),
            "notes" => self.notes(),
            "colours" => self.colours(),
            "about-book" => self.about_book(),
            "folders" => self.folders(),
            "settings" => self.settings(),
            "look" => self.look(),
            "facts" => self.facts(),
            "credits" => self.credits(),
            "voice" => self.voice(),
            "server" => self.server(),
            "server-books" => self.shelf.far.books.iter().map(|b| far_card(self.shelf, b)).collect(),
            "about-remote" => self.about_remote(),
            _ => Vec::new(),
        };
        let total = items.len();
        let items: Vec<Item> = items.into_iter().skip(req.offset).take(req.limit).collect();
        Ok(SourceResult { more: req.offset + items.len() < total, total, items, ..SourceResult::default() })
    }

    fn each(&self, _: &str, _: &[String], _: usize) -> Result<Vec<Each>, SourceError> {
        Ok(Vec::new())
    }

    fn subject(&self) -> Result<Item, SourceError> {
        let act = |id: &str, label: &str, icon: &str, action: Action| ItemAction {
            id: id.into(),
            label: label.into(),
            icon: icon.into(),
            action: Some(action),
            ..ItemAction::default()
        };
        if let Some(b) = self.remote() {
            let with = |op: &str| {
                let mut c = command(op);
                c.item.clone_from(&b.id);
                c
            };
            let here = used(self.shelf).any(|c| c.id == b.id);
            let way = self.shelf.far.getting.contains_key(&b.id);
            let mut item = far_card(self.shelf, &b);
            item.actions = match (here, way) {
                (_, true) => vec![act("stop", "Stop", "close", with("serverStop"))],
                (true, _) => {
                    let question =
                        format!("Delete the copy of {} from this device? It stays on the server, and so do your notes here.", b.title);
                    vec![
                        act("read", "Read", "book", with("serverRead")),
                        act("drop", "Delete the copy", "close", asked(with("serverDrop"), question)),
                    ]
                }
                _ => vec![act("read", "Read", "book", with("serverRead")), act("get", "Keep for later", "download", with("serverGet"))],
            };
            item.action = None;
            return Ok(item);
        }
        let b = self.shelf.book(self.given("key")).ok_or(SourceError::NotFound)?;
        let with = |op: &str| command(op).with("key", b.key.as_str());
        let label = if b.done || b.reached >= 1.0 {
            "Read again"
        } else if b.reached > 0.0 {
            "Continue"
        } else {
            "Read"
        };
        let mut actions = Vec::new();
        if !b.missing {
            actions.push(act("read", label, "book", Action::navigate(read(&b.key))));
        }
        actions.push(act("export", "Export its notes", "share", with("exportBook")));
        let question = if self.shelf.kept.copies.iter().any(|c| c.file == b.file) {
            format!("Delete the copy of {} from this device? It stays on the server, and so do your notes here.", b.title)
        } else {
            format!("Take {} out of the library? Its file stays, and so do your notes.", b.title)
        };
        actions.push(act("remove", "Remove", "close", asked(with("remove"), question)));
        let mut item = card(b, Action::navigate(read(&b.key)));
        (item.actions, item.action) = (actions, None);
        Ok(item)
    }

    fn seasons(&self, _: &str) -> Result<Vec<Item>, SourceError> {
        Ok(Vec::new())
    }

    fn facets(&self, _: &str, fields: &[String]) -> Result<Vec<Facet>, SourceError> {
        let facet =
            |id: &str, label: &str, options: Vec<EnumOption>| Facet { id: id.into(), label: label.into(), options, ..Facet::default() };
        let one = |id: &String| {
            Some(match id.as_str() {
                "format" => facet(id, "Kind", vec![option("book", "Books"), option("pdf", "PDFs"), option("comic", "Comics")]),
                "kind" => facet(id, "Kind", vec![option("book", "Books"), option("comic", "Comics")]),
                "state" => {
                    facet(id, "Read", vec![option("new", "Not started"), option("started", "Started"), option("finished", "Finished")])
                }
                "what" => facet(
                    id,
                    "Type",
                    vec![option("highlight", "Highlights and notes"), option("bookmark", "Bookmarks"), option("ink", "Drawings")],
                ),
                "colour" => {
                    let named = |(colour, name, _): &(&str, &str, &str)| {
                        let meaning = self.shelf.kept.meanings.get(*colour).filter(|w| !w.is_empty());
                        option(colour, &meaning.map_or_else(|| (*name).to_owned(), |w| format!("{name}: {w}")))
                    };
                    facet(id, "Colour", COLOURS.iter().map(named).collect())
                }
                "written" => facet(id, "Words", vec![option("1", "Only with your own words")]),
                "of" => {
                    let mut books: Vec<EnumOption> = Vec::new();
                    for n in self.shelf.notes.iter() {
                        if books.last().is_none_or(|b| b.value != n.key) {
                            books.push(option(&n.key, &n.title));
                        }
                    }
                    facet(id, "Book", books)
                }
                _ => return None,
            })
        };
        Ok(fields.iter().filter_map(one).collect())
    }
}

/// The colours of highlights: how a module keeps one, what it is called, and what it looks like.
pub const COLOURS: [(&str, &str, &str); 4] =
    [("yellow", "Yellow", "#ffd60a"), ("green", "Green", "#34c759"), ("blue", "Blue", "#0a84ff"), ("pink", "Pink", "#ff375f")];

fn context<'a>(data: &'a Data<'a>, seen: &Seen) -> RenderContext<'a> {
    let viewport = Viewport { width: seen.size.0 as i64, height: seen.size.1 as i64 };
    RenderContext {
        platform: "desktop".into(),
        profile: profile_for(&seen.form, "").with_viewport(&viewport),
        viewport,
        locale: seen.locale.clone(),
        capabilities: if seen.reduce_motion { vec!["reducedMotion".into()] } else { Vec::new() },
        admin: true,
        server_name: "WittyReader".into(),
        modules: vec![APP.into()],
        params: data.params.clone(),
        resolver: Some(data),
        ui: Some(parts()),
        experience: catalogue::experience(&data.shelf.kept.look).or_else(|| catalogue::experience("lumen")),
        ..RenderContext::default()
    }
}

/// One of the app's pages, laid out for the window. `None`: there is none at this address.
pub fn page(shelf: &Shelf, route: &str, seen: &Seen) -> Option<Document> {
    let (path, params) = split(route);
    let page = page_of(shelf, path.strip_prefix("/page/")?, &params)?;
    let data = Data { shelf, params: &params };
    render(&page, &context(&data, seen)).map_err(|e| log::error!("{path} can't be drawn: {e}")).ok()
}

/// The rest of a list of a page, by the address the page says for it.
pub fn more(shelf: &Shelf, route: &str, url: &str, seen: &Seen) -> Option<SectionItems> {
    let (path, params) = split(route);
    let page = page_of(shelf, path.strip_prefix("/page/")?, &params)?;
    let (of, asked) = split(url);
    let node = of.split_once("/sections/")?.1.split('/').next()?;
    let offset = asked.get("cursor").and_then(|c| c.parse().ok()).unwrap_or(0);
    let data = Data { shelf, params: &params };
    render_section(&page, &unescape(node), offset, "", &context(&data, seen)).ok()
}

/// The app's menu.
pub fn menu(shelf: &Shelf, seen: &Seen) -> Menu {
    let params = BTreeMap::new();
    let data = Data { shelf, params: &params };
    let ctx = context(&data, seen);
    let items = places()
        .iter()
        .filter(|p| p.id != "wittyreader-server" || shelf.kept.server.is_some())
        .map(|p| NavItem { id: p.id.clone(), kind: "page".into(), page: p.id.clone(), ..NavItem::default() })
        .collect();
    let mut menu = render_navigation(&Navigation { items, ..Navigation::default() }, &|id| places().iter().find(|p| p.id == id), &[], &ctx);
    menu.shell = ctx.experience.map(|look| shell_for(look, &seen.form));
    menu
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shelf() -> Shelf {
        let book = |key: &str, title: &str, reached: f64| Shown {
            key: key.into(),
            format: "book",
            title: title.into(),
            author: "A. Nobody".into(),
            opened: (reached > 0.0).then(jiff::Timestamp::now),
            reached,
            ..Shown::default()
        };
        Shelf { books: vec![book("a", "The lamp", 0.5), book("b", "The tide", 0.0)], ..Shelf::default() }
    }

    #[test]
    fn an_address_comes_apart_as_it_was_put_together() {
        let to = address(LIBRARY, &[("series", "Lamps & tides"), ("none", "")]);
        let (path, params) = split(&to);
        assert_eq!((path, params["series"].as_str(), params.len()), (LIBRARY, "Lamps & tides", 1));
    }

    #[test]
    fn every_page_draws_with_books_and_without() {
        let seen = Seen { size: (1200.0, 800.0), form: "desktop".into(), locale: "en".into(), reduce_motion: false };
        for shelf in [shelf(), Shelf::default()] {
            for id in ["library", "shelf", "notes", "folders", "settings", "look", "voice", "server", "welcome", "about", "credits"] {
                assert!(page(&shelf, &format!("/page/wittyreader-{id}"), &seen).is_some(), "{id}");
            }
            assert!(page(&shelf, &book("z"), &seen).is_none(), "a book that isn't there has no page");
        }
        assert!(page(&shelf(), &book("a"), &seen).is_some());
        assert_eq!(menu(&shelf(), &seen).items.len(), 5);
    }

    #[test]
    fn the_server_s_page_draws_at_every_step_and_only_then_is_in_the_menu() {
        let seen = Seen { size: (400.0, 800.0), form: "phone".into(), locale: "en".into(), reduce_motion: true };
        let known = Known { address: "http://nas:9797".into(), name: "Home".into(), person: "Nobody".into(), ..Known::default() };
        let mut shelf = shelf();
        let before = menu(&shelf, &seen).items.len();
        shelf.far.books = vec![Remote { id: "7".into(), kind: "book".into(), title: "The well".into(), ..Remote::default() }];
        for step in [Step::Out, Step::Found(known.clone()), Step::Lost(known.clone()), Step::In(known.clone())] {
            shelf.far.step = step;
            for problem in ["", "It is away."] {
                shelf.far.problem = problem.into();
                assert!(page(&shelf, SERVER, &seen).is_some());
            }
        }
        assert!(page(&shelf, &remote("7"), &seen).is_some());
        assert!(page(&shelf, &remote("8"), &seen).is_none());
        shelf.kept.server = Some(known);
        assert_eq!(menu(&shelf, &seen).items.len(), before + 1);
    }

    #[test]
    fn searching_looks_at_every_word() {
        let shelf = shelf();
        let find = |words: &str| {
            let params = BTreeMap::from([("search".to_owned(), words.to_owned())]);
            Data { shelf: &shelf, params: &params }.books().len()
        };
        assert_eq!((find("nobody lamp"), find("nobody"), find("lamp tide")), (1, 2, 0));
    }
}
