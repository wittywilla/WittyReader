// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 WittyWilla and contributors

//! The person's library: the books every module found in their folders, and the files they opened by
//! themselves, as one list. Nothing is copied or moved, and nothing leaves the device.

use crate::{
    dictionary::Dictionaries,
    identity::{self, Prints, Record},
    kept::{Away, Kept},
    notes::{self, Backup, Joined, Note, Of},
    reader::{Opened, Reader, Refusal},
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
    /// Its print, when it was needed. Empty: it wasn't.
    pub print: String,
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
    /// What takes up space on this device.
    pub storage: Storage,
}

/// What takes up space on this device, in bytes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Storage {
    /// The person's own files, which the app only reads.
    pub books: u64,
    /// The copies from their servers.
    pub copies: u64,
    /// Their notes, places and settings.
    pub notes: u64,
    /// Covers and pages that were made ready.
    pub covers: u64,
    /// Themes, dictionaries and what the app writes down for when something goes wrong.
    pub other: u64,
}

impl Storage {
    /// What the app itself takes: all but the person's own files.
    pub fn own(&self) -> u64 {
        self.copies + self.notes + self.covers + self.other
    }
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
    prints: Mutex<Prints>,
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
    let file = whole(file);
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

/// Whether a file is a comic.
pub fn is_comic(file: &Path) -> bool {
    format(file) == "comic"
}

/// A path the one way the app writes it: a folder that is reached by a link is named as what it leads to, the
/// same as the modules name it. A file that is gone keeps its name in the folder it was in.
fn whole(path: &Path) -> PathBuf {
    let there = std::fs::canonicalize(path).ok().or_else(|| Some(std::fs::canonicalize(path.parent()?).ok()?.join(path.file_name()?)));
    match there {
        // Windows names it with a prefix that not every program reads.
        Some(p) => match p.to_str().and_then(|s| s.strip_prefix(r"\\?\")).filter(|s| s.as_bytes().get(1) == Some(&b':')) {
            Some(plain) => PathBuf::from(plain),
            None => p,
        },
        None => std::path::absolute(path).unwrap_or_else(|_| path.to_owned()),
    }
}

fn file_title(file: &Path) -> String {
    file.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

fn file_name(file: &Path) -> String {
    file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

/// The headings of a book's chapters by their number, the first of each.
fn headings(opened: &Opened) -> std::collections::BTreeMap<usize, String> {
    let mut out = std::collections::BTreeMap::new();
    for c in opened.book.contents() {
        let path = c.to.split('#').next().unwrap_or_default();
        let at = opened.spine.iter().position(|p| p == path).or_else(|| path.parse().ok());
        if let Some(at) = at {
            out.entry(at).or_insert_with(|| c.title.clone());
        }
    }
    out
}

/// Gives an open book what another copy of it has.
async fn tell(book: &witty_app::Book, how: &identity::Settled) -> Result<(), Problem> {
    for mark in &how.add {
        book.add_mark(mark).await?;
    }
    for (id, mark) in &how.change {
        book.change_mark(*id, &mark.color, &mark.note).await?;
    }
    for id in &how.remove {
        book.remove_mark(*id).await?;
    }
    Ok(())
}

/// How many bytes the files of a folder take, without following links out of it.
fn taken(folder: &Path, deep: usize) -> u64 {
    let list = std::fs::read_dir(folder).into_iter().flatten().flatten();
    list.map(|entry| match entry.metadata() {
        Ok(m) if m.is_dir() && deep > 0 => taken(&entry.path(), deep - 1),
        Ok(m) if m.is_file() => m.len(),
        _ => 0,
    })
    .sum()
}

/// How many bytes the modules' own copies of covers and pages take: what is in their folders named `cache`.
fn made_ready(data: &Path) -> u64 {
    let modules = std::fs::read_dir(data.join("modules")).into_iter().flatten().flatten();
    modules.map(|m| taken(&m.path().join("module").join("cache"), 6)).sum()
}

fn said(p: &Problem) -> String {
    if p.detail.is_empty() { p.title.clone() } else { format!("{}. {}", p.title.trim_end_matches('.'), p.detail) }
}

fn shown(module: usize, mut e: Entry) -> Shown {
    e.file = whole(&e.file);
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
        print: String::new(),
        from: Some((module, e.item)),
        file: e.file,
    }
}

impl Library {
    /// Starts the modules and reads what the app kept. What went wrong and doesn't stop it is in the second
    /// answer. Call it in a tokio runtime.
    pub fn start(modules: &Path, data: &Path) -> Result<(Self, Vec<String>), String> {
        std::fs::create_dir_all(data).map_err(|e| format!("The app can't keep its things in {}: {e}", data.display()))?;
        let data = &whole(data);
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
        let prints = Mutex::new(Prints::read(data));
        Ok((
            Self(Arc::new(Inside {
                prints,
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

    /// The print of a file, and its size. None: it isn't there.
    pub fn print(&self, file: &Path) -> Option<(String, u64)> {
        let mut prints = self.0.prints.lock().unwrap_or_else(|p| p.into_inner());
        let out = prints.of(file);
        prints.write(self.0.reader.data());
        out
    }

    fn module_id(&self, module: usize) -> &str {
        &self.0.reader.modules()[module].manifest().id
    }

    /// Keeps a second time what is written in a book, by what is in its file, and gives everything that is written in
    /// the book. That is more than this item has when another copy of the file was read since.
    fn remember(&self, file: &Path, module: usize, item: &str, marks: Vec<witty_app::Mark>) -> (Vec<witty_app::Mark>, Record) {
        let Some((print, size)) = self.print(file) else { return (marks, Record::default()) };
        let data = self.0.reader.data();
        let module = self.module_id(module);
        let mut record = match identity::record(data, &print) {
            // Another copy was read last: this one is told when it is opened.
            Some(r) if r.item != item || r.module != module => return (r.with(&marks), r),
            Some(r) => r,
            // A book nothing was ever written in needs no record.
            None if marks.is_empty() => return (marks, Record::default()),
            None => Record { module: module.to_owned(), item: item.to_owned(), path: file.to_owned(), size, ..Record::default() },
        };
        if record.marks != marks {
            record.saw(marks.clone());
            if let Err(e) = identity::keep(data, &print, &record) {
                log::warn!("{e}");
            }
        }
        (marks, record)
    }

    /// Notes that are brought in are wanted again, whatever was deleted before.
    fn recall(&self, file: &Path, wanted: &[witty_app::Mark]) {
        let Some((print, _)) = self.print(file) else { return };
        let data = self.0.reader.data();
        let Some(mut record) = identity::record(data, &print) else { return };
        let before = record.gone.len();
        record.gone.retain(|m| !wanted.iter().any(|w| notes::same(w, m)));
        if record.gone.len() != before
            && let Err(e) = identity::keep(data, &print, &record)
        {
            log::warn!("{e}");
        }
    }

    /// Keeps where the person stopped in a book, by what is in its file.
    pub fn remember_place(&self, file: &Path, place: f64) {
        let Some((print, _)) = self.print(file) else { return };
        let data = self.0.reader.data();
        let Some(mut record) = identity::record(data, &print) else { return };
        if (record.place - place).abs() > f64::EPSILON {
            record.place = place;
            if let Err(e) = identity::keep(data, &print, &record) {
                log::warn!("{e}");
            }
        }
    }

    /// Gives a book that is another item than last time, as after its file was renamed or moved, what was
    /// written in it and where the person stopped.
    async fn follow(&self, file: &Path, opened: &Opened) {
        let Some((print, size)) = self.print(file) else { return };
        let data = self.0.reader.data();
        let mut record = identity::record(data, &print).unwrap_or_default();
        let module = self.module_id(opened.module).to_owned();
        let headings = headings(opened);
        if record.item == opened.item && record.module == module {
            if record.headings != headings {
                record.headings = headings;
                if let Err(e) = identity::keep(data, &print, &record) {
                    log::warn!("{e}");
                }
            }
            return;
        }
        record.headings = headings;
        if !record.item.is_empty() {
            if !opened.book.keeps_marks() && !record.marks.is_empty() {
                return;
            }
            if let Err(p) = tell(&opened.book, &identity::settle(&record, &opened.book.marks())).await {
                // The record stays as it is, so it is tried again the next time.
                log::warn!("The notes of a moved book can't be brought along: {}", said(&p));
                return;
            }
            // The person goes on where they stopped last, in whichever copy that was.
            if record.place > 0.0
                && (record.place - opened.book.place().0).abs() > 1e-6
                && let Err(p) = opened.book.go(record.place).await
            {
                log::warn!("The place in a moved book can't be found: {}", said(&p));
            }
        }
        (record.module, record.item, record.path, record.size) = (module, opened.item.clone(), file.to_owned(), size);
        record.saw(opened.book.marks());
        record.place = opened.book.place().0;
        if let Err(e) = identity::keep(data, &print, &record) {
            log::warn!("{e}");
        }
    }

    /// Brings along what the app knew of files that were renamed or moved: the one that is gone and the one that
    /// came have the same print.
    fn moved(&self, books: &[Shown]) {
        let kept = self.kept();
        let gone: Vec<&crate::kept::File> = kept.files.iter().filter(|f| !f.print.is_empty() && !f.path.exists()).collect();
        let mut moves: Vec<(PathBuf, PathBuf)> = Vec::new();
        for f in gone {
            let there = books.iter().filter(|b| !b.missing && std::fs::metadata(&b.file).is_ok_and(|m| m.len() == f.size));
            if let Some(b) = there.into_iter().find(|b| self.print(&b.file).is_some_and(|(p, _)| p == f.print)) {
                moves.push((f.path.clone(), b.file.clone()));
            }
        }
        if moves.is_empty() {
            return;
        }
        let changed = self.change(|k| {
            for (from, to) in &moves {
                let Some(old) = k.files.iter().find(|f| f.path == *from).cloned() else { continue };
                k.files.retain(|f| f.path != *from);
                let new = k.at(to);
                new.added = old.added.or(new.added);
                new.opened = new.opened.max(old.opened);
                new.reached = new.reached.max(old.reached);
                (new.print, new.size) = (old.print.clone(), old.size);
                if new.title.is_empty() {
                    (new.title, new.author) = (old.title, old.author);
                }
            }
        });
        if let Err(e) = changed {
            log::warn!("{e}");
        }
    }

    /// The same file twice is one book: the one that was read last, else the one in a folder.
    fn once(&self, books: &mut Vec<Shown>) {
        let mut sizes: HashMap<u64, Vec<usize>> = HashMap::new();
        for (i, b) in books.iter().enumerate() {
            if let Ok(m) = std::fs::metadata(&b.file) {
                sizes.entry(m.len()).or_default().push(i);
            }
        }
        let mut seen: HashMap<String, usize> = HashMap::new();
        let mut drop = HashSet::new();
        for same in sizes.values().filter(|s| s.len() > 1) {
            for &i in same {
                let Some((print, _)) = self.print(&books[i].file) else { continue };
                books[i].print = print.clone();
                let Some(&first) = seen.get(&print) else {
                    seen.insert(print, i);
                    continue;
                };
                let rank = |b: &Shown| (b.opened, !b.alone, std::cmp::Reverse(b.file.clone()));
                let (keep, lose) = if rank(&books[i]) > rank(&books[first]) { (i, first) } else { (first, i) };
                let (reached, done) = (books[lose].reached, books[lose].done);
                books[keep].reached = books[keep].reached.max(reached);
                books[keep].done |= done;
                seen.insert(print, keep);
                drop.insert(lose);
            }
        }
        let mut i = 0;
        books.retain(|_| {
            i += 1;
            !drop.contains(&(i - 1))
        });
    }

    /// Everything as it is now.
    pub async fn shelf(&self) -> Shelf {
        let found = self.entries().await;
        self.moved(&found);
        let kept = self.kept();
        let hidden: HashSet<&Path> = kept.hidden.iter().map(PathBuf::as_path).collect();
        let own: HashMap<&Path, &crate::kept::File> = kept.files.iter().map(|f| (f.path.as_path(), f)).collect();
        let mut books = found;
        // Another copy of a book that was taken out is that book too. Its print is asked for only where its size fits.
        let away = |file: &Path| {
            hidden.contains(file)
                || kept.away.iter().any(|a| std::fs::metadata(file).is_ok_and(|m| m.len() == a.size))
                    && self.print(file).is_some_and(|(print, _)| kept.away.iter().any(|a| a.print == print))
        };
        books.retain(|b| (!b.alone || own.contains_key(b.file.as_path())) && !away(&b.file));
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
            print: f.print.clone(),
            ..Shown::default()
        }));
        self.once(&mut books);
        let copied: HashSet<&Path> = kept.copies.iter().map(|c| c.file.as_path()).collect();
        let own = books.iter().filter(|b| !b.missing && !copied.contains(b.file.as_path()));
        let taken_by_books: u64 = own.filter_map(|b| std::fs::metadata(&b.file).ok()).map(|m| m.len()).sum();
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
            storage: {
                let size = |f: &Path| std::fs::metadata(f).map_or(0, |m| m.len());
                let data = self.0.reader.data();
                let copies: u64 = kept.copies.iter().map(|c| size(&c.file)).sum();
                let covers = made_ready(data);
                let modules = taken(&data.join("modules"), 8).saturating_sub(covers);
                let notes = modules + taken(&data.join("books"), 1) + size(&data.join("reader.json"));
                let all = taken(data, 9);
                Storage { books: taken_by_books, copies, notes, covers, other: all.saturating_sub(copies + covers + notes) }
            },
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
                    let e = self.0.reader.modules()[i].entries().await.unwrap_or_default().into_iter().find(|e| whole(&e.file) == path);
                    let print = self.print(&path);
                    let mut kept = self.locked();
                    kept.back(&path, print.as_ref().map(|(print, _)| print.as_str()));
                    let f = kept.at(&path);
                    if let Some(e) = e {
                        (f.title, f.author) = (e.title, e.author);
                    }
                    out.files.push(path);
                }
                Err(p) => out.refused.push(format!("{}: {}.", file_name(&path), Refusal::of(&p, &path).title)),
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
            return self.drop_one(&copy);
        }
        let print = self.print(file);
        self.change(|k| {
            // Every copy of it goes, or the next one would stand there in its place.
            k.files.retain(|f| f.path != file && print.as_ref().is_none_or(|(print, _)| f.print != *print));
            if !alone {
                k.hidden.push(file.to_owned());
            }
            if let Some((print, size)) = print {
                k.away.retain(|a| a.print != print);
                k.away.push(Away { print, size });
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
        self.follow(&file, &opened).await;
        if let Some(copy) = self.copy_at(&file).filter(|c| c.moved) {
            opened.book.go(copy.at as f64 / 1000.0).await?;
        }
        let entry = self.0.reader.modules()[opened.module].entry(&opened.item).await.ok();
        let print = self.print(&file);
        let kept = self.change(|k| {
            k.back(&file, print.as_ref().map(|(print, _)| print.as_str()));
            let f = k.at(&file);
            f.opened = Some(Timestamp::now());
            f.title = opened.book.title().to_owned();
            if let Some((print, size)) = print {
                (f.print, f.size) = (print, size);
            }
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
        // Notes that were brought in may be of a book nobody opened here yet.
        let noted: HashSet<PathBuf> = match only {
            Some(_) => HashSet::new(),
            None => identity::records(self.0.reader.data()).into_iter().filter(|(_, r)| !r.marks.is_empty()).map(|(_, r)| r.path).collect(),
        };
        books.retain(|b| only.map_or(b.opened.is_some() || b.reached > 0.0 || b.done || noted.contains(&b.file), |k| b.key == k));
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
            let (marks, record) = self.remember(&b.file, *module, item, marks);
            let headings = record.headings;
            out.extend(marks.into_iter().map(|mark| Note {
                key: b.key.clone(),
                title: b.title.clone(),
                author: b.author.clone(),
                heading: headings.range(..=mark.chapter).next_back().map(|(_, h)| h.trim().to_owned()).unwrap_or_default(),
                pages: b.format != "book",
                mark,
            }));
        }
        let mut all = self.0.notes.lock().unwrap_or_else(|p| p.into_inner());
        *all = Arc::new(match only {
            None => out.clone(),
            Some(key) => all.iter().filter(|n| n.key != key).chain(&out).cloned().collect(),
        });
        out
    }

    /// Notes as a file that another device takes in. They have to be in the order of their books.
    pub async fn backup(&self, notes: Vec<Note>) -> Result<Vec<u8>, String> {
        let books = self.shelf().await.books;
        let mut out: Vec<Of> = Vec::new();
        let mut last = String::new();
        for n in notes {
            if n.key != last {
                let path = books.iter().find(|b| b.key == n.key).map(|b| b.file.as_path()).unwrap_or(Path::new(""));
                let (print, size) = self.print(path).unwrap_or_default();
                out.push(Of { title: n.title, author: n.author, file: file_name(path), print, size, notes: Vec::new() });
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
            // What is in the file says it best. A book that was saved anew goes by its name and its title.
            let exact = |b: &&Shown| {
                of.size > 0
                    && std::fs::metadata(&b.file).is_ok_and(|m| m.len() == of.size)
                    && self.print(&b.file).is_some_and(|(print, _)| print == of.print)
            };
            let named = |b: &&Shown| lower(&file_name(&b.file)) == lower(&of.file) && !of.file.is_empty();
            let titled = |b: &&Shown| lower(&b.title) == lower(&of.title) && lower(&b.author) == lower(&of.author);
            let book = books
                .iter()
                .find(exact)
                .or_else(|| books.iter().find(|b| named(b) && titled(b)))
                .or_else(|| books.iter().find(titled))
                .or_else(|| books.iter().find(named));
            let Some((file, (module, item))) = book.and_then(|b| Some((&b.file, b.from.as_ref()?))) else {
                absent.push(of.title);
                continue;
            };
            let app = &self.0.reader.modules()[*module];
            let mut have = app.marks(item).await.map_err(|p| said(&p))?;
            self.recall(file, &of.notes);
            for m in of.notes {
                match notes::joined(&have, &m) {
                    Joined::New => {}
                    Joined::There => {
                        there += 1;
                        continue;
                    }
                    // The same mark with words where this one has none: it takes the words.
                    Joined::Fuller(id) => {
                        app.remove_mark(item, id).await.map_err(|p| said(&p))?;
                        have.retain(|h| h.id != id);
                    }
                }
                have.push(app.add_mark(item, &m).await.map_err(|p| said(&p))?);
                added += 1;
            }
            self.remember(file, *module, item, have);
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

    /// A book added by itself and one found in a folder are shelved alike: with what the book says of itself,
    /// and with its cover. Needs the modules and invented books: `WITTYREADER_SHELF` is
    /// `<modules>;<a book with a title and a cover>;<a folder with another and one that has no title>`.
    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "needs modules and books: set WITTYREADER_SHELF"]
    async fn a_single_file_and_a_folder_are_shelved_alike() {
        let set = std::env::var("WITTYREADER_SHELF").expect("WITTYREADER_SHELF");
        let [modules, one, folder] = set.split(';').collect::<Vec<_>>()[..] else { panic!("three paths") };
        let data = std::env::temp_dir().join(format!("wittyreader-shelf-{}", std::process::id()));
        let (library, _) = Library::start(Path::new(modules), &data).unwrap();
        let added = library.add(&[PathBuf::from(one), PathBuf::from(folder)]).await;
        assert!(added.refused.is_empty(), "{:?}", added.refused);
        let mut books = Vec::new();
        // The covers come a moment after the books.
        for _ in 0..120 {
            books = library.shelf().await.books;
            if books.len() == 3 && books.iter().all(|b| !b.picture.is_empty()) {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        }
        let mut shown: Vec<(&str, &str, bool)> =
            books.iter().map(|b| (b.title.as_str(), b.author.as_str(), !b.picture.is_empty())).collect();
        shown.sort_unstable();
        assert_eq!(
            shown,
            [("A drawn book", "A. Nobody", true), ("A second drawn book", "A. Nobody", true), ("untitled", "A. Nobody", true)]
        );
        library.stop().await;
        drop(std::fs::remove_dir_all(data));
    }
}
