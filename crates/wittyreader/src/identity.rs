// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 WittyWilla and contributors

//! A book is known by what is in its file, not by where the file is. What the person wrote on it and where they
//! stopped are kept a second time by that print, so a file that was renamed, moved or copied is the same book.
//!
//! The print is the SDK's (`witty_app::file_is`): the size, the first and the last 64 KiB. It is read again
//! only when a file's size or time changed.

use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    time::UNIX_EPOCH,
};
use witty_app::Mark;

/// The most of one book's record that is read.
const LARGEST: u64 = 64 << 20;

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

/// The marks of a record that a book doesn't have yet.
pub fn missing(record: &Record, have: &[Mark]) -> Vec<Mark> {
    record.marks.iter().filter(|m| !have.iter().any(|h| crate::notes::same(h, m))).cloned().collect()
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
