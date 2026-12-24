// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 WittyWilla and contributors

//! Drives the whole app with no window and draws its screens to pictures, for someone to look at. It takes a
//! folder of modules and made-up books, so it runs only when asked:
//!
//! ```bash
//! WITTYREADER_LOOK="<modules>:<made-up books>:<pictures>" cargo test --bin wittyreader -- --ignored screens
//! ```
//!
//! It opens no window, makes no sound and reaches no server. It also renames a book and looks whether what was
//! written in it is still there.

use super::*;
use std::thread::sleep;
use witty_scene::Paint;
use witty_shell::Waker;

const SIZES: [(&str, f32, f32, bool); 4] =
    [("phone", 390.0, 844.0, false), ("tablet", 834.0, 1194.0, false), ("computer", 1280.0, 800.0, false), ("tv", 1920.0, 1080.0, true)];

struct Seen {
    app: Window,
    text: Text,
    out: PathBuf,
}

fn viewport(size: (f32, f32), tv: bool) -> Viewport {
    Viewport { size, scale: 1.0, insets: Default::default(), tv, comfort: Default::default() }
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
        let v = viewport(size, tv);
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
        for (size, w, h, tv) in SIZES.into_iter().filter(|(n, ..)| sizes.is_empty() || sizes.contains(n)) {
            let scene = self.scene((w, h), tv);
            let marks = witty_paint::Marks { focused: scene.default_focus, ..Default::default() };
            let (pictures, _) = self.app.sources();
            let drawn = witty_paint::render(&scene, 1.0, marks, &mut self.text, pictures, None, &Default::default());
            let bytes: Vec<u8> = drawn.data().iter().flat_map(|p| [p.r, p.g, p.b, p.a]).collect();
            let picture = image::RgbaImage::from_raw(drawn.width().into(), drawn.height().into(), bytes).expect("its own size");
            picture.save(self.out.join(format!("{name}-{size}.png"))).expect("the picture is kept");
        }
    }

    fn go(&mut self, to: &str) {
        self.app.go(to, &mut Ask::default());
        self.pump(8);
    }

    fn open(&mut self, file: &std::path::Path) {
        self.app.open(file.to_owned());
        self.until("the book opens", |a| a.reading.is_some() && a.opening.is_none());
        self.scene((1280.0, 800.0), false);
    }

    fn press(&mut self, part: &str) {
        self.app.act(Action::Control { node: parts::READ.into(), part: part.into() }, &mut Ask::default());
        self.pump(6);
        self.scene((1280.0, 800.0), false);
    }

    /// Waits for a book to have so many marks: they are kept beside what else the machine does.
    fn marked(&mut self, count: usize, what: &str) {
        self.until(what, |a| a.reading.as_ref().is_some_and(|b| b.book().marks().len() == count));
    }
}

#[test]
#[ignore = "needs a folder of modules and made-up books"]
fn screens() {
    let given = std::env::var("WITTYREADER_LOOK").expect("WITTYREADER_LOOK=<modules>:<books>:<pictures>");
    let [modules, books, out]: [&str; 3] = given.split(':').collect::<Vec<_>>().try_into().expect("three folders");
    let work = std::env::temp_dir().join(format!("wittyreader-look-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&work);
    let (data, shelf) = (work.join("data"), work.join("books"));
    std::fs::create_dir_all(&data).unwrap();
    std::fs::create_dir_all(&shelf).unwrap();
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
    let mut s = Seen { app, text: Text::default(), out: out.into() };
    s.until("the app starts", |a| a.library.is_some() && !a.trail.is_empty());
    s.picture("welcome", &[]);
    s.app.change(|k| k.welcomed = true, &mut Ask::default());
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
    assert_eq!(s.app.shelf.books.len(), 3, "the books are in");
    s.go(pages::LIBRARY);
    s.picture("library", &[]);

    // A book of words: its layouts, its colours, a note, a footnote.
    s.open(&files[0]);
    s.picture("epub", &[]);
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
    s.picture("pdf-scroll", &["phone", "computer"]);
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
