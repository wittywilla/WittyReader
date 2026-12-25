// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 WittyWilla and contributors

//! The modules the app is built with, each running inside it with no server, and the books they open.

use std::path::{Path, PathBuf};
use witty_api::Problem;
use witty_app::{App, Book, Look, Place, Setup};
use witty_host::{Asset, FILE_LASTS};

/// The app's modules, running.
pub struct Reader {
    modules: Vec<App>,
    data: PathBuf,
}

/// A book that is open.
#[derive(Clone)]
pub struct Opened {
    /// Which module reads it, by its place in [`Reader::modules`].
    pub module: usize,
    /// Its item there.
    pub item: String,
    /// Its place in that module's app.
    pub place: Place,
    /// Its pages.
    pub book: Book,
    /// The size of each page that is a picture, where the module says it.
    pub sizes: Vec<(f32, f32)>,
    /// The paths of its chapters, for a book of words.
    pub spine: Vec<String>,
}

fn sizes_and_spine(info: &serde_json::Value) -> (Vec<(f32, f32)>, Vec<String>) {
    let list = |k: &str| info[k].as_array().into_iter().flatten();
    let side = |v: &serde_json::Value| v.as_f64().map(|n| n as f32).filter(|n| n.is_finite() && *n > 0.0);
    let spine: Vec<String> = list("spine").filter_map(|v| v.as_str().map(str::to_owned)).collect();
    let sizes: Vec<(f32, f32)> = list("sizes").filter_map(|s| side(&s[0]).zip(side(&s[1]))).collect();
    // One that can't be read would put the others on the wrong pages.
    let whole = info["pages"].as_u64().is_some_and(|n| n == sizes.len() as u64);
    (if whole { sizes } else { Vec::new() }, spine)
}

fn ending(file: &Path) -> String {
    file.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default()
}

impl Reader {
    /// Starts every module that has a folder in `modules`, and keeps what they keep in `data`. A module that
    /// can't start is said in the second answer, and the others go on without it. Call it in a tokio runtime.
    pub fn start(modules: &Path, data: &Path) -> Result<(Self, Vec<String>), String> {
        let list = std::fs::read_dir(modules).map_err(|e| format!("The app's modules can't be read from {}: {e}", modules.display()))?;
        let mut folders: Vec<PathBuf> = list.flatten().map(|f| f.path()).filter(|p| p.join("witty.json").is_file()).collect();
        folders.sort();
        let (mut running, mut wrong) = (Vec::new(), Vec::new());
        for folder in folders {
            let name = folder.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            match Setup::open(&folder, Some(data.join("modules").join(&name))).and_then(App::start) {
                Ok(app) => running.push(app),
                Err(e) => wrong.push(format!("{name}: {e}")),
            }
        }
        if running.is_empty() {
            return Err(format!("None of the app's modules could start. {}", wrong.join(" ")));
        }
        Ok((Self { modules: running, data: data.to_owned() }, wrong))
    }

    /// The modules that run.
    pub fn modules(&self) -> &[App] {
        &self.modules
    }

    /// Where the app keeps its things.
    pub fn data(&self) -> &Path {
        &self.data
    }

    /// The endings of the files the modules read, in lower case.
    pub fn endings(&self) -> Vec<String> {
        let mut all: Vec<String> = self
            .modules
            .iter()
            .flat_map(|m| &m.manifest().extends.readers)
            .flat_map(|r| r.formats.iter().map(|f| f.to_lowercase()))
            .collect();
        all.sort();
        all.dedup();
        all
    }

    /// The modules in the order a file is offered to them: those whose reader names its ending first, for some
    /// open files by other names too.
    pub fn order(&self, file: &Path) -> Vec<usize> {
        let ending = ending(file);
        let reads = |m: &App| m.manifest().extends.readers.iter().any(|r| r.formats.iter().any(|f| f.eq_ignore_ascii_case(&ending)));
        let mut order: Vec<usize> = (0..self.modules.len()).collect();
        order.sort_by_key(|i| !reads(&self.modules[*i]));
        order
    }

    /// Opens a file straight from the disk, where the person stopped in it.
    pub async fn open(&self, file: &Path, look: &Look) -> Result<Opened, Problem> {
        let mut last = None;
        for i in self.order(file) {
            match self.modules[i].open(file).await {
                Ok(route) => return self.show(i, &route, look).await,
                // Not one of this module's: the next may read it.
                Err(p) if p.status == 415 => last = Some(p),
                Err(p) => return Err(p),
            }
        }
        Err(last.unwrap_or_else(|| Problem::new(415, "WM4004", "Not a book", "Nothing here reads this file.")))
    }

    /// Opens a book of a module by its place in that module's app.
    pub async fn show(&self, module: usize, route: &str, look: &Look) -> Result<Opened, Problem> {
        let place = self.modules[module].visit(route, look).await?;
        let item = place.view().and_then(|v| v.reads).unwrap_or_default();
        let book = place.book().await?.ok_or_else(|| {
            let why = format!("{} doesn't take this kind of file apart for an app.", self.modules[module].name());
            Problem::new(501, "WM3001", "This can't be read here", why)
        })?;
        let view = place.view().map(|v| v.name).unwrap_or_default();
        let app = &self.modules[module];
        let info = app.host().reader_ask("", app.person(), &view, Some(&item), "reader.info", serde_json::json!({})).await;
        let (sizes, spine) = sizes_and_spine(&info.unwrap_or_default());
        Ok(Opened { module, item, place, book, sizes, spine })
    }

    /// Where the picture of a page is, for [`App::read`](witty_app::App::read). It is good for this item and
    /// this page only, for a while.
    pub fn page_address(&self, module: usize, item: &str, page: usize) -> String {
        let app = &self.modules[module];
        app.host().reader_url_lasting("", app.person(), item, &Asset::Page(page), FILE_LASTS)
    }

    /// The text of a chapter, as the module gives it: its HTML, with nothing in it that runs.
    pub async fn chapter(&self, module: usize, item: &str, path: &str) -> Result<String, Problem> {
        let app = &self.modules[module];
        let at = app.host().reader_url_lasting("", app.person(), item, &Asset::Chapter(path.to_owned()), FILE_LASTS);
        let ticket = at.split_once("ticket=").map_or("", |(_, t)| t.split('&').next().unwrap_or_default());
        let ticket = percent_encoding::percent_decode_str(ticket).decode_utf8_lossy();
        let (_, bytes) = app.host().reader_chapter(item, path, &ticket).await?;
        Ok(String::from_utf8_lossy(&bytes).into_owned())
    }

    /// Stops the modules, once what they keep is written.
    pub async fn stop(&self) {
        for m in &self.modules {
            m.stop().await;
        }
    }
}

/// Why a file can't be opened, for the person: what is wrong with it, and what that means.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refusal {
    /// In a few words.
    pub title: String,
    /// In a sentence or two.
    pub why: String,
}

impl Refusal {
    /// What a module or the library said about a file, in plain words.
    pub fn of(p: &Problem, file: &Path) -> Self {
        // The host says a module's own answer only by its number, at the end of the detail.
        let answered = p.detail.rsplit_once("the module answered ").and_then(|(_, n)| n.trim().parse::<u16>().ok());
        let kind = match ending(file).as_str() {
            "pdf" => "PDF",
            "cbz" | "cbr" | "cb7" | "cbt" => "comic",
            _ => "book",
        };
        let (title, why) = if !file.exists() {
            (
                "This file isn't there anymore".to_owned(),
                "It was moved, renamed or deleted, or the drive it is on isn't connected.".to_owned(),
            )
        } else {
            match (answered.unwrap_or(p.status), p.code.as_str()) {
                (423, _) => (
                    format!("This {kind} is locked with a password"),
                    "WittyReader can't unlock it. If you know the password, save a copy without one in the app that locked it, and open that copy.".into(),
                ),
                (_, "locked") => (
                    format!("This {kind} is protected"),
                    "Its publisher's copy protection lets only their own app open it. A copy without protection opens here.".into(),
                ),
                (422, _) => (
                    format!("This {kind} can't be read"),
                    "The file is damaged, locked, or not what its name says. If you downloaded it, downloading it again often helps.".into(),
                ),
                (413, _) => (format!("This {kind} is too large"), "It is larger than WittyReader can open.".into()),
                (415, _) => ("This isn't a book WittyReader can open".into(), "It opens EPUB books, PDFs, comics and a few more kinds of files.".into()),
                (403, "WM4003") => (p.title.clone(), p.detail.clone()),
                (401 | 403, _) => ("This file can't be read".into(), "This device doesn't let WittyReader read it. Check who may open the file.".into()),
                _ => (format!("This {kind} can't be opened"), "Something went wrong while opening it. Try again, or open another book.".into()),
            }
        };
        Self { title, why }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_refusal_is_said_in_plain_words() {
        let dir = std::env::temp_dir();
        let file = dir.join(format!("wittyreader-refusal-{}.pdf", std::process::id()));
        std::fs::write(&file, b"x").unwrap();
        let of = |status, detail: &str| Refusal::of(&Problem::new(status, "WM3004", "Something went wrong", detail), &file);
        assert_eq!(of(502, "readerInfo: the module answered 423").title, "This PDF is locked with a password");
        assert_eq!(of(502, "readerInfo: the module answered 422").title, "This PDF can't be read");
        assert_eq!(of(415, "Nothing here reads this file.").title, "This isn't a book WittyReader can open");
        for n in [400, 422, 423, 500] {
            let said = of(502, &format!("readerInfo: the module answered {n}"));
            assert!(!said.why.contains("module") && !said.why.contains("reader"), "{said:?}");
        }
        std::fs::remove_file(&file).unwrap();
        assert_eq!(of(415, "").title, "This file isn't there anymore");
    }
}
