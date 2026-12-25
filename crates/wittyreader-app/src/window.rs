// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 WittyWilla and contributors

//! The window: which page of the app shows, the menu around it, and an open book over it. Pages are drawn as
//! in every Witty app, by `witty-page`; what they are filled with is the library's.

use crate::{
    artwork::Artwork,
    parts::{self, Skin},
    reading::{Around, Asks, Reading},
    voice::{self, Line, Speaker},
    work::{Done, Work, said},
};
use serde_json::Value;
use std::{
    collections::HashSet,
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};
use witty_app::{Look, Place, Turn};
use witty_page::{Chrome, Deed, Outcome, Page, Space};
use witty_paint::{Pictures, Text};
use witty_scene::{Action, Direction, NodeId, Rgba, Scene};
use witty_screens::{Action as Does, PropsExt, ServerName, scene as screens};
use witty_shell::{App, Ask, Event, Geometry, Key, NamedKey, Viewport, Waker};
use wittyreader::{
    kept,
    library::{self, Library, Shelf},
    notes,
    pages::{self, Seen},
    reader::Refusal,
    server::Step,
    themes,
};

/// How long something said stays.
const SAID: Duration = Duration::from_secs(5);
/// The most pages Back goes through.
const DEEP: usize = 40;

/// A page someone went to.
struct Entry {
    id: u64,
    route: String,
    page: Option<Box<Page>>,
    /// The page of a module it is, with the module's place among them.
    place: Option<(usize, Option<Place>)>,
    /// What it was drawn for. Something else: it is made again.
    seen: Option<Seen>,
    /// Lists that are asked to go on, and those that did.
    more: Vec<String>,
    asked: HashSet<String>,
    problem: Option<String>,
}

impl Entry {
    fn stale(&mut self) {
        self.seen = None;
    }
}

/// The app.
pub struct Window {
    work: Option<Work>,
    library: Option<Library>,
    shelf: Shelf,
    data: PathBuf,
    /// The app can't go on: why.
    problem: Option<String>,
    trail: Vec<Entry>,
    count: u64,
    reading: Option<Reading>,
    /// The mark to show in the book that is being opened.
    mark: Option<i64>,
    opening: Option<PathBuf>,
    chrome: Option<Chrome>,
    /// What the menu was made for.
    framed: Option<(Seen, String, bool, bool)>,
    theme: Arc<screens::Theme>,
    skin: Skin,
    /// What the theme was made for.
    themed: Option<(String, String, bool, bool)>,
    dressed: Option<screens::Colour>,
    toast: Option<(String, bool, Instant)>,
    over: usize,
    art: Artwork,
    viewport: Option<Viewport>,
    focused: Option<NodeId>,
    /// What the app was opened with before the library was there.
    waiting: Vec<PathBuf>,
    locale: String,
    /// The system's voice, once something was read aloud.
    speaker: Option<Box<dyn Speaker>>,
    /// What the person is using now.
    held: witty_shell::Hand,
    /// They press with a finger or a pen, not with a mouse.
    touches: bool,
}

#[cfg(test)]
mod look;

/// How much larger letters are on a TV than their sizes for a screen on a desk, in a window this wide: what is read
/// from across a room is judged by its share of the screen. The least words of an open book and of the app's own
/// messages are then 18 points of a screen 1280 wide.
fn from_afar(v: &Viewport) -> f32 {
    if v.tv { v.size.0 / 887.0 } else { 1.0 }
}

/// The same for the words of a book: 24 points of a screen 1280 wide.
fn book_from_afar(v: &Viewport) -> f32 {
    if v.tv { v.size.0 / 960.0 } else { 1.0 }
}

/// The same for the app's pages, which are laid out for a TV 1920 wide, and whose least words are 25 points of that.
fn page_from_afar(v: &Viewport) -> f32 {
    if v.tv { v.size.0 / 1920.0 * 1.08 } else { 1.0 }
}

fn space(v: &Viewport) -> Space {
    Space {
        size: v.size,
        insets: v.insets,
        text_scale: v.comfort.text_scale * page_from_afar(v),
        right_to_left: false,
        reduce_motion: v.comfort.reduce_motion,
        high_contrast: v.comfort.high_contrast,
        reduce_transparency: v.comfort.reduce_transparency,
        bold_text: v.comfort.bold_text,
        letters: 0,
        ..Space::default()
    }
}

/// The room for a page that gets no wider than this: in the middle of what the menu leaves.
fn centred(mut room: Space, widest: f32) -> Space {
    let over = room.size.0 - room.insets.left - room.insets.right - widest * room.text_scale.max(1.0);
    if over > 0.0 {
        room.insets.left += over / 2.0;
        room.insets.right += over / 2.0;
    }
    room
}

/// The room for a page of the app, or of a module's. A TV has no room to spare beside a page, and a module's page isn't
/// laid out for one: only its words are made as large.
fn fitted<T>(mut room: Space, v: &Viewport, module: &Option<T>, widest: f32) -> Space {
    if !v.tv {
        return centred(room, widest);
    }
    if module.is_some() {
        room.text_scale = v.comfort.text_scale * from_afar(v);
    }
    room
}

/// The room for a page that fits in the window with much to spare: it stands in the middle.
fn lowered(room: &Space, scene: &Scene) -> Option<Space> {
    let end = scene.nodes.iter().filter(|n| n.scroller.is_some()).map(|n| n.rect.bottom()).fold(0.0, f32::max);
    let over = room.size.1 - room.insets.bottom - end;
    let mut room = room.clone();
    room.insets.top += (over * 0.5).round();
    (over > 0.0).then_some(room)
}

fn against(direction: Direction) -> Option<Direction> {
    Some(match direction {
        Direction::Up => Direction::Down,
        Direction::Down => Direction::Up,
        Direction::Left => Direction::Right,
        Direction::Right => Direction::Left,
        _ => return None,
    })
}

/// Puts in place what a setting says, when it is one of its choices.
fn style<T: serde::de::DeserializeOwned>(of: &mut T, value: String) {
    if let Ok(chosen) = serde_json::from_value(value.into()) {
        *of = chosen;
    }
}

/// A name a file can have on every system.
fn file_name(title: &str) -> String {
    witty_app::paths::file_name(title).chars().take(100).collect()
}

impl Window {
    /// The app, whose modules start on another thread while the window opens.
    pub fn new(modules: PathBuf, data: PathBuf, waker: Waker) -> Self {
        let work = Work::new(modules, data.clone(), waker);
        let problem = work.as_ref().err().map(|e| format!("The app can't start its threads: {e}"));
        let theme = Arc::new(themes::worn(&data, &kept::Kept::read_only(&data), false));
        Self {
            work: work.ok(),
            library: None,
            shelf: Shelf::default(),
            data,
            problem,
            trail: Vec::new(),
            count: 0,
            reading: None,
            mark: None,
            opening: None,
            chrome: None,
            framed: None,
            skin: Skin::of(&theme),
            theme,
            themed: None,
            dressed: None,
            toast: None,
            over: 0,
            art: Artwork::default(),
            viewport: None,
            focused: None,
            waiting: Vec::new(),
            locale: sys_locale::get_locale().unwrap_or_else(|| "en".into()),
            speaker: None,
            held: witty_shell::Hand::Pointer,
            touches: false,
        }
    }

    fn say(&mut self, words: impl Into<String>, bad: bool, ask: &mut Ask) {
        let words = words.into();
        ask.announce(words.clone());
        ask.refresh();
        self.toast = Some((words, bad, Instant::now() + SAID));
    }

    /// How pages look: for the modules' own pages, and with `book` for the pages of a book.
    fn look(&self, book: bool) -> Look {
        let Some(v) = &self.viewport else { return Look::default() };
        Look {
            width: v.size.0,
            height: v.size.1,
            text_scale: v.comfort.text_scale * if book { self.shelf.kept.text_size * book_from_afar(v) } else { from_afar(v) },
            reduce_motion: v.comfort.reduce_motion,
            high_contrast: v.comfort.high_contrast,
            bold_text: v.comfort.bold_text,
            dark: themes::dark(&self.theme),
            locale: self.locale.clone(),
            wears: Some(self.theme.clone()),
            books: self.shelf.kept.books,
            ..Look::default()
        }
    }

    fn seen(&self, size: (f32, f32)) -> Seen {
        let look = Look { width: size.0, ..self.look(false) };
        let tv = self.viewport.is_some_and(|v| v.tv);
        Seen { size, form: if tv { "tv" } else { look.form() }.to_owned(), locale: self.locale.clone(), reduce_motion: look.reduce_motion }
    }

    // Reading aloud.

    /// The system's voice, which starts when it is first needed.
    fn speaker(&mut self) -> Result<&mut Box<dyn Speaker>, String> {
        if self.speaker.is_none() {
            let Some(work) = &self.work else { return Err("The app isn't ready yet.".into()) };
            self.speaker = Some(voice::speaker(work.told())?);
        }
        self.speaker.as_mut().ok_or_else(String::new)
    }

    /// The voices there are, for the settings.
    fn list_voices(&mut self) {
        match self.speaker().map(|s| s.voices()) {
            Ok(voices) => self.shelf.voices = voices,
            Err(e) => log::warn!("{e}"),
        }
    }

    fn hush(&mut self) {
        if let Some(s) = &mut self.speaker {
            s.hush();
        }
    }

    /// Says something aloud, in the voice the person chose for its language.
    fn speak(&mut self, n: u64, text: String, tag: Option<String>, ask: &mut Ask) -> Result<(), String> {
        let tag = tag.unwrap_or_else(|| self.locale.clone());
        let of = library::language(&tag);
        if !self.shelf.kept.voice.heard.contains(&of) {
            let heard = of.clone();
            self.change(|k| k.voice.heard.push(heard), ask);
        }
        let kept = &self.shelf.kept.voice;
        let line = Line { n, text, language: tag, voice: kept.chosen.get(&of).cloned(), speed: kept.speed };
        self.speaker()?.say(line)
    }

    // Where the person is.

    fn new_entry(&mut self, route: String, place: Option<usize>) -> Entry {
        self.count += 1;
        Entry {
            id: self.count,
            route,
            page: None,
            place: place.map(|m| (m, None)),
            seen: None,
            more: Vec::new(),
            asked: HashSet::new(),
            problem: None,
        }
    }

    /// Goes to an address: a page of the app or of a module, a book, or a place on the web.
    fn go(&mut self, to: &str, ask: &mut Ask) {
        ask.refresh();
        if ["https://", "http://", "mailto:"].iter().any(|p| to.starts_with(p)) {
            return ask.open_link(to);
        }
        if let Some(key) = to.strip_prefix("/read/") {
            let file = self.shelf.book(key).map(|b| b.file.clone());
            return match file {
                Some(file) => self.open(file),
                None => self.say("That book isn't in the library any more.", true, ask),
            };
        }
        let here = self.trail.last().and_then(|e| e.place.as_ref()).map(|(m, _)| *m);
        let to = match to {
            "/settings" | "native:settings" | "native:moduleSettings" => pages::SETTINGS.to_owned(),
            "/" | "/home" => pages::LIBRARY.to_owned(),
            // An address of a module's own page is inside that module.
            to if here.is_some() && !to.starts_with("/page/wittyreader-") && !to.starts_with("/module/") => {
                format!("/module/{}{to}", here.unwrap_or_default())
            }
            to => to.to_owned(),
        };
        let module = to.strip_prefix("/module/").map(|rest| rest.split('/').next().unwrap_or_default().parse::<usize>());
        let module = match module {
            Some(Ok(m)) if m < self.shelf.modules.len() => Some(m),
            Some(_) => return self.say("There is no such page.", true, ask),
            None => None,
        };
        // A place of the menu is where Back ends.
        if self.chrome.as_ref().is_some_and(|c| c.tabs().any(|tab| tab == to)) || to == pages::LIBRARY {
            self.trail.clear();
        }
        if self.trail.last().is_some_and(|e| e.route == to) {
            self.trail.pop();
        }
        if self.trail.len() >= DEEP {
            self.trail.remove(1);
        }
        let entry = self.new_entry(to.clone(), module);
        let id = entry.id;
        self.trail.push(entry);
        if let Some(m) = module {
            self.visit(id, m, &to);
        } else if to == pages::VOICE {
            self.list_voices();
        } else if to == pages::SERVER {
            self.look_far();
        } else if to.starts_with(pages::NOTES) || to.starts_with("/page/wittyreader-book") {
            self.read_notes(pages::split(&to).1.get("key").cloned());
        }
    }

    /// Asks the server for the books its page lists.
    fn look_far(&self) {
        let Some((path, params)) = self.trail.last().map(|e| pages::split(&e.route)) else { return };
        if path == pages::SERVER && self.shelf.kept.server.is_some() {
            let given = |k: &str| params.get(k).cloned().unwrap_or_default();
            let (kind, words) = (given("kind"), given("search"));
            self.far(|l| async move { l.far_look(&kind, &words).await });
        }
    }

    /// Does something with the server. What comes of it arrives as [`Done::Far`].
    fn far<F>(&self, what: impl FnOnce(Library) -> F)
    where
        F: Future<Output = ()> + Send + 'static,
    {
        if let (Some(work), Some(library)) = (&self.work, self.library.clone()) {
            let doing = what(library);
            work.start(async move {
                doing.await;
                Done::Far
            });
        }
    }

    /// Opens a module's own page.
    fn visit(&self, entry: u64, module: usize, route: &str) {
        let (Some(work), Some(library)) = (&self.work, self.library.clone()) else { return };
        let inside = route.strip_prefix(&format!("/module/{module}")).filter(|r| !r.is_empty()).unwrap_or("/settings").to_owned();
        let look = self.look(false);
        work.start(async move {
            let place = library.reader().modules()[module].visit(&inside, &look).await;
            Done::Place(entry, place.map_err(|p| said(&p)))
        });
    }

    fn read_notes(&self, only: Option<String>) {
        if let (Some(work), Some(library)) = (&self.work, self.library.clone()) {
            work.alter(async move {
                library.read_notes(only.as_deref()).await;
                Ok(String::new())
            });
        }
    }

    /// Opens a file to read it.
    fn open(&mut self, file: PathBuf) {
        let look = self.look(true);
        if let (Some(work), Some(library)) = (&self.work, self.library.clone()) {
            self.opening = Some(file.clone());
            work.start(async move {
                let opened = library.open(&file, &look).await.map(Box::new).map_err(|p| {
                    log::warn!("{} can't be opened: {}", file.display(), said(&p));
                    Refusal::of(&p, &file)
                });
                Done::Opened(file, opened)
            });
        }
    }

    /// A file can't be opened: a page says why, and has the ways on. It stays until the person leaves it.
    fn refused(&mut self, file: &std::path::Path, what: Refusal, ask: &mut Ask) {
        self.close_book(ask);
        let name = file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let Refusal { title, why } = what;
        let key = library::key(file);
        if self.trail.is_empty() {
            self.go(pages::LIBRARY, ask);
        }
        self.go(&pages::address(pages::PROBLEM, &[("file", &name), ("title", &title), ("why", &why), ("key", &key)]), ask);
        ask.announce(format!("{title}. {why}"));
    }

    /// Closes the open book, and keeps where the person is.
    fn close_book(&mut self, ask: &mut Ask) {
        let Some(book) = self.reading.take() else { return };
        self.hush();
        if let Some(library) = &self.library {
            library.reached(&book.file, book.book());
            library.remember_place(&book.file, book.book().place().0);
            if let Err(e) = library.change(|k| book.keep(k)) {
                self.say(e, true, ask);
            }
        }
        self.read_notes(Some(library::key(&book.file)));
        if let (Some(work), Some(library)) = (&self.work, self.library.clone().filter(|l| l.copy_at(&book.file).is_some())) {
            work.alter(async move { library.far_sync(false).await });
        }
        ask.title("WittyReader");
        ask.refresh();
        self.trail.iter_mut().for_each(Entry::stale);
    }

    /// Adds files and folders. One file alone is opened.
    fn add(&mut self, paths: Vec<PathBuf>, open: bool, ask: &mut Ask) {
        if paths.is_empty() {
            return;
        }
        let (Some(work), Some(library)) = (&self.work, self.library.clone()) else { return self.waiting.extend(paths) };
        let one = (open && paths.len() == 1 && paths[0].is_file()).then(|| paths[0].clone());
        if let Some(file) = one {
            return self.open(file);
        }
        work.start(async move {
            let added = library.add(&paths).await;
            Done::Added(added, None)
        });
        ask.announce("Adding…");
    }

    /// Changes how the app looks, or something else it keeps.
    fn change(&mut self, how: impl FnOnce(&mut kept::Kept), ask: &mut Ask) {
        if let Some(library) = &self.library {
            let kept = library.change(how);
            self.shelf.kept = library.kept();
            if let Some(book) = &mut self.reading {
                book.settings(&self.shelf.kept);
            }
            if let Err(e) = kept {
                self.say(e, true, ask);
            }
        }
        self.trail.iter_mut().for_each(Entry::stale);
        ask.refresh();
    }

    /// Wears a theme of the person's that is new or was changed. An empty ID is the Look's own.
    fn wear_own(&mut self, id: String, ask: &mut Ask) {
        self.shelf.themes = themes::all(&self.data);
        // It may look other than before under the same name.
        self.themed = None;
        self.change(
            |k| {
                // A theme that is chosen is worn, whatever the system is set to.
                k.matches &= id.is_empty();
                k.theme = id;
            },
            ask,
        );
    }

    /// Has a file or files chosen, one of the app's own dialogs.
    fn choose(&self, title: &str) -> rfd::FileDialog {
        rfd::FileDialog::new().set_title(title)
    }

    /// Does one of the app's own commands.
    fn command(&mut self, op: &str, item: &str, params: &serde_json::Map<String, Value>, ask: &mut Ask) {
        let Some(library) = self.library.clone() else { return };
        let given = |k: &str| params.get(k).map(|v| v.as_str().map_or_else(|| v.to_string(), str::to_owned)).unwrap_or_default();
        let key = if item.is_empty() { given("key") } else { item.to_owned() };
        let book = self.shelf.book(&key).cloned();
        let work = |this: &Self, how: std::pin::Pin<Box<dyn Future<Output = Result<String, String>> + Send>>| {
            if let Some(work) = &this.work {
                work.alter(how);
            }
        };
        match op {
            "addFiles" => {
                let endings = self.shelf.endings.clone();
                let chosen = self.choose("Open a book, or add several").add_filter("Books, PDFs and comics", &endings).pick_files();
                self.add(chosen.unwrap_or_default(), true, ask);
            }
            "addFolder" => {
                let chosen = self.choose("Add a folder of books").pick_folders();
                self.add(chosen.unwrap_or_default(), false, ask);
            }
            "removeFolder" => {
                let path = PathBuf::from(given("path"));
                work(
                    self,
                    Box::pin(async move {
                        library.remove_folder(&path).map(|()| "The folder is out of the library. Its files are where they were.".into())
                    }),
                );
            }
            "rescan" => {
                library.rescan();
                self.say("Looking through your folders…", false, ask);
            }
            "remove" => {
                let Some(book) = book else { return };
                if self.trail.len() > 1 {
                    self.trail.pop();
                } else {
                    self.go(pages::LIBRARY, ask);
                }
                work(
                    self,
                    Box::pin(
                        async move { library.remove(&book.file, book.alone).map(|()| format!("{} is out of the library.", book.title)) },
                    ),
                );
            }
            "reveal" => {
                let folder = book.as_ref().and_then(|b| b.file.parent()).map(std::path::Path::to_owned);
                if let Some(Err(e)) = folder.map(open::that_detached) {
                    self.say(format!("The folder can't be opened: {e}"), true, ask);
                }
            }
            "exportNotes" | "exportNotesFile" | "exportBook" | "exportBookFile" | "backup" => {
                let one = op.starts_with("exportBook");
                let only = book.as_ref().map(|b| b.key.clone()).filter(|_| one);
                let name = book.as_ref().filter(|_| one).map_or("Notes".to_owned(), |b| format!("{} notes", file_name(&b.title)));
                // What the page of notes shows is what is written out.
                let shows = matches!(op, "exportNotes" | "exportNotesFile");
                let asked = self.trail.last().filter(|_| shows).map(|e| pages::split(&e.route).1).unwrap_or_default();
                let meanings = self.shelf.kept.meanings.clone();
                let file = !matches!(op, "exportNotes" | "exportBook");
                if let Some(work) = &self.work {
                    work.start(async move {
                        let all = library.read_notes(only.as_deref()).await;
                        let shown = notes::filtered(&all, &asked);
                        if shown.is_empty() {
                            return Done::Say(Ok("There are no notes to save.".into()));
                        }
                        if !file {
                            return Done::Save(format!("{name}.md"), notes::markdown(shown, &meanings).into_bytes());
                        }
                        match library.backup(shown.into_iter().cloned().collect()).await {
                            Ok(bytes) => Done::Save(format!("{name}.json"), bytes),
                            Err(e) => Done::Say(Err(e)),
                        }
                    });
                }
            }
            "colours" => self.go("/page/wittyreader-colours", ask),
            "importNotes" => {
                let Some(file) = self.choose("Bring in notes").add_filter("Notes from WittyReader", &["json"]).pick_file() else { return };
                work(
                    self,
                    Box::pin(async move {
                        let big = std::fs::metadata(&file).map_err(|e| format!("The file can't be read: {e}"))?.len() > notes::LARGEST;
                        if big {
                            return Err("That file is too big to be a file of notes.".into());
                        }
                        let bytes = std::fs::read(&file).map_err(|e| format!("The file can't be read: {e}"))?;
                        let how = library.restore(&bytes).await;
                        library.read_notes(None).await;
                        how
                    }),
                );
            }
            "importTheme" => {
                let Some(file) = self.choose("Bring in a theme").add_filter("Themes", &["zip"]).pick_file() else { return };
                match themes::bring(&self.data, &file) {
                    Ok(id) => {
                        self.wear_own(id, ask);
                        self.say("The app wears it now.", false, ask);
                    }
                    Err(e) => self.say(e, true, ask),
                }
            }
            "makeTheme" => match themes::begin(&self.data, &self.theme) {
                Ok(id) => {
                    self.wear_own(id, ask);
                    self.go(pages::THEME, ask);
                }
                Err(e) => self.say(e, true, ask),
            },
            "exportTheme" => {
                if let (Some((name, bytes)), Some(work)) = (themes::packed(&self.data, &self.shelf.kept.theme), &self.work) {
                    work.start(async move { Done::Save(format!("{}.zip", file_name(&name)), bytes) });
                }
            }
            "removeTheme" => {
                let id = self.shelf.kept.theme.clone();
                match themes::remove(&self.data, &id) {
                    Ok(()) => {
                        self.wear_own(String::new(), ask);
                        self.back(ask);
                        self.say("The theme is deleted.", false, ask);
                    }
                    Err(e) => self.say(e, true, ask),
                }
            }
            "dropCopies" => work(self, Box::pin(async move { library.drop_every_copy().map(|()| "The copies are deleted.".into()) })),
            "set" if given("name") == "server" => {
                let id = given("value");
                self.far(|l| async move {
                    l.far_use(&id).await;
                    l.far_look("", "").await;
                });
            }
            "set" if given("name").starts_with("theme-") => {
                let (name, id) = (given("name"), self.shelf.kept.theme.clone());
                match themes::alter(&self.data, &id, &name["theme-".len()..], &given("value")) {
                    Ok((id, said)) => {
                        self.wear_own(id, ask);
                        if !said.is_empty() {
                            self.say(said, false, ask);
                        }
                    }
                    Err(e) => {
                        // What was typed or chosen isn't kept: the page shows what is.
                        self.trail.iter_mut().for_each(Entry::stale);
                        self.say(e, true, ask);
                    }
                }
            }
            "set" => {
                let (name, value) = (given("name"), given("value"));
                self.change(
                    |k| match name.as_str() {
                        "look" => k.look = value,
                        "theme" => {
                            // A theme that is chosen is worn, also when it is dark and the system is light.
                            k.matches &= value.is_empty();
                            k.theme = value;
                        }
                        "matches" => k.matches = value == "true",
                        "tv" => k.tv = value == "true",
                        "letters" => style(&mut k.books.letters, value),
                        "margins" => style(&mut k.books.margins, value),
                        "lines" => style(&mut k.books.lines, value),
                        meaning if meaning.starts_with("meaning-") => {
                            let colour = meaning["meaning-".len()..].to_owned();
                            let words: String = value.trim().chars().take(40).collect();
                            if words.is_empty() {
                                k.meanings.remove(&colour);
                            } else {
                                k.meanings.insert(colour, words);
                            }
                        }
                        "voiceSpeed" => k.voice.speed = value.parse::<f32>().map_or(1.0, |n| (n / 100.0).clamp(0.5, 2.5)),
                        "textSize" => k.text_size = value.parse::<f32>().map_or(1.0, |n| (n / 100.0).clamp(0.6, 2.5)),
                        name => match name.strip_prefix("voice-") {
                            Some(language) if value.is_empty() => _ = k.voice.chosen.remove(language),
                            Some(language) => _ = k.voice.chosen.insert(language.to_owned(), value),
                            None => {}
                        },
                    },
                    ask,
                );
            }
            "hear" => {
                let words = "This is how books are read to you.".to_owned();
                if let Err(e) = self.speak(voice::number(), words, Some("en".into()), ask) {
                    self.say(e, true, ask);
                }
            }
            "serverFind" => {
                let typed = given("address");
                if !typed.trim().is_empty() {
                    self.far(|l| async move { l.far_find(&typed).await });
                }
            }
            "serverPair" => self.far(|l| async move { l.far_pair().await }),
            "serverCancel" => library.far_cancel(),
            "serverAdd" => library.far_add(),
            "serverMore" => self.far(|l| async move { l.far_more().await }),
            "serverLeave" => work(self, Box::pin(async move { library.far_leave().await })),
            "serverSync" => work(
                self,
                Box::pin(async move {
                    let words = library.far_sync(true).await?;
                    Ok(if words.is_empty() { "The copies and your places are as the server has them.".into() } else { words })
                }),
            ),
            "serverRead" => {
                let used = self.shelf.kept.server.as_ref().map(|k| k.id.clone()).unwrap_or_default();
                let copy = self.shelf.kept.copies.iter().find(|c| c.id == item && c.server == used).map(|c| c.file.clone());
                match (copy, &self.work) {
                    (Some(file), _) => self.open(file),
                    (None, Some(work)) => {
                        let id = item.to_owned();
                        work.start(async move {
                            match library.far_get(&id).await {
                                Ok(file) => Done::Added(library::Added { files: vec![file.clone()], ..Default::default() }, Some(file)),
                                Err(e) => Done::Say(Err(e)),
                            }
                        });
                    }
                    (None, None) => {}
                }
            }
            "serverGet" => {
                let id = item.to_owned();
                work(self, Box::pin(async move { library.far_get(&id).await.map(|_| "The book is on this device now.".into()) }));
            }
            "serverStop" => library.far_stop(item),
            "serverDrop" => {
                let id = item.to_owned();
                work(self, Box::pin(async move { library.drop_copy(&id).map(|()| "The copy is deleted.".into()) }));
            }
            "openNote" => {
                let Some(book) = book else { return };
                self.mark = given("id").parse().ok();
                self.open(book.file);
            }
            _ => log::warn!("Nothing does {op}"),
        }
    }

    // What a page asks for.

    fn outcomes(&mut self, all: Vec<Outcome>, ask: &mut Ask) {
        for outcome in all {
            match outcome {
                Outcome::Query(changes) => self.query(changes),
                Outcome::Run(deed) => self.run(*deed, ask),
                Outcome::Items(url) => {
                    if let Some(e) = self.trail.last_mut() {
                        if url.is_empty() { e.stale() } else { e.more.push(url) }
                    }
                }
                // What is due by itself: once is enough while an answer is on its way.
                Outcome::Reread(url) => {
                    if let Some(e) = self.trail.last_mut().filter(|e| !e.more.contains(&url)) {
                        e.more.push(url);
                    }
                }
                Outcome::RereadPage => {
                    if let Some(e) = self.trail.last_mut() {
                        e.stale();
                    }
                }
                Outcome::Focus(id) => ask.focus(id),
                Outcome::Say(words) => ask.announce(words),
                Outcome::Again => {
                    if let Some(library) = &self.library {
                        library.rescan();
                    }
                    self.trail.iter_mut().for_each(Entry::stale);
                }
                Outcome::Search(words) => self.go(&pages::address(pages::LIBRARY, &[("search", &words)]), ask),
                // Pages change how a list is shown by themselves, and the app asks for no words.
                Outcome::View { .. } | Outcome::Words { .. } => {}
            }
        }
        ask.refresh();
    }

    /// The page's filters, its order or its search changed.
    fn query(&mut self, changes: Vec<(String, String)>) {
        let look = self.look(false);
        let Some(e) = self.trail.last_mut() else { return };
        if let Some((_, place)) = &e.place {
            if let (Some(place), Some(work)) = (place.clone(), &self.work) {
                let id = e.id;
                work.start(async move {
                    let how = place.param(&look, changes.into_iter().collect()).await;
                    Done::Place(id, how.map(|()| place).map_err(|p| said(&p)))
                });
            }
            return;
        }
        let (path, mut params) = pages::split(&e.route);
        let path = path.to_owned();
        params.extend(changes);
        let pairs: Vec<(&str, &str)> = params.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
        e.route = pages::address(&path, &pairs);
        e.stale();
        self.look_far();
    }

    /// Carries out an action of a page.
    fn run(&mut self, deed: Deed, ask: &mut Ask) {
        let does = &deed.action;
        // The page asks what has to be asked, and gives the action again without its question.
        if !does.confirm.is_empty() || !does.phrase.is_empty() || !does.reauth.is_empty() {
            let asked = self.trail.last_mut().and_then(|e| e.page.as_deref_mut()).map(|page| page.ask(deed));
            return self.outcomes(asked.unwrap_or_default(), ask);
        }
        match does.kind.as_str() {
            "navigate" => self.go(&does.to.clone(), ask),
            "back" => _ = self.back(ask),
            "external" => self.go(&does.url.clone(), ask),
            "native" => self.go(&format!("native:{}", does.to), ask),
            "copy" => {
                ask.copy(does.params.text("text"));
                self.say("Copied.", false, ask);
            }
            "command" if does.op.starts_with("wittyreader:") => {
                let op = does.op["wittyreader:".len()..].to_owned();
                if let Some(control) = &deed.control
                    && let Some(page) = self.trail.last_mut().and_then(|e| e.page.as_deref_mut())
                {
                    page.kept(control);
                }
                let (item, params) = (does.item.clone(), does.params.clone());
                self.command(&op, &item, &params, ask);
            }
            _ => self.module_does(deed),
        }
    }

    /// Carries out an action of a module's page.
    fn module_does(&mut self, deed: Deed) {
        let look = self.look(false);
        let Some(e) = self.trail.last() else { return };
        let (Some((_, Some(place))), Some(work)) = (&e.place, &self.work) else { return };
        let (place, id) = (place.clone(), e.id);
        let node = deed.control.or(deed.form).unwrap_or(deed.section);
        work.start(async move { Done::Answer(id, Box::new(place.act(&look, &deed.action, &node).await)) });
    }

    /// What a module's page answered.
    fn answered(&mut self, id: u64, done: witty_app::Done, ask: &mut Ask) {
        if let Some(e) = self.trail.iter_mut().find(|e| e.id == id) {
            // Its page changed with it, or says what is wrong.
            e.stale();
        }
        if let Some(note) = done.note {
            let words = [note.title, note.text].into_iter().filter(|w| !w.is_empty()).collect::<Vec<_>>().join(". ");
            self.say(words, matches!(note.tone.as_str(), "danger" | "error" | "warning"), ask);
        }
        if let Some(words) = done.copy {
            ask.copy(words);
        }
        if let Some(url) = done.web {
            ask.open_link(url);
        }
        if let Some(file) = done.download
            && let (Some(work), Some(library)) = (&self.work, self.library.clone())
            && let Some((m, _)) = self.trail.iter().find(|e| e.id == id).and_then(|e| e.place.as_ref())
        {
            let m = *m;
            work.start(async move {
                match library.reader().modules()[m].read(&file.url).await {
                    Ok(bytes) => Done::Save(file_name(&file.name), bytes),
                    Err(p) => Done::Say(Err(said(&p))),
                }
            });
        }
        if done.back || done.close {
            self.back(ask);
        }
        if let Some(go) = done.go {
            self.go(&go.to, ask);
        }
        ask.refresh();
    }

    /// Goes back. `false`: there is nowhere to go back to.
    fn back(&mut self, ask: &mut Ask) -> bool {
        ask.refresh();
        if let Some(book) = &mut self.reading {
            if !book.back(ask) {
                self.close_book(ask);
            }
            return true;
        }
        if let Some(page) = self.trail.last_mut().and_then(|e| e.page.as_deref_mut()).filter(|p| p.is_asking()) {
            let closed = page.close();
            self.outcomes(closed, ask);
            return true;
        }
        if self.chrome.as_mut().is_some_and(Chrome::close_list) {
            return true;
        }
        if self.trail.len() > 1 {
            self.trail.pop();
            if let Some(e) = self.trail.last_mut() {
                e.stale();
            }
            return true;
        }
        let home = self.trail.first().is_none_or(|e| e.route.starts_with(pages::LIBRARY));
        if !home {
            self.go(pages::LIBRARY, ask);
        }
        !home
    }

    fn asks(&mut self, asks: Asks, ask: &mut Ask) {
        match asks {
            Asks::Nothing => {}
            Asks::Close => self.close_book(ask),
            Asks::Say(words, bad) => self.say(words, bad, ask),
            Asks::Size(by) => {
                self.change(|k| k.text_size = if by == 0.0 { 1.0 } else { (k.text_size * by).clamp(0.6, 2.5) }, ask);
                let words = format!("The words are at {}%", (self.shelf.kept.text_size * 100.0).round());
                ask.announce(words);
            }
            Asks::Speak(n, words, language) => {
                if let Err(e) = self.speak(n, words, language, ask) {
                    let stops = self.reading.as_mut().zip(self.work.as_ref()).map(|(book, work)| book.spoken(n, Err(e), work));
                    self.asks(stops.unwrap_or(Asks::Nothing), ask);
                }
            }
            Asks::Hush => self.hush(),
            Asks::Mean(words, language) => {
                if let (Some(work), Some(library)) = (&self.work, self.library.clone()) {
                    let language = language.unwrap_or_else(|| self.locale.clone());
                    work.start(async move {
                        let (looking, asked) = (words.clone(), library);
                        let how = tokio::task::spawn_blocking(move || asked.dictionaries().look(&language, &looking)).await;
                        Done::Meant(words, how.unwrap_or_else(|e| Err(format!("The dictionary can't be read: {e}"))))
                    });
                }
            }
            Asks::Keep => self.keep_reading(ask),
            Asks::Letters(name) => self.change(|k| style(&mut k.books.letters, name), ask),
            Asks::Second => self.second_copy(),
            Asks::Speed(by) => {
                self.change(|k| k.voice.speed = ((k.voice.speed + by) * 10.0).round().clamp(5.0, 25.0) / 10.0, ask);
                let again = self.reading.as_mut().map_or(Asks::Nothing, Reading::again);
                self.asks(again, ask);
            }
        }
    }

    /// Keeps what was chosen and learned in the open book.
    fn keep_reading(&mut self, ask: &mut Ask) {
        let Some(book) = self.reading.take() else { return };
        self.change(|k| book.keep(k), ask);
        self.reading = Some(book);
    }

    /// A second copy of the open book, to draw the right page of two.
    fn second_copy(&self) {
        let look = self.look(true);
        if let (Some(book), Some(work), Some(library)) = (&self.reading, &self.work, self.library.clone()) {
            let file = book.file.clone();
            work.start(async move {
                let opened = library.reader().open(&file, &look).await.map(Box::new).map_err(|p| said(&p));
                Done::Second(file, opened)
            });
        }
    }

    /// Something was done on another thread.
    fn done(&mut self, done: Done, ask: &mut Ask) {
        match done {
            Done::Started(Err(e)) => self.problem = Some(e),
            Done::Started(Ok((library, wrong))) => {
                self.shelf.kept = library.kept();
                self.library = Some(library);
                if !wrong.is_empty() {
                    self.say(wrong.join(" "), true, ask);
                }
            }
            Done::Shelf(shelf) => {
                let first = self.trail.is_empty();
                // What the person is changing now is newer than what was read before it.
                let kept = self.library.as_ref().map(Library::kept).unwrap_or_default();
                let far = self.library.as_ref().map(Library::far).unwrap_or_default();
                let voices = std::mem::take(&mut self.shelf.voices);
                self.shelf = Shelf { kept, far, voices, ..*shelf };
                self.trail.iter_mut().for_each(Entry::stale);
                if first {
                    self.go(pages::LIBRARY, ask);
                    let waiting = std::mem::take(&mut self.waiting);
                    self.add(waiting, true, ask);
                }
            }
            Done::Sentence(n, how) => {
                if let (Some(book), Some(library), Some(work)) = (&mut self.reading, &self.library, &self.work) {
                    let asks = book.sentence(n, how, library, work);
                    self.asks(asks, ask);
                }
            }
            Done::Spoken(n, how) => {
                if let (Some(book), Some(work)) = (&mut self.reading, &self.work) {
                    let asks = book.spoken(n, how, work);
                    self.asks(asks, ask);
                }
            }
            Done::Far => {
                let Some(library) = &self.library else { return };
                let was = matches!(self.shelf.far.step, Step::In(_));
                (self.shelf.far, self.shelf.kept) = (library.far(), library.kept());
                self.trail.iter_mut().filter(|e| e.route.starts_with("/page/wittyreader-")).for_each(Entry::stale);
                if !was && matches!(self.shelf.far.step, Step::In(_)) {
                    self.look_far();
                }
            }
            Done::Added(added, open) => {
                if let Some(work) = &self.work {
                    work.changed();
                }
                let count = |n: usize, one: &str, many: &str| match n {
                    0 => None,
                    1 => Some(format!("1 {one}")),
                    n => Some(format!("{n} {many}")),
                };
                let there: Vec<String> =
                    [count(added.files.len(), "file", "files"), count(added.folders, "folder", "folders")].into_iter().flatten().collect();
                let mut words = if there.is_empty() { String::new() } else { format!("{} added. ", there.join(" and ")) };
                let more = added.refused.len().saturating_sub(3);
                words += &added.refused.iter().take(3).cloned().collect::<Vec<_>>().join(" ");
                if more > 0 {
                    words += &format!(" And {more} more.");
                }
                self.say(words.trim().to_owned(), !added.refused.is_empty(), ask);
                if let Some(file) = open {
                    self.open(file);
                }
            }
            Done::Opened(file, opened) => {
                if self.opening.as_ref() != Some(&file) {
                    return;
                }
                self.opening = None;
                match opened {
                    Ok(opened) => {
                        self.close_book(ask);
                        // Back from it leads to where the person was, not to what was wrong before.
                        self.trail.retain(|e| !e.route.starts_with(pages::PROBLEM));
                        if self.trail.is_empty() {
                            self.go(pages::LIBRARY, ask);
                        }
                        let key = library::key(&file);
                        let author = self.shelf.book(&key).map(|b| b.author.clone()).unwrap_or_default();
                        let Some(library) = self.library.clone() else { return };
                        let print = library.print(&file).map(|(print, _)| print).unwrap_or_default();
                        let mut book = Reading::new(file, author, *opened, &library, &self.shelf.kept, print);
                        if let Some(work) = &self.work {
                            book.count(work);
                        }
                        book.holds(self.held);
                        book.touched_with(self.touches);
                        ask.title(format!("{} – WittyReader", book.title()));
                        if let (Some(mark), Some(work)) = (self.mark.take(), &self.work) {
                            book.show(mark, work);
                        }
                        self.reading = Some(book);
                    }
                    Err(e) => {
                        self.mark = None;
                        self.refused(&file, e, ask);
                    }
                }
                if let Some(work) = &self.work {
                    work.changed();
                }
            }
            Done::Place(id, place) => {
                if let Some(e) = self.trail.iter_mut().find(|e| e.id == id) {
                    match place {
                        Ok(place) => {
                            if let Some((_, there)) = &mut e.place {
                                *there = Some(place);
                            }
                            e.stale();
                        }
                        Err(p) => e.problem = Some(p),
                    }
                }
            }
            Done::Answer(id, done) => self.answered(id, *done, ask),
            Done::Paired(how) => {
                if let Some(book) = &mut self.reading {
                    let asks = book.paired(how);
                    self.asks(asks, ask);
                }
            }
            Done::Second(file, opened) => {
                if let (Some(book), Ok(opened)) = (self.reading.as_mut().filter(|b| b.file == file), opened) {
                    book.second(opened.book);
                }
            }
            Done::Note(to, words) => {
                if let (Some(book), Some(work)) = (&mut self.reading, &self.work) {
                    book.noted(to, words, work);
                }
            }
            Done::Words(item, page, words) => {
                let asks = match (&mut self.reading, &self.work) {
                    (Some(book), Some(work)) if book.item == item => book.words_came(page, words, work),
                    _ => Asks::Nothing,
                };
                self.asks(asks, ask);
            }
            Done::Counted(all) => {
                if let Some(book) = &mut self.reading {
                    book.counted(all);
                }
            }
            Done::Nothing => {}
            Done::Turned(how) => {
                let look = self.look(true);
                if let (Some(book), Some(library), Some(work)) = (&mut self.reading, &self.library, &self.work) {
                    let asks = book.turned(how, library, work, &look, ask);
                    self.asks(asks, ask);
                }
            }
            Done::Found(words, hits) => {
                if let Some(book) = &mut self.reading {
                    let asks = book.found(words, hits);
                    self.asks(asks, ask);
                }
            }
            Done::Meant(words, how) => {
                if let Some(said) = self.reading.as_mut().and_then(|book| book.meant(words, how)) {
                    ask.announce(said);
                }
            }
            Done::Marked(how) => {
                if let (Some(book), Some(work)) = (&mut self.reading, &self.work) {
                    book.marked(work);
                }
                match how {
                    Ok(words) if words.is_empty() => {}
                    Ok(words) => self.say(words, false, ask),
                    Err(e) => self.say(e, true, ask),
                }
            }
            Done::Picture(url, picture) => {
                self.art.arrived(&url, picture);
                return ask.redraw();
            }
            Done::Say(Ok(words)) => self.say(words, false, ask),
            Done::Say(Err(words)) => self.say(words, true, ask),
            Done::Save(name, bytes) => {
                if let Some(file) = self.choose("Save").set_file_name(name).save_file() {
                    match witty_app::paths::write(&file, &bytes) {
                        Ok(()) => self.say(format!("Saved in {}.", file.display()), false, ask),
                        Err(e) => self.say(format!("It can't be saved there: {e}"), true, ask),
                    }
                }
            }
        }
        ask.refresh();
    }

    // Drawing.

    fn wear(&mut self, v: &Viewport) {
        let kept = &self.shelf.kept;
        let now = (kept.look.clone(), kept.theme.clone(), kept.matches, v.comfort.light);
        if self.library.is_some() && self.themed.as_ref() != Some(&now) {
            self.theme = Arc::new(themes::worn(&self.data, kept, v.comfort.light));
            self.skin = Skin::of(&self.theme);
            self.themed = Some(now);
        }
    }

    /// The system's own title bar goes with the theme.
    fn dress(&mut self, ask: &mut Ask) {
        let ground = self.theme.colour("bg");
        if self.dressed != Some(ground) {
            self.dressed = Some(ground);
            let part = |token: &str| Rgba(self.theme.colour(token).over(ground).parts());
            ask.dark_window(themes::dark(&self.theme), ["bg", "fg", "border"].map(part));
        }
    }

    fn page_scene(&mut self, v: &Viewport, before: Option<&Scene>, text: &mut Text) -> Scene {
        let (all, seen) = (space(v), self.seen(v.size));
        let framed = (seen.clone(), self.shelf.kept.look.clone(), self.shelf.kept.server.is_some(), pages::is_new(&self.shelf));
        if self.framed.as_ref() != Some(&framed) {
            let menu = pages::menu(&self.shelf, &seen);
            let name = ServerName::plain("WittyReader");
            self.chrome = match self.chrome.take() {
                Some(old) if self.framed.as_ref().is_some_and(|(_, look, ..)| *look == framed.1) => old.renewed(menu, name, text),
                _ => Chrome::new(menu, name, &all, &self.theme, text),
            };
            self.framed = Some(framed);
        }
        if let Some(chrome) = &mut self.chrome {
            chrome.set_look(&all, &self.theme, text);
        }
        let look = self.look(false);
        let letters = 14.0 * v.comfort.text_scale * from_afar(v);
        let Some(e) = self.trail.last_mut() else {
            return parts::message(v.size, text, &self.skin, letters, "WittyReader", "Opening your library…");
        };
        if e.seen.as_ref() != Some(&seen) {
            let document = match &e.place {
                Some((_, Some(place))) => {
                    // The page was made for the window as it was: the module is asked for one that fits.
                    if e.seen.is_some()
                        && let Some(work) = &self.work
                    {
                        let (place, id) = (place.clone(), e.id);
                        work.start(async move { Done::Place(id, place.fit(&look).await.map(|()| place).map_err(|p| said(&p))) });
                    }
                    place.document()
                }
                Some((_, None)) => None,
                None => pages::page(&self.shelf, &e.route, &seen),
            };
            match (document, &mut e.page) {
                (Some(document), Some(page)) => page.replace(document, text),
                (Some(document), none) => {
                    let room = self.chrome.as_ref().map_or_else(|| all.clone(), |c| c.page_space(&document));
                    let room = fitted(room, v, &e.place, pages::widest(&self.shelf, &e.route));
                    *none = Some(Box::new(Page::new(document, room, &self.theme, text)));
                }
                (None, page) => *page = None,
            }
            e.asked.clear();
            e.seen = Some(seen.clone());
        }
        let Some(page) = &mut e.page else {
            let words = match (&e.problem, &e.place) {
                (Some(problem), _) => problem.as_str(),
                (None, Some(_)) => "Loading…",
                (None, None) => "This page isn't there any more. Escape goes back.",
            };
            return parts::message(v.size, text, &self.skin, letters, "WittyReader", words);
        };
        page.set_theme(&self.theme, text);
        let room = self.chrome.as_ref().map_or_else(|| all.clone(), |c| c.page_space(page.document()));
        let room = fitted(room, v, &e.place, pages::widest(&self.shelf, &e.route));
        let mut scene = page.scene(&room, before, text);
        let short = pages::is_short(&self.shelf, &e.route).then(|| lowered(&room, &scene)).flatten();
        let room = short.unwrap_or(room);
        if pages::is_short(&self.shelf, &e.route) {
            scene = page.scene(&room, before, text);
        }
        // Lists that are nearly seen to their end go on. Filling one may show the end of the next.
        for _ in 0..4 {
            let mut wanted: Vec<String> = page.wanted().map(str::to_owned).collect();
            wanted.append(&mut e.more);
            wanted.retain(|url| e.asked.insert(url.clone()));
            if wanted.is_empty() {
                break;
            }
            for url in wanted {
                match &e.place {
                    Some((_, Some(place))) => {
                        let node =
                            url.split_once("/sections/").and_then(|(_, r)| r.split(['/', '?']).next()).unwrap_or_default().to_owned();
                        if let Some(work) = &self.work {
                            let (place, id) = (place.clone(), e.id);
                            work.start(async move { Done::Place(id, place.more(&node, &url).await.map(|()| place).map_err(|p| said(&p))) });
                        }
                    }
                    Some(_) => {}
                    None => {
                        if let Some(items) = pages::more(&self.shelf, &e.route, &url, &seen) {
                            page.fill(items, text);
                        }
                    }
                }
            }
            scene = page.scene(&room, before, text);
        }
        if let Some(chrome) = &mut self.chrome {
            chrome.show(page.document(), scene.scrollers.first().is_some_and(|s| s.offset > 0.0));
            chrome.set_dock(page.dock_height());
            if let Some((width, height)) = page.side_dock()
                && let Some(at) = chrome.dock_at(page.document(), width, height)
            {
                page.place_side_dock(&mut scene, at);
            }
            chrome.paint(&mut scene, before, text);
        }
        page.overlay(&mut scene, before, &all, text);
        scene
    }

    fn page(&self) -> Option<&Page> {
        self.trail.last()?.page.as_deref()
    }
}

impl App for Window {
    fn television(&self) -> bool {
        self.shelf.kept.tv
    }

    fn scene(&mut self, v: &Viewport, before: Option<&Scene>, text: &mut Text) -> Scene {
        self.viewport = Some(*v);
        self.wear(v);
        if let Some(before) = before {
            for page in self.trail.iter_mut().filter_map(|e| e.page.as_deref_mut()) {
                page.leave(before);
            }
        }
        let mut near = *v;
        near.comfort.text_scale *= from_afar(v);
        let letters = 14.0 * near.comfort.text_scale;
        let look = self.look(true);
        let mut scene = if let Some(problem) = &self.problem {
            parts::message(v.size, text, &self.skin, letters, "WittyReader can't start", problem)
        } else if let (Some(book), Some(work)) = (&mut self.reading, &self.work) {
            let mut around = Around { viewport: &near, look: &look, theme: &self.theme, skin: &self.skin, work, art: &mut self.art };
            let mut scene = book.scene(&mut around, before, text);
            // The page says itself that it has focus: a ring around the whole window would only be in the way.
            if self.focused.is_none_or(|id| id == Reading::page() || scene.node(id).is_none()) {
                scene.ring = None;
            }
            if matches!(book.wants(work, &look), Asks::Second) {
                self.second_copy();
            }
            scene
        } else {
            self.page_scene(v, before, text)
        };
        if let Some((words, bad, _)) = &self.toast {
            parts::toast(&mut scene, text, &self.skin, letters, words, *bad);
        }
        if self.over > 0 {
            parts::drop_here(&mut scene, text, &self.skin, letters, self.over);
        }
        scene
    }

    fn next(&self, scene: &Scene, from: NodeId, direction: Direction) -> Option<NodeId> {
        if let Some(book) = &self.reading {
            return book.next(scene, from, direction);
        }
        let page = self.page()?;
        if page.is_asking() {
            return None;
        }
        let Some(chrome) = self.chrome.as_ref().filter(|c| c.is_shown()) else {
            return page.next(scene, from, direction);
        };
        let rect = |id: NodeId| scene.node(id).map(|node| scene.on_screen(node).0).unwrap_or_default();
        // Staying where it is says there's nowhere to go, which the window's own order would otherwise find.
        let stay = || (direction != Direction::Next && direction != Direction::Previous).then_some(from);
        match chrome.stop_of(from) {
            Some(stop) => chrome
                .next(stop, direction)
                .or_else(|| {
                    let out = chrome.edge().and_then(against) == Some(direction);
                    out.then(|| page.towards(scene, rect(from), direction)).flatten()
                })
                .or_else(stay),
            None => page
                .next(scene, from, direction)
                .or_else(|| (chrome.edge() == Some(direction)).then(|| chrome.enter(rect(from))).flatten())
                .or_else(|| page.stray(scene, from, direction))
                .or_else(stay),
        }
    }

    fn keeps(&self, _: &Scene, from: NodeId, direction: Direction) -> bool {
        match &self.reading {
            Some(book) => book.keeps(from, direction),
            None => self.page().is_some_and(|page| page.keeps(from, direction)),
        }
    }

    fn in_hand(&mut self, hand: witty_shell::Hand) -> bool {
        self.held = hand;
        self.reading.as_mut().is_some_and(|book| book.holds(hand))
    }

    fn pressed_with(&mut self, pointer: witty_shell::Pointer) {
        self.touches = pointer != witty_shell::Pointer::Mouse;
        if let Some(book) = &mut self.reading {
            book.touched_with(self.touches);
        }
    }

    fn focused(&mut self, scene: &Scene, id: NodeId) -> bool {
        let before = self.focused.replace(id);
        if let Some(book) = &mut self.reading {
            // The ring is drawn around everything but the page.
            return book.gone_to(id) || (before == Some(Reading::page())) != (id == Reading::page());
        }
        let stop = self.chrome.as_ref().and_then(|c| c.stop_of(id));
        if stop.is_none()
            && let Some(page) = self.trail.last_mut().and_then(|e| e.page.as_deref_mut())
        {
            page.focused(scene, id);
        }
        self.chrome.as_mut().is_some_and(|c| c.focus_in(stop))
    }

    fn hovered(&mut self, _: &Scene, id: Option<NodeId>) -> bool {
        let over = id.is_some_and(|id| self.chrome.as_ref().is_some_and(|c| c.stop_of(id).is_some()));
        self.reading.is_none() && self.chrome.as_mut().is_some_and(|c| c.hover(over))
    }

    fn scrolled(&mut self, scene: &Scene) -> bool {
        let moved = scene.scrollers.first().is_some_and(|s| s.offset > 0.0);
        self.reading.is_none() && self.chrome.as_mut().is_some_and(|c| c.scroll(moved))
    }

    fn reveal(&self, scene: &mut Scene, id: NodeId) {
        match self.page().filter(|_| self.reading.is_none()) {
            Some(page) => page.reveal(scene, id),
            None => scene.reveal(id),
        }
    }

    fn grabs(&self, _: &Scene, id: NodeId) -> bool {
        self.reading.as_ref().is_some_and(|book| book.grabs(id))
    }

    fn pressed_by(&mut self, force: Option<f32>) {
        if let Some(book) = &mut self.reading {
            book.pressed_by(force);
        }
    }

    fn grabbed(&mut self, id: NodeId, x: f32, y: f32, done: bool, ask: &mut Ask) {
        let look = self.look(true);
        if let (Some(book), Some(work)) = (&mut self.reading, &self.work) {
            book.grabbed(id, (x, y), done, work, &look, ask);
        }
    }

    fn pinched(&mut self, by: f32, x: f32, y: f32, ask: &mut Ask) -> bool {
        let taken = self.reading.as_mut().is_some_and(|book| book.pinched(by, x, y));
        if taken {
            ask.refresh();
        }
        taken
    }

    fn wheeled(&mut self, dx: f32, dy: f32, ask: &mut Ask) -> bool {
        let look = self.look(true);
        let (Some(book), Some(work)) = (&mut self.reading, &self.work) else { return false };
        ask.refresh();
        book.wheeled(dx, dy, work, &look)
    }

    fn pictures(&mut self) -> &mut Pictures {
        &mut self.art.pictures
    }

    fn showing(&mut self, url: &str, width: u32, height: u32) {
        if url.starts_with("ink:") || !self.art.showing(url, (width, height)) {
            return;
        }
        // A module's own page says its pictures by the module's own addresses.
        let of_module = self.trail.last().and_then(|e| e.place.as_ref()).map(|(m, _)| *m).filter(|_| self.reading.is_none());
        let whole = match of_module {
            Some(m) if url.starts_with("/api/") => library::address(m, url),
            _ => url.to_owned(),
        };
        if let (Some(work), Some(library)) = (&self.work, &self.library) {
            work.picture(library, url.to_owned(), whole, (width, height));
        }
    }

    fn act(&mut self, action: Action, ask: &mut Ask) {
        ask.refresh();
        match action {
            Action::Control { node, part } if node == parts::READ => {
                let look = self.look(true);
                if let (Some(book), Some(work)) = (&mut self.reading, &self.work) {
                    let asks = book.press(&part, work, &look, ask);
                    self.asks(asks, ask);
                }
            }
            Action::Control { node, part } => {
                let pressed = self.trail.last_mut().and_then(|e| e.page.as_deref_mut()).map(|page| page.press(&node, &part));
                self.outcomes(pressed.unwrap_or_default(), ask);
            }
            Action::Frame(stop) => {
                if let Some(action) = self.chrome.as_mut().and_then(|c| c.pick(stop)) {
                    self.act(action, ask);
                }
            }
            Action::Navigate(to) => self.go(&to, ask),
            Action::Back => _ = self.back(ask),
            Action::Command { op, item, section, params, confirm } => {
                let params = serde_json::from_str(&params).unwrap_or_default();
                let action = Does { kind: "command".into(), op, item, params, confirm, ..Does::default() };
                self.run(Deed { action, section, ..Deed::default() }, ask);
            }
            Action::Play { item, .. } => self.go(&pages::read(&item), ask),
            Action::App(name) => log::warn!("Nothing does {name}"),
        }
    }

    fn event(&mut self, event: Event, ask: &mut Ask) -> bool {
        match &event {
            Event::FilesOver(n) => {
                self.over = (*n).max(1);
                ask.refresh();
                return self.library.is_some();
            }
            Event::FilesLeft => {
                self.over = 0;
                ask.refresh();
                return true;
            }
            Event::FilesDropped(paths) | Event::FilesOpened(paths) => {
                self.over = 0;
                let paths = paths.clone();
                ask.refresh();
                self.add(paths, true, ask);
                return true;
            }
            Event::Hidden => {
                if let Some(library) = &self.library
                    && let Err(e) = library.change(|_| {})
                {
                    log::warn!("{e}");
                }
                return false;
            }
            Event::Back => return self.back(ask),
            // Space presses what has focus, as everywhere. On the page of a book it turns it.
            Event::Key { key: Key::Named(NamedKey::Space), shift, ctrl: false, .. } => {
                let on_page = self.focused.is_none_or(|id| id == Reading::page());
                if !on_page || self.reading.is_none() {
                    ask.press(NamedKey::Enter);
                    return true;
                }
                let look = self.look(true);
                if let (Some(book), Some(work)) = (&mut self.reading, &self.work) {
                    let asks = book.turn(if *shift { Turn::Back } else { Turn::Next }, work, &look);
                    self.asks(asks, ask);
                    ask.refresh();
                }
                return true;
            }
            Event::Key { key: Key::Char('['), ctrl: true, .. } => return self.back(ask),
            Event::Key { key: Key::Char(c), ctrl: true, .. } => match c {
                'o' => {
                    self.command("addFiles", "", &Default::default(), ask);
                    return true;
                }
                'w' if self.reading.is_some() => {
                    self.close_book(ask);
                    return true;
                }
                'w' | 'q' => {
                    ask.quit();
                    return true;
                }
                ',' => {
                    self.close_book(ask);
                    self.go(pages::SETTINGS, ask);
                    return true;
                }
                _ => {}
            },
            _ => {}
        }
        let look = self.look(true);
        if let (Some(book), Some(work)) = (&mut self.reading, &self.work) {
            let Some(asks) = book.event(&event, self.focused, work, &look, ask) else { return false };
            self.asks(asks, ask);
            return true;
        }
        let Some(page) = self.trail.last_mut().and_then(|e| e.page.as_deref_mut()) else { return false };
        let outcomes = match &event {
            Event::Type(field, words) => page.type_into(*field, Some(words)),
            Event::Erase(field) => page.type_into(*field, None),
            Event::SetValue(node, to) => page.set_value(*node, *to),
            Event::Left | Event::Right => {
                let on = event == Event::Right;
                page.step(on).or_else(|| page.swiped(on).then(Vec::new))
            }
            Event::Context(node) => page.context(*node, false),
            Event::Key { key: Key::Named(NamedKey::F5), .. } => Some(vec![Outcome::Again]),
            _ => None,
        };
        let Some(outcomes) = outcomes else { return false };
        self.outcomes(outcomes, ask);
        true
    }

    fn goes_back(&self) -> bool {
        self.reading.is_some()
            || self.trail.len() > 1
            || self.page().is_some_and(Page::is_asking)
            || self.chrome.as_ref().is_some_and(Chrome::list_open)
            || self.trail.first().is_some_and(|e| !e.route.starts_with(pages::LIBRARY))
    }

    fn wake(&mut self, ask: &mut Ask) {
        let now = Instant::now();
        if self.toast.as_ref().is_some_and(|(.., until)| *until <= now) {
            self.toast = None;
            ask.refresh();
        }
        for done in self.work.as_ref().map(Work::arrived).unwrap_or_default() {
            self.done(done, ask);
        }
        if self.reading.is_none() {
            let page = self.trail.last_mut().and_then(|e| e.page.as_deref_mut());
            let woken = page.filter(|p| p.alarm().is_some_and(|at| at <= now)).map(|page| page.wake(now));
            if let Some(outcomes) = woken {
                self.outcomes(outcomes, ask);
            }
        }
        self.dress(ask);
    }

    fn alarm(&self) -> Option<Instant> {
        let page = self.page().filter(|_| self.reading.is_none()).and_then(Page::alarm);
        self.toast.as_ref().map(|(.., until)| *until).into_iter().chain(page).min()
    }

    fn closing(&mut self, g: &Geometry) {
        self.hush();
        let window = kept::Window { size: g.size, position: g.position, fullscreen: g.fullscreen };
        if let Some(library) = &self.library {
            if let Some(book) = &self.reading {
                library.reached(&book.file, book.book());
                library.remember_place(&book.file, book.book().place().0);
            }
            if let Err(e) = library.change(|k| {
                k.window = Some(window);
                if let Some(book) = &self.reading {
                    book.keep(k);
                }
            }) {
                log::error!("{e}");
            }
            if let Some(work) = &self.work {
                work.finish(library.stop());
            }
        }
    }
}
