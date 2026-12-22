// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 WittyWilla and contributors

//! The modules the app is built with, each running inside it with no server, and the books they open.

use std::path::{Path, PathBuf};
use witty_api::Problem;
use witty_app::{App, Book, Look, Place, Setup};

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
        Ok(Opened { module, item, place, book })
    }

    /// Stops the modules, once what they keep is written.
    pub async fn stop(&self) {
        for m in &self.modules {
            m.stop().await;
        }
    }
}
