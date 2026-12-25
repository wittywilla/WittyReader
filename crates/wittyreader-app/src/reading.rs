// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 WittyWilla and contributors

//! An open book: its pages, and around them what goes to a chapter, finds words, and writes on the page. What
//! a page looks like, where the person is and what they wrote are all `witty_app::Book`'s.

mod display;
mod flow;
mod pictures;
mod undo;
mod words;

pub use flow::Spread;

use crate::{
    artwork::Artwork,
    ink,
    parts::{Draw, FINGER, How, READ, Skin, id, press},
    voice,
    work::{Done, Work, said},
};
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{Arc, Mutex},
    time::Instant,
};
use witty_api::Problem;
use witty_app::BookStyle;
use witty_app::{Book, Hit, Look, Mark, Sentence, Stroke, Tool, Turn};
use witty_page::Measure;
use witty_paint::Text;
use witty_scene::{Access, Direction, Fill, NodeId, Paint, Range, Rect, Rgba, Role, Scene, TextStyle, When, spatial};
use witty_screens::PropsExt;
use witty_shell::{Ask, Event, Key, NamedKey, Viewport};
use wittyreader::{
    arrange::{self, Arranged},
    choices::{self, How as Reads, Layout, Light, Pace},
    dictionary::Found,
    kept::Kept,
    library::{self, Library},
    notes,
    pages::COLOURS,
    reader::Opened,
};

/// The colours of pens.
const INKS: [(&str, &str); 6] =
    [("Black", "#1c1c1e"), ("White", "#f2f2f7"), ("Blue", "#0a84ff"), ("Red", "#ff375f"), ("Green", "#34c759"), ("Yellow", "#ffd60a")];
/// How much thicker a line is than its tool's thinnest.
const WIDTHS: [(&str, f32); 3] = [("Thin line", 1.0), ("Medium line", 1.7), ("Thick line", 2.8)];
/// How much a line covers of what is under it.
const COVERS: [(&str, f32); 4] = [("Solid", 1.0), ("A little see-through", 0.65), ("See-through", 0.35), ("Very see-through", 0.15)];
/// How near the eraser has to come to a line.
const NEAR: f32 = 6.0;
/// How far a press may move and still be a tap.
const STILL: f32 = 6.0;
/// The most a page of pictures is enlarged.
const CLOSEST: f32 = 6.0;
/// The widest two pages of words get beside each other, in points at the usual size of text.
const SPREAD: f32 = 1500.0;
/// The most rows of a panel.
const ROWS: usize = 1500;
/// The most letters of a note.
const LONGEST: usize = 8000;

/// What is in the person's hand.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Hold {
    Pen,
    Pencil,
    Marker,
    Eraser,
}

impl Hold {
    const ALL: [(Self, &'static str, &'static str); 4] = [
        (Self::Pen, "pen", "Pen"),
        (Self::Pencil, "pencil", "Pencil"),
        (Self::Marker, "marker", "Highlighter"),
        (Self::Eraser, "eraser", "Eraser"),
    ];

    /// The tool it draws with, and its thinnest line.
    fn draws(self) -> (Tool, f32) {
        match self {
            Self::Pen | Self::Eraser => (Tool::Pen, 2.4),
            Self::Pencil => (Tool::Pencil, 1.6),
            Self::Marker => (Tool::Marker, 14.0),
        }
    }

    /// Its place among what is remembered of each tool.
    fn slot(self) -> usize {
        match self {
            Self::Pen | Self::Eraser => 0,
            Self::Pencil => 1,
            Self::Marker => 2,
        }
    }
}

/// What a line of a tool looks like. Each tool keeps its own.
#[derive(Clone, Copy)]
struct Nib {
    ink: usize,
    thick: usize,
    cover: usize,
}

/// What stands on a button of a strip.
enum Sign {
    /// Its words.
    Words,
    /// A dot of colour before its words.
    Dot(Rgba),
    /// Nothing but a dot or a line, this wide and high as a part of the words' size: its words are only said.
    Only(Rgba, (f32, f32)),
}

/// A button of a strip: its part, its words, how it looks, and what stands on it.
type Tooth = (String, String, How, Sign);

/// What is open beside the page.
#[derive(Clone, PartialEq)]
enum Panel {
    None,
    Contents,
    Find,
    Notes,
    Note(Box<Draft>),
    Word,
    Display,
    Footnote {
        to: String,
        words: String,
    },
    /// What a narrow window has no room for above the page.
    More,
}

/// A button above the page: its part, its words, and whether it is on.
type Above = (&'static str, &'static str, Option<bool>);

/// A note that is being written.
#[derive(Clone, PartialEq)]
struct Draft {
    /// The mark it is on. None: what is selected becomes one.
    of: Option<Mark>,
    quote: String,
    colour: String,
    words: String,
}

/// What the pointer did on the page. It is worked out as the page is drawn, where letters can be measured.
enum Touch {
    Tap(f32, f32),
    Select((f32, f32), (f32, f32)),
    Wrote(Vec<[f32; 3]>),
    Erase(Vec<[f32; 3]>),
}

struct Drag {
    from: (f32, f32),
    last: (f32, f32),
    moved: bool,
    points: Vec<[f32; 3]>,
}

/// What an open book is drawn with.
pub struct Around<'a> {
    /// The window.
    pub viewport: &'a Viewport,
    /// How the pages of books look.
    pub look: &'a Look,
    /// The theme, as pages know it.
    pub theme: &'a witty_screens::scene::Theme,
    /// The theme, as the app's own parts are drawn with it.
    pub skin: &'a Skin,
    /// Who does what takes time.
    pub work: &'a Work,
    /// The pictures.
    pub art: &'a mut Artwork,
}

/// A sentence that is said.
#[derive(Clone)]
struct Said {
    text: String,
    language: Option<String>,
    /// Where it is in words that are laid out. None: it is on a picture of a page.
    sentence: Option<Sentence>,
}

/// The book is read aloud.
struct Aloud {
    /// The number of the line that is said, or asked for.
    n: u64,
    /// The sentence that is said. None: it is being looked for.
    now: Option<Said>,
    paused: bool,
}

/// An open book.
pub struct Reading {
    /// Its file.
    pub file: PathBuf,
    author: String,
    module: usize,
    book: Book,
    bars: bool,
    /// The screen is a TV, or a remote is in hand: the bars are gone to, and are away while the page is read.
    afar: bool,
    tv: bool,
    /// How the book is read with a remote is still to be said: until the first page is turned or the bars are used.
    hint: bool,
    /// What takes focus in the bar at the top.
    above: Vec<NodeId>,
    /// Focus is in something around the page.
    away: bool,
    panel: Panel,
    hand: Option<Hold>,
    nibs: [Nib; 3],
    history: undo::History,
    more: Vec<Above>,
    /// The words of pages that are pictures. None: they were asked for.
    words: HashMap<usize, Option<Vec<witty_app::Word>>>,
    /// The words that are chosen on such a page.
    picked: Option<words::Picked>,
    /// The page and the sentence of it that is said.
    speaking: Option<(usize, usize)>,
    find: String,
    looking: bool,
    hits: Option<(String, Vec<Hit>)>,
    /// Where the page is in the window.
    area: Rect,
    /// The room a press on the page may be in: the page, and what is empty beside it.
    room: Rect,
    /// The open panel lies over the page: there is no room for both.
    covers: bool,
    /// What takes focus in the row of buttons that lies over the page, and in the panel.
    strip: Vec<NodeId>,
    beside: Vec<NodeId>,
    zoom: f32,
    pan: (f32, f32),
    /// How high the window was when the pages were last laid out.
    high: f32,
    drag: Option<Drag>,
    touches: Vec<Touch>,
    force: Option<f32>,
    links: Vec<(witty_screens::Action, String)>,
    /// The lines that are in the picture of them, where it is, and its address.
    shown: Option<(Vec<Stroke>, Rect, f32, String)>,
    live: Option<String>,
    made: u64,
    /// A page is being turned, and what is wanted after it.
    turning: bool,
    then: Option<Turn>,
    /// Where the bar at the foot is held.
    seek: Option<f64>,
    shown_bar: Rect,
    aloud: Option<Aloud>,
    /// The word that is typed to be looked up, and what was found.
    word: String,
    meant: Option<(String, Result<Found, String>)>,
    /// The book's item in its module.
    pub(crate) item: String,
    /// The library, for what is read of the book beside its pages.
    reader: Library,
    /// The sizes of its pages that are pictures, where the module says them.
    sizes: Vec<(f32, f32)>,
    /// It is a comic: its art is never drawn in other colours.
    comic: bool,
    /// The paths of its chapters.
    spine: Vec<String>,
    /// The book's print, by which its choices are its own.
    print: String,
    /// How it is shown.
    how: Reads,
    own_how: bool,
    light: Light,
    letters: BookStyle,
    pace: Pace,
    since: Instant,
    /// The page of pictures that is read.
    page: usize,
    /// The page is to be moved to.
    jump: bool,
    arranged: Arranged,
    /// The addresses of pages, so each is asked for once.
    made_for: HashMap<usize, String>,
    addresses: Box<dyn Fn(usize) -> String + Send>,
    /// A second copy of a book of words, which draws the right page of two.
    second: Option<Book>,
    /// The window is wide enough for two pages of words.
    wide: bool,
    second_asked: bool,
    paired: bool,
    full: bool,
    paired_for: Option<(f32, f32, f32)>,
    measuring: Arc<Mutex<Text>>,
    /// How high a chapter that is scrolled is.
    tall: f32,
    to_end: bool,
    /// How far down the chapter it was left, to go back there.
    restore: Option<f32>,
    /// The letters of each chapter.
    counted: Vec<usize>,
    meanings: notes::Meanings,
    /// What the person is using now, which says the buttons that are named.
    held: witty_shell::Hand,
    /// They press with a finger or a pen, not with a mouse.
    touched: bool,
}

/// What a press on an open book asks of the window.
pub enum Asks {
    /// Nothing more.
    Nothing,
    /// The book is closed.
    Close,
    /// This is said for a moment.
    Say(String, bool),
    /// Words in books are this much larger or smaller.
    Size(f32),
    /// This is said aloud, as the line with this number, in the language it is in if the book says one.
    Speak(u64, String, Option<String>),
    /// The voice stops.
    Hush,
    /// What these words mean, in the book's language if it says one.
    Mean(String, Option<String>),
    /// The voice is this much faster or slower.
    Speed(f32),
    /// What was chosen about how books are shown is kept.
    Keep,
    /// The letters books are written in, by their name.
    Letters(String),
    /// A second copy of the book is needed, to draw the right page of two.
    Second,
}

fn place(c: f64, of: usize, pictures: bool) -> String {
    let n = (c as usize + 1).min(of);
    if pictures { format!("page {n}") } else { format!("part {n}") }
}

/// Words with a large letter first, as a line of their own begins.
fn begun(words: &str) -> String {
    let mut letters = words.chars();
    letters.next().map(|c| c.to_uppercase().chain(letters).collect()).unwrap_or_default()
}

impl Reading {
    /// A book that was just opened.
    pub fn new(file: PathBuf, author: String, opened: Opened, library: &Library, kept: &Kept, print: String) -> Self {
        let history = undo::History::new(opened.book.marks());
        let own = kept.own.get(&print).cloned().unwrap_or_default();
        let (at, _) = opened.book.place();
        let restore = own.scrolled.filter(|(place, _)| (*place - at).abs() < 0.01).map(|(_, part)| part.clamp(0.0, 1.0));
        let (reader, module, item) = (library.clone(), opened.module, opened.item.clone());
        let addresses: Box<dyn Fn(usize) -> String + Send> = Box::new(move |page| reader.reader().page_address(module, &item, page));
        Self {
            comic: library::is_comic(&file),
            file,
            author,
            module: opened.module,
            item: opened.item,
            reader: library.clone(),
            sizes: opened.sizes,
            spine: opened.spine,
            page: at as usize,
            book: opened.book,
            bars: true,
            afar: false,
            tv: false,
            hint: false,
            above: Vec::new(),
            away: false,
            panel: Panel::None,
            hand: None,
            nibs: [Nib { ink: 0, thick: 0, cover: 0 }, Nib { ink: 0, thick: 0, cover: 1 }, Nib { ink: INKS.len() - 1, thick: 0, cover: 2 }],
            history,
            more: Vec::new(),
            words: HashMap::new(),
            picked: None,
            speaking: None,
            find: String::new(),
            looking: false,
            hits: None,
            area: Rect::default(),
            room: Rect::default(),
            covers: false,
            strip: Vec::new(),
            beside: Vec::new(),
            zoom: 1.0,
            pan: (0.0, 0.0),
            high: 0.0,
            drag: None,
            touches: Vec::new(),
            force: None,
            links: Vec::new(),
            shown: None,
            live: None,
            made: 0,
            turning: false,
            then: None,
            seek: None,
            shown_bar: Rect::default(),
            aloud: None,
            word: String::new(),
            meant: None,
            own_how: own.how.is_some(),
            how: own.how.unwrap_or(kept.how),
            print,
            light: kept.light,
            letters: kept.books,
            pace: kept.pace,
            since: Instant::now(),
            jump: true,
            arranged: Arranged::default(),
            made_for: HashMap::new(),
            addresses,
            second: None,
            wide: false,
            second_asked: false,
            paired: false,
            full: false,
            paired_for: None,
            measuring: Arc::new(Mutex::new(Text::default())),
            tall: 0.0,
            to_end: false,
            restore,
            counted: Vec::new(),
            meanings: kept.meanings.clone(),
            held: witty_shell::Hand::Pointer,
            touched: false,
        }
    }

    /// Another kind of thing is in the person's hand. `true`: the screen changes with it.
    pub fn holds(&mut self, held: witty_shell::Hand) -> bool {
        std::mem::replace(&mut self.held, held) != held
    }

    /// A finger or a pen is used, or a mouse.
    pub fn touched_with(&mut self, touched: bool) {
        self.touched = touched;
    }

    /// What does something with what is in hand: keys, buttons of a remote or a controller, or the places of the page
    /// a finger presses. None for a mouse, which presses what it sees.
    fn legend(&self) -> Option<String> {
        use witty_shell::{Hand, Pad};
        let scrolls = self.scrolls() || self.pictures() && self.layout() == Layout::Scroll;
        let words = match self.held {
            _ if self.tv && self.bars => "Left and right go along the menu · Back returns to the page".into(),
            _ if self.afar && self.scrolls() => "Up and down move the page · OK opens the menu · Back closes the book".into(),
            _ if self.afar => "Left and right turn the page · OK or up opens the menu · Back closes the book".into(),
            Hand::Pointer if !self.touched => return None,
            Hand::Pointer if self.hand == Some(Hold::Eraser) => "Drag over a line to erase it · Done stops drawing".into(),
            Hand::Pointer if self.hand.is_some() => "Draw with a finger or a pen · Done stops drawing".into(),
            Hand::Pointer => {
                let turn = if scrolls { "Swipe up or down to scroll" } else { "Tap a side to turn the page" };
                let more = if self.pictures() { "pinch to zoom" } else { "drag over words to mark them" };
                format!("{turn} · tap the middle to hide the bars · {more}")
            }
            Hand::Keyboard => {
                let ctrl = if cfg!(target_os = "macos") { "⌘" } else { "Ctrl+" };
                if self.hand.is_some() {
                    format!("{ctrl}Z undo · {ctrl}Y redo · Esc stops drawing")
                } else {
                    format!(
                        "Space on · Shift+Space back · {ctrl}F search · {ctrl}T contents · {ctrl}K display · {ctrl}D bookmark · Esc close"
                    )
                }
            }
            // A remote always reads from afar.
            Hand::Remote => return None,
            Hand::Pad(pad) => {
                let [turn, size, display, back] = match pad {
                    Pad::Letters => ["LB RB", "LT RT", "X", "B"],
                    Pad::Crossed => ["L R", "ZL ZR", "Y", "B"],
                    Pad::Shapes => ["L1 R1", "L2 R2", "Square", "Circle"],
                };
                format!("{turn} turn the page · {size} size · {display} display · Menu hides the bars · {back} closes")
            }
        };
        // A line may end between two hints, never within one.
        Some(words.split(" · ").map(|hint| hint.replace(' ', "\u{a0}")).collect::<Vec<_>>().join(" · "))
    }

    /// What a colour of a highlight means to the person, or its name.
    fn called_colour(&self, name: &str, label: &str) -> String {
        self.meanings.get(name).filter(|m| !m.is_empty()).map_or_else(|| label.to_owned(), |m| format!("{label}: {m}"))
    }

    /// What the settings of the app say now.
    pub fn settings(&mut self, kept: &Kept) {
        (self.light, self.letters) = (kept.light, kept.books);
        self.meanings.clone_from(&kept.meanings);
    }

    /// Writes into the app's settings what was chosen and learned here.
    pub fn keep(&self, k: &mut Kept) {
        k.light = self.light;
        k.pace = self.pace;
        if self.print.is_empty() {
            return;
        }
        let scrolled = (!self.pictures() && self.flows() == Layout::Scroll && self.tall > 1.0)
            .then(|| (self.book.place().0, (-self.pan.1 / self.tall).clamp(0.0, 1.0)));
        if !self.own_how && scrolled.is_none() {
            if let Some(own) = k.own.get_mut(&self.print) {
                own.scrolled = None;
            }
            return;
        }
        let own = k.own.entry(self.print.clone()).or_default();
        if self.own_how {
            own.how = Some(self.how);
        }
        own.scrolled = scrolled;
    }

    /// The person read on from the page that shows: how long it took says how fast they read.
    fn read_on(&mut self, to: usize) {
        if to > self.page {
            let seconds = self.since.elapsed().as_secs_f32();
            self.pace.read_page(seconds);
        }
        self.since = Instant::now();
    }

    /// How long what is left takes, in words. None: it isn't known yet.
    fn time_left(&self) -> Option<String> {
        let (at, of) = self.book.place();
        if self.pictures() {
            let left = of.saturating_sub(self.page + 1) as f32;
            return (left > 0.0).then(|| format!("about {} left", choices::left(left * self.pace.page)));
        }
        let chapter = (at as usize).min(self.counted.len().checked_sub(1)?);
        let here = self.counted[chapter] as f32 * (1.0 - at.fract() as f32);
        let after: usize = self.counted.iter().skip(chapter + 1).sum();
        let part = choices::left(here / self.pace.letters);
        let all = choices::left((here + after as f32) / self.pace.letters);
        Some(format!("about {part} left in this chapter, {all} in the book"))
    }

    /// The letters of the chapters were counted.
    pub fn counted(&mut self, all: Vec<usize>) {
        self.counted = all;
    }

    /// Its title.
    pub fn title(&self) -> &str {
        self.book.title()
    }

    /// The book itself.
    pub fn book(&self) -> &Book {
        &self.book
    }

    /// Its pages are pictures, not words that are laid out.
    pub fn pictures(&self) -> bool {
        !self.book.takes_selections()
    }

    /// The page that shows, and where the words of it are in the window, for the screens that are driven.
    #[cfg(test)]
    pub(crate) fn seen(&self) -> (usize, Vec<(f32, f32)>) {
        (self.page, self.word_places())
    }

    /// The page itself, as a thing that has focus.
    pub fn page() -> NodeId {
        id("page")
    }

    // What is done on other threads.

    /// Turns the page. A chapter or a strip that is scrolled moves by most of a screen.
    pub fn turn(&mut self, to: Turn, work: &Work, look: &Look) -> Asks {
        self.unselect();
        self.bars &= !self.afar || self.away;
        self.hint = false;
        if self.turning {
            self.then = Some(to);
            return Asks::Nothing;
        }
        let nowhere = if self.pictures() {
            self.turn_pages(to, work)
        } else {
            if matches!(to, Turn::Next) {
                self.read_letters();
            }
            self.turn_words(to, work, look)
        };
        nowhere.map_or(Asks::Nothing, |words| Asks::Say(words, false))
    }

    /// Learns how fast the person reads from a page of words that is turned.
    fn read_letters(&mut self) {
        let (_, sheets) = self.book.sheet();
        let chapter = self.counted.get(self.book.place().0 as usize);
        if let Some(letters) = chapter.map(|n| n / sheets.max(1)) {
            self.pace.read_letters(letters, self.since.elapsed().as_secs_f32());
        }
        self.since = Instant::now();
    }

    fn go<F>(&mut self, work: &Work, how: impl FnOnce(Book) -> F)
    where
        F: Future<Output = Result<bool, Problem>> + Send + 'static,
    {
        self.turning = true;
        let going = how(self.book.clone());
        work.start(async move { Done::Turned(going.await.map_err(|p| said(&p))) });
    }

    fn mark<F>(&self, work: &Work, how: impl FnOnce(Book) -> F)
    where
        F: Future<Output = Result<String, Problem>> + Send + 'static,
    {
        let doing = how(self.book.clone());
        work.start(async move { Done::Marked(doing.await.map_err(|p| said(&p))) });
    }

    /// The page was turned, or there was none to turn to.
    pub fn turned(&mut self, how: Result<bool, String>, library: &Library, work: &Work, look: &Look, ask: &mut Ask) -> Asks {
        self.turning = false;
        if self.pictures() {
            self.page = self.book.place().0 as usize;
        } else {
            self.paired = self.paired && self.two();
            // A chapter that was gone to is shown from its top, one that was turned back to from its end.
            self.pan.1 = 0.0;
            self.to_end &= matches!(how, Ok(true));
        }
        library.reached(&self.file, &self.book);
        ask.refresh();
        match how {
            Err(e) => {
                self.then = None;
                Asks::Say(e, true)
            }
            Ok(true) => {
                if let Some(to) = self.then.take() {
                    self.turn(to, work, look);
                }
                // Who turns the page is read to from there, and hears no page number over the book.
                match self.aloud.as_mut().map(|a| (a.paused, a.now.take())) {
                    None => ask.announce(self.told()),
                    Some((true, _)) => {}
                    Some((false, _)) => {
                        self.begin(work);
                        return Asks::Hush;
                    }
                }
                Asks::Nothing
            }
            Ok(false) => {
                self.then = None;
                let (at, of) = self.book.place();
                let words = if at as usize + 1 >= of { "That was the last page." } else { "There is nothing further that way." };
                Asks::Say(words.into(), false)
            }
        }
    }

    /// What was looked for was found.
    pub fn found(&mut self, words: String, how: Result<Vec<Hit>, String>) -> Asks {
        self.looking = false;
        match how {
            Ok(hits) => {
                self.hits = Some((words, hits));
                Asks::Nothing
            }
            Err(e) => Asks::Say(e, true),
        }
    }

    // Reading aloud.

    /// Has a sentence looked for, marked and turned to. It arrives as [`Done::Sentence`].
    fn seek_line<F>(&mut self, work: &Work, which: impl FnOnce(Book) -> F)
    where
        F: Future<Output = Result<Option<Sentence>, Problem>> + Send + 'static,
    {
        let n = voice::number();
        self.aloud = Some(Aloud { n, now: None, paused: false });
        let (book, looking) = (self.book.clone(), which(self.book.clone()));
        work.start(async move {
            let found = async {
                let found = looking.await?;
                book.unselect();
                book.say(found.as_ref()).await?;
                Ok(found)
            };
            Done::Sentence(n, found.await.map_err(|p: Problem| said(&p)))
        });
    }

    /// Reads aloud from what is selected, or from the page that shows.
    fn begin(&mut self, work: &Work) -> Asks {
        if self.pictures() {
            return self.begin_pages(work);
        }
        self.seek_line(work, move |b| async move { b.sentence().await });
        Asks::Hush
    }

    /// Goes to the sentence after the one that is said, or before it.
    fn beside_line(&mut self, after: bool, work: &Work) -> Asks {
        if self.pictures() {
            return self.beside_pages(after, work);
        }
        match self.aloud.as_mut().and_then(|a| a.now.take()).and_then(|s| s.sentence) {
            Some(s) => self.seek_line(work, move |b| async move { b.beside(&s, after).await }),
            None => return self.begin(work),
        }
        Asks::Hush
    }

    /// Reads aloud no more.
    fn end(&mut self, work: &Work) -> Asks {
        self.speaking = None;
        if self.aloud.take().is_some() && !self.pictures() {
            self.mark(work, move |b| async move { b.say(None).await.map(|()| String::new()) });
        }
        Asks::Hush
    }

    /// The sentence that was looked for.
    pub fn sentence(&mut self, n: u64, how: Result<Option<Sentence>, String>, library: &Library, work: &Work) -> Asks {
        let Some(aloud) = self.aloud.as_mut().filter(|a| a.n == n) else { return Asks::Nothing };
        match how {
            Ok(Some(s)) => {
                let now = Said { text: s.text.clone(), language: s.language.clone(), sentence: Some(s) };
                aloud.now = Some(now.clone());
                library.reached(&self.file, &self.book);
                if aloud.paused { Asks::Nothing } else { Asks::Speak(n, now.text, now.language) }
            }
            Ok(None) => {
                self.end(work);
                Asks::Say("There is nothing more to read aloud.".into(), false)
            }
            Err(e) => {
                self.end(work);
                Asks::Say(e, true)
            }
        }
    }

    /// The voice said a line, or can't.
    pub fn spoken(&mut self, n: u64, how: Result<(), String>, work: &Work) -> Asks {
        if self.aloud.as_ref().is_none_or(|a| a.n != n || a.paused) {
            return Asks::Nothing;
        }
        match how {
            Ok(()) => match self.beside_line(true, work) {
                // What was said is over: there is nothing to stop.
                Asks::Hush => Asks::Nothing,
                then => then,
            },
            Err(e) => {
                self.end(work);
                Asks::Say(e, true)
            }
        }
    }

    /// Says the same sentence again, as after its speed changed.
    pub fn again(&mut self) -> Asks {
        let Some(aloud) = self.aloud.as_mut().filter(|a| !a.paused) else { return Asks::Nothing };
        let Some(s) = aloud.now.clone() else { return Asks::Nothing };
        aloud.n = voice::number();
        Asks::Speak(aloud.n, s.text, s.language)
    }

    /// The buttons while the book is read aloud.
    fn heard(&mut self, d: &mut Draw<'_>, r: Rect) {
        let Some(aloud) = &self.aloud else { return };
        let main = How { main: true, ..How::default() };
        let all = [
            ("back", "Sentence before", How::default()),
            ("pause", if aloud.paused { "Go on" } else { "Pause" }, main),
            ("next", "Next sentence", How::default()),
            ("slower", "Slower", How::default()),
            ("faster", "Faster", How::default()),
            ("stop", "Stop", How::default()),
        ];
        let all = all.into_iter().map(|(part, label, how)| (format!("aloud/{part}"), label.to_owned(), how, Sign::Words)).collect();
        self.strip(d, r, "aloud", vec![all]);
    }

    // The dictionary.

    /// Has a word looked up. It arrives as [`Done::Meant`].
    fn define(&mut self) -> Asks {
        let words = self.word.trim().to_owned();
        self.meant = None;
        if words.is_empty() { Asks::Nothing } else { Asks::Mean(words, self.book.language()) }
    }

    /// What a word means. What was asked before it is let go. The answer is what a screen reader hears of it: why
    /// there is none is on the screen as a state, which it says by itself.
    pub fn meant(&mut self, words: String, how: Result<Found, String>) -> Option<String> {
        if self.panel != Panel::Word || words != self.word.trim() {
            return None;
        }
        let said = how.as_ref().ok().and_then(|found| {
            let (word, meaning) = found.words.first().and_then(|w| Some((w, w.meanings.first()?)))?;
            let all: usize = found.words.iter().map(|w| w.meanings.len()).sum();
            let more = if all > 1 { format!(" {all} meanings in the dictionary panel.") } else { String::new() };
            Some(format!("{}, {}: {}.{more}", word.word, meaning.class, meaning.text.trim_end_matches('.')))
        });
        self.meant = Some((words, how));
        said
    }

    /// The meanings, under the field of the panel.
    fn meanings(&self, d: &mut Draw<'_>, r: Rect, before: Option<&Scene>) {
        let (size, edge) = (d.size, d.size);
        let plain = |d: &Draw<'_>| TextStyle::new(size, d.theme.text_secondary).lines(8);
        let found = match &self.meant {
            Some((_, Ok(found))) => found,
            other => {
                let words = match other {
                    Some((_, Err(why))) => why.as_str(),
                    _ if self.word.trim().is_empty() => "Mark a word in the book, or type one here.",
                    _ => "Press Look up.",
                };
                let style = plain(d);
                d.words("word/none", Rect::new(r.x + edge, r.y, r.w - edge * 2.0, 0.0), words, style, Role::Status);
                return;
            }
        };
        d.scrolls("panel/list", r, before);
        let line = |y: f32, into: f32| Rect::new(edge + into, y, r.w - edge * 2.0 - into, 0.0);
        let mut y = 0.0;
        for (n, w) in found.words.iter().enumerate() {
            let style = d.theme.title(size * 1.25).lines(3);
            y += d.words(&format!("word/{n}"), line(y, 0.0), &w.word, style, Role::Heading) + size * 0.4;
            let mut class = "";
            for (m, meaning) in w.meanings.iter().take(ROWS).enumerate() {
                let part = format!("word/{n}/{m}");
                if meaning.class != class {
                    class = &meaning.class;
                    let style = d.theme.strong(size * 0.9, d.theme.accent_text);
                    y += d.words(&format!("{part}/class"), line(y, 0.0), class, style, Role::Text) + size * 0.2;
                }
                let style = TextStyle::new(size, d.theme.text).lines(30);
                y += d.words(&part, line(y, size), &meaning.text, style, Role::Text) + size * 0.2;
                for (e, example) in meaning.examples.iter().enumerate() {
                    let style = plain(d);
                    y += d.words(&format!("{part}/example/{e}"), line(y, size), &format!("“{example}”"), style, Role::Text) + size * 0.2;
                }
                if !meaning.same.is_empty() {
                    let (words, style) = (format!("Also: {}", meaning.same.join(", ")), plain(d));
                    y += d.words(&format!("{part}/same"), line(y, size), &words, style, Role::Text) + size * 0.2;
                }
                y += size * 0.5;
            }
            y += size * 0.6;
        }
        let style = TextStyle::new(size * 0.85, d.theme.text_secondary).lines(4);
        y += d.words("word/from", line(y, 0.0), &format!("From {}", found.from), style, Role::Text);
        d.ends(y + edge);
    }

    /// Where the person is, in words.
    fn told(&self) -> String {
        let (at, of) = self.book.place();
        let n = (at as usize + 1).min(of);
        if self.pictures() {
            let shown: Vec<usize> = self.arranged.leaves.iter().map(|l| l.page + 1).collect();
            return match (self.layout(), shown.as_slice()) {
                (Layout::Two, [a, b]) => format!("Pages {} and {} of {of}", a.min(b), a.max(b)),
                _ => format!("Page {n} of {of}"),
            };
        }
        if self.how.layout == Layout::Scroll {
            return format!("Part {n} of {of}");
        }
        let (sheet, sheets) = self.book.sheet();
        format!("Part {n} of {of}, page {} of {sheets}", sheet + 1)
    }

    /// Which entry of the contents a place of the book is in: the last one that isn't after it.
    fn entry_at(&self, at: f64) -> Option<usize> {
        let at = at as usize;
        let contents = self.book.contents();
        let of = |to: &str| {
            if self.pictures() {
                return to.parse().ok();
            }
            let path = to.split('#').next().unwrap_or_default();
            self.spine.iter().position(|s| s == path)
        };
        let before = contents.iter().enumerate().filter_map(|(n, c)| of(&c.to).filter(|p| *p <= at).map(|p| (p, n)));
        // Of several in one chapter the first is named: which of them the page is under isn't known.
        before.max_by_key(|(p, n)| (*p, std::cmp::Reverse(*n))).map(|(_, n)| n)
    }

    /// What the chapter a place is in is called, or which part or page it is.
    fn called_place(&self, at: f64) -> String {
        let plain = begun(&place(at, self.book.len(), self.pictures()));
        match self.entry_at(at).and_then(|n| self.book.contents().get(n)).map(|c| c.title.trim()).filter(|t| !t.is_empty()) {
            Some(title) if self.pictures() => format!("{title}, {}", place(at, self.book.len(), true)),
            Some(title) => title.to_owned(),
            None => plain,
        }
    }

    fn cites(&self, quote: &str, at: f64) -> String {
        notes::citation(quote, self.book.title(), &self.author, &place(at, self.book.len(), self.pictures()))
    }

    // The page.

    fn inside(&self, x: f32, y: f32) -> (f32, f32) {
        let (_, (left, top)) = self.side(x);
        (x - left, y - top)
    }

    /// Enlarges a page of pictures around a place of the window.
    fn enlarge(&mut self, by: f32, x: f32, y: f32) {
        let (px, py) = (x - self.area.x - self.pan.0, y - self.area.y - self.pan.1);
        let zoom = (self.zoom * by).clamp(1.0, CLOSEST);
        let by = zoom / self.zoom;
        self.zoom = zoom;
        self.pan = (self.pan.0 + px * (1.0 - by), self.pan.1 + py * (1.0 - by));
    }

    fn handle(&mut self, a: &Around<'_>, text: &mut Text) {
        for touch in std::mem::take(&mut self.touches) {
            let mut measure = Measure(text);
            match touch {
                Touch::Tap(x, y) => {
                    let found = if self.pictures() {
                        self.highlight_on_page(x, y)
                    } else {
                        let (px, py) = self.inside(x, y);
                        self.side(x).0.highlight_at(px, py, &mut measure)
                    };
                    if let Some(mark) = found {
                        self.edit(mark);
                    } else if self.selected().is_some() {
                        self.unselect();
                    } else {
                        let part = (x - self.area.x) / self.area.w.max(1.0);
                        let from_right = if self.pictures() { self.reads_from_right() } else { self.book.right_to_left() };
                        let on = if from_right { Turn::Back } else { Turn::Next };
                        let back = if from_right { Turn::Next } else { Turn::Back };
                        match part {
                            p if p < 0.3 => _ = self.turn(back, a.work, a.look),
                            p if p > 0.7 => _ = self.turn(on, a.work, a.look),
                            _ => {
                                self.bars = !self.bars;
                                self.panel = Panel::None;
                            }
                        }
                    }
                }
                Touch::Select(from, to) if self.pictures() => self.pick(from, to),
                Touch::Select(from, to) => {
                    let (book, (left, top)) = self.side(from.0);
                    book.select((from.0 - left, from.1 - top), (to.0 - left, to.1 - top), &mut measure);
                }
                Touch::Wrote(points) => {
                    let mark = if self.pictures() {
                        let stroke = self.stroke(&points);
                        self.written_on_page(&stroke)
                    } else {
                        let x = points.first().map_or(0.0, |p| p[0]);
                        let (book, _) = self.side(x);
                        let stroke = self.stroke(&points);
                        book.written(&stroke, &mut measure).map_err(|p| log::warn!("A line isn't kept: {}", said(&p))).ok()
                    };
                    if let Some(mark) = mark {
                        self.mark(a.work, move |b| async move { b.add_mark(&mark).await.map(|_| String::new()) });
                    }
                }
                Touch::Erase(points) => {
                    let lines = self.lines_shown(&mut measure);
                    let gone: Vec<i64> =
                        lines.iter().filter(|s| points.iter().any(|[x, y, _]| s.touches(*x, *y, NEAR))).map(|s| s.id).collect();
                    if !gone.is_empty() {
                        self.mark(a.work, move |b| async move {
                            for id in gone {
                                b.remove_mark(id).await?;
                            }
                            Ok(String::new())
                        });
                    }
                }
            }
        }
    }

    /// The handwriting on what shows, in points of the window.
    fn lines_shown(&self, measure: &mut Measure<'_>) -> Vec<Stroke> {
        if self.pictures() {
            return self.drawn_on_pages();
        }
        let mut all = Vec::new();
        let mut sides = vec![self.side(self.area.x)];
        if self.two() && self.paired {
            sides.push(self.side(self.area.right() - 1.0));
        }
        for (book, (left, top)) in sides {
            let mut strokes = book.strokes(measure);
            strokes.iter_mut().for_each(|s| s.points.iter_mut().for_each(|p| (p[0], p[1]) = (p[0] + left, p[1] + top)));
            all.extend(strokes);
        }
        all
    }

    /// The line of the tool in hand.
    fn nib(&self) -> Nib {
        self.nibs[self.hand.unwrap_or(Hold::Pen).slot()]
    }

    fn change_nib(&mut self, how: impl FnOnce(&mut Nib)) {
        how(&mut self.nibs[self.hand.unwrap_or(Hold::Pen).slot()]);
    }

    /// The line these points of the window make, in the page's own points.
    fn stroke(&self, points: &[[f32; 3]]) -> Stroke {
        let (tool, thin) = self.hand.unwrap_or(Hold::Pen).draws();
        let nib = self.nib();
        // A page of words takes the line in its own page's points; a page of pictures in the window's.
        let points = points.iter().map(|[x, y, p]| {
            let (x, y) = if self.pictures() { (*x, *y) } else { self.inside(*x, *y) };
            [x, y, *p]
        });
        let (width, opacity) = (thin * WIDTHS[nib.thick].1, COVERS[nib.cover].1);
        Stroke { id: 0, tool, width, opacity, color: INKS[nib.ink].1.into(), points: points.collect() }
    }

    fn edit(&mut self, mark: Mark) {
        let colour = if mark.color.is_empty() { "yellow".to_owned() } else { mark.color.clone() };
        self.panel = Panel::Note(Box::new(Draft { quote: mark.quote.clone(), colour, words: mark.note.clone(), of: Some(mark) }));
        self.bars = true;
    }

    /// The screen.
    pub fn scene(&mut self, a: &mut Around<'_>, before: Option<&Scene>, text: &mut Text) -> Scene {
        let (v, size) = (a.viewport, 14.0 * a.viewport.comfort.text_scale);
        let (w, h) = v.size;
        let i = v.insets;
        if v.tv != self.tv {
            // On a TV a book opens as it is read, with a line that says how, and nothing over its first words.
            self.bars = !v.tv || self.panel != Panel::None;
            self.hint = v.tv;
        }
        (self.tv, self.afar) = (v.tv, v.tv || self.held == witty_shell::Hand::Remote);
        let hints = self.legend().filter(|_| self.bars);
        let under = if hints.is_some() { size * if w < size * 60.0 { 2.6 } else { 2.0 } } else { 0.0 };
        let (top, foot) = ((size * 3.8).max(50.0), (size * 2.8).max(44.0) + under);
        let small = if v.tv { 0.9 } else { 0.8 };
        let whole = Rect::new(i.left, i.top, w - i.left - i.right, h - i.top - i.bottom);
        // A panel stands beside the page where there is room for both, and over it where there isn't.
        let panel = if self.panel == Panel::None { 0.0 } else { (size * 27.0).min(whole.w) };
        self.covers = panel > 0.0 && (v.tv || whole.w - panel < size * 34.0);
        let panel = if self.covers && whole.w - panel < size * 12.0 { whole.w } else { panel };
        let framed = Rect::new(whole.x, whole.y + top, whole.w, (whole.h - top - foot).max(1.0));
        let between = Rect { w: if self.covers { framed.w } else { framed.w - panel }, ..framed };
        // On a TV the page has all of the screen, and the bars lie over it while they are used.
        let free = if v.tv { whole } else { between };
        let edge = if v.tv { Rect::new(0.0, 0.0, w, h) } else { whole };
        // Words stay where they are as the bars go; a picture takes the room.
        self.room = if self.bars || !self.pictures() { free } else { whole };
        self.area = self.room;
        if !self.pictures() && arrange::chosen(self.how.layout, free.w, free.h) == Layout::Two {
            // Two pages of a very wide window lie beside each other in its middle, as in a book.
            let w = free.w.min((SPREAD * a.look.text_scale.max(1.0)).round());
            self.area = Rect { x: free.x + ((free.w - w) / 2.0).round(), w, ..free };
        }
        self.handle(a, text);

        let mut scene = Scene::new(self.book.title(), v.size, &a.skin.window);
        scene.push(
            &format!("{READ}/ground"),
            Rect::new(0.0, 0.0, w, h),
            None,
            Paint::Box { fill: Fill::Solid(self.ground(a)), radius: 0.0, border: None },
        );
        let stops = if self.pictures() {
            self.pages(&mut scene, a);
            Vec::new()
        } else {
            self.words(&mut scene, a, text)
        };
        self.lines(&mut scene, a, text);
        self.veil(&mut scene, self.area);
        // What was scrolled or moved past the room for pages is under the ground again.
        for (n, over) in [Rect::new(0.0, 0.0, w, self.area.y), Rect::new(0.0, self.area.bottom(), w, (h - self.area.bottom()).max(0.0))]
            .into_iter()
            .enumerate()
        {
            if over.h > 0.0 {
                let paint = Paint::Box { fill: Fill::Solid(self.ground(a)), radius: 0.0, border: None };
                scene.push(&format!("{READ}/light/{n}"), over, None, paint);
            }
        }

        let stops_from = |d: &Draw<'_>, from: usize| -> Vec<NodeId> {
            d.scene.nodes[from..].iter().filter(|n| n.focus.is_some()).map(|n| n.id).collect()
        };
        let title = self.book.title().to_owned();
        let mut d = Draw::new(&mut scene, text, a.skin, size);
        // The page itself is held: a tap turns it, and a line is drawn or words are chosen on it.
        let focus = d.focus("");
        let node = d.scene.push(&format!("{READ}/page"), self.room, None, Paint::None);
        // Under a panel that covers it, it can't be gone to.
        (node.focus, node.action) = ((!self.covers).then_some(focus), Some(press("next")));
        node.access = Some(Access::new(Role::Main, format!("{}. {}. Return turns the page.", title, self.told())));
        // The page has focus while it is read. A ring around all of the window would only be in the way, so a
        // short line at its head says so.
        // With nothing else to go to, there is nothing to tell apart.
        if self.bars || !self.tv {
            let y = if self.tv { framed.y } else { self.room.y };
            let sign = Rect::new(self.room.x + self.room.w / 2.0 - size * 2.0, y + 5.0, size * 4.0, 3.0);
            let paint = Paint::Box { fill: Fill::Solid(d.theme.accent_text), radius: 1.5, border: None };
            d.scene.push(&format!("{READ}/page/focus"), sign, None, paint).when = When::Focused(Self::page());
        }
        self.links.clear();
        for (n, (rect, action, words)) in stops.into_iter().filter(|(r, ..)| r.intersect(&self.area).h > 1.0).enumerate() {
            let focus = d.focus("");
            let node = d.scene.push(&format!("{READ}/link/{n}"), rect, None, Paint::None);
            if self.hand.is_none() && !self.covers {
                (node.focus, node.action) = (Some(focus), Some(press(format!("link/{n}"))));
            }
            node.access = Some(Access::new(Role::Link, words.clone()));
            self.links.push((action, words));
        }
        let from = d.scene.nodes.len();
        if self.bars {
            let r = Rect::new(whole.x, whole.y, whole.w, top);
            d.surface("top", Rect::new(edge.x, edge.y, edge.w, r.bottom() - edge.y), 0.0);
            self.top(&mut d, r);
        }
        self.above = stops_from(&d, from);
        if self.bars {
            let y = whole.bottom() - foot;
            d.surface("foot", Rect::new(edge.x, y, edge.w, edge.bottom() - y), 0.0);
            self.foot(&mut d, Rect::new(whole.x, whole.bottom() - foot, whole.w, foot - under));
            if let Some(words) = &hints {
                let line = Rect::new(whole.x, whole.bottom() - under, whole.w, under);
                if !self.tv {
                    d.surface("legend", line, 0.0);
                }
                let style = TextStyle::new(size * small, d.theme.text_secondary).lines(2).centered();
                let inner = Rect::new(line.x + size, line.y, line.w - size * 2.0, line.h);
                let high = d.measure(words, &style, inner.w).1.min(line.h);
                d.words("legend/words", Rect::new(inner.x, inner.y + (inner.h - high) / 2.0, inner.w, high), words, style, Role::Status);
            }
        }
        if let Some(words) = &self.legend().filter(|_| self.hint && !self.bars) {
            // In the margin under the page, where no book has words.
            let style = TextStyle::new(size * small, d.theme.text_secondary).lines(1).centered();
            let (wide, high) = d.measure(words, &style, whole.w - size * 2.0);
            let (wide, tall) = (wide + size * 2.0, high + size * 0.7);
            let r = Rect::new(whole.x + (whole.w - wide) / 2.0, whole.bottom() - tall, wide, tall);
            d.surface("hint", r, tall / 2.0);
            d.words("hint/words", Rect::new(r.x + size, r.y + size * 0.35, wide - size * 2.0 + 2.0, high), words, style, Role::Status);
        }
        let from = d.scene.nodes.len();
        if self.hand.is_some() {
            self.tools(&mut d, between);
        } else if self.selected().is_some() && !matches!(self.panel, Panel::Note(_)) {
            self.chosen(&mut d, between);
        } else if self.aloud.is_some() {
            self.heard(&mut d, between);
        }
        self.strip = stops_from(&d, from);
        let from = d.scene.nodes.len();
        if self.panel != Panel::None {
            self.beside(&mut d, Rect::new(whole.right() - panel, framed.y, panel, framed.h), before);
        }
        self.beside = stops_from(&d, from);
        scene.id = NodeId::of(READ);
        scene.far = v.tv;
        scene.default_focus = if self.covers { self.beside.first().copied() } else { Some(Self::page()) };
        scene
    }

    /// What a page of words needs that isn't there yet: a second copy to lie beside it, or the pair laid again.
    pub fn wants(&mut self, work: &Work, look: &Look) -> Asks {
        if self.pictures() || self.area.w <= 0.0 {
            return Asks::Nothing;
        }
        let wide = self.flows() == Layout::Two;
        self.wide = self.area.w >= 700.0;
        if wide && self.second.is_none() && !self.second_asked {
            self.second_asked = true;
            return Asks::Second;
        }
        if self.two() && !self.turning {
            let look = self.sheet_look(look);
            if self.paired_for != Some((look.width, look.height, look.text_scale)) {
                self.set_pair(work, &look);
            }
        }
        Asks::Nothing
    }

    /// The handwriting: what is kept, and the line that is being drawn.
    fn lines(&mut self, scene: &mut Scene, a: &mut Around<'_>, text: &mut Text) {
        let scale = a.viewport.scale;
        let strokes = self.lines_shown(&mut Measure(text));
        let same = self.shown.as_ref().is_some_and(|(s, _, by, _)| *s == strokes && *by == scale);
        if !same {
            let at = ink::around(&strokes, self.area);
            self.made += 1;
            let old = self.shown.take().map(|(.., url)| url);
            if let Some(picture) = ink::picture(&strokes, at, scale) {
                let url = format!("ink:{}", self.made);
                a.art.made(&url, old.as_deref(), picture);
                self.shown = Some((strokes, at, scale, url));
            }
        }
        let image = |url: &str| Paint::Image { url: url.into(), fill: false, radius: 0.0, placeholder: Rgba([0; 4]) };
        if let Some((.., at, _, url)) = &self.shown {
            let node = scene.push(&format!("{READ}/ink"), *at, None, image(url));
            node.access = Some(Access::new(Role::Image, "What you drew on this page"));
        }
        let line = self.drag.as_ref().filter(|d| d.moved && self.hand.is_some_and(|h| h != Hold::Eraser));
        if let Some(points) = line.map(|d| d.points.clone()) {
            let mut stroke = self.stroke(&points);
            stroke.points = points;
            let at = ink::around(std::slice::from_ref(&stroke), self.area);
            if let Some(picture) = ink::picture(&[stroke], at, scale) {
                self.made += 1;
                let url = format!("ink:{}", self.made);
                a.art.made(&url, self.live.as_deref(), picture);
                scene.push(&format!("{READ}/ink/live"), at, None, image(&url));
                self.live = Some(url);
            }
        }
    }

    fn top(&mut self, d: &mut Draw<'_>, r: Rect) {
        let (size, gap) = (d.size, d.size * 0.3);
        let high = d.tall(3.1);
        let y = r.y + (r.h - high) / 2.0;
        let back = d.wide("Close");
        d.button("close", "top", Rect::new(r.x + gap, y, back, high), "Close", How { flat: true, ..How::default() });
        d.called("close", "Close the book");
        let open = |p: &Panel| Some(self.panel == *p);
        let mut all: Vec<Above> = Vec::new();
        if !self.book.contents().is_empty() {
            all.push(("contents", "Contents", open(&Panel::Contents)));
        }
        all.push(("find-open", "Search", open(&Panel::Find)));
        if self.can_hear() {
            all.push(("aloud", "Read aloud", Some(self.aloud.is_some())));
        }
        if self.book.keeps_marks() {
            all.push(("notes", "Notes", open(&Panel::Notes)));
            all.push(("bookmark", "Bookmark", Some(self.book.bookmark().is_some())));
        }
        // Nobody draws with a remote.
        if self.book.takes_ink() && !self.tv {
            all.push(("draw", "Draw", Some(self.hand.is_some())));
        }
        all.push(("display", "Display", open(&Panel::Display)));
        all.push(("smaller", "A−", None));
        all.push(("larger", "A+", None));
        let wides: Vec<f32> = all.iter().map(|(_, label, _)| d.wide(label)).collect();
        // A narrow window has the ones that fit, and one for the others.
        let fitting = |room: f32| {
            let mut used = 0.0;
            wides
                .iter()
                .take_while(|w| {
                    used += **w + gap;
                    used <= room
                })
                .count()
        };
        let room = r.w - back - gap * 3.0;
        let (mut all, mut wides) = (all, wides.clone());
        let mut fits = fitting(room);
        self.more.clear();
        if fits < all.len() {
            let more = d.wide("More");
            fits = fitting(room - more - gap);
            self.more = all.split_off(fits);
            wides.truncate(fits);
            all.push(("more", "More", open(&Panel::More)));
            wides.push(more);
            fits += 1;
        }
        let mut x = r.right() - wides[..fits].iter().map(|w| w + gap).sum::<f32>();
        // In the middle of the window, or of what the buttons leave when they reach that far.
        let left = r.x + back + gap * 4.0;
        let most = x - gap * 3.0 - left;
        let style = d.theme.strong(size, d.theme.text).lines(1).centered();
        let wide = d.measure(self.book.title(), &style, if self.tv { 10_000.0 } else { most.max(1.0) }).0.ceil() + 2.0;
        let middle = r.x + (r.w - wide) / 2.0;
        let title = if middle >= left && middle + wide <= left + most {
            Rect::new(middle, r.y, wide, r.h)
        } else {
            Rect::new(left, r.y, most, r.h)
        };
        // On a TV it is whole or isn't there: the person knows what they opened.
        if (title.w > size * 11.0 && !self.tv) || (wide <= most && most > 0.0) {
            let words = d.measure(self.book.title(), &style, title.w).1;
            d.words(
                "title",
                Rect::new(title.x, title.y + (title.h - words) / 2.0, title.w, words),
                self.book.title(),
                style,
                Role::Heading,
            );
        }
        for ((part, label, on), wide) in all.into_iter().zip(wides).take(fits) {
            d.button(part, "top", Rect::new(x, y, wide, high), label, How { on, flat: true, ..How::default() });
            match part {
                "smaller" => d.called(part, if self.pictures() { "Smaller page" } else { "Smaller words" }),
                "larger" => d.called(part, if self.pictures() { "Larger page" } else { "Larger words" }),
                _ => {}
            }
            x += wide + gap;
        }
    }

    fn foot(&mut self, d: &mut Draw<'_>, r: Rect) {
        let size = d.size;
        let (at, of) = (self.seek.unwrap_or(self.book.place().0), self.book.len());
        let words = match self.seek {
            Some(_) => format!("Go to {}", place(at, of, self.pictures())),
            None => match self.time_left() {
                // A narrow window has no room for both.
                Some(left) if r.w > size * 60.0 => format!("{} · {left}", self.told()),
                // With very large letters not even for where the page is: how far that is says the most.
                _ if r.w < size * 24.0 => format!("{}%", (at / of.max(1) as f64 * 100.0).round()),
                _ => self.told(),
            },
        };
        let style = TextStyle::new(size * if self.tv { 0.9 } else { 0.85 }, d.theme.text_secondary);
        let (wide, high) = d.measure(&words, &style, r.w * 0.5);
        d.words("place", Rect::new(r.right() - wide - size, r.y + (r.h - high) / 2.0, wide + 2.0, high), &words, style, Role::Status);
        let bar = Rect::new(r.x + size, r.y, r.w - wide - size * 3.5, r.h);
        if bar.w < size * 6.0 || of < 2 {
            return;
        }
        let far = (at / of as f64).clamp(0.0, 1.0) as f32;
        let from_right = if self.pictures() { self.reads_from_right() } else { self.book.right_to_left() };
        let far = if from_right { 1.0 - far } else { far };
        let line = |x: f32, w: f32| Rect::new(x, bar.y + bar.h / 2.0 - 2.0, w, 4.0);
        let paint = |c| Paint::Box { fill: Fill::Solid(c), radius: 2.0, border: None };
        d.scene.push(&format!("{READ}/seek/way"), line(bar.x, bar.w), None, paint(d.theme.track));
        let read = if from_right { line(bar.x + bar.w * far, bar.w * (1.0 - far)) } else { line(bar.x, bar.w * far) };
        d.scene.push(&format!("{READ}/seek/read"), read, None, paint(d.theme.accent));
        let knob = Rect::new(bar.x + bar.w * far - size * 0.5, bar.y + (bar.h - size) / 2.0, size, size);
        d.scene.push(
            &format!("{READ}/seek/knob"),
            knob,
            None,
            Paint::Box { fill: Fill::Solid(d.theme.accent), radius: size * 0.5, border: None },
        );
        let focus = d.focus("");
        let node = d.scene.push(&format!("{READ}/seek"), bar, None, Paint::None);
        (node.focus, node.action) = (Some(focus), Some(press("nothing")));
        node.access = Some(Access::new(Role::Slider, "Place in the book").value(words).range(Range {
            min: 0.0,
            max: of as f64,
            now: at,
            step: Some(1.0),
        }));
        self.shown_bar = bar;
    }

    /// The tools for drawing, in one or more rows over the foot of the page: what is in hand, then its line, then
    /// what takes back.
    fn tools(&mut self, d: &mut Draw<'_>, r: Rect) {
        let on = |on: bool| How { on: Some(on), ..How::default() };
        let hands = Hold::ALL
            .iter()
            .map(|(hand, part, label)| (format!("hand/{part}"), (*label).to_owned(), on(self.hand == Some(*hand)), Sign::Words));
        let mut groups: Vec<Vec<Tooth>> = vec![hands.collect()];
        if self.hand != Some(Hold::Eraser) {
            let (nib, ink) = (self.nib(), d.theme.text);
            groups.push(
                INKS.iter()
                    .enumerate()
                    .map(|(n, (label, hex))| {
                        (format!("ink/{n}"), format!("{label} ink"), on(nib.ink == n), Sign::Only(ink::colour(hex), (1.2, 1.2)))
                    })
                    .collect(),
            );
            let widths = WIDTHS.iter().enumerate().map(|(n, (label, _))| {
                (format!("thick/{n}"), (*label).to_owned(), on(nib.thick == n), Sign::Only(ink, (1.6, [0.15, 0.3, 0.5][n])))
            });
            let covers = COVERS.iter().enumerate().map(|(n, (label, cover))| {
                let Rgba([red, green, blue, _]) = ink;
                let shade = Rgba([red, green, blue, (cover * 255.0) as u8]);
                (format!("cover/{n}"), (*label).to_owned(), on(nib.cover == n), Sign::Only(shade, (1.6, 1.0)))
            });
            groups.push(widths.collect());
            groups.push(covers.collect());
        }
        let mut last: Vec<Tooth> = Vec::new();
        for (part, label, can) in [("undo", "Undo", self.history.can_undo()), ("redo", "Redo", self.history.can_redo())] {
            if can {
                last.push((part.into(), label.into(), How::default(), Sign::Words));
            }
        }
        last.push(("hand/none".into(), "Done".into(), How { main: true, ..How::default() }, Sign::Words));
        groups.push(last);
        self.strip(d, r, "tools", groups);
    }

    /// What can be done with the words that are selected.
    fn chosen(&mut self, d: &mut Draw<'_>, r: Rect) {
        let (mut colours, mut all): (Vec<Tooth>, Vec<Tooth>) = Default::default();
        if self.book.keeps_marks() {
            colours.extend(COLOURS.iter().map(|(name, label, hex)| {
                (format!("colour/{name}"), self.called_colour(name, label), How::default(), Sign::Dot(ink::colour(hex)))
            }));
            all.push(("note-new".into(), "Add a note".into(), How::default(), Sign::Words));
        }
        if self.can_hear() {
            all.push(("define".into(), "Look up".into(), How::default(), Sign::Words));
            all.push(("aloud/from".into(), "Read aloud from here".into(), How::default(), Sign::Words));
        }
        for (part, label) in [("copy", "Copy"), ("cite", "Copy with its source"), ("unselect", "Cancel")] {
            all.push((part.into(), label.into(), How::default(), Sign::Words));
        }
        self.strip(d, r, "chosen", vec![colours, all]);
    }

    /// Buttons over the foot of the page. A group stays in one row where a row has room for it.
    fn strip(&self, d: &mut Draw<'_>, r: Rect, name: &str, groups: Vec<Vec<Tooth>>) {
        // Large words on a narrow window would leave nothing of the page to draw on: there the signs, which have no words,
        // stay as large as a finger, and the buttons are lower.
        let narrow = r.w < d.size * 40.0;
        let (size, high) = (d.size, d.tall(if narrow { 2.2 } else { 2.9 }));
        let unit = if narrow { size.min(15.0) } else { size };
        let sign_high = (unit * 2.9).max(FINGER);
        let (gap, apart, most) = (unit * 0.4, unit * 0.9, r.w - unit * 2.0);
        // Each row has the buttons in it, with how far each is from the one before it and how wide it is.
        let mut rows: Vec<Vec<(&Tooth, f32, f32)>> = vec![Vec::new()];
        let mut used = 0.0;
        for group in &groups {
            let wides: Vec<f32> = group
                .iter()
                .map(|(_, label, _, sign)| match sign {
                    Sign::Words => d.wide(label),
                    Sign::Dot(_) => d.wide(label) + size,
                    Sign::Only(..) => sign_high,
                })
                .collect();
            let whole: f32 = wides.iter().map(|w| w + gap).sum();
            let mut before = if used > 0.0 { apart } else { 0.0 };
            if used > 0.0 && used + before + whole > most {
                rows.push(Vec::new());
                (used, before) = (0.0, 0.0);
            }
            for (tooth, wide) in group.iter().zip(wides) {
                if used + before + wide > most && used > 0.0 {
                    rows.push(Vec::new());
                    (used, before) = (0.0, 0.0);
                }
                rows.last_mut().expect("there is one").push((tooth, before, wide));
                used += before + wide;
                before = gap;
            }
        }
        rows.retain(|row| !row.is_empty());
        let wide_of = |row: &Vec<(&Tooth, f32, f32)>| row.iter().map(|(_, before, w)| before + w).sum::<f32>();
        let wide = rows.iter().map(wide_of).fold(0.0, f32::max) + gap * 2.0;
        let high_of = |row: &Vec<(&Tooth, f32, f32)>| {
            if row.iter().all(|((.., sign), ..)| matches!(sign, Sign::Only(..))) { sign_high } else { high }
        };
        let tall = rows.iter().map(|row| high_of(row) + gap).sum::<f32>() + gap;
        let ground = Rect::new(r.x + (r.w - wide) / 2.0, r.bottom() - tall - unit * 0.6, wide, tall);
        d.surface(name, ground, d.theme.sheet);
        let mut y = ground.y + gap;
        for row in rows {
            let mut x = r.x + (r.w - wide_of(&row)) / 2.0;
            let line = high_of(&row);
            for ((part, label, how, sign), before, wide) in row {
                x += before;
                let high = if matches!(sign, Sign::Only(..)) { sign_high } else { line };
                let rect = Rect::new(x, y + (line - high) / 2.0, wide, high);
                let middle = |across: f32, x: f32| Rect::new(x, y + (line - across) / 2.0, across, across);
                let (colour, dot) = match sign {
                    Sign::Words => {
                        d.button(part, name, rect, label, *how);
                        x += wide;
                        continue;
                    }
                    // The dot stands before the words, which are centred in what is left.
                    Sign::Dot(colour) => {
                        d.button(part, name, rect, label, How { dot: size, ..*how });
                        (*colour, middle(size * 0.8, x + size * 0.7))
                    }
                    Sign::Only(colour, across) => {
                        d.button(part, name, rect, "", *how);
                        d.called(part, label);
                        let (w, h) = (unit * across.0, unit * across.1);
                        (*colour, Rect::new(x + (wide - w) / 2.0, middle(h, x).y, w, h))
                    }
                };
                let paint = Paint::Box { fill: Fill::Solid(colour), radius: dot.h / 2.0, border: Some((1.0, d.theme.outline)) };
                d.scene.push(&format!("{READ}/{part}/dot"), dot, None, paint);
                x += wide;
            }
            y += line + gap;
        }
    }

    /// The panel beside the page.
    fn beside(&mut self, d: &mut Draw<'_>, r: Rect, before: Option<&Scene>) {
        let (size, edge) = (d.size, d.size);
        // On a TV it reaches the edge of the screen, and its words keep away from it.
        d.surface("panel", Rect { w: if self.tv { d.scene.size.0 - r.x } else { r.w }, ..r }, 0.0);
        let title = match &self.panel {
            Panel::Contents => "Contents",
            Panel::Find => "Search in this book",
            Panel::Notes => "Notes in this book",
            Panel::Note(_) => "Note",
            Panel::Word => "Dictionary",
            Panel::Display => "Display",
            Panel::More => "More",
            Panel::Footnote { .. } => "Note",
            Panel::None => return,
        };
        let close = d.wide("Close");
        let mut y = r.y + edge;
        d.words(
            "panel/title",
            Rect::new(r.x + edge, y + size * 0.75, r.w - close - edge * 3.0, size * 2.0),
            title,
            d.theme.title(size * 1.15),
            Role::Heading,
        );
        d.button(
            "panel-close",
            "",
            Rect::new(r.right() - close - edge * 0.5, y, close, d.tall(2.9)),
            "Close",
            How { flat: true, ..How::default() },
        );
        d.called("panel-close", "Close this panel");
        y += d.tall(2.9) + size * 0.7;
        let list = |y: f32| Rect::new(r.x, y, r.w, (r.bottom() - y).max(1.0));
        let row = |y: f32| Rect::new(edge * 0.45, y, r.w - edge * 0.9, 0.0);
        let none = |d: &mut Draw<'_>, y: f32, words: &str| {
            let style = TextStyle::new(size, d.theme.text_secondary).lines(6);
            d.words("panel/none", Rect::new(r.x + edge, y, r.w - edge * 2.0, 0.0), words, style, Role::Status);
        };
        match self.panel.clone() {
            Panel::Contents => {
                d.scrolls("panel/list", list(y), before);
                let mut at = 0.0;
                let here = self.entry_at(self.book.place().0);
                for (n, c) in self.book.contents().iter().take(ROWS).enumerate() {
                    let deep = c.depth.min(6) as f32 * size;
                    let rect = Rect::new(row(at).x + deep, at, row(at).w - deep, 0.0);
                    let part = format!("to/{n}");
                    at += if here == Some(n) {
                        d.row_here(&part, rect, &c.title, "You are here")
                    } else {
                        d.row(&part, rect, &c.title, "", None)
                    };
                }
                d.ends(at + edge);
            }
            Panel::Find => {
                d.field(
                    "find",
                    Rect::new(r.x + edge, y, r.w - edge * 2.0, d.tall(2.5)),
                    "Words to look for",
                    "Words to look for",
                    &self.find,
                    "find-now",
                );
                y += d.tall(2.5) + size * 0.7;
                let go = d.wide("Search");
                d.button("find-now", "", Rect::new(r.x + edge, y, go, d.tall(2.3)), "Search", How { main: true, ..How::default() });
                y += d.tall(2.3) + size * 0.7;
                match &self.hits {
                    _ if self.looking => none(d, y, "Looking…"),
                    None => {}
                    Some((words, hits)) if hits.is_empty() => none(d, y, &format!("“{words}” isn't in this book.")),
                    Some((_, hits)) => {
                        let found = match hits.len() {
                            1 => "Found once".to_owned(),
                            n => format!("Found {n} times"),
                        };
                        let style = TextStyle::new(size * 0.9, d.theme.text_secondary);
                        y += d.words("panel/found", Rect::new(r.x + edge, y, r.w - edge * 2.0, 0.0), &found, style, Role::Status)
                            + size * 0.5;
                        d.scrolls("panel/list", list(y), before);
                        let mut at = 0.0;
                        for (n, hit) in hits.iter().take(ROWS).enumerate() {
                            let title = self.called_place(hit.chapter as f64);
                            at += d.row(&format!("hit/{n}"), row(at), &title, &notes::whole_words(&hit.snippet), None);
                        }
                        d.ends(at + edge);
                    }
                }
            }
            Panel::Display => self.display(d, r, y, before),
            Panel::More => {
                d.scrolls("panel/list", list(y), before);
                let mut at = 0.0;
                for (part, label, on) in self.more.clone() {
                    let rect = Rect::new(edge, at, r.w - edge * 2.0, d.tall(3.2));
                    d.button(part, "more", rect, label, How { on, ..How::default() });
                    at += d.tall(3.2) + size * 0.5;
                }
                d.ends(at + edge);
            }
            Panel::Footnote { words, .. } => {
                let style = TextStyle::new(size, d.theme.text).lines(60);
                y += d.words("foot-note", Rect::new(r.x + edge, y, r.w - edge * 2.0, 0.0), &words, style, Role::Text) + size;
                let go = d.wide("Go to it");
                d.button("note-go", "", Rect::new(r.x + edge, y, go, d.tall(2.3)), "Go to it", How::default());
            }
            Panel::Word => {
                let field = Rect::new(r.x + edge, y, r.w - edge * 2.0, d.tall(2.5));
                d.field("word", field, "Word to look up", "Word to look up", &self.word, "define-now");
                y += d.tall(2.5) + size * 0.7;
                let go = d.wide("Look up");
                d.button("define-now", "", Rect::new(r.x + edge, y, go, d.tall(2.3)), "Look up", How { main: true, ..How::default() });
                y += d.tall(2.3) + size * 0.7;
                self.meanings(d, list(y), before);
            }
            Panel::Notes => {
                let mut x = r.x + edge;
                for (part, label, can) in [("undo", "Undo", self.history.can_undo()), ("redo", "Redo", self.history.can_redo())] {
                    if can {
                        let wide = d.wide(label);
                        d.button(part, "history", Rect::new(x, y, wide, d.tall(2.2)), label, How::default());
                        x += wide + size * 0.4;
                    }
                }
                if self.history.can_undo() || self.history.can_redo() {
                    y += d.tall(2.2) + size * 0.6;
                }
                let marks = self.book.marks();
                if marks.is_empty() {
                    let how = if self.pictures() {
                        "Mark a page with Bookmark, or draw on it."
                    } else {
                        "Drag over words to highlight them, mark a page with Bookmark, or draw on it."
                    };
                    return none(d, y, how);
                }
                d.scrolls("panel/list", list(y), before);
                let mut at = 0.0;
                // All lines on one page or in one chapter are one drawing.
                let drawn = |m: &Mark| {
                    let page = m.chapter;
                    marks.iter().filter(move |o| o.kind == "ink" && o.chapter == page)
                };
                for m in marks.iter().filter(|m| m.kind != "ink" || drawn(m).next().is_some_and(|first| first.id == m.id)).take(ROWS) {
                    let drawing = m.kind == "ink";
                    let words = if drawing { notes::drawing(drawn(m).count()) } else { notes::quoted(m) };
                    let mut kind = notes::called(m).to_owned();
                    if let Some(meaning) = self.meanings.get(&m.color).filter(|w| !w.is_empty() && m.kind == "highlight") {
                        kind = format!("{kind} ({meaning})");
                    }
                    let place = self.called_place(m.pos);
                    let where_ = if drawing { place } else { format!("{kind}, {place}") };
                    let under = if m.note.trim().is_empty() { where_ } else { format!("{} ({where_})", m.note.trim()) };
                    let colour = (m.kind != "bookmark").then(|| ink::colour(if m.color.is_empty() { "yellow" } else { &m.color }));
                    at += d.row(&format!("mark/{}", m.id), row(at), &words, &under, colour) + size * 0.3;
                    let mut x = row(at).x + size * 0.7;
                    for (part, label) in [("edit", "Edit"), ("delete", "Delete")] {
                        if part == "edit" && m.kind != "highlight" {
                            continue;
                        }
                        let wide = d.wide(label);
                        d.button(
                            &format!("{part}/{}", m.id),
                            "list",
                            Rect::new(x, at, wide, d.tall(2.0)),
                            label,
                            How { danger: part == "delete", ..How::default() },
                        );
                        let short: String = words.chars().take(60).collect();
                        d.called(&format!("{part}/{}", m.id), &format!("{label}: {short}"));
                        x += wide + size * 0.4;
                    }
                    at += d.tall(2.0) + size * 0.6;
                }
                d.ends(at + edge);
            }
            Panel::Note(note) => {
                let style = TextStyle::new(size, d.theme.text_secondary).lines(6);
                y += d.words("note/quote", Rect::new(r.x + edge, y, r.w - edge * 2.0, 0.0), &note.quote, style, Role::Text) + size;
                let mut x = r.x + edge;
                for (name, label, hex) in COLOURS {
                    let label = self.called_colour(name, label);
                    let label = label.as_str();
                    let wide = d.wide(label) + size * 0.9;
                    if x + wide > r.right() - edge {
                        (x, y) = (r.x + edge, y + d.tall(2.2) + size * 0.4);
                    }
                    let how = How { on: Some(note.colour == name), dot: size * 0.9, ..How::default() };
                    d.button(&format!("tint/{name}"), "tints", Rect::new(x, y, wide, d.tall(2.2)), label, how);
                    let dot = Rect::new(x + size * 0.7, y + (d.tall(2.2) - size * 0.7) / 2.0, size * 0.7, size * 0.7);
                    let fill = Fill::Solid(ink::colour(hex));
                    d.scene.push(
                        &format!("{READ}/tint/{name}/dot"),
                        dot,
                        None,
                        Paint::Box { fill, radius: size * 0.35, border: Some((1.0, d.theme.border)) },
                    );
                    x += wide + size * 0.4;
                }
                y += d.tall(2.3) + size * 0.7;
                let high = (r.bottom() - y - size * 8.0).clamp(size * 5.0, size * 16.0);
                d.field(
                    "note",
                    Rect::new(r.x + edge, y, r.w - edge * 2.0, high),
                    "Your note",
                    "What do you think of it?",
                    &note.words,
                    "note-save",
                );
                y += high + size * 0.8;
                let mut x = r.x + edge;
                let mut all = vec![
                    ("note-save", "Save", How { main: true, ..How::default() }),
                    ("note-cite", "Copy with its source", How::default()),
                ];
                if note.of.is_some() {
                    all.push(("note-delete", "Delete", How { danger: true, ..How::default() }));
                }
                for (part, label, how) in all {
                    let wide = d.wide(label);
                    if x + wide > r.right() - edge {
                        (x, y) = (r.x + edge, y + d.tall(2.3) + size * 0.4);
                    }
                    d.button(part, "note-actions", Rect::new(x, y, wide, d.tall(2.3)), label, how);
                    x += wide + size * 0.4;
                }
            }
            Panel::None => {}
        }
    }

    // What the person does.

    /// Whether the pointer is held by a part of the screen.
    pub fn grabs(&self, on: NodeId) -> bool {
        on == Self::page() || on == id("seek")
    }

    /// Where the arrows lead. The page is as large as the window, and what lies over it or beside it would be passed
    /// by if only the distance counted: so each of these is gone through by itself, and left at its edge.
    pub fn next(&self, scene: &Scene, from: NodeId, direction: Direction) -> Option<NodeId> {
        let within = |of: &[NodeId]| spatial::nearest(scene, from, direction, false, |n| of.contains(&n.id));
        let (seek, page) = (id("seek"), Self::page());
        let there = |to: NodeId| scene.node(to).filter(|n| n.focus.is_some()).map(|n| n.id);
        let inside = |of: &[NodeId]| of.contains(&from);
        match direction {
            Direction::Next | Direction::Previous => None,
            _ if inside(&self.beside) => within(&self.beside).or_else(|| match direction {
                Direction::Left => there(page),
                Direction::Down => there(seek),
                _ => None,
            }),
            _ if inside(&self.strip) => within(&self.strip).or_else(|| match direction {
                Direction::Up => there(page),
                Direction::Down => there(seek),
                Direction::Right => self.beside.first().copied(),
                _ => None,
            }),
            // From across the room: up from the page into the bar at the top, down from that to the one at the foot, and
            // on to the page.
            Direction::Up if self.afar && (from == page || from == seek && self.strip.is_empty()) => self.first_above(),
            Direction::Up if self.afar && self.above.contains(&from) => there(page),
            Direction::Down if self.afar && self.above.contains(&from) && self.beside.is_empty() => {
                self.strip.first().copied().or_else(|| there(seek))
            }
            Direction::Down if self.afar && from == seek => there(page),
            // The page lies under the bars of a TV, so what is nearest isn't always in the bar.
            Direction::Left | Direction::Right if self.afar && self.above.contains(&from) => within(&self.above).or(Some(from)),
            Direction::Down if from == page => self.strip.first().copied(),
            Direction::Up if from == seek => self.strip.first().copied().or_else(|| there(page)).or_else(|| self.beside.last().copied()),
            // From the bar at the top: into a panel under it, and else to the page.
            Direction::Down if from != seek && !self.beside.is_empty() => {
                let bar = scene.node(from).is_some_and(|n| n.focus.as_ref().is_some_and(|f| f.group.as_deref() == Some("top")));
                let under = scene.node(from).zip(scene.node(self.beside[0])).is_some_and(|(a, b)| {
                    let panel = self.beside.iter().filter_map(|n| scene.node(*n)).map(|n| scene.on_screen(n).0.x).fold(b.rect.x, f32::min);
                    self.covers || a.rect.right() > panel
                });
                (bar && under).then(|| self.beside[0])
            }
            _ => None,
        }
    }

    /// Whether left and right are a part's own.
    pub fn keeps(&self, from: NodeId, direction: Direction) -> bool {
        // Up on the page scrolls it where it can be scrolled, and else brings the bars back.
        let up = direction == Direction::Up && self.afar && from == Self::page() && (!self.bars || self.scrolls());
        up || matches!(direction, Direction::Left | Direction::Right) && self.grabs(from)
    }

    /// Words that run down in one long page.
    fn scrolls(&self) -> bool {
        !self.pictures() && self.flows() == Layout::Scroll
    }

    /// Where focus goes first in the bar at the top: not to what closes the book.
    fn first_above(&self) -> Option<NodeId> {
        self.above.get(1).or(self.above.first()).copied()
    }

    /// Focus is somewhere else now. From across the room the bars go away as the page is gone back to. `true`: the
    /// screen changes with it.
    pub fn gone_to(&mut self, to: NodeId) -> bool {
        let away = self.above.contains(&to) || self.strip.contains(&to) || self.beside.contains(&to) || to == id("seek");
        let back = std::mem::replace(&mut self.away, away) && to == Self::page();
        let gone = back && self.afar && self.bars && self.panel == Panel::None;
        self.bars &= !gone;
        gone
    }

    /// Brings the bars back for a remote or a controller, and goes to them.
    fn show_bars(&mut self, ask: &mut Ask) {
        (self.bars, self.hint) = (true, false);
        let first = if self.book.contents().is_empty() { "find-open" } else { "contents" };
        ask.focus(id(first));
    }

    /// How hard the pen is pressed.
    pub fn pressed_by(&mut self, force: Option<f32>) {
        self.force = force;
    }

    /// The pointer moves while the page or the bar at the foot is held.
    pub fn grabbed(&mut self, on: NodeId, (x, y): (f32, f32), done: bool, work: &Work, look: &Look, ask: &mut Ask) {
        ask.refresh();
        if on == id("seek") {
            let bar = self.shown_bar;
            let part = f64::from(((x - bar.x) / bar.w.max(1.0)).clamp(0.0, 1.0));
            let from_right = if self.pictures() { self.reads_from_right() } else { self.book.right_to_left() };
            let part = if from_right { 1.0 - part } else { part };
            let of = self.book.len() as f64;
            let to = if self.pictures() { (part * of).floor().min(of - 1.0) } else { (part * of).min(of - 0.001) };
            self.seek = (!done).then_some(to);
            if done && self.pictures() {
                self.turn_to_page(to as usize, work);
            } else if done {
                self.go(work, move |b| async move { b.go(to).await.map(|()| true) });
            }
            return;
        }
        let force = self.force.unwrap_or(0.5);
        let new = Drag { from: (x, y), last: (x, y), moved: false, points: Vec::new() };
        let drag = self.drag.get_or_insert(new);
        let (dx, dy) = (x - drag.last.0, y - drag.last.1);
        drag.moved |= (x - drag.from.0).hypot(y - drag.from.1) > STILL || self.hand.is_some();
        if drag.points.last().is_none_or(|[px, py, _]| (px - x).hypot(py - y) > 0.4) {
            drag.points.push([x, y, force]);
        }
        drag.last = (x, y);
        let (from, moved) = (drag.from, drag.moved);
        // A chapter that is scrolled is pulled up and down; words are chosen by a pull sideways.
        let scrolls = !self.pictures() && self.flows() == Layout::Scroll && (y - from.1).abs() > (x - from.0).abs();
        if self.hand.is_none() && moved {
            if scrolls {
                self.pan.1 = (self.pan.1 + dy).clamp((self.area.h - self.tall).min(0.0), 0.0);
            } else if !self.pictures() || self.on_word(from.0, from.1) {
                self.touches.retain(|t| !matches!(t, Touch::Select(..)));
                self.touches.push(Touch::Select(from, (x, y)));
            } else {
                self.move_pictures(dx, dy);
            }
        }
        if !done {
            return;
        }
        let Some(drag) = self.drag.take() else { return };
        match self.hand {
            Some(Hold::Eraser) => self.touches.push(Touch::Erase(drag.points)),
            Some(_) => self.touches.push(Touch::Wrote(drag.points)),
            None if !drag.moved => self.touches.push(Touch::Tap(x, y)),
            // A page of pictures that isn't enlarged is turned by pulling it aside.
            None if self.pictures() && !self.on_word(from.0, from.1) => {
                if let Some(to) = self.pulled(x - from.0, y - from.1) {
                    self.turn(to, work, look);
                }
            }
            None => {}
        }
    }

    /// Two fingers moved apart, or the wheel turned with Control held.
    pub fn pinched(&mut self, by: f32, x: f32, y: f32) -> bool {
        if self.pictures() && by.is_finite() {
            self.drag = None;
            self.enlarge(by, x, y);
        }
        self.pictures()
    }

    /// The wheel turned: a page that is moved or scrolled moves, and any other is turned.
    pub fn wheeled(&mut self, dx: f32, dy: f32, work: &Work, look: &Look) -> bool {
        if !self.pictures() && self.flows() == Layout::Scroll {
            let least = (self.area.h - self.tall).min(0.0);
            let at_edge = if dy > 0.0 { self.pan.1 <= least + 1.0 } else { self.pan.1 >= -1.0 };
            if !at_edge {
                self.pan.1 = (self.pan.1 - dy).clamp(least, 0.0);
            } else if dy.abs() >= 8.0 && !self.turning {
                self.turn(if dy > 0.0 { Turn::Next } else { Turn::Back }, work, look);
            }
        } else if self.pictures() && self.move_pictures(-dx, -dy) {
        } else if dy.abs() >= 8.0 && !self.turning {
            self.turn(if dy > 0.0 { Turn::Next } else { Turn::Back }, work, look);
        }
        true
    }

    /// Back closes what is open first. `false`: nothing is, so the book closes.
    pub fn back(&mut self, ask: &mut Ask) -> bool {
        if self.panel != Panel::None {
            self.panel = Panel::None;
        } else if self.hand.is_some() {
            self.hand = None;
        } else if self.selected().is_some() {
            self.unselect();
        } else if self.zoom > 1.0 {
            (self.zoom, self.jump) = (1.0, true);
        } else if self.afar && self.bars && self.away {
            (self.bars, self.away) = (false, false);
            ask.focus(Self::page());
        } else {
            return false;
        }
        true
    }

    /// What was typed, or a key. `None`: it isn't for the book.
    pub fn event(&mut self, event: &Event, focused: Option<NodeId>, work: &Work, look: &Look, ask: &mut Ask) -> Option<Asks> {
        ask.refresh();
        let from_right = if self.pictures() { self.reads_from_right() } else { self.book.right_to_left() };
        let (on, back) = if from_right { (Turn::Back, Turn::Next) } else { (Turn::Next, Turn::Back) };
        match event {
            Event::Type(field, words) => {
                let (to, most) = self.typed(*field)?;
                let room = most.saturating_sub(to.chars().count());
                to.extend(words.chars().filter(|c| !c.is_control() || *c == '\n').take(room));
            }
            Event::Erase(field) => drop(self.typed(*field)?.0.pop()),
            Event::Left | Event::Right if focused == Some(id("seek")) => {
                let step = if self.pictures() { 1.0 } else { 0.1 };
                let step = if (*event == Event::Right) == from_right { -step } else { step };
                let to = (self.book.place().0 + step).clamp(0.0, self.book.len() as f64 - 0.001);
                if self.pictures() {
                    self.turn_to_page(to as usize, work);
                } else {
                    self.go(work, move |b| async move { b.go(to).await.map(|()| true) });
                }
            }
            Event::SetValue(field, to) if *field == id("seek") => {
                let to = to.clamp(0.0, self.book.len() as f64 - 0.001);
                self.go(work, move |b| async move { b.go(to).await.map(|()| true) });
            }
            Event::Up if self.afar && focused == Some(Self::page()) && !self.scrolls() => self.show_bars(ask),
            Event::Left => return Some(self.turn(back, work, look)),
            Event::Right => return Some(self.turn(on, work, look)),
            // In a scrolled chapter, up and down on the page scroll it.
            Event::Up | Event::Down if focused == Some(Self::page()) && !self.pictures() && self.flows() == Layout::Scroll => {
                self.wheeled(0.0, if *event == Event::Down { 90.0 } else { -90.0 }, work, look);
            }
            // The bumpers of a controller turn pages, and its triggers make the words or the page larger.
            Event::Button(witty_shell::Button::RightBumper) => return Some(self.turn(Turn::Next, work, look)),
            Event::Button(witty_shell::Button::LeftBumper) => return Some(self.turn(Turn::Back, work, look)),
            Event::Button(witty_shell::Button::RightTrigger) => return Some(self.press("larger", work, look, ask)),
            Event::Button(witty_shell::Button::LeftTrigger) => return Some(self.press("smaller", work, look, ask)),
            Event::Button(witty_shell::Button::Options) => return Some(self.press("display", work, look, ask)),
            Event::Button(witty_shell::Button::Search) => return Some(self.press("find-open", work, look, ask)),
            Event::Button(witty_shell::Button::Menu) => self.bars = !self.bars,
            Event::Key { key: Key::Named(named), ctrl, .. } => match named {
                // Of the keys for sound and pictures, the one that plays and pauses is the voice's.
                NamedKey::MediaPlayPause if self.aloud.is_some() => return Some(self.press("aloud/pause", work, look, ask)),
                NamedKey::MediaPlayPause => return Some(self.press("aloud", work, look, ask)),
                NamedKey::PageDown => return Some(self.turn(Turn::Next, work, look)),
                NamedKey::PageUp => return Some(self.turn(Turn::Back, work, look)),
                NamedKey::Home if !ctrl => return Some(self.turn(Turn::First, work, look)),
                NamedKey::End if !ctrl => return Some(self.turn(Turn::Last, work, look)),
                _ => return None,
            },
            Event::Key { key: Key::Char(c), ctrl: true, .. } => {
                let part = match c {
                    'f' => "find-open",
                    'd' => "bookmark",
                    'k' => "display",
                    'g' | 't' => "contents",
                    'z' => "undo",
                    'y' => "redo",
                    'e' if self.can_hear() => "define",
                    'l' if self.can_hear() => "aloud",
                    'p' if self.aloud.is_some() => "aloud/pause",
                    'c' if self.selected().is_some() => "copy",
                    '+' | '=' => "larger",
                    '-' => "smaller",
                    '0' => "usual",
                    _ => return None,
                };
                return Some(self.press(part, work, look, ask));
            }
            _ => return None,
        }
        Some(Asks::Nothing)
    }

    /// The words of a field, and how many letters it takes.
    fn typed(&mut self, field: NodeId) -> Option<(&mut String, usize)> {
        match &mut self.panel {
            Panel::Find if field == id("find") => Some((&mut self.find, 200)),
            Panel::Word if field == id("word") => Some((&mut self.word, 100)),
            Panel::Note(note) if field == id("note") => Some((&mut note.words, LONGEST)),
            _ => None,
        }
    }

    fn open(&mut self, panel: Panel, ask: &mut Ask) {
        self.bars = true;
        self.panel = if self.panel == panel { Panel::None } else { panel };
        // Whoever opened it with keys or a controller goes on in it, at what they most likely want.
        let first = match self.panel {
            Panel::None => return,
            Panel::Contents => format!("to/{}", self.entry_at(self.book.place().0).unwrap_or_default()),
            Panel::Notes => self.book.marks().first().map_or("panel-close".into(), |m| format!("mark/{}", m.id)),
            Panel::Display => format!("layout/{}", self.layout_name()),
            Panel::More => self.more.first().map_or("panel-close", |(part, ..)| *part).to_owned(),
            Panel::Find => "find".into(),
            _ => "panel-close".into(),
        };
        ask.focus(id(&first));
    }

    /// Goes back to the page from a panel that lies over it, once something in it was gone to.
    fn uncover(&mut self, ask: &mut Ask) {
        if self.covers {
            self.panel = Panel::None;
            ask.focus(Self::page());
        }
    }

    /// A part of the screen was pressed.
    pub fn press(&mut self, part: &str, work: &Work, look: &Look, ask: &mut Ask) -> Asks {
        ask.refresh();
        let (name, which) = part.split_once('/').unwrap_or((part, ""));
        let number = which.parse::<usize>().ok();
        if let Some(asks) = self.choose(name, which) {
            return asks;
        }
        // What was pressed in "More" takes its place.
        if self.panel == Panel::More && name != "more" {
            self.panel = Panel::None;
        }
        match name {
            "more" => self.open(Panel::More, ask),
            "close" => return Asks::Close,
            "next" if self.afar => self.show_bars(ask),
            "next" => return self.turn(Turn::Next, work, look),
            "display" => self.open(Panel::Display, ask),
            "note-go" => {
                if let Panel::Footnote { to, .. } = std::mem::replace(&mut self.panel, Panel::None) {
                    ask.focus(Self::page());
                    self.go(work, move |b| async move { b.follow(&to).await });
                }
            }
            "contents" => self.open(Panel::Contents, ask),
            "find-open" => {
                self.open(Panel::Find, ask);
                if self.panel == Panel::None {
                    ask.focus(Self::page());
                }
            }
            "notes" => self.open(Panel::Notes, ask),
            "panel-close" => {
                self.panel = Panel::None;
                ask.focus(Self::page());
            }
            "find-now" if self.find.trim().is_empty() => ask.focus(id("find")),
            "find-now" => {
                self.looking = true;
                let (book, words) = (self.book.clone(), self.find.trim().to_owned());
                work.start(async move {
                    let hits = book.search(&words).await.map_err(|p| said(&p));
                    Done::Found(words, hits)
                });
            }
            "to" => {
                self.uncover(ask);
                if let Some(to) = number.and_then(|n| self.book.contents().get(n)).map(|c| c.to.clone()) {
                    if self.pictures() {
                        if let Ok(page) = to.parse() {
                            self.turn_to_page(page, work);
                        }
                    } else {
                        self.go(work, move |b| async move { b.follow(&to).await });
                    }
                }
            }
            "hit" => {
                self.uncover(ask);
                let hit = number.and_then(|n| self.hits.as_ref()?.1.get(n)).cloned();
                if let Some(hit) = hit {
                    if self.pictures() {
                        self.turn_to_page(hit.chapter, work);
                    } else {
                        self.go(work, move |b| async move { b.show(&hit).await.map(|()| true) });
                    }
                }
            }
            "link" => {
                let Some((action, words)) = number.and_then(|n| self.links.get(n)).cloned() else { return Asks::Nothing };
                if action.kind == "external" {
                    ask.open_link(action.url);
                } else {
                    self.link(action.params.text("to").to_owned(), words, work);
                }
            }
            "mark" | "edit" | "delete" => {
                let found = which.parse().ok().and_then(|n: i64| self.book.marks().into_iter().find(|m| m.id == n));
                let Some(mark) = found else { return Asks::Nothing };
                match name {
                    "mark" => {
                        self.uncover(ask);
                        self.show_it(mark, work);
                    }
                    "edit" => {
                        self.edit(mark);
                        ask.focus(id("note"));
                    }
                    // A drawing goes with all its lines. Undo brings them back at once.
                    _ => self.mark(work, move |b| async move {
                        let lines = b.marks().into_iter().filter(|m| m.kind == "ink" && m.chapter == mark.chapter).map(|m| m.id);
                        for id in if mark.kind == "ink" { lines.collect() } else { vec![mark.id] } {
                            b.remove_mark(id).await?;
                        }
                        Ok("Deleted.".into())
                    }),
                }
            }
            "bookmark" if self.book.keeps_marks() => {
                self.mark(work, move |b| async move {
                    b.toggle_bookmark().await.map(|on| if on { "Bookmarked." } else { "Bookmark removed." }.into())
                });
            }
            "aloud" => return self.listen(which, work),
            "define" => {
                (self.panel, self.bars) = (Panel::Word, true);
                if let Some(words) = self.selected() {
                    self.word = words.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(100).collect();
                    self.unselect();
                    return self.define();
                }
                ask.focus(id("word"));
            }
            "define-now" if self.word.trim().is_empty() => ask.focus(id("word")),
            "define-now" => return self.define(),
            "draw" if self.hand.is_some() => self.hand = None,
            "draw" => {
                self.unselect();
                (self.hand, self.panel) = (Some(Hold::Pen), Panel::None);
            }
            "hand" => self.hand = Hold::ALL.iter().find(|(_, part, _)| *part == which).map(|(hand, ..)| *hand),
            "thick" => self.change_nib(|n| n.thick = number.unwrap_or(0).min(WIDTHS.len() - 1)),
            "cover" => self.change_nib(|n| n.cover = number.unwrap_or(0).min(COVERS.len() - 1)),
            "ink" => self.change_nib(|n| n.ink = number.unwrap_or(0).min(INKS.len() - 1)),
            "undo" => self.replay(true, work),
            "redo" => self.replay(false, work),
            "colour" => {
                let colour = which.to_owned();
                if !self.pictures() {
                    self.mark(work, move |b| async move { b.highlight(&colour, "").await.map(|_| String::new()) });
                } else if let Some(mark) = self.picked_mark(&colour, "") {
                    self.unselect();
                    self.mark(work, move |b| async move { b.add_mark(&mark).await.map(|_| String::new()) });
                }
            }
            "note-new" => {
                let quote = self.selected().unwrap_or_default();
                self.panel = Panel::Note(Box::new(Draft { of: None, quote, colour: "yellow".into(), words: String::new() }));
                ask.focus(id("note"));
            }
            "copy" | "cite" => {
                let Some(quote) = self.selected() else { return Asks::Nothing };
                let at = self.picked.map_or(self.book.place().0, |p| p.page as f64);
                ask.copy(if name == "cite" { self.cites(&quote, at) } else { quote });
                self.unselect();
                return Asks::Say("Copied.".into(), false);
            }
            "unselect" => self.unselect(),
            "tint" => {
                if let Panel::Note(note) = &mut self.panel {
                    note.colour = which.to_owned();
                }
            }
            "note-save" | "note-delete" | "note-cite" => return self.note(name, work, ask),
            "larger" | "smaller" | "usual" if self.pictures() => {
                self.jump = name == "usual";
                let (x, y) = (self.area.x + self.area.w / 2.0, self.area.y + self.area.h / 2.0);
                let by = match name {
                    "larger" => 1.25,
                    "smaller" => 0.8,
                    _ => 1.0 / self.zoom,
                };
                self.enlarge(by, x, y);
            }
            "larger" => return Asks::Size(1.1),
            "smaller" => return Asks::Size(1.0 / 1.1),
            "usual" => return Asks::Size(0.0),
            _ => {}
        }
        Asks::Nothing
    }

    /// What the buttons of the voice do.
    fn listen(&mut self, what: &str, work: &Work) -> Asks {
        match what {
            "from" => return self.begin(work),
            "" | "stop" if self.aloud.is_some() => return self.end(work),
            "" if self.can_hear() => return self.begin(work),
            "pause" => match self.aloud.as_mut() {
                Some(a) if a.paused => {
                    a.paused = false;
                    // A page that was turned meanwhile is read from its start.
                    if a.now.is_some() {
                        return self.again();
                    }
                    return self.begin(work);
                }
                Some(a) => a.paused = true,
                None => {}
            },
            "back" => return self.beside_line(false, work),
            "next" => return self.beside_line(true, work),
            "slower" => return Asks::Speed(-0.1),
            "faster" => return Asks::Speed(0.1),
            _ => {}
        }
        // Whatever is said now stops until the next sentence is there.
        Asks::Hush
    }

    fn note(&mut self, what: &str, work: &Work, ask: &mut Ask) -> Asks {
        let Panel::Note(note) = self.panel.clone() else { return Asks::Nothing };
        let note = *note;
        if what == "note-cite" {
            let at = note.of.as_ref().map_or(self.book.place().0, |m| m.pos);
            ask.copy(self.cites(&note.quote, at));
            return Asks::Say("Copied.".into(), false);
        }
        self.panel = Panel::None;
        ask.focus(Self::page());
        let words = note.words.trim().to_owned();
        match note.of {
            Some(mark) if what == "note-delete" => {
                self.mark(work, move |b| async move { b.remove_mark(mark.id).await.map(|()| "It is gone.".into()) })
            }
            Some(mark) => {
                self.mark(work, move |b| async move { b.change_mark(mark.id, &note.colour, &words).await.map(|()| "Saved.".into()) })
            }
            None if self.pictures() => {
                if let Some(mark) = self.picked_mark(&note.colour, &words) {
                    self.unselect();
                    self.mark(work, move |b| async move { b.add_mark(&mark).await.map(|_| "Saved.".into()) });
                }
            }
            None => self.mark(work, move |b| async move { b.highlight(&note.colour, &words).await.map(|_| "Saved.".into()) }),
        }
        Asks::Nothing
    }

    /// The person's marks changed: it can be taken back.
    pub fn marked(&mut self, work: &Work) {
        if let Some(second) = self.second.clone() {
            // The right page of two shows the same notes.
            work.start(async move {
                if let Err(p) = second.read_marks().await {
                    log::warn!("The notes can't be read again: {}", said(&p));
                }
                Done::Nothing
            });
        }
        self.history.changed(self.book.marks());
    }

    /// Opens at a mark, by its number.
    pub fn show(&mut self, number: i64, work: &Work) {
        if let Some(mark) = self.book.marks().into_iter().find(|m| m.id == number) {
            self.show_it(mark, work);
        }
    }

    fn show_it(&mut self, mark: Mark, work: &Work) {
        if self.pictures() {
            self.turn_to_page(mark.pos as usize, work);
        } else {
            self.go(work, move |b| async move { b.show_mark(&mark).await.map(|()| true) });
        }
    }
}

/// Puts what a page of words is drawn with into the app's scene, moved to where it stands.
pub(super) fn translated(scene: &mut Scene, still: Scene, by: (f32, f32), side: usize, module: usize) {
    for (n, mut node) in still.nodes.into_iter().enumerate() {
        node.rect = node.rect.translated(by.0, by.1);
        (node.action, node.focus) = (None, None);
        if node.access.is_some() {
            node.id = NodeId::of(&format!("{READ}/said/{side}/{n}"));
        }
        if let Paint::Image { url, .. } = &mut node.paint {
            *url = library::address(module, url);
        }
        scene.nodes.push(node);
    }
}
