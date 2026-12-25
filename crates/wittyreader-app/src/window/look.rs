// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 WittyWilla and contributors

//! Drives the whole app with no window and draws its screens to pictures, for someone to look at. It takes a
//! folder of modules and made-up books, so it runs only when asked:
//!
//! ```bash
//! WITTYREADER_LOOK="<modules>;<made-up books>;<pictures>" cargo test --bin wittyreader -- --ignored screens
//! ```
//!
//! It opens no window, makes no sound and reaches no server. It also renames a book and looks whether what was
//! written in it is still there.

use super::*;
use std::thread::sleep;
use witty_app::server::Remote;
use witty_scene::Paint;
use witty_shell::Waker;

/// What the shell makes of every TV, in points. Its pictures are 1920 by 1080.
const TV: (f32, f32) = (2304.0, 1296.0);

const SIZES: [(&str, f32, f32, bool); 4] =
    [("phone", 390.0, 844.0, false), ("tablet", 834.0, 1194.0, false), ("computer", 1280.0, 800.0, false), ("tv", TV.0, TV.1, true)];

struct Seen {
    app: Window,
    text: Text,
    out: PathBuf,
    comfort: witty_shell::Comfort,
    /// Where the app last asked focus to go.
    focus: Option<witty_scene::NodeId>,
    /// What can't be reached with the arrows alone, or has no name for a screen reader.
    lost: Vec<String>,
}

fn viewport(size: (f32, f32), tv: bool) -> Viewport {
    // A TV may not show its edges.
    let insets = if tv { witty_scene::Insets { top: 65.0, right: 115.0, bottom: 65.0, left: 115.0 } } else { Default::default() };
    Viewport { size, scale: if tv { 1920.0 / TV.0 } else { 1.0 }, insets, tv, comfort: Default::default() }
}

impl Seen {
    fn pump(&mut self, times: usize) {
        for _ in 0..times {
            sleep(Duration::from_millis(40));
            self.app.wake(&mut Ask::default());
        }
    }

    fn until(&mut self, what: &str, done: impl Fn(&Window) -> bool) {
        // A machine that is busy building takes long to start a module.
        for _ in 0..6000 {
            if done(&self.app) {
                return;
            }
            self.pump(1);
        }
        panic!("never: {what}");
    }

    /// The screen as it is at one size, with its pictures read.
    fn scene(&mut self, size: (f32, f32), tv: bool) -> witty_scene::Scene {
        let v = Viewport { comfort: self.comfort, ..viewport(size, tv) };
        let mut before = None;
        for _ in 0..6 {
            let scene = self.app.scene(&v, before.as_ref(), &mut self.text);
            let wanted: Vec<(String, u32, u32)> = scene
                .nodes
                .iter()
                .filter_map(|n| match &n.paint {
                    Paint::Image { url, .. } => Some((url.clone(), n.rect.w.max(1.0) as u32, n.rect.h.max(1.0) as u32)),
                    _ => None,
                })
                .collect();
            for (url, w, h) in wanted {
                self.app.showing(&url, w, h);
            }
            before = Some(scene);
            self.pump(5);
        }
        self.app.scene(&v, before.as_ref(), &mut self.text)
    }

    fn picture(&mut self, name: &str, sizes: &[&str]) {
        let chosen: Vec<_> = SIZES.into_iter().filter(|(n, ..)| sizes.is_empty() || sizes.contains(n)).collect();
        self.draw(name, &chosen);
    }

    fn draw(&mut self, name: &str, sizes: &[(&str, f32, f32, bool)]) {
        for &(size, w, h, tv) in sizes {
            let scene = self.scene((w, h), tv);
            let focused = self.focus.filter(|id| scene.node(*id).is_some()).or(scene.default_focus);
            if let Some(id) = focused {
                self.app.focused(&scene, id);
            }
            let scene = self.scene((w, h), tv);
            self.walk(&format!("{name}-{size}"), &scene, focused);
            let marks = witty_paint::Marks { focused, ..Default::default() };
            let (pictures, _) = self.app.sources();
            let drawn = witty_paint::render(&scene, viewport((w, h), tv).scale, marks, &mut self.text, pictures, None, &Default::default());
            let bytes: Vec<u8> = drawn.data().iter().flat_map(|p| [p.r, p.g, p.b, p.a]).collect();
            let picture = image::RgbaImage::from_raw(drawn.width().into(), drawn.height().into(), bytes).expect("its own size");
            picture.save(self.out.join(format!("{name}-{size}.png"))).expect("the picture is kept");
        }
    }

    /// Goes everywhere the arrows of a keyboard, a remote or a controller lead to, and notes what they never reach.
    fn walk(&mut self, name: &str, scene: &witty_scene::Scene, from: Option<witty_scene::NodeId>) {
        let stops: Vec<_> = scene.nodes.iter().filter(|n| n.focus.is_some()).collect();
        let Some(from) = from else {
            if !stops.is_empty() {
                self.lost.push(format!("{name}: focus starts nowhere"));
            }
            return;
        };
        let (mut reached, mut todo) = (HashSet::from([from]), vec![from]);
        while let Some(at) = todo.pop() {
            for way in [Direction::Up, Direction::Down, Direction::Left, Direction::Right] {
                if self.app.keeps(scene, at, way) {
                    continue;
                }
                let to = self.app.next(scene, at, way).or_else(|| witty_scene::step(scene, Some(at), way));
                todo.extend(to.filter(|to| reached.insert(*to)));
            }
        }
        for stop in stops {
            let said = stop.access.as_ref().map_or("", |a| a.label.trim());
            if said.is_empty() {
                self.lost.push(format!("{name}: something at {:?} has no name", stop.rect));
            }
            if !reached.contains(&stop.id) {
                self.lost.push(format!("{name}: the arrows don't reach \"{said}\""));
            }
        }
    }

    /// What an arrow of a remote does on a TV, with the focus where it was left.
    fn arrow(&mut self, way: Direction, says: Event) -> Option<witty_scene::NodeId> {
        let scene = self.scene(TV, true);
        let at = self.focus.filter(|id| scene.node(*id).is_some()).or(scene.default_focus)?;
        self.app.focused(&scene, at);
        let to = (!self.app.keeps(&scene, at, way))
            .then(|| self.app.next(&scene, at, way).or_else(|| witty_scene::step(&scene, Some(at), way)))
            .flatten();
        let mut ask = Ask::default();
        if to.is_none() {
            self.app.event(says, &mut ask);
            self.pump(6);
        }
        self.focus = to.or(ask.focusing()).or(Some(at));
        let scene = self.scene(TV, true);
        if let Some(at) = self.focus {
            self.app.focused(&scene, at);
        }
        self.focus
    }

    /// A remote in an open book: the bars go as a page is turned, and come back when they are gone to.
    fn remote(&mut self, name: &str) {
        let page = Some(crate::reading::Reading::page());
        self.focus = None;
        self.arrow(Direction::Right, Event::Right);
        let shown = |s: &mut Self| s.scene(TV, true).nodes.iter().any(|n| n.id == parts::id("close"));
        assert!(!shown(self), "{name}: the bars are away while the page is read");
        self.draw(name, &TOUR[3..]);
        self.focus = page;
        assert_eq!(self.arrow(Direction::Up, Event::Up), Some(parts::id("contents")), "{name}: up brings the bar back");
        assert!(shown(self), "{name}: the bars are back");
        let at = self.focus;
        self.draw(&name.replace("-on", "-menu"), &TOUR[3..]);
        self.focus = at;
        let along = self.arrow(Direction::Right, Event::Right);
        assert_eq!(along, Some(parts::id("find-open")), "{name}: right goes along the bar");
        assert_eq!(self.arrow(Direction::Down, Event::Down), Some(parts::id("seek")), "{name}: down goes to the foot");
        assert_eq!(self.arrow(Direction::Down, Event::Down), page, "{name}: and down again to the page");
        assert!(!shown(self), "{name}: which has the screen to itself again");
        let mut ask = Ask::default();
        self.app.act(Action::Control { node: parts::READ.into(), part: "next".into() }, &mut ask);
        self.focus = ask.focusing();
        assert_eq!(self.focus, Some(parts::id("contents")), "{name}: OK brings the bar back too");
        let scene = self.scene(TV, true);
        self.app.focused(&scene, parts::id("contents"));
        assert!(self.app.back(&mut Ask::default()) && self.app.reading.is_some(), "{name}: back leaves the bars first");
    }

    fn go(&mut self, to: &str) {
        self.app.go(to, &mut Ask::default());
        self.focus = None;
        self.pump(8);
    }

    fn open(&mut self, file: &std::path::Path) {
        self.app.open(file.to_owned());
        self.focus = None;
        self.until("the book opens", |a| a.reading.is_some() && a.opening.is_none());
        self.scene((1280.0, 800.0), false);
    }

    fn press(&mut self, part: &str) {
        let mut ask = Ask::default();
        self.app.act(Action::Control { node: parts::READ.into(), part: part.into() }, &mut ask);
        self.focus = ask.focusing();
        self.pump(6);
        self.scene((1280.0, 800.0), false);
    }

    /// Draws a line with what is in hand, from one place on the page to another.
    fn stroke(&mut self, from: (f32, f32), to: (f32, f32)) {
        for step in 0..=12 {
            let at = step as f32 / 12.0;
            let (x, y) = (from.0 + (to.0 - from.0) * at, from.1 + (to.1 - from.1) * at);
            self.app.grabbed(crate::reading::Reading::page(), x, y, step == 12, &mut Ask::default());
        }
        self.scene((1280.0, 800.0), false);
        self.pump(6);
    }

    fn seen(&self) -> (usize, Vec<(f32, f32)>) {
        self.app.reading.as_ref().map(|b| b.seen()).unwrap_or_default()
    }

    /// Whether a part of the open book's screen is there at a size.
    fn has(&mut self, size: (f32, f32), part: &str) -> bool {
        let id = parts::id(part);
        self.scene(size, false).nodes.iter().any(|n| n.id == id)
    }

    /// Waits for a book to have so many marks: they are kept beside what else the machine does.
    fn marked(&mut self, count: usize, what: &str) {
        self.until(what, |a| a.reading.as_ref().is_some_and(|b| b.book().marks().len() == count));
    }
}

/// Makes a folder that leads to another one.
fn link(to: &std::path::Path, at: &std::path::Path) {
    #[cfg(unix)]
    std::os::unix::fs::symlink(to, at).expect("a link");
    // A junction needs no rights of an administrator.
    #[cfg(windows)]
    assert!(std::process::Command::new("cmd").args(["/C", "mklink", "/J"]).arg(at).arg(to).output().expect("mklink").status.success());
}

#[test]
#[ignore = "needs a folder of modules and made-up books"]
fn screens() {
    let given = std::env::var("WITTYREADER_LOOK").expect("WITTYREADER_LOOK=<modules>;<books>;<pictures>");
    let [modules, books, out]: [&str; 3] = given.split(';').collect::<Vec<_>>().try_into().expect("three folders");
    let work = std::env::temp_dir().join(format!("wittyreader-look-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&work);
    // The books are reached by a link, as a folder of a person's often is: the modules name what it leads to.
    let (data, real, shelf) = (work.join("data"), work.join("real"), work.join("books"));
    std::fs::create_dir_all(&data).unwrap();
    std::fs::create_dir_all(&real).unwrap();
    link(&real, &shelf);
    std::fs::create_dir_all(out).unwrap();
    let files: Vec<PathBuf> = ["made-up.epub", "made-up.pdf", "made-up.cbz"]
        .iter()
        .map(|name| {
            let to = shelf.join(name);
            std::fs::copy(PathBuf::from(books).join(name), &to).unwrap();
            to
        })
        .collect();

    let app = Window::new(PathBuf::from(modules), data, Waker::new(|| {}));
    let mut s = Seen { app, text: Text::default(), out: out.into(), comfort: Default::default(), focus: None, lost: Vec::new() };
    s.until("the app starts", |a| a.library.is_some() && !a.trail.is_empty());
    s.picture("welcome", &[]);
    // A module that starts on a busy machine can be too late for the first time.
    for _ in 0..3 {
        s.app.add(files.clone(), false, &mut Ask::default());
        for _ in 0..1500 {
            if s.app.shelf.books.len() == 3 {
                break;
            }
            s.pump(1);
        }
    }
    let there: Vec<&str> = s.app.shelf.books.iter().map(|b| b.title.as_str()).collect();
    assert_eq!(there.len(), 3, "the books are in: {there:?}");
    s.go(pages::LIBRARY);
    assert!(s.app.shelf.books.iter().all(|b| b.from.is_some()), "a linked path and what it leads to are one");
    s.picture("library", &[]);

    // A book of words: its layouts, its colours, a note, a footnote.
    s.open(&files[0]);
    s.picture("epub", &[]);
    // A phone has no room for every button: the others are behind "More", and all of them can be reached.
    assert!(!s.has((390.0, 844.0), "display") && s.has((390.0, 844.0), "more"), "a phone has More");
    s.press("more");
    for part in ["notes", "bookmark", "draw", "display"] {
        assert!(s.has((390.0, 844.0), part), "{part} is in More");
    }
    s.picture("epub-more", &["phone"]);
    s.press("display");
    assert!(s.has((390.0, 844.0), "layout/scroll"), "Display opens from More");
    s.press("panel-close");
    s.press("link/0");
    s.pump(15);
    s.picture("epub-footnote", &["phone", "computer"]);
    s.press("panel-close");
    s.press("display");
    s.picture("epub-display", &[]);
    s.press("layout/two");
    s.pump(20);
    s.press("panel-close");
    s.picture("epub-two", &["computer", "tv", "tablet"]);
    s.press("display");
    s.press("layout/scroll");
    s.press("paper/sepia");
    s.press("warm/more");
    s.press("bright/less");
    s.press("panel-close");
    s.picture("epub-scroll-sepia", &["phone", "computer"]);
    s.press("display");
    s.press("layout/one");
    s.press("paper/night");
    s.press("panel-close");
    s.press("bookmark");
    s.marked(1, "the bookmark is kept");
    s.press("notes");
    s.picture("epub-notes", &["phone", "computer"]);
    s.press("panel-close");
    s.press("undo");
    s.marked(0, "the bookmark is taken back");
    s.press("redo");
    s.marked(1, "and done again");
    s.press("close");

    // Pictures of pages.
    s.open(&files[1]);
    s.picture("pdf", &[]);
    s.press("display");
    s.picture("pdf-display", &["phone", "computer"]);
    s.press("layout/two");
    s.press("paper/night");
    s.press("panel-close");
    s.press("next");
    s.picture("pdf-two-night", &["computer", "tv"]);
    s.press("display");
    s.press("layout/scroll");
    s.press("fit/width");
    s.press("paper/theme");
    s.press("panel-close");
    // The place in a strip stays when the window gets another size.
    s.press("next");
    s.press("next");
    s.press("next");
    let at = s.seen().0;
    assert!(at > 0, "the strip was scrolled to a later page");
    for (w, h) in [(390.0, 844.0), (834.0, 1194.0), (1920.0, 1080.0), (1280.0, 800.0)] {
        s.scene((w, h), false);
        assert_eq!(s.seen().0, at, "the page stays at {w} by {h}");
    }
    s.picture("pdf-scroll", &["phone", "computer"]);
    // Words of a PDF page: pulled over, they are chosen and highlighted.
    s.press("display");
    s.press("layout/one");
    s.press("fit/page");
    s.press("panel-close");
    // A module and an SDK that don't agree on how words are given leave the pictures without them: that is said
    // here, and the rest is looked at all the same.
    let book = s.app.reading.as_ref().expect("open").book().clone();
    let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().build().expect("a runtime");
    match runtime.block_on(book.words(s.seen().0)) {
        Err(e) => println!("NOT PROVEN: the words of a PDF page: {}", e.detail),
        Ok(_) => {
            s.until("the words of the page come", |a| a.reading.as_ref().is_some_and(|b| !b.seen().1.is_empty()));
            s.scene((1280.0, 800.0), false);
            let words = s.seen().1;
            let (from, to) = (words[0], words[words.len().min(3) - 1]);
            let page = parts::id("page");
            s.app.grabbed(page, from.0, from.1, false, &mut Ask::default());
            s.app.grabbed(page, to.0, to.1, false, &mut Ask::default());
            s.app.grabbed(page, to.0, to.1, true, &mut Ask::default());
            s.scene((1280.0, 800.0), false);
            s.picture("pdf-chosen", &["phone", "computer"]);
            s.scene((1280.0, 800.0), false);
            let before = s.app.reading.as_ref().map_or(0, |b| b.book().marks().len());
            s.press("colour/yellow");
            s.marked(before + 1, "the highlight is kept");
            s.picture("pdf-highlighted", &["computer"]);
        }
    }
    s.press("close");
    s.open(&files[2]);
    s.press("display");
    s.press("layout/two");
    s.press("side/right");
    s.press("panel-close");
    s.press("next");
    s.picture("comic-two-rtl", &["computer", "phone"]);
    s.press("close");

    s.go(pages::NOTES);
    s.picture("notes", &[]);
    s.go(pages::SETTINGS);
    s.picture("settings", &[]);
    s.go("/page/wittyreader-colours");
    s.picture("colours", &["phone", "computer"]);
    s.go(pages::SERVER);
    s.picture("server", &[]);

    // A renamed book is the same book.
    let renamed = shelf.join("renamed.epub");
    std::fs::rename(&files[0], &renamed).unwrap();
    s.app.add(vec![renamed.clone()], false, &mut Ask::default());
    s.pump(30);
    s.open(&renamed);
    s.marked(1, "the bookmark came along");
    s.press("close");
    s.go(pages::LIBRARY);
    assert_eq!(s.app.shelf.books.len(), 3, "no ghost of the old name stays");
    s.picture("library-after", &["computer"]);
    drop(std::fs::remove_dir_all(work));
}

/// Looks at books somebody has: their pages with pictures, wide and narrow, and their own letters where they
/// bring some.
///
/// ```bash
/// WITTYREADER_BOOKS="<modules>;<folder of EPUBs>;<pictures>" cargo test --bin wittyreader -- --ignored books
/// ```
#[test]
#[ignore = "needs a folder of modules and of books"]
fn books() {
    let given = std::env::var("WITTYREADER_BOOKS").expect("WITTYREADER_BOOKS=<modules>;<books>;<pictures>");
    let [modules, books, out]: [&str; 3] = given.split(';').collect::<Vec<_>>().try_into().expect("three folders");
    let data = std::env::temp_dir().join(format!("wittyreader-books-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&data);
    std::fs::create_dir_all(&data).unwrap();
    std::fs::create_dir_all(out).unwrap();
    let mut files: Vec<PathBuf> = std::fs::read_dir(books).unwrap().flatten().map(|f| f.path()).collect();
    files.sort();
    let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().build().expect("a runtime");

    let app = Window::new(PathBuf::from(modules), data.clone(), Waker::new(|| {}));
    let mut s = Seen { app, text: Text::default(), out: out.into(), comfort: Default::default(), focus: None, lost: Vec::new() };
    s.until("the app starts", |a| a.library.is_some() && !a.trail.is_empty());
    s.app.add(files.clone(), false, &mut Ask::default());
    s.until("the books are in", |a| a.shelf.books.len() == files.len());
    s.go(pages::LIBRARY);
    s.picture("real-library", &["phone", "computer"]);

    for (n, file) in files.iter().enumerate() {
        let name = format!("real{n}");
        s.open(file);
        let book = s.app.reading.as_ref().expect("open").book().clone();
        for size in ["computer", "phone"] {
            let (_, w, h, _) = SIZES.into_iter().find(|(s, ..)| *s == size).expect("a size");
            let (mut drawn, mut at) = (0, 0.0);
            let mut seen: Vec<Vec<(u32, u32)>> = Vec::new();
            // The first page, then pages with pictures: past the front matter, a tenth of a chapter at a time.
            while at < book.len() as f64 && drawn < 4 {
                runtime.block_on(book.go(at)).expect("a place");
                let shown = |scene: &witty_scene::Scene| -> Vec<(u32, u32)> {
                    let images = scene.nodes.iter().filter(|n| matches!(&n.paint, Paint::Image { .. }));
                    images.map(|n| (n.rect.w as u32, n.rect.h as u32)).collect()
                };
                // A quick look first: reading the pictures of a page takes a moment.
                let quick = s.app.scene(&viewport((w, h), false), None, &mut s.text);
                if at == 0.0 || (!shown(&quick).is_empty() && !seen.contains(&shown(&quick))) {
                    let pictures = shown(&s.scene((w, h), false));
                    println!("{name} {size} at {at:.1}: pictures {pictures:?}");
                    s.picture(&format!("{name}-{drawn}"), &[size]);
                    seen.push(pictures);
                    drawn += 1;
                }
                at = if at == 0.0 && book.len() > 3 { 3.0 } else { at + 0.1 };
            }
        }
        println!("{name}: own letters {}", book.own_letters());
        s.press("display");
        assert_eq!(s.has((1280.0, 800.0), "letters/own"), book.own_letters(), "offered only where there are some");
        s.press("panel-close");
        if book.own_letters() {
            runtime.block_on(book.go(0.0)).expect("a place");
            s.picture(&format!("{name}-serif"), &["computer", "phone"]);
            s.app.change(|k| k.books.letters = witty_app::Letters::Own, &mut Ask::default());
            s.picture(&format!("{name}-own"), &["computer", "phone"]);
            s.press("display");
            s.picture(&format!("{name}-panel"), &["computer", "phone"]);
            s.press("panel-close");
            s.app.change(|k| k.books.letters = witty_app::Letters::Serif, &mut Ask::default());
        }
        s.press("close");
    }
    // The covers, once the modules have looked at the books.
    s.go(pages::LIBRARY);
    s.pump(200);
    s.picture("real-library-after", &["phone", "computer"]);
    for b in &s.app.shelf.books {
        println!("cover of {}: {:?}", b.title, b.picture.chars().take(60).collect::<String>());
    }
    drop(std::fs::remove_dir_all(data));
}

/// Names of screens, how wide and high they are, and whether they are a TV.
type Sizes = &'static [(&'static str, f32, f32, bool)];

/// The sizes the tour is drawn at.
const TOUR: [(&str, f32, f32, bool); 4] =
    [("phone", 390.0, 844.0, false), ("computer", 1440.0, 900.0, false), ("wide", 2560.0, 1080.0, false), ("tv", TV.0, TV.1, true)];

/// Draws every page of the app with a shelf of made-up books: the first start, the shelf, an open book with its
/// panels, the settings, a server at every step, and what is said when a file can't be opened. Once in the usual
/// look, once in a light one, and once with letters twice as large.
///
/// ```bash
/// packaging/pictures/books.py <made-up books>
/// WITTYREADER_TOUR="<modules>;<made-up books>;<pictures>" cargo test --bin wittyreader -- --ignored tour
/// ```
#[test]
#[ignore = "needs a folder of modules and made-up books"]
fn tour() {
    use wittyreader::server::{Far, Step};
    let given = std::env::var("WITTYREADER_TOUR").expect("WITTYREADER_TOUR=<modules>;<books>;<pictures>");
    let [modules, books, out]: [&str; 3] = given.split(';').collect::<Vec<_>>().try_into().expect("three folders");
    let work = std::env::temp_dir().join(format!("wittyreader-tour-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&work);
    let (data, shelf) = (work.join("data"), work.join("Books"));
    std::fs::create_dir_all(&data).unwrap();
    std::fs::create_dir_all(&shelf).unwrap();
    std::fs::create_dir_all(out).unwrap();
    let mut files: Vec<PathBuf> = std::fs::read_dir(PathBuf::from(books).join("shelf"))
        .unwrap()
        .flatten()
        .map(|f| {
            let to = shelf.join(f.file_name());
            std::fs::copy(f.path(), &to).unwrap();
            to
        })
        .collect();
    files.sort();
    let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().build().expect("a runtime");
    let app = Window::new(PathBuf::from(modules), data, Waker::new(|| {}));
    let mut s = Seen { app, text: Text::default(), out: out.into(), comfort: Default::default(), focus: None, lost: Vec::new() };
    s.draw("00-opening", &TOUR[1..2]);
    s.until("the app starts", |a| a.library.is_some() && !a.trail.is_empty());
    s.app.toast = None;

    let looks: [(&str, &str, f32, Sizes); 3] = [("dark", "", 1.0, &TOUR), ("light", "light", 1.0, &TOUR), ("large", "", 2.0, &TOUR[..2])];
    let wear = |s: &mut Seen, theme: &str, scale: f32| {
        s.comfort.text_scale = scale;
        s.app.change(|k| (k.theme, k.matches) = (theme.into(), theme.is_empty()), &mut Ask::default());
    };
    for (look, theme, scale, sizes) in looks {
        wear(&mut s, theme, scale);
        s.app.trail.clear();
        s.go(pages::LIBRARY);
        s.draw(&format!("{look}-01-start"), sizes);
        s.go(pages::NOTES);
        s.draw(&format!("{look}-03-no-notes"), &sizes[..2]);
    }

    s.app.add(vec![shelf.clone()], false, &mut Ask::default());
    s.until("the books are in", |a| a.shelf.books.len() == files.len());
    s.go(pages::LIBRARY);
    s.pump(100);
    // Some are begun, and one is read.
    for (n, at) in [(9, 4.0), (11, 5.0), (3, 5.99), (1, 3.4), (0, 1.35)] {
        s.open(&files[n]);
        let book = s.app.reading.as_ref().expect("open").book().clone();
        runtime.block_on(book.go(at)).expect("a place");
        if n == 0 {
            runtime.block_on(book.toggle_bookmark()).expect("a bookmark");
        }
        s.pump(5);
        s.press("close");
        s.pump(5);
    }
    s.until("the books are begun", |a| a.shelf.books.iter().filter(|b| b.reached > 0.0).count() >= 4);
    s.pump(20);
    let lamp = s.app.shelf.books.iter().find(|b| b.file == files[0]).expect("the first book").key.clone();

    for (look, theme, scale, sizes) in looks {
        wear(&mut s, theme, scale);
        s.app.toast = None;
        let named = |n: &str| format!("{look}-{n}");
        s.go(pages::LIBRARY);
        s.draw(&named("10-library"), sizes);
        s.go(&pages::address(pages::LIBRARY, &[("search", "zebra")]));
        s.draw(&named("11-nothing-found"), &sizes[..2]);
        s.go("/page/wittyreader-shelf");
        s.draw(&named("12-series"), sizes);
        s.go(&pages::book(&lamp));
        s.draw(&named("13-book"), sizes);
        s.go(pages::NOTES);
        s.pump(10);
        s.draw(&named("14-notes"), sizes);
        s.go("/page/wittyreader-folders");
        s.draw(&named("15-folders"), &sizes[..2]);
        for (n, page) in [
            ("20-settings", "settings"),
            ("21-look", "look"),
            ("22-voice", "voice"),
            ("23-colors", "colours"),
            ("24-about", "about"),
            ("25-space", "storage"),
        ] {
            s.go(&format!("/page/wittyreader-{page}"));
            let few = if matches!(n, "20-settings" | "21-look" | "25-space") { sizes } else { &sizes[..2] };
            s.draw(&named(n), few);
        }
        // A theme is made, which the app wears at once, and deleted again.
        s.app.command("makeTheme", "", &Default::default(), &mut Ask::default());
        s.pump(8);
        assert!(s.app.shelf.kept.theme.starts_with("custom-"), "the new theme is worn");
        s.draw(&named("26-theme"), sizes);
        let paper = [("name", "theme-page"), ("value", "#f3ead7")].map(|(k, v)| (k.to_owned(), v.into()));
        s.app.command("set", "", &paper.into_iter().collect(), &mut Ask::default());
        s.pump(8);
        s.app.toast = None;
        s.draw(&named("27-theme-paper"), &sizes[..2]);
        s.app.command("removeTheme", "", &Default::default(), &mut Ask::default());
        assert!(!s.app.shelf.themes.iter().any(|t| t.own), "the theme is deleted");
        wear(&mut s, theme, scale);
        s.app.toast = None;
        // A server that isn't there: the steps are shown as they would be, and nothing is asked of anyone.
        let known = witty_app::server::Known {
            address: "http://192.168.1.20:8080".into(),
            name: "Attic".into(),
            person: "Wren".into(),
            fingerprint: "4F2A 91C0 77BE".into(),
            ..Default::default()
        };
        let pairing = wittyreader::server::Code { code: "K7QM-2XPD".into(), pin: None };
        let list = ["The Salt Road", "Eleven Windows", "A Clock for Edda"].iter().enumerate();
        let theirs = list.map(|(n, t)| Remote { id: n.to_string(), kind: "book".into(), title: (*t).into(), ..Remote::default() });
        let theirs: Vec<Remote> = theirs.collect();
        for (n, step) in [
            ("30-server", Step::Out),
            ("31-server-found", Step::Found(known.clone())),
            ("32-server-code", Step::Code(known.clone(), pairing)),
            ("33-server-in", Step::In(known.clone())),
            ("34-server-lost", Step::Lost(known.clone())),
        ] {
            s.go(pages::SERVER);
            let books = if matches!(step, Step::In(_)) { theirs.clone() } else { Vec::new() };
            s.app.shelf.far = Far::default();
            (s.app.shelf.far.step, s.app.shelf.far.books) = (step, books);
            s.app.trail.iter_mut().for_each(Entry::stale);
            s.draw(&named(n), if n == "30-server" { sizes } else { &sizes[..2] });
        }
        let other = |id: &str, name: &str| witty_app::server::Known { id: id.into(), name: name.into(), ..known.clone() };
        s.app.shelf.kept.server = Some(other("a", "Attic"));
        s.app.shelf.kept.others = vec![other("b", "Boathouse"), other("c", "Cellar")];
        (s.app.shelf.far.step, s.app.shelf.far.books) = (Step::In(other("a", "Attic")), theirs.clone());
        s.app.trail.iter_mut().for_each(Entry::stale);
        s.draw(&named("36-servers"), sizes);
        (s.app.shelf.kept.server, s.app.shelf.kept.others) = (None, Vec::new());
        s.app.shelf.far.step = Step::Out;
        s.app.shelf.far.problem = "Nothing answers at that address. Is the server on, and is this device on the same network?".into();
        s.app.trail.iter_mut().for_each(Entry::stale);
        s.draw(&named("35-server-away"), &sizes[..2]);
        s.app.shelf.far = Far::default();

        s.app.trail.clear();
        s.go(pages::LIBRARY);
        s.open(&files[0]);
        s.draw(&named("40-reading"), sizes);
        if sizes.len() > 3 {
            s.remote(&named("40-reading-on"));
        }
        for (n, part) in [("41-contents", "contents"), ("42-search", "find-open"), ("43-book-notes", "notes"), ("44-display", "display")] {
            s.press(part);
            if part == "find-open" {
                s.app.act(Action::Control { node: parts::READ.into(), part: "nothing".into() }, &mut Ask::default());
                let field = parts::id("find");
                s.app.event(Event::Type(field, "kettle".into()), &mut Ask::default());
                s.press("find-now");
                s.pump(30);
            }
            s.draw(&named(n), sizes);
            s.press("panel-close");
        }
        // The keys and buttons are named for what is in hand.
        let hands = [("40-with-keys", witty_shell::Hand::Keyboard), ("40-with-pad", witty_shell::Hand::Pad(witty_shell::Pad::Letters))];
        for (n, hand) in hands {
            s.app.in_hand(hand);
            s.draw(&named(n), &sizes[..2]);
        }
        s.app.in_hand(witty_shell::Hand::Pointer);
        s.app.pressed_with(witty_shell::Pointer::Touch);
        s.draw(&named("40-with-touch"), &sizes[..2]);
        s.press("draw");
        s.draw(&named("45-draw"), &sizes[..2]);
        s.press("hand/none");
        s.app.pressed_with(witty_shell::Pointer::Mouse);
        s.press("close");
        s.open(&files[9]);
        s.draw(&named("46-pdf"), sizes);
        let words = s.app.reading.as_ref().expect("open").book().clone();
        assert!(runtime.block_on(words.words(0)).is_ok_and(|w| !w.is_empty()), "a PDF gives its words");
        // Some of them are marked, and the mark is taken back.
        s.scene((1280.0, 800.0), false);
        s.pump(10);
        s.scene((1280.0, 800.0), false);
        let (_, places) = s.seen();
        s.stroke(places[12], places[17]);
        s.press("colour/yellow");
        s.marked(1, "words of a PDF are marked");
        s.draw(&named("46-pdf-marked"), &sizes[..2]);
        s.press("undo");
        s.marked(0, "and the mark is taken back");
        s.press("close");
        s.open(&files[11]);
        s.draw(&named("47-comic"), sizes);
        // Lines are drawn on it, taken back and brought back, and kept with the comic and with a copy of it.
        s.press("draw");
        s.press("cover/2");
        s.stroke((560.0, 300.0), (720.0, 420.0));
        s.marked(1, "a line on a comic");
        s.stroke((560.0, 420.0), (720.0, 300.0));
        s.marked(2, "a second one");
        s.press("undo");
        s.marked(1, "it is taken back");
        s.press("redo");
        s.marked(2, "it is there again");
        s.draw(&named("48-drawn"), &sizes[..2]);
        s.press("hand/none");
        s.press("notes");
        s.draw(&named("49-drawn-notes"), &sizes[..2]);
        s.press("panel-close");
        s.press("close");
        s.pump(5);
        let copy = work.join(format!("{look} copy.cbz"));
        std::fs::copy(&files[11], &copy).unwrap();
        s.open(&copy);
        s.marked(2, "the copy has them too");
        let ids: Vec<i64> = s.app.reading.as_ref().expect("open").book().marks().iter().map(|m| m.id).collect();
        s.press("notes");
        s.press(&format!("delete/{}", ids[0]));
        s.marked(0, "a drawing is deleted whole");
        s.press("panel-close");
        s.press("close");
        s.pump(5);
        s.open(&files[11]);
        s.marked(0, "and is gone from the first one");
        s.press("close");

        for (n, file) in [("50-damaged", "damaged.epub"), ("51-locked", "locked.pdf")] {
            s.app.toast = None;
            s.app.add(vec![PathBuf::from(books).join(file)], true, &mut Ask::default());
            s.until("it is refused", |a| a.opening.is_none());
            s.draw(&named(n), sizes);
            s.app.back(&mut Ask::default());
        }
    }
    drop(std::fs::remove_dir_all(work));
    s.lost.dedup();
    assert!(s.lost.is_empty(), "not everything can be reached or has a name:\n{}", s.lost.join("\n"));
}
