// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 WittyWilla and contributors

//! The app's own pages: the library, series and authors, a book, every note, the folders and the settings. They
//! are SDUI pages, laid out by the renderer every Witty app shares, so they look the same on every system and
//! wear every Look and theme.

use crate::{
    library::{Shelf, Shown},
    notes::{self, Note},
    server::Step,
    themes::Named,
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
/// What is shown when a file can't be opened.
pub const PROBLEM: &str = "/page/wittyreader-problem";
/// The settings.
pub const SETTINGS: &str = "/page/wittyreader-settings";
/// Every note.
pub const NOTES: &str = "/page/wittyreader-notes";
/// The person's server.
pub const SERVER: &str = "/page/wittyreader-server";
/// What takes up space.
pub const STORAGE: &str = "/page/wittyreader-storage";
/// The theme the person makes: the one the app wears.
pub const THEME: &str = "/page/wittyreader-theme";
/// Reading aloud.
pub const VOICE: &str = "/page/wittyreader-voice";

const SOURCES: [&str; 22] = [
    "storage",
    "theme",
    "server-which",
    "now",
    "begin",
    "wear",
    "problem",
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
const COMMANDS: [&str; 32] = [
    "dropCopies",
    "makeTheme",
    "exportTheme",
    "removeTheme",
    "exportNotesFile",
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
];

/// Who a page is drawn for: the window, and what the person asked of their system.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Seen {
    /// The window's size.
    pub size: (f32, f32),
    /// The form of the device: `tv`, or `desktop`, `tablet` or `phone`, as the window's size makes it.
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
    let mut props = props(p);
    // A list that says something when nothing is in it stays on the page to say it.
    if !props.text("emptyText").is_empty() {
        props.insert("empty".into(), "message".into());
    }
    Section { id: id.into(), component: component.into(), props, ..Section::default() }
}

fn filled(id: &str, component: &str, p: Value, source: &str) -> Section {
    Section { source: props(json!({"type": format!("{APP}.{source}")})), ..section(id, component, p) }
}

fn row(id: &str, parts: Vec<Section>) -> Section {
    Section { children: parts, ..section(id, "Stack", json!({"direction": "row", "gap": "m", "wrap": true, "align": "center"})) }
}

/// Two groups beside each other, or one above the other where there is no room.
fn halves(one: Section, other: Section) -> Section {
    Section { children: vec![one, other], ..section("halves", "Split", json!({"gap": "xl", "stackBelow": "expanded"})) }
}

/// Parts of a page that belong together, closer to each other than to the rest.
fn stack(id: &str, parts: Vec<Section>) -> Section {
    Section { children: parts, ..section(id, "Stack", json!({"gap": "m"})) }
}

fn heading(id: &str, words: &str) -> Section {
    section(id, "Text", json!({"text": words, "format": "plain", "role": "heading"}))
}

/// A list with a title, of one part of what a source has.
fn part(id: &str, title: &str, source: &str, of: &str) -> Section {
    Section { source: props(json!({"type": format!("{APP}.{source}"), "of": of})), ..section(id, "List", json!({"title": title})) }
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

/// A list to choose from.
fn select(value: &str, options: Vec<EnumOption>) -> Control {
    Control { kind: "select".into(), value: Some(value.into()), options, ..Control::default() }
}

fn option(value: &str, label: &str) -> EnumOption {
    EnumOption { value: value.into(), label: label.into(), ..EnumOption::default() }
}

fn percent(b: &Shown) -> String {
    if b.done || b.reached >= 1.0 {
        "Finished".into()
    } else if b.reached > 0.0 {
        format!("{}% read", ((b.reached * 100.0).round() as i64).clamp(1, 99))
    } else {
        "Not started".into()
    }
}

/// How far a book is read, and when it was last, in a sentence.
fn stands(b: &Shown) -> String {
    let last = b.opened.map(notes::day);
    match (b.done || b.reached >= 1.0, last) {
        (true, Some(day)) => format!("You finished this book. You last opened it on {day}."),
        (true, None) => "You finished this book.".into(),
        (false, Some(day)) if b.reached > 0.0 => {
            format!("You have read {}. You last opened it on {day}.", percent(b).trim_end_matches(" read"))
        }
        _ => "You haven't started this book yet.".into(),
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

/// Whether someone is in the middle of a book.
fn is_begun(b: &Shown) -> bool {
    b.opened.is_some() && !b.missing && !b.done && b.reached < 1.0
}

/// A drawing of an open book with a ribbon where the reading stopped, for beside the book to go on with. The SDK's
/// own drawing for that place is of a film that was stopped.
fn left_open(reached: f64) -> String {
    use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};
    let mut lines = String::new();
    for (side, page) in [(74, 0), (212, 1)] {
        for n in 0..9 {
            // A paragraph ends now and then, and what is read is darker than what isn't.
            let wide = if (n + page * 4) % 5 == 3 { 62 } else { 114 };
            let read = f64::from(n + page * 9) / 18.0 < reached;
            let ink = if read { "#7a6a55" } else { "#cbbfa9" };
            lines += &format!(r#"<rect x="{side}" y="{}" width="{wide}" height="5" rx="2.5" fill="{ink}"/>"#, 84 + n * 15);
        }
    }
    let svg = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="800" height="600" viewBox="0 0 400 300"><rect width="400" height="300" fill="#3b3247"/><rect x="48" y="58" width="304" height="190" rx="8" fill="#231d2c"/><rect x="56" y="54" width="288" height="184" rx="5" fill="#e4d9c4"/><rect x="58" y="50" width="142" height="184" rx="4" fill="#f7f0e1"/><rect x="200" y="50" width="142" height="184" rx="4" fill="#f7f0e1"/><rect x="190" y="50" width="10" height="184" fill="#e9dfcb"/><rect x="200" y="50" width="6" height="184" fill="#efe6d4"/>{lines}<path d="M306 50h18v62l-9-9-9 9z" fill="#c8553d"/></svg>"##
    );
    format!("data:image/svg+xml,{}", utf8_percent_encode(&svg, NON_ALPHANUMERIC))
}

/// The copies of the server in use.
fn used(shelf: &Shelf) -> impl Iterator<Item = &crate::kept::Copy> {
    let server = shelf.kept.server.as_ref().map(|k| k.id.as_str()).unwrap_or_default();
    shelf.kept.copies.iter().filter(move |c| c.server == server)
}

/// An address as people say it, without what only programs need.
fn plain(address: &str) -> &str {
    let address = address.split_once("://").map_or(address, |(_, rest)| rest);
    address.trim_end_matches('/')
}

fn far_card(shelf: &Shelf, b: &Remote) -> Item {
    let here = used(shelf).any(|c| c.id == b.id);
    let mut item = Item {
        id: b.id.clone(),
        kind: "book".into(),
        title: b.title.clone(),
        subtitle: match shelf.far.getting.get(&b.id) {
            Some(percent) => format!("On its way, {percent}%"),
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

/// What a server is called: its name, or else its address.
fn called_server(k: &Known) -> &str {
    if k.name.is_empty() { plain(&k.address) } else { &k.name }
}

/// The address that opens a server with a code filled in, as the server's own page has it. None: another device
/// can't reach the server there.
fn code_link(k: &Known, code: &str) -> Option<String> {
    let host = plain(&k.address);
    let here = ["localhost", "127.", "[::1]"].iter().any(|h| host.starts_with(h));
    let link = format!("{}/pair#{code}", k.address.trim_end_matches('/'));
    (!here && link.starts_with("http")).then_some(link)
}

/// The page of the server, as it stands.
fn server_page(shelf: &Shelf, shelf_asked: bool) -> Vec<Section> {
    let far = &shelf.far;
    let mut s = Vec::new();
    if !far.problem.is_empty() {
        s.push(section("problem", "Notice", json!({"tone": "danger", "title": "That didn't work", "text": far.problem})));
    }
    let busy = |words: &str| section("busy", "Notice", json!({"tone": "info", "title": words}));
    let known = |k: &Known| called_server(k).to_owned();
    // With more than one server, the first thing on the page is which.
    if matches!(far.step, Step::In(_) | Step::Lost(_)) && !shelf.kept.others.is_empty() {
        s.push(filled("which", "List", json!({}), "server-which"));
    }
    match &far.step {
        Step::Out => {
            s.push(text(
                "lead",
                "Read the books on your own WittyMediaServer, even when you are away from home. This app never asks for your password: you approve it on the server.",
            ));
            if far.busy {
                s.push(busy("Looking for your server…"));
            }
            let form = section("find", "Form", json!({"submitLabel": "Find my server", "op": format!("{APP}:serverFind")}));
            s.push(Section { children: vec![filled("address", "List", json!({}), "server")], ..form });
            if far.adding {
                s.push(row("tools", vec![button("cancel", "Cancel", "close", "serverCancel", false)]));
            }
        }
        Step::Found(k) => {
            s.push(section(
                "found",
                "Notice",
                json!({"tone": "success", "title": format!("Found {}", known(k)), "text": "Make sure it is yours: your server's settings show the same key as this page."}),
            ));
            s.push(section("key", "Code", json!({"text": k.fingerprint, "label": "Key"})));
            if far.busy {
                s.push(busy("Asking for a code…"));
            }
            s.push(row(
                "tools",
                vec![
                    button("pair", "Yes, connect", "plug", "serverPair", true),
                    button("cancel", "Not this one", "close", "serverCancel", false),
                ],
            ));
        }
        Step::Code(k, p) => {
            let words = format!(
                "Open {} in a browser or its app, sign in, and approve this code as a new device. This page moves on by itself.",
                known(k)
            );
            s.push(text("lead", &words));
            let mut typed = vec![section("code", "Code", json!({"text": p.code, "label": "Code"}))];
            if let Some(pin) = &p.pin {
                typed.push(section("pin", "Code", json!({"text": pin, "label": "PIN, if you are asked for one"})));
            }
            typed.push(row("tools", vec![button("cancel", "Cancel", "close", "serverCancel", false)]));
            let typed = stack("typed", typed);
            match code_link(k, &p.code) {
                Some(link) => {
                    let label = "Or scan this with a phone that is signed in to the server";
                    s.push(halves(typed, section("scan", "QR", json!({"value": link, "label": label}))));
                }
                None => s.push(typed),
            }
        }
        Step::Lost(k) => {
            let words = "You can go on reading the copies on this device until they run out. Connect again to renew them, get more books and keep your place on every device.";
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
            s.push(stack(
                "find",
                vec![
                    section("search", "SearchBox", json!({"placeholder": "Search by title", "target": "books", "minLength": 1})),
                    section("filter", "FilterBar", json!({"target": "books", "fields": ["kind"], "sorts": [], "showCount": false})),
                ],
            ));
            if far.busy && far.books.is_empty() {
                s.push(busy("Asking the server…"));
            }
            let none = if far.busy {
                ""
            } else {
                if shelf_asked { "No book on the server matches." } else { "There are no books on this server yet." }
            };
            s.push(filled("books", "Grid", json!({"cardStyle": "book", "emptyText": none}), "server-books"));
            if far.next.is_some() {
                s.push(row("on", vec![button("more", "Show more", "plus", "serverMore", false)]));
            }
            s.push(filled("rows", "List", json!({"title": "This server"}), "server"));
        }
    }
    s
}

/// The person's own theme, when the app wears one.
fn worn_theme(shelf: &Shelf) -> Option<&Named> {
    shelf.themes.iter().find(|t| t.own && t.id == shelf.kept.theme)
}

/// `tv`: it is for a TV, where nothing is dragged, and what is begun is seen without going anywhere.
fn page_of(shelf: &Shelf, id: &str, params: &BTreeMap<String, String>, tv: bool) -> Option<Page> {
    let given = |k: &str| params.get(k).map_or("", String::as_str);
    let (title, icon, sections) = match id.strip_prefix("wittyreader-")? {
        // Nothing is on the shelf yet: what the app does, the ways to begin, and how it should look.
        "library" if shelf.books.is_empty() => {
            let lead = if shelf.folders.is_empty() {
                "Read the books, PDFs and comics on this device, and keep your place and your notes in every one."
            } else {
                "There are no books in your folders yet. New ones show up here on their own as soon as they are in a folder."
            };
            let private = if tv {
                "Your files stay where they are, and nothing leaves this device."
            } else {
                "Your files stay where they are, and nothing leaves this device. You can also drop files on this window."
            };
            let ways = Section {
                children: vec![
                    button("files", "Open a book", "book", "addFiles", true),
                    filled("begin", "List", json!({}), "begin"),
                    section("private", "Text", json!({"text": private, "format": "plain", "role": "caption"})),
                ],
                ..section("ways", "Stack", json!({"gap": "m"}))
            };
            let halves = halves(ways, filled("wear", "List", json!({"title": "How should it look?"}), "wear"));
            let title = if shelf.folders.is_empty() { "Welcome to WittyReader" } else { "Library" };
            (title.into(), "book", vec![text("lead", lead), halves])
        }
        "library" => {
            let group = [("series", given("series")), ("author", given("author"))].into_iter().find(|(_, v)| !v.is_empty());
            let mut s = Vec::new();
            let mut tools = Vec::new();
            if group.is_none() {
                if ["search", "format", "state"].iter().all(|k| given(k).is_empty()) {
                    let now = filled("now", "Hero", json!({"style": "continue", "title": "Continue reading"}), "now");
                    let reading = filled("reading", "Shelf", json!({"title": "Also open", "cardStyle": "book"}), "reading");
                    let begun = shelf.books.iter().filter(|b| is_begun(b)).count();
                    if tv && begun > 1 {
                        // One above the other, the second wouldn't fit on the screen.
                        s.push(halves(now, reading));
                    } else {
                        s.extend([now, reading]);
                    }
                }
                let asked = ["search", "format", "state"].iter().any(|k| !given(k).is_empty());
                tools.push(heading("all", if asked { "What was found" } else { "All books" }));
            }
            let mut row = Vec::new();
            if group.is_none() {
                row.push(button("files", "Open a book", "book", "addFiles", false));
                row.push(button("folder", "Add a folder", "folder", "addFolder", false));
            }
            let search = json!({"placeholder": "Search titles, authors and series", "target": "books", "minLength": 1});
            row.push(section("search", "SearchBox", search));
            tools.push(self::row("tools", row));
            let orders = json!([
                {"value": "read", "label": "Recently read", "descFirst": true},
                {"value": "new", "label": "Recently added", "descFirst": true},
                {"value": "name", "label": "Title"},
                {"value": "writer", "label": "Author"},
                {"value": "place", "label": "Place in its series"},
            ]);
            tools.push(section(
                "filter",
                "FilterBar",
                json!({"target": "books", "fields": ["format", "state"], "sorts": [], "ownSorts": orders, "showCount": false}),
            ));
            s.push(stack("find", tools));
            let none = json!({"cardStyle": "book", "emptyText": "No book matches", "emptyHint": "Try fewer words, or take a filter away.",
                "emptyAction": {"label": "Show all books", "to": LIBRARY}});
            s.push(filled("books", "Grid", none, "books"));
            (group.map_or("Library", |(_, name)| name).to_owned(), "book", s)
        }
        "shelf" => {
            let tab = |id: &str, label: &str, component: &str, p: Value| {
                let list = Section {
                    source: props(json!({"type": format!("{APP}.groups"), "by": id})),
                    ..section(&format!("{id}-list"), component, p)
                };
                Section { children: vec![list], ..section(id, "Tab", json!({"label": label})) }
            };
            let series = json!({"cardStyle": "book", "emptyText": "None of your books names a series."});
            let tabs = vec![
                tab("series", "Series", "Grid", series),
                tab("author", "Authors", "List", json!({"emptyText": "None of your books names its author."})),
            ];
            ("Browse".into(), "grid", vec![Section { children: tabs, ..section("by", "Tabs", json!({"default": "series"})) }])
        }
        "notes" => {
            let nothing = shelf.notes.is_empty();
            let none = if nothing {
                json!({"emptyText": "No notes yet", "emptyHint": "Highlights, notes, bookmarks and drawings from your books come together here.",
                    "emptyAction": {"label": "Go to your library", "to": LIBRARY}})
            } else {
                json!({"emptyText": "No note matches", "emptyHint": "Try fewer words, or take a filter away.",
                    "emptyAction": {"label": "Show all notes", "to": NOTES}})
            };
            let mut s = Vec::new();
            if !nothing {
                let search = json!({"placeholder": "Search your notes", "target": "notes", "minLength": 1});
                let filter = json!({"target": "notes", "fields": ["what", "colour", "written", "of"], "sorts": [], "showCount": false});
                s.push(stack("find", vec![section("search", "SearchBox", search), section("filter", "FilterBar", filter)]));
            }
            s.push(filled("notes", "List", none, "notes"));
            let mut out = Vec::new();
            if !nothing {
                let some = ["search", "what", "colour", "written", "of"].iter().any(|k| !given(k).is_empty());
                let (text, file) = if some { ("Save these as text", "Save these as backup") } else { ("Save as text", "Save as backup") };
                out.push(button("export", text, "download", "exportNotes", false));
                out.push(button("file", file, "devices", "exportNotesFile", false));
            }
            out.push(button("import", "Bring in notes", "plus", "importNotes", false));
            s.push(row("out", out));
            ("Notes".into(), "list", s)
        }
        "book" => {
            let b = shelf.book(given("key"))?;
            let mut s = vec![section("header", "DetailHeader", json!({"actions": [], "facts": ["year"]}))];
            if b.missing {
                let words = format!("{} isn't there now. Plug in its drive or put the file back, and it opens again.", b.file.display());
                s.push(section("missing", "Notice", json!({"tone": "warning", "title": "The file can't be found", "text": words})));
            }
            let mut mine = vec![filled(
                "notes",
                "List",
                json!({"title": "Your notes", "emptyText": "You haven't marked anything in this book yet."}),
                "notes",
            )];
            if shelf.notes.iter().any(|n| n.key == b.key) {
                mine.push(row(
                    "out",
                    vec![
                        button("text", "Save as text", "download", "exportBook", false),
                        button("json", "Save as backup", "devices", "exportBookFile", false),
                    ],
                ));
            }
            s.push(halves(filled("facts", "List", json!({"title": "About this book"}), "about-book"), stack("mine", mine)));
            (b.title.clone(), "book", s)
        }
        "folders" => {
            let s = vec![
                text(
                    "lead",
                    "New books in these folders show up in your library on their own. Your files are never moved, changed or deleted.",
                ),
                row(
                    "tools",
                    vec![
                        button("add", "Add a folder", "plus", "addFolder", true),
                        button("again", "Check for new books", "history", "rescan", false),
                    ],
                ),
                filled("folders", "List", json!({"emptyText": "No folders yet. Add one to see its books here."}), "folders"),
            ];
            ("Folders".into(), "folder", s)
        }
        "settings" => ("Settings".into(), "settings", {
            let mine = Section {
                children: vec![part("library", "Your library", "settings", "library"), part("app", "This app", "settings", "app")],
                ..section("mine", "Stack", json!({"gap": "l"}))
            };
            vec![halves(part("reading", "Reading", "settings", "reading"), mine)]
        }),
        "look" => {
            let worn = worn_theme(shelf);
            let mut ways = Vec::new();
            if worn.is_some_and(|t| t.made.is_some()) {
                ways.push(section("change", "Button", json!({"label": "Change this theme", "icon": "settings", "to": THEME})));
            }
            ways.push(button("make", "Make a theme", "sparkles", "makeTheme", false));
            ways.push(button("bring", "Add a theme from a file", "plus", "importTheme", false));
            if worn.is_some() {
                ways.push(button("send", "Save this theme as a file", "download", "exportTheme", false));
            }
            let s = vec![halves(
                stack("app", vec![filled("wear", "List", json!({"title": "The app"}), "wear"), row("ways", ways)]),
                filled("rows", "List", json!({"title": "Words in books"}), "look"),
            )];
            ("How it looks".into(), "settings", s)
        }
        "theme" => {
            let t = worn_theme(shelf).filter(|t| t.made.is_some())?;
            let question = format!("Delete the theme {}? Save it as a file first if you want it again.", t.name);
            let mut remove = button("remove", "Delete this theme", "close", "removeTheme", false);
            remove.props.insert("confirm".into(), question.into());
            let s = vec![
                text("lead", "The app wears this theme while you make it, so you see every change at once."),
                filled("rows", "List", json!({}), "theme"),
                row("tools", vec![button("send", "Save as a file", "download", "exportTheme", true), remove]),
            ];
            ("Your theme".into(), "sparkles", s)
        }
        "storage" => {
            let words = format!("WittyReader itself takes {} on this device.", size(shelf.storage.own()));
            let s = vec![text("lead", &words), filled("rows", "List", json!({}), "storage")];
            ("Space used".into(), "disc", s)
        }
        "colours" => {
            let s = vec![
                text("lead", "Give each highlight color a meaning of your own. You see it when you choose a color, and in your notes."),
                filled("rows", "List", json!({}), "colours"),
            ];
            ("Highlight colors".into(), "settings", s)
        }
        "voice" => {
            let s = vec![
                text("lead", "The voices of this device read your books aloud. Nothing is sent anywhere."),
                filled("rows", "List", json!({}), "voice"),
                row("tools", vec![button("hear", "Hear it", "play", "hear", false)]),
            ];
            ("Reading aloud".into(), "mic", s)
        }
        "server" => ("Your server".into(), "devices", server_page(shelf, !given("search").is_empty() || !given("kind").is_empty())),
        "remote" => {
            let id = given("id");
            let title = Data { shelf, params }.remote()?.title;
            let mut s = vec![section("header", "DetailHeader", json!({"actions": [], "facts": ["year"]}))];
            if let Some(percent) = shelf.far.getting.get(id) {
                let words = format!("On its way, {percent}%");
                s.push(section("way", "Notice", json!({"tone": "info", "title": words, "text": "You can go on using the app."})));
            }
            s.push(filled("facts", "List", json!({"title": "About this book"}), "about-remote"));
            (title, "book", s)
        }
        "problem" => {
            let s = vec![
                section("why", "Notice", json!({"tone": "danger", "title": given("title"), "text": given("why")})),
                filled("ways", "List", json!({"title": "What you can do"}), "problem"),
            ];
            (given("file").to_owned(), "book", s)
        }
        "about" => ("About WittyReader".into(), "info", vec![filled("rows", "List", json!({}), "facts")]),
        "credits" => {
            let none = "This copy of the app has no list of its parts.";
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
            page("shelf", "Browse", "grid"),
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

    /// The book that was read last, with a button that opens it where it was left.
    fn now(&self) -> Vec<Item> {
        let Some(b) = self.begun().into_iter().next() else { return Vec::new() };
        let go = Action::navigate(read(&b.key));
        let button = |id: &str, label: &str, icon: &str, action: Action| ItemAction {
            id: id.into(),
            label: label.into(),
            icon: icon.into(),
            action: Some(action),
            ..ItemAction::default()
        };
        let facts: Vec<String> = [b.author.clone(), percent(b)].into_iter().filter(|w| !w.is_empty()).collect();
        let actions =
            vec![button("go", "Continue", "book", go.clone()), button("about", "About this book", "info", Action::navigate(book(&b.key)))];
        let mut item = Item { subtitle: facts.join(" · "), actions, badges: Vec::new(), year: 0, ..card(b, go) };
        item.images.insert("screen".into(), left_open(b.reached));
        vec![item]
    }

    /// The books that were begun, the last one that was open first.
    fn begun(&self) -> Vec<&Shown> {
        let mut found: Vec<&Shown> = self.shelf.books.iter().filter(|b| is_begun(b)).collect();
        found.sort_by_key(|b| std::cmp::Reverse(b.opened));
        found
    }

    /// The other books that were begun.
    fn reading(&self) -> Vec<Item> {
        self.begun()
            .into_iter()
            .skip(1)
            .take(12)
            .map(|b| Item { subtitle: percent(b), ..card(b, Action::navigate(read(&b.key))) })
            .collect()
    }

    fn groups(&self, by: &str) -> Vec<Item> {
        let mut found: BTreeMap<(String, &str), Vec<&Shown>> = BTreeMap::new();
        for b in &self.shelf.books {
            let name = if by == "series" { &b.series } else { &b.author };
            if !name.is_empty() {
                found.entry((name.to_lowercase(), name)).or_default().push(b);
            }
        }
        let one = |((_, name), mut books): ((String, &str), Vec<&Shown>)| {
            let count = if books.len() == 1 { "1 book".to_owned() } else { format!("{} books", books.len()) };
            let to = Some(Action::navigate(address(LIBRARY, &[(by, name)])));
            if by == "author" {
                return Item { trailing: count, ..line(name, "user", name, "", to) };
            }
            // A series wears the cover of its first book.
            books.sort_by(|a, b| a.number.unwrap_or(f64::MAX).total_cmp(&b.number.unwrap_or(f64::MAX)));
            let mut item = Item { kind: "book".into(), ..line(name, "collection", name, &count, to) };
            if let Some(b) = books.iter().find(|b| !b.picture.is_empty()) {
                item.images.insert("poster".into(), b.picture.clone());
            }
            item
        };
        found.into_iter().map(one).collect()
    }

    fn notes(&self) -> Vec<Item> {
        let key = self.given("key");
        let one = |(n, lines): (&Note, usize)| {
            let m = &n.mark;
            let quote = if m.quote.trim().is_empty() { notes::called(m).to_owned() } else { notes::quoted(m).chars().take(300).collect() };
            let meaning = self.shelf.kept.meanings.get(n.colour()).filter(|w| !w.is_empty() && m.kind == "highlight");
            let kind = match meaning {
                _ if m.kind == "ink" => notes::drawing(lines),
                Some(w) => format!("{} ({w})", notes::called(m)),
                None => notes::called(m).to_owned(),
            };
            let place = n.named_place();
            let title = if key.is_empty() { n.title.clone() } else { String::new() };
            let day = notes::made(m).map(notes::day).unwrap_or_default();
            let from = [title, kind, place, day].into_iter().filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" · ");
            let under = if m.note.is_empty() { from } else { format!("{} · {from}", m.note.trim()) };
            let id = format!("{}-{}", n.key, m.id);
            let mut open = command("openNote").with("key", n.key.as_str()).with("id", m.id);
            open.item.clone_from(&n.key);
            line(&id, mark_icon(&m.kind), &quote, &under, Some(open))
        };
        notes::gathered(notes::filtered(&self.shelf.notes, self.params)).into_iter().map(one).collect()
    }

    /// The other ways to begin, beside opening a book.
    fn begin(&self) -> Vec<Item> {
        vec![
            line("folder", "folder", "Add a folder", "Every book in it, and new ones as they come", Some(command("addFolder"))),
            line("server", "devices", "Connect to a server", "Read the books of your own WittyMediaServer", Some(Action::navigate(SERVER))),
        ]
    }

    /// The ways on from a file that can't be opened.
    fn problem(&self) -> Vec<Item> {
        let mut out = Vec::new();
        if self.shelf.book(self.given("key")).is_some() {
            out.push(line("again", "history", "Try again", "", Some(Action::navigate(read(self.given("key"))))));
        }
        out.push(line("other", "plus", "Open another book", "", Some(command("addFiles"))));
        out.push(line("library", "book", "Go to your library", "", Some(Action::navigate(LIBRARY))));
        out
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
        let mut out = vec![line("format", "book", "Kind", format_name(b.format), None)];
        if !b.series.is_empty() {
            let place = b.number.map(|n| format!("Book {n} · See the whole series")).unwrap_or_else(|| "See the whole series".into());
            out.push(line("series", "collection", &b.series, &place, Some(Action::navigate(address(LIBRARY, &[("series", &b.series)])))));
        }
        if !b.author.is_empty() {
            out.push(line(
                "author",
                "user",
                &b.author,
                "See all books by this author",
                Some(Action::navigate(address(LIBRARY, &[("author", &b.author)]))),
            ));
        }
        // The folder by its name: the whole way to it is what the file manager shows.
        let folder =
            b.file.parent().and_then(Path::file_name).map(|n| format!("In the folder {}", n.to_string_lossy())).unwrap_or_default();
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
                out.push(line("author", "user", &c.author, "", None));
            }
            out.push(self.lasts(c));
        } else {
            let words = "It is copied to this device first, so you can also read it offline.";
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
                    ..Control::default()
                };
                vec![Item { control: Some(field), ..line("address", "", "Server address", "The one you open in your browser", None) }]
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
                let mut out = vec![line(
                    "who",
                    "user",
                    &k.person,
                    &format!(
                        "{} {} at {}",
                        if matches!(far.step, Step::In(_)) { "Signed in to" } else { "Signed out of" },
                        if k.name.is_empty() { "the server" } else { &k.name },
                        plain(&k.address)
                    ),
                    None,
                )];
                if matches!(far.step, Step::In(_)) {
                    out.push(line(
                        "copies",
                        "download",
                        &count,
                        if copies == 0 { "Match where you stopped now" } else { "Renew them now, and match where you stopped" },
                        Some(command("serverSync")),
                    ));
                }
                out.push(line("leave", "signout", "Sign out", "", Some(asked(command("serverLeave"), question))));
                if self.shelf.kept.others.len() + 1 < crate::server::MOST_SERVERS {
                    out.push(line("add", "plus", "Add another server", "", Some(command("serverAdd"))));
                }
                out
            }
        }
    }

    /// Which of the person's servers is used.
    fn which(&self) -> Vec<Item> {
        let (Some(now), others) = (&self.shelf.kept.server, &self.shelf.kept.others) else { return Vec::new() };
        let mut all: Vec<&Known> = std::iter::once(now).chain(others).collect();
        all.sort_by_key(|k| (called_server(k).to_lowercase(), k.id.clone()));
        let one = |k: &&Known| EnumOption { hint: format!("{} at {}", k.person, plain(&k.address)), ..option(&k.id, called_server(k)) };
        let under = format!("One of your {} servers", all.len());
        vec![set("server", "Server", &under, select(&now.id, all.iter().map(one).collect()))]
    }

    /// What takes up space, and what can be done about it.
    fn storage(&self) -> Vec<Item> {
        let s = &self.shelf.storage;
        let go = |to: &str| Some(Action::navigate(to));
        let sized = |id: &str, icon: &str, title: &str, words: &str, bytes: u64, action: Option<Action>| Item {
            trailing: size(bytes),
            ..line(id, icon, title, words, action)
        };
        let copies = self.shelf.kept.copies.len();
        let count = |n: usize, one: &str, many: &str| if n == 1 { format!("1 {one}") } else { format!("{n} {many}") };
        let mine = self.shelf.books.iter().filter(|b| !b.missing && !self.shelf.kept.copies.iter().any(|c| c.file == b.file)).count();
        let question = "Delete every copy from your servers? The books stay on the servers, and your notes and places stay here.";
        // Without any, the way to the server they would come from.
        let drop = if copies > 0 { Some(asked(command("dropCopies"), question.into())) } else { go(SERVER) };
        let held = if copies == 0 {
            "Books you keep for later".to_owned()
        } else {
            format!("{}. Press to delete all", count(copies, "book", "books"))
        };
        let whose = format!("{}, never deleted by the app", count(mine, "file", "files"));
        vec![
            sized("books", "book", "Your books", &whose, s.books, go("/page/wittyreader-folders")),
            sized("copies", "download", "Copies from your servers", &held, s.copies, drop),
            sized("notes", "list", "Notes, places and settings", "Back them up from Notes or Settings", s.notes, go(NOTES)),
            sized("covers", "grid", "Covers and pages kept ready", "Old ones go by themselves", s.covers, None),
            sized("other", "settings", "Themes, dictionaries and logs", "", s.other, go("/page/wittyreader-look")),
        ]
    }

    /// The theme the person makes, one thing at a time.
    fn theme(&self) -> Vec<Item> {
        let Some((t, r)) = worn_theme(self.shelf).and_then(|t| Some((t, t.made.as_ref()?))) else { return Vec::new() };
        let colour = |value: &str| Control { kind: "colour".into(), value: Some(value.into()), ..Control::default() };
        let name = Control { kind: "field".into(), value: Some(t.name.as_str().into()), max_length: 40, ..Control::default() };
        let corners = Control {
            kind: "slider".into(),
            value: Some(json!(r.corners)),
            min: Some(0.0),
            max: Some(24.0),
            step: 2.0,
            ..Control::default()
        };
        vec![
            set("theme-name", "Name", "", name),
            set("theme-page", "Page", "Panels and fields take shades of it", colour(&r.page)),
            set("theme-words", "Words", "Quieter words are worked out from it", colour(&r.words)),
            set("theme-accent", "Accent", "Buttons, and what is chosen", colour(&r.accent)),
            set("theme-corners", "Round corners", "", corners),
        ]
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

    fn settings(&self, of: &str) -> Vec<Item> {
        let go = |to: &str| Some(Action::navigate(to));
        match of {
            "reading" => {
                let mut out = vec![
                    line("look", "sparkles", "How it looks", "The app, and the words in books", go("/page/wittyreader-look")),
                    line("voice", "mic", "Reading aloud", "The voice, and how fast", go(VOICE)),
                    line("colours", "star", "Highlight colors", "What each color means to you", go("/page/wittyreader-colours")),
                ];
                for (i, name) in self.shelf.modules.iter().enumerate() {
                    let (icon, title, holds) = match name.to_lowercase() {
                        n if n.contains("pdf") => ("copy", "PDFs", "Zoom, two pages across and page color"),
                        n if n.contains("comic") => ("comic", "Comics", "Layout, reading direction and page size"),
                        n if n.contains("book") => ("book", "Books", "Page color, margins, line spacing and layout"),
                        _ => ("settings", name.as_str(), "What it lets you change"),
                    };
                    out.push(line(&format!("module{i}"), icon, title, holds, go(&format!("/module/{i}"))));
                }
                out
            }
            "library" => vec![
                line("folders", "folder", "Folders", "Where the app looks for books", go("/page/wittyreader-folders")),
                line("server", "devices", "Your server", "Read the books on your own WittyMediaServer", go(SERVER)),
                line("text", "copy", "Save notes as text", "To read or print them anywhere", Some(command("exportNotes"))),
                line("backup", "download", "Back up your notes", "Save them all in one file", Some(command("backup"))),
                line("import", "plus", "Bring in notes", "From a backup, or from another device", Some(command("importNotes"))),
            ],
            _ => {
                let taken = format!("{} for copies, notes and covers", size(self.shelf.storage.own()));
                vec![
                    line("storage", "disc", "Space used", &taken, go(STORAGE)),
                    line(
                        "about",
                        "info",
                        "About WittyReader",
                        concat!("Version ", env!("CARGO_PKG_VERSION")),
                        go("/page/wittyreader-about"),
                    ),
                ]
            }
        }
    }

    /// How the app itself looks: its Look, its colors, and whether it follows the system.
    fn wear(&self) -> Vec<Item> {
        let kept = &self.shelf.kept;
        let looks = &catalogue::catalogue().experiences;
        let looks = looks.iter().map(|l| EnumOption { hint: l.tagline.clone(), ..option(&l.id, &l.name) }).collect();
        let themes = std::iter::once(option("", "Automatic")).chain(self.shelf.themes.iter().map(|t| option(&t.id, &t.name))).collect();
        vec![
            set("look", "Look", "The shape of pages and menus", select(&kept.look, looks)),
            set("theme", "Theme", "Automatic takes the Look's own colors", select(&kept.theme, themes)),
            set(
                "matches",
                "Match this device",
                "Turn dark or light along with your system",
                Control { kind: "switch".into(), value: Some(kept.matches.into()), ..Control::default() },
            ),
            set(
                "tv",
                "Use on a TV",
                "Large words, for a remote or a controller",
                Control { kind: "switch".into(), value: Some(kept.tv.into()), ..Control::default() },
            ),
        ]
    }

    /// How the words of books look.
    fn look(&self) -> Vec<Item> {
        let kept = &self.shelf.kept;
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
            option("own", "The book's own"),
        ];
        vec![
            set("textSize", "Text size", "", size),
            set("letters", "Font", "", select(&chosen(json!(letters)), kinds)),
            set(
                "margins",
                "Margins",
                "Around the words, and beside wide pages",
                select(&chosen(json!(margins)), of([("slim", "Slim"), ("usual", "Usual"), ("wide", "Wide")])),
            ),
            set("lines", "Line spacing", "", select(&chosen(json!(lines)), of([("close", "Close"), ("usual", "Usual"), ("open", "Open")]))),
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
            line("reads", "book", "Opens", &self.shelf.endings.join(", ").to_uppercase(), None),
            line("modules", "collection", "Reads them with", &self.shelf.modules.join(", "), None),
            line("licence", "info", "Free software", "GPL-3.0-or-later", None),
            line(
                "credits",
                "collection",
                "What it is made with",
                "Every part, and its license",
                Some(Action::navigate("/page/wittyreader-credits")),
            ),
            line("source", "share", "Source code", env!("CARGO_PKG_REPOSITORY"), web(env!("CARGO_PKG_REPOSITORY"))),
        ]
    }
}

/// A number of bytes as people read it.
fn size(bytes: u64) -> String {
    match bytes {
        0 => "Nothing".into(),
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
            "now" => self.now(),
            "reading" => self.reading(),
            "books" => self.books(),
            "groups" => self.groups(req.source.text("by")),
            "notes" => self.notes(),
            "begin" => self.begin(),
            "wear" => self.wear(),
            "problem" => self.problem(),
            "colours" => self.colours(),
            "about-book" => self.about_book(),
            "folders" => self.folders(),
            "settings" => self.settings(req.source.text("of")),
            "look" => self.look(),
            "facts" => self.facts(),
            "credits" => self.credits(),
            "voice" => self.voice(),
            "server" => self.server(),
            "server-which" => self.which(),
            "storage" => self.storage(),
            "theme" => self.theme(),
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
        let question = if self.shelf.kept.copies.iter().any(|c| c.file == b.file) {
            format!("Delete the copy of {} from this device? It stays on the server, and so do your notes here.", b.title)
        } else {
            format!("Take {} out of the library? Its file stays, and so do your notes.", b.title)
        };
        actions.push(act("remove", "Remove from library", "close", asked(with("remove"), question)));
        let mut item = card(b, Action::navigate(read(&b.key)));
        (item.actions, item.action, item.badges) = (actions, None, Vec::new());
        let of = match (b.series.is_empty(), b.number) {
            (true, _) => String::new(),
            (false, Some(n)) => format!("Book {n} of {}", b.series),
            (false, None) => b.series.clone(),
        };
        let by = if b.author.is_empty() { String::new() } else { format!("By {}", b.author) };
        item.tagline = [by, of].into_iter().filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" · ");
        item.overview = stands(b);
        Ok(item)
    }

    fn seasons(&self, _: &str) -> Result<Vec<Item>, SourceError> {
        Ok(Vec::new())
    }

    fn facets(&self, _: &str, fields: &[String]) -> Result<Vec<Facet>, SourceError> {
        let facet = |id: &str, label: &str, options: Vec<EnumOption>| Facet { id: id.into(), label: label.into(), options };
        let one = |id: &String| {
            Some(match id.as_str() {
                "format" => facet(id, "Type", vec![option("book", "Books"), option("pdf", "PDFs"), option("comic", "Comics")]),
                "kind" => facet(id, "Type", vec![option("book", "Books"), option("comic", "Comics")]),
                "state" => {
                    facet(id, "Progress", vec![option("new", "Not started"), option("started", "Started"), option("finished", "Finished")])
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
                    facet(id, "Color", COLOURS.iter().map(named).collect())
                }
                "written" => facet(id, "Written by you", vec![option("1", "Only notes with your own words")]),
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

/// How wide a page gets at most, in points at the usual size of text: shelves of covers take the room there is, two
/// groups beside each other less, and lines of words no more than an eye follows. It stands in the middle of the rest.
pub fn widest(shelf: &Shelf, route: &str) -> f32 {
    let (path, _) = split(route);
    match path.strip_prefix("/page/wittyreader-") {
        Some("library") if shelf.books.is_empty() => 1080.0,
        Some("library") => 1600.0,
        Some("server") if matches!(shelf.far.step, Step::In(_)) => 1600.0,
        Some("look" | "book" | "settings" | "shelf") => 1180.0,
        _ => 860.0,
    }
}

/// Whether a page has so little on it that it stands lower in a tall window, nearer to its middle.
pub fn is_short(shelf: &Shelf, route: &str) -> bool {
    let (path, _) = split(route);
    path == PROBLEM || path == LIBRARY && shelf.books.is_empty() || path == SERVER && !matches!(shelf.far.step, Step::In(_))
}

/// Nothing is here to look through yet: the menu then has only what leads somewhere.
pub fn is_new(shelf: &Shelf) -> bool {
    shelf.books.is_empty() && shelf.folders.is_empty() && shelf.notes.is_empty()
}

/// One of the app's pages, laid out for the window. `None`: there is none at this address.
pub fn page(shelf: &Shelf, route: &str, seen: &Seen) -> Option<Document> {
    let (path, params) = split(route);
    let page = page_of(shelf, path.strip_prefix("/page/")?, &params, seen.form == "tv")?;
    let data = Data { shelf, params: &params };
    let ctx = context(&data, seen);
    // The Looks make every spotlight a wide picture of a film. The one of this app is a book to go on with.
    let look = ctx.experience.cloned().map(|mut look| {
        look.pages.hero.clear();
        look
    });
    let ctx = RenderContext { experience: look.as_ref(), ..ctx };
    render(&page, &ctx).map_err(|e| log::error!("{path} can't be drawn: {e}")).ok()
}

/// The rest of a list of a page, by the address the page says for it.
pub fn more(shelf: &Shelf, route: &str, url: &str, seen: &Seen) -> Option<SectionItems> {
    let (path, params) = split(route);
    let page = page_of(shelf, path.strip_prefix("/page/")?, &params, seen.form == "tv")?;
    let (of, asked) = split(url);
    let node = of.split_once("/sections/")?.1.split('/').next()?;
    let offset = asked.get("cursor").and_then(|c| c.parse().ok()).unwrap_or(0);
    let data = Data { shelf, params: &params };
    let ctx = context(&data, seen);
    // The Looks make every spotlight a wide picture of a film. The one of this app is a book to go on with.
    let look = ctx.experience.cloned().map(|mut look| {
        look.pages.hero.clear();
        look
    });
    let ctx = RenderContext { experience: look.as_ref(), ..ctx };
    render_section(&page, &unescape(node), offset, "", &ctx).ok()
}

/// The app's menu.
pub fn menu(shelf: &Shelf, seen: &Seen) -> Menu {
    let params = BTreeMap::new();
    let data = Data { shelf, params: &params };
    let ctx = context(&data, seen);
    let items = places()
        .iter()
        .filter(|p| match p.id.as_str() {
            "wittyreader-server" => shelf.kept.server.is_some(),
            "wittyreader-library" => true,
            _ => !is_new(shelf),
        })
        .map(|p| NavItem { id: p.id.clone(), kind: "page".into(), page: p.id.clone(), ..NavItem::default() })
        .collect();
    let mut menu = render_navigation(&Navigation { items }, &|id| places().iter().find(|p| p.id == id), &[], &ctx);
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
            for id in
                ["library", "shelf", "notes", "folders", "settings", "look", "voice", "server", "problem", "about", "credits", "storage"]
            {
                assert!(page(&shelf, &format!("/page/wittyreader-{id}"), &seen).is_some(), "{id}");
            }
            assert!(page(&shelf, &book("z"), &seen).is_none(), "a book that isn't there has no page");
        }
        assert!(page(&shelf(), &book("a"), &seen).is_some());
        assert_eq!(menu(&shelf(), &seen).items.len(), 5);
        assert_eq!(menu(&Shelf::default(), &seen).items.len(), 2, "with nothing to look through, the library and the settings");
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
    fn the_last_book_is_offered_first_and_the_others_after_it() {
        let mut shelf = shelf();
        let params = BTreeMap::new();
        shelf.books[1].opened = Some(jiff::Timestamp::UNIX_EPOCH);
        shelf.books[1].reached = 0.2;
        let data = Data { shelf: &shelf, params: &params };
        let now = data.now();
        assert_eq!((now[0].title.as_str(), now[0].actions[0].label.as_str()), ("The lamp", "Continue"));
        assert_eq!(now[0].subtitle, "A. Nobody · 50% read");
        assert_eq!(data.reading().iter().map(|i| i.title.as_str()).collect::<Vec<_>>(), ["The tide"]);
    }

    #[test]
    fn an_address_is_shown_without_what_only_programs_need() {
        assert_eq!((plain("http://nas:9797/"), plain("nas")), ("nas:9797", "nas"));
    }

    #[test]
    fn no_look_turns_the_book_to_go_on_with_into_a_film_poster() {
        let seen = Seen { size: (1200.0, 800.0), form: "desktop".into(), locale: "en".into(), reduce_motion: false };
        for look in &catalogue::catalogue().experiences {
            let mut shelf = shelf();
            shelf.kept.look.clone_from(&look.id);
            let page = page(&shelf, LIBRARY, &seen).expect("the library");
            let hero = page.root.children.iter().find(|n| n.component == "Hero").expect("a book to go on with");
            assert_eq!(hero.props.text("style"), "continue", "{}", look.id);
        }
    }

    #[test]
    fn a_page_with_nothing_on_it_says_so() {
        fn said(n: &witty_screens::Node) -> bool {
            n.state == "empty" && !n.props.text("emptyText").is_empty() || n.children.iter().any(said)
        }
        let seen = Seen { size: (1200.0, 800.0), form: "desktop".into(), locale: "en".into(), reduce_motion: false };
        let nothing = Shelf::default();
        for route in [NOTES, "/page/wittyreader-shelf", "/page/wittyreader-folders"] {
            assert!(said(&page(&nothing, route, &seen).expect("a page").root), "{route}");
        }
        let searched = page(&shelf(), &address(LIBRARY, &[("search", "zebra")]), &seen).expect("the library");
        assert!(said(&searched.root), "a search that finds nothing");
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
