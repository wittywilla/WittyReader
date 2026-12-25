// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 WittyWilla and contributors

//! A book is known by what is in its file, not by where the file is. What the person wrote on it and where they
//! stopped are kept a second time by that print, so a file that was renamed, moved or copied is the same book.
//!
//! The print is the SDK's (`witty_app::file_is`): the size, the first and the last 64 KiB. It is read again
//! only when a file's size or time changed.

use crate::notes::same;
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    time::UNIX_EPOCH,
};
use witty_app::Mark;

/// The most of one book's record that is read.
const LARGEST: u64 = 64 << 20;
/// The most deleted marks that are remembered of a book. The ones deleted longest ago go first.
const MOST_GONE: usize = 2000;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Print {
    size: u64,
    modified: u128,
    print: String,
}

/// The prints of files that were asked for.
#[derive(Debug, Default)]
pub struct Prints {
    known: HashMap<PathBuf, Print>,
    changed: bool,
}

fn stamp(file: &Path) -> Option<(u64, u128)> {
    let m = std::fs::metadata(file).ok().filter(std::fs::Metadata::is_file)?;
    let modified = m.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_nanos());
    Some((m.len(), modified))
}

impl Prints {
    /// Those kept in the app's folder. A file of them that can't be read is as none: they are read again.
    pub fn read(data: &Path) -> Self {
        let known = std::fs::read(data.join("prints.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        Self { known, changed: false }
    }

    /// Writes them, when one is new.
    pub fn write(&mut self, data: &Path) {
        if !self.changed {
            return;
        }
        let written = serde_json::to_vec(&self.known)
            .map_err(|e| e.to_string())
            .and_then(|b| witty_app::paths::write(&data.join("prints.json"), &b).map_err(|e| e.to_string()));
        match written {
            Ok(()) => self.changed = false,
            Err(e) => log::warn!("The prints of files can't be kept: {e}"),
        }
    }

    /// The print of a file, and its size. None: it isn't there.
    pub fn of(&mut self, file: &Path) -> Option<(String, u64)> {
        let (size, modified) = stamp(file)?;
        if let Some(p) = self.known.get(file).filter(|p| p.size == size && p.modified == modified) {
            return Some((p.print.clone(), size));
        }
        let print = witty_app::file_is(file).ok()?.print;
        self.known.insert(file.to_owned(), Print { size, modified, print: print.clone() });
        self.changed = true;
        Some((print, size))
    }
}

/// What is kept of a book by its print.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Record {
    /// The module that reads it, by its ID.
    pub module: String,
    /// Its item there.
    pub item: String,
    /// Where its file was.
    pub path: PathBuf,
    /// How large its file is.
    pub size: u64,
    /// Where the person stopped, in pages or chapters.
    pub place: f64,
    /// What they wrote on it.
    pub marks: Vec<Mark>,
    /// What they deleted, so it doesn't come back from another copy of the file that still has it.
    pub gone: Vec<Mark>,
    /// The headings of its chapters, by their number, as its contents name them.
    pub headings: std::collections::BTreeMap<usize, String>,
}

/// A print is a name of a file of the app's only when it is nothing but hex digits.
fn file(data: &Path, print: &str) -> Option<PathBuf> {
    (print.len() == 64 && print.bytes().all(|b| b.is_ascii_hexdigit())).then(|| data.join("books").join(format!("{print}.json")))
}

/// What is kept of a book. A record that can't be read is as none, and is never written over.
pub fn record(data: &Path, print: &str) -> Option<Record> {
    let file = file(data, print)?;
    if std::fs::metadata(&file).ok()?.len() > LARGEST {
        return None;
    }
    serde_json::from_slice(&std::fs::read(file).ok()?).ok()
}

/// Every record there is, with its print.
pub fn records(data: &Path) -> Vec<(String, Record)> {
    let list = std::fs::read_dir(data.join("books")).into_iter().flatten().flatten();
    list.filter_map(|f| {
        let name = f.file_name().into_string().ok()?;
        let print = name.strip_suffix(".json")?.to_owned();
        record(data, &print).map(|r| (print, r))
    })
    .collect()
}

/// Keeps what is known of a book.
pub fn keep(data: &Path, print: &str, record: &Record) -> Result<(), String> {
    let file = file(data, print).ok_or_else(|| "That isn't a print of a file.".to_owned())?;
    if file.exists() && self::record(data, print).is_none() {
        return Err("What was kept of this book can't be read, so it isn't written over.".into());
    }
    let bytes = serde_json::to_vec(record).map_err(|e| e.to_string())?;
    let folder = data.join("books");
    std::fs::create_dir_all(&folder).map_err(|e| format!("The app can't keep its things: {e}"))?;
    witty_app::paths::write(&file, &bytes).map_err(|e| format!("The app can't keep its things: {e}"))
}

fn has(all: &[Mark], m: &Mark) -> bool {
    all.iter().any(|a| same(a, m))
}

impl Record {
    /// Takes over what the item the record is of has now. What it had and hasn't any more was deleted.
    pub fn saw(&mut self, now: Vec<Mark>) {
        let deleted: Vec<Mark> = self.marks.iter().filter(|m| !has(&now, m)).cloned().collect();
        self.gone.extend(deleted);
        self.gone.retain(|m| !has(&now, m));
        self.gone.drain(..self.gone.len().saturating_sub(MOST_GONE));
        self.marks = now;
    }

    /// What was written in the book when another item of it has these marks: the record's, and those the record
    /// never heard of.
    pub fn with(&self, other: &[Mark]) -> Vec<Mark> {
        let new = other.iter().filter(|m| !has(&self.marks, m) && !has(&self.gone, m));
        let mut all: Vec<Mark> = self.marks.iter().chain(new).cloned().collect();
        all.sort_by(|a, b| a.pos.total_cmp(&b.pos).then(a.id.cmp(&b.id)));
        all
    }
}

/// What has to be done to another item of the same book, so that it has what the record has.
#[derive(Debug, Default, PartialEq)]
pub struct Settled {
    /// The marks it doesn't have yet.
    pub add: Vec<Mark>,
    /// Its marks, by their number, that have other words or another colour: as they should be.
    pub change: Vec<(i64, Mark)>,
    /// Its marks, by their number, that were deleted since.
    pub remove: Vec<i64>,
}

/// Compares another item's marks with the record, which is of the item that was read last and so is newer.
pub fn settle(record: &Record, have: &[Mark]) -> Settled {
    let change = |h: &Mark| {
        let m = record.marks.iter().find(|m| same(m, h))?;
        // Words are never replaced by none: they may have been brought in since.
        let loses = m.note.trim().is_empty() && !h.note.trim().is_empty();
        (!loses && (m.note != h.note || m.color != h.color)).then(|| (h.id, m.clone()))
    };
    Settled {
        add: record.marks.iter().filter(|m| !has(have, m)).cloned().collect(),
        change: have.iter().filter_map(change).collect(),
        remove: have.iter().filter(|h| has(&record.gone, h) && !has(&record.marks, h)).map(|h| h.id).collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("wittyreader-identity-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn a_renamed_file_has_the_same_print_and_another_does_not() {
        let d = folder("print");
        std::fs::write(d.join("a"), b"a made-up book").unwrap();
        let mut prints = Prints::default();
        let first = prints.of(&d.join("a")).unwrap();
        std::fs::rename(d.join("a"), d.join("b")).unwrap();
        assert_eq!(prints.of(&d.join("b")), Some(first.clone()));
        assert_eq!(prints.of(&d.join("a")), None);
        std::fs::write(d.join("c"), b"another book!!").unwrap();
        assert_ne!(prints.of(&d.join("c")).unwrap().0, first.0);
        std::fs::remove_dir_all(d).unwrap();
    }

    fn mark(id: i64, quote: &str, note: &str) -> Mark {
        Mark { id, kind: "highlight".into(), quote: quote.into(), note: note.into(), color: "yellow".into(), ..Mark::default() }
    }

    #[test]
    fn what_was_deleted_in_one_copy_stays_deleted_in_the_other() {
        let mut r = Record::default();
        r.saw(vec![mark(1, "a lamp", ""), mark(2, "a door", "old")]);
        // In the first copy the lamp's mark is deleted, and the door's gets other words.
        r.saw(vec![mark(2, "a door", "new")]);
        let second = [mark(7, "a lamp", ""), mark(8, "a door", "old"), mark(9, "a stair", "only here")];
        let todo = settle(&r, &second);
        assert_eq!((todo.add.len(), todo.remove.as_slice()), (0, [7].as_slice()));
        assert_eq!((todo.change[0].0, todo.change[0].1.note.as_str()), (8, "new"));
        let shown: Vec<String> = r.with(&second).into_iter().map(|m| m.quote).collect();
        assert_eq!(shown, ["a door", "a stair"], "a copy that wasn't opened since doesn't bring it back in the list either");
        // Written again, it is there again, everywhere.
        r.saw(vec![mark(2, "a door", "new"), mark(3, "a lamp", "")]);
        assert!(r.gone.is_empty());
        assert_eq!(settle(&r, &second).remove, [0_i64; 0]);
    }

    #[test]
    fn words_are_never_replaced_by_none() {
        let mut r = Record::default();
        r.saw(vec![mark(1, "a lamp", "")]);
        assert_eq!(settle(&r, &[mark(4, "a lamp", "brought in")]), Settled::default());
    }

    #[test]
    fn an_empty_copy_is_given_everything_and_takes_nothing_away() {
        let mut r = Record::default();
        r.saw(vec![mark(1, "a lamp", "mine")]);
        assert_eq!(settle(&r, &[]).add.len(), 1);
        assert_eq!(r.with(&[]).len(), 1);
    }

    #[test]
    fn a_record_that_is_damaged_is_never_written_over() {
        let d = folder("record");
        let print = "ab".repeat(32);
        let one = Record { place: 2.5, ..Record::default() };
        keep(&d, &print, &one).unwrap();
        assert_eq!(record(&d, &print), Some(one.clone()));
        std::fs::write(d.join("books").join(format!("{print}.json")), b"{").unwrap();
        assert!(keep(&d, &print, &one).is_err());
        assert_eq!(std::fs::read(d.join("books").join(format!("{print}.json"))).unwrap(), b"{");
        assert!(keep(&d, "../../outside", &one).is_err());
        std::fs::remove_dir_all(d).unwrap();
    }
}
