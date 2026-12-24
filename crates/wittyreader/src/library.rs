// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 WittyWilla and contributors

//! The person's library: the books every module found in their folders, and the files they opened by
//! themselves, as one list. Nothing is copied or moved, and nothing leaves the device.

use crate::{
    dictionary::Dictionaries,
    kept::Kept,
    notes::{self, Backup, Note, Of},
    reader::{Opened, Reader},
    server::{Far, Link},
    themes::{self, Named},
};
use jiff::Timestamp;
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard},
};
use witty_api::Problem;
use witty_app::{Entry, Look};
use witty_credits::{CreditsFile, Entry as Credit};

/// A book as the library shows it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Shown {
    /// Its name in the app's own addresses, made from where its file is.
    pub key: String,
    /// `book`, `pdf` or `comic`.
    pub format: &'static str,
    /// The module that reads it, and its item there. None: nothing here can read it now.
    pub from: Option<(usize, String)>,
    /// Its title.
    pub title: String,
    /// Who wrote it.
    pub author: String,
    /// The series it is in.
    pub series: String,
    /// Its place in the series.
    pub number: Option<f64>,
    /// When it came out.
    pub year: i64,
    /// Its file.
    pub file: PathBuf,
    /// Its cover, as [`picture`] takes apart. Empty: it has none.
    pub picture: String,
    /// When it was added.
    pub added: Option<Timestamp>,
    /// When it was last read.
    pub opened: Option<Timestamp>,
    /// How far the person is, from 0 to 1.
    pub reached: f64,
    /// They read it to its end.
    pub done: bool,
    /// It is in none of the folders.
    pub alone: bool,
    /// Its file isn't there now.
    pub missing: bool,
}

/// A folder the app looks through.
#[derive(Debug, Clone, PartialEq)]
pub struct Watched {
    /// What it is called.
    pub name: String,
    /// Where it is.
    pub path: PathBuf,
    /// It isn't there now.
    pub missing: bool,
}

/// Everything the app's pages show, as it was at one moment.
#[derive(Debug, Clone, Default)]
pub struct Shelf {
    /// The books.
    pub books: Vec<Shown>,
    /// The folders.
    pub folders: Vec<Watched>,
    /// Every note of every book, once the notes were asked for.
    pub notes: Arc<Vec<Note>>,
    /// What the app itself keeps.
    pub kept: Kept,
    /// The themes there are.
    pub themes: Vec<Named>,
    /// The modules' names.
    pub modules: Vec<String>,
    /// The endings of the files that can be read.
    pub endings: Vec<String>,
    /// What the app and its modules are made with.
    pub credits: Arc<Vec<Credit>>,
    /// The person's server.
    pub far: Far,
    /// The voices of this device, once they were asked for.
    pub voices: Vec<Voice>,
}

/// A voice of the system.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Voice {
    /// The system's name for it.
    pub id: String,
    /// What it is called.
    pub name: String,
    /// The language it speaks, as BCP 47 names it.
    pub language: String,
}

impl Shelf {
    /// A book by its key.
    pub fn book(&self, key: &str) -> Option<&Shown> {
        self.books.iter().find(|b| b.key == key)
    }
}

/// The credits the app was packed with, beside its modules, and those in each module. A build that wasn't packed
/// has none.
fn credits(modules: &Path) -> Vec<Credit> {
    let own = modules.parent().map(|p| p.join("credits"));
    let theirs = std::fs::read_dir(modules).into_iter().flatten().flatten().map(|e| e.path());
    let files = own.into_iter().chain(theirs).filter_map(|d| std::fs::read(d.join(witty_credits::JSON_FILE)).ok());
    let mut all: Vec<Credit> = files
        .flat_map(|bytes| match CreditsFile::parse(&bytes) {
            Ok(f) => f.entries,
            Err(e) => {
                log::warn!("Some credits can't be read: {e}");
                Vec::new()
            }
        })
        .collect();
    all.sort_by_cached_key(|e| (e.name.to_lowercase(), e.version.clone()));
    all.dedup_by(|a, b| a.name == b.name && a.version == b.version);
    all
}

struct Inside {
    reader: Reader,
    kept: Mutex<Kept>,
    notes: Mutex<Arc<Vec<Note>>>,
    credits: Arc<Vec<Credit>>,
    link: Link,
    dictionaries: Dictionaries,
}

/// The library. Clones are the same one.
#[derive(Clone)]
pub struct Library(Arc<Inside>);

/// What became of files that were added.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Added {
    /// The files that are in the library now.
    pub files: Vec<PathBuf>,
    /// How many folders are looked through from now on.
    pub folders: usize,
    /// What couldn't be added, and why, in plain words.
    pub refused: Vec<String>,
}

/// A name of a file for the app's addresses, the same at every start.
pub fn key(file: &Path) -> String {
    // FNV-1a: only a name, and it has to stay the same whatever Rust's own hash becomes.
    let hash = file
        .as_os_str()
        .as_encoded_bytes()
        .iter()
        .fold(0xcbf2_9ce4_8422_2325_u64, |h, b| (h ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3));
    format!("{hash:016x}")
}

/// The address of a module's picture for the whole app: `/m`, the module's place, and its own address.
pub fn address(module: usize, picture: &str) -> String {
    if picture.is_empty() || picture.starts_with("data:") { picture.to_owned() } else { format!("/m{module}{picture}") }
}

/// Which module a picture is of, and its address there.
pub fn picture(address: &str) -> Option<(usize, &str)> {
    let rest = address.strip_prefix("/m")?;
    let at = rest.find('/')?;
    Some((rest[..at].parse().ok()?, &rest[at..]))
}

/// The language a tag such as `en-GB` is of, without its place.
pub fn language(tag: &str) -> String {
    tag.split(['-', '_']).next().unwrap_or_default().to_lowercase()
}

/// What a language is called, in English like the app. One that isn't here goes by its tag.
pub fn language_name(language: &str) -> &str {
    const NAMES: [(&str, &str); 40] = [
        ("ar", "Arabic"),
        ("bg", "Bulgarian"),
        ("ca", "Catalan"),
        ("cs", "Czech"),
        ("da", "Danish"),
        ("de", "German"),
        ("el", "Greek"),
        ("en", "English"),
        ("es", "Spanish"),
        ("et", "Estonian"),
        ("eu", "Basque"),
        ("fa", "Persian"),
        ("fi", "Finnish"),
        ("fr", "French"),
        ("ga", "Irish"),
        ("gl", "Galician"),
        ("he", "Hebrew"),
        ("hi", "Hindi"),
        ("hr", "Croatian"),
        ("hu", "Hungarian"),
        ("id", "Indonesian"),
        ("is", "Icelandic"),
        ("it", "Italian"),
        ("ja", "Japanese"),
        ("ko", "Korean"),
        ("la", "Latin"),
        ("lt", "Lithuanian"),
        ("lv", "Latvian"),
        ("nb", "Norwegian"),
        ("nl", "Dutch"),
        ("pl", "Polish"),
        ("pt", "Portuguese"),
        ("ro", "Romanian"),
        ("ru", "Russian"),
        ("sk", "Slovak"),
        ("sv", "Swedish"),
        ("th", "Thai"),
        ("tr", "Turkish"),
        ("uk", "Ukrainian"),
        ("zh", "Chinese"),
    ];
    NAMES.iter().find(|(id, _)| *id == language).map_or(language, |(_, name)| name)
}

fn format(file: &Path) -> &'static str {
    match file.extension().map(|e| e.to_string_lossy().to_lowercase()).as_deref() {
        Some("pdf") => "pdf",
        Some("cbz" | "cbr" | "cb7" | "cbt") => "comic",
        _ => "book",
    }
}

fn whole(path: &Path) -> PathBuf {
    std::path::absolute(path).unwrap_or_else(|_| path.to_owned())
}

fn file_title(file: &Path) -> String {
    file.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

fn file_name(file: &Path) -> String {
    file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

fn said(p: &Problem) -> String {
    if p.detail.is_empty() { p.title.clone() } else { format!("{}. {}", p.title.trim_end_matches('.'), p.detail) }
}

fn shown(module: usize, e: Entry) -> Shown {
    Shown {
        key: key(&e.file),
        format: format(&e.file),
        title: if e.title.trim().is_empty() { file_title(&e.file) } else { e.title },
        author: e.author,
        series: e.series,
        number: e.number,
        year: e.year,
        picture: address(module, &e.picture),
        added: e.added,
        opened: e.opened,
        reached: e.reached,
        done: e.done,
        alone: e.alone,
        missing: !e.file.exists(),
        from: Some((module, e.item)),
        file: e.file,
    }
}

impl Library {
    /// Starts the modules and reads what the app kept. What went wrong and doesn't stop it is in the second
    /// answer. Call it in a tokio runtime.
    pub fn start(modules: &Path, data: &Path) -> Result<(Self, Vec<String>), String> {
        std::fs::create_dir_all(data).map_err(|e| format!("The app can't keep its things in {}: {e}", data.display()))?;
        let (kept, wrong) = Kept::read(data);
        let (reader, mut notes) = Reader::start(modules, data)?;
        notes.extend(wrong);
        // Those that come with the app, and those the person put in its folder.
        let come = modules.parent().map(|p| p.join("dictionaries"));
        let dictionaries = Dictionaries::of(&come.into_iter().chain([data.join("dictionaries")]).collect::<Vec<_>>());
        let mut credits = credits(modules);
        credits.extend(dictionaries.credits());
        credits.sort_by_cached_key(|e| (e.name.to_lowercase(), e.version.clone()));
        // A packed app lists its dictionaries in its own credits too.
        credits.dedup();
        let credits = Arc::new(credits);
        Ok((
            Self(Arc::new(Inside {
                reader,
                kept: Mutex::new(kept),
                notes: Mutex::default(),
                credits,
                link: Link::default(),
                dictionaries,
            })),
            notes,
        ))
    }

    /// The modules.
    pub fn reader(&self) -> &Reader {
        &self.0.reader
    }

    /// The dictionaries of this device.
    pub fn dictionaries(&self) -> &Dictionaries {
        &self.0.dictionaries
    }

    pub(crate) fn link(&self) -> &Link {
        &self.0.link
    }

    fn locked(&self) -> MutexGuard<'_, Kept> {
        self.0.kept.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// What the app keeps.
    pub fn kept(&self) -> Kept {
        self.locked().clone()
    }

    /// Changes what the app keeps, and writes it.
    pub fn change(&self, how: impl FnOnce(&mut Kept)) -> Result<(), String> {
        let mut kept = self.locked();
        how(&mut kept);
        kept.write(self.0.reader.data())
    }

    /// Has the modules look at the files that were opened by themselves before, so that they have their covers
    /// and notes again. None of them is opened for the person.
    pub async fn adopt(&self) {
        let mut files = self.kept().files;
        files.sort_by_key(|f| std::cmp::Reverse(f.opened.or(f.added)));
        let known: HashSet<PathBuf> = self.entries().await.into_iter().map(|b| b.file).collect();
        for f in files.into_iter().filter(|f| !known.contains(&f.path) && f.path.is_file()) {
            // One that can't be read any more says so when it is opened.
            let _ = self.know(&f.path).await;
        }
    }

    /// Has the module that reads a file look at it, and says which it was.
    async fn know(&self, file: &Path) -> Result<usize, Problem> {
        let mut last = None;
        for i in self.0.reader.order(file) {
            match self.0.reader.modules()[i].open(file).await {
                Ok(_) => return Ok(i),
                Err(p) if p.status == 415 => last = Some(p),
                Err(p) => return Err(p),
            }
        }
        Err(last.unwrap_or_else(|| Problem::new(415, "WM4004", "Not a book", "Nothing here reads this file.")))
    }

    async fn entries(&self) -> Vec<Shown> {
        let mut found: HashMap<PathBuf, Shown> = HashMap::new();
        for (i, m) in self.0.reader.modules().iter().enumerate() {
            // A module that can't answer now leaves the others' books on the page.
            for e in m.entries().await.unwrap_or_default() {
                if e.file.as_os_str().is_empty() {
                    continue;
                }
                let one = shown(i, e);
                match found.get(&one.file) {
                    Some(there) if !there.alone || one.alone => {}
                    _ => drop(found.insert(one.file.clone(), one)),
                }
            }
        }
        found.into_values().collect()
    }

    /// Everything as it is now.
    pub async fn shelf(&self) -> Shelf {
        let kept = self.kept();
        let hidden: HashSet<&Path> = kept.hidden.iter().map(PathBuf::as_path).collect();
        let own: HashMap<&Path, &crate::kept::File> = kept.files.iter().map(|f| (f.path.as_path(), f)).collect();
        let mut books = self.entries().await;
        books.retain(|b| !hidden.contains(b.file.as_path()) && (!b.alone || own.contains_key(b.file.as_path())));
        for b in &mut books {
            if let Some(f) = own.get(b.file.as_path()) {
                b.opened = b.opened.max(f.opened);
                b.added = f.added.or(b.added);
                b.reached = b.reached.max(f.reached);
            }
        }
        let there: HashSet<PathBuf> = books.iter().map(|b| b.file.clone()).collect();
        books.extend(kept.files.iter().filter(|f| !there.contains(&f.path)).map(|f| Shown {
            key: key(&f.path),
            format: format(&f.path),
            title: if f.title.is_empty() { file_title(&f.path) } else { f.title.clone() },
            author: f.author.clone(),
            file: f.path.clone(),
            added: f.added,
            opened: f.opened,
            reached: f.reached,
            alone: true,
            missing: !f.path.exists(),
            ..Shown::default()
        }));
        Shelf {
            books,
            folders: self.folders(),
            notes: self.0.notes.lock().unwrap_or_else(|p| p.into_inner()).clone(),
            themes: themes::all(self.0.reader.data()),
            modules: self.0.reader.modules().iter().map(|m| m.name().to_owned()).collect(),
            endings: self.0.reader.endings(),
            credits: self.0.credits.clone(),
            far: self.far(),
            voices: Vec::new(),
            kept,
        }
    }

    fn folders(&self) -> Vec<Watched> {
        let mut out: Vec<Watched> = Vec::new();
        for f in self.0.reader.modules().iter().flat_map(|m| m.folders()) {
            if !out.iter().any(|w| w.path == f.path) {
                out.push(Watched { missing: !f.path.is_dir(), name: f.name, path: f.path });
            }
        }
        out.sort_by(|a, b| a.path.cmp(&b.path));
        out
    }

    /// Adds files and folders where they are. A folder is looked through from now on.
    pub async fn add(&self, paths: &[PathBuf]) -> Added {
        let mut out = Added::default();
        for path in paths.iter().map(|p| whole(p)) {
            if path.is_dir() {
                match self.add_folder(&path) {
                    Ok(()) => out.folders += 1,
                    Err(e) => out.refused.push(e),
                }
                continue;
            }
            match self.know(&path).await {
                Ok(i) => {
                    let e = self.0.reader.modules()[i].entries().await.unwrap_or_default().into_iter().find(|e| e.file == path);
                    let mut kept = self.locked();
                    kept.hidden.retain(|p| *p != path);
                    let f = kept.at(&path);
                    if let Some(e) = e {
                        (f.title, f.author) = (e.title, e.author);
                    }
                    out.files.push(path);
                }
                Err(p) => out.refused.push(format!("{}: {}", file_name(&path), said(&p))),
            }
        }
        if let Err(e) = self.change(|_| {}) {
            out.refused.push(e);
        }
        out
    }

    /// Has every module look through a folder.
    pub fn add_folder(&self, path: &Path) -> Result<(), String> {
        let path = whole(path);
        if self.folders().iter().any(|f| f.path == path) {
            return Err(format!("{} is in the library already.", path.display()));
        }
        let name = path.file_name().map_or_else(|| path.display().to_string(), |n| n.to_string_lossy().into_owned());
        let (mut taken, mut last) = (false, None);
        for m in self.0.reader.modules().iter().filter(|m| !m.kinds().is_empty()) {
            match m.add_folder(&name, "", &path) {
                Ok(()) => taken = true,
                Err(e) => last = Some(e),
            }
        }
        if taken { Ok(()) } else { Err(last.unwrap_or_else(|| "Nothing here looks through folders.".into())) }
    }

    /// Takes a folder out of the library. The files in it stay, and so do the notes on them.
    pub fn remove_folder(&self, path: &Path) -> Result<(), String> {
        for m in self.0.reader.modules() {
            if m.folders().iter().any(|f| f.path == path) {
                m.remove_folder(path)?;
            }
        }
        Ok(())
    }

    /// Looks through every folder again.
    pub fn rescan(&self) {
        self.0.reader.modules().iter().for_each(|m| m.rescan());
    }

    /// Takes a book out of the library. Its file stays, and so do the notes on it: it has them again when it is
    /// added again. Only a copy of the server's is deleted.
    pub fn remove(&self, file: &Path, alone: bool) -> Result<(), String> {
        if let Some(copy) = self.copy_at(file) {
            return self.drop_copy(&copy.id);
        }
        self.change(|k| {
            k.files.retain(|f| f.path != file);
            if !alone {
                k.hidden.push(file.to_owned());
            }
        })
    }

    /// Opens a file to read it, where the person stopped.
    pub async fn open(&self, file: &Path, look: &Look) -> Result<Opened, Problem> {
        let file = whole(file);
        if !self.may_read(&file).await {
            let why = "This copy ran out, and the server has to say that you may still read it. Connect to it, and open the book again.";
            return Err(Problem::new(403, "WM4003", "The server has to be asked first", why));
        }
        let opened = self.0.reader.open(&file, look).await?;
        if let Some(copy) = self.copy_at(&file).filter(|c| c.moved) {
            opened.book.go(copy.at as f64 / 1000.0).await?;
        }
        let entry = self.0.reader.modules()[opened.module].entry(&opened.item).await.ok();
        let kept = self.change(|k| {
            k.hidden.retain(|p| *p != file);
            let f = k.at(&file);
            f.opened = Some(Timestamp::now());
            f.title = opened.book.title().to_owned();
            if let Some(e) = entry {
                f.author = e.author;
            }
            k.copies.iter_mut().filter(|c| c.file == file).for_each(|c| c.moved = false);
        });
        // The book is open all the same: it only isn't among those that were read last.
        if let Err(e) = kept {
            log::warn!("{e}");
        }
        Ok(opened)
    }

    /// Notes how far the person is in an open book. [`change`](Self::change) writes it, once they close it.
    pub fn reached(&self, file: &Path, book: &witty_app::Book) {
        let (at, of) = book.place();
        let (sheet, sheets) = book.sheet();
        // The last page counts as the end, though its last word isn't behind the person.
        let last = at as usize + 1 >= of && sheet + 1 >= sheets;
        let reached = if last { 1.0 } else { (at / of.max(1) as f64).clamp(0.0, 1.0) };
        let (mut kept, file) = (self.locked(), whole(file));
        let f = kept.at(&file);
        (f.reached, f.opened) = (reached, Some(Timestamp::now()));
        if let Some(c) = kept.copies.iter_mut().find(|c| c.file == file) {
            (c.at, c.done) = ((at * 1000.0).round().max(0.0) as u64, last);
        }
    }

    /// Reads the notes of the books that were opened, or of one, and gives them in the order of the books.
    pub async fn read_notes(&self, only: Option<&str>) -> Vec<Note> {
        let mut books = self.shelf().await.books;
        books.retain(|b| only.map_or(b.opened.is_some() || b.reached > 0.0 || b.done, |k| b.key == k));
        books.sort_by_cached_key(|b| (b.title.to_lowercase(), b.key.clone()));
        let mut out = Vec::new();
        for b in books {
            let Some((module, item)) = &b.from else { continue };
            let mut marks = match self.0.reader.modules()[*module].marks(item).await {
                Ok(marks) => marks,
                Err(p) => {
                    log::warn!("The notes of {} can't be read: {}", b.key, said(&p));
                    continue;
                }
            };
            marks.sort_by(|a, b| a.pos.total_cmp(&b.pos).then(a.id.cmp(&b.id)));
            out.extend(marks.into_iter().map(|mark| Note { key: b.key.clone(), title: b.title.clone(), author: b.author.clone(), mark }));
        }
        let mut all = self.0.notes.lock().unwrap_or_else(|p| p.into_inner());
        *all = Arc::new(match only {
            None => out.clone(),
            Some(key) => all.iter().filter(|n| n.key != key).chain(&out).cloned().collect(),
        });
        out
    }

    /// Every note as a file that another device takes in.
    pub async fn backup(&self) -> Result<Vec<u8>, String> {
        let (notes, books) = (self.read_notes(None).await, self.shelf().await.books);
        let mut out: Vec<Of> = Vec::new();
        let mut last = String::new();
        for n in notes {
            if n.key != last {
                let file = books.iter().find(|b| b.key == n.key).map(|b| file_name(&b.file)).unwrap_or_default();
                out.push(Of { title: n.title, author: n.author, file, notes: Vec::new() });
                last = n.key;
            }
            out.last_mut().expect("one was just added").notes.push(n.mark);
        }
        serde_json::to_vec_pretty(&Backup::of(out)).map_err(|e| e.to_string())
    }

    /// Takes in a file of notes: those of the books that are here, each once. It answers in plain words.
    pub async fn restore(&self, bytes: &[u8]) -> Result<String, String> {
        let from = Backup::read(bytes)?;
        let books = self.shelf().await.books;
        let lower = |s: &str| s.trim().to_lowercase();
        let (mut added, mut there, mut absent) = (0, 0, Vec::new());
        for of in from.books {
            let named = |b: &&Shown| lower(&file_name(&b.file)) == lower(&of.file) && !of.file.is_empty();
            let titled = |b: &&Shown| lower(&b.title) == lower(&of.title) && lower(&b.author) == lower(&of.author);
            let book =
                books.iter().find(|b| named(b) && titled(b)).or_else(|| books.iter().find(titled)).or_else(|| books.iter().find(named));
            let Some((module, item)) = book.and_then(|b| b.from.as_ref()) else {
                absent.push(of.title);
                continue;
            };
            let app = &self.0.reader.modules()[*module];
            let mut have = app.marks(item).await.map_err(|p| said(&p))?;
            for m in of.notes {
                if have.iter().any(|h| notes::same(h, &m)) {
                    there += 1;
                    continue;
                }
                have.push(app.add_mark(item, &m).await.map_err(|p| said(&p))?);
                added += 1;
            }
        }
        let mut out = format!("{added} {} added", if added == 1 { "note" } else { "notes" });
        if there > 0 {
            out += &format!(", {there} were here already");
        }
        if !absent.is_empty() {
            absent.truncate(5);
            out += &format!(". Add these books first, then bring the notes in again: {}", absent.join(", "));
        }
        Ok(out + ".")
    }

    /// Stops the modules, once what they keep is written.
    pub async fn stop(&self) {
        self.0.reader.stop().await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_s_address_says_its_module() {
        assert_eq!(picture(&address(2, "/api/app/picture/x")), Some((2, "/api/app/picture/x")));
        assert_eq!(address(1, ""), "");
        assert_eq!(picture("/api/app/picture/x"), None);
        assert_eq!(picture("/m/x"), None);
    }

    #[test]
    fn a_key_stays_the_same() {
        assert_eq!(key(Path::new("")), "cbf29ce484222325");
        assert_ne!(key(Path::new("/a")), key(Path::new("/b")));
    }
}
