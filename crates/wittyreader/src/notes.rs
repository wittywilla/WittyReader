// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 WittyWilla and contributors

//! What the person wrote in their books: as one list, as Markdown to read elsewhere, and as a file that another
//! device takes in again.

use jiff::{Timestamp, tz::TimeZone};
use serde::{Deserialize, Serialize};
use std::fmt::Write as _;
use witty_app::Mark;

/// What a file of notes says it is.
const FORMAT: &str = "wittyreader-notes";
/// The largest file of notes that is read.
pub const LARGEST: u64 = 64 << 20;

/// Something written on a book, and which book.
#[derive(Debug, Clone, PartialEq)]
pub struct Note {
    /// The book, by its key in the library.
    pub key: String,
    /// The book's title.
    pub title: String,
    /// Who wrote the book.
    pub author: String,
    /// What was written.
    pub mark: Mark,
}

/// The book of some notes, in a file of them.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Of {
    /// Its title.
    pub title: String,
    /// Who wrote it.
    pub author: String,
    /// The name of its file, without its folder.
    pub file: String,
    /// What was written on it.
    pub notes: Vec<Mark>,
}

/// A file of notes.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Backup {
    /// Always `wittyreader-notes`.
    pub format: String,
    /// The version of the format: 1.
    pub version: u32,
    /// The books, and what was written on each.
    pub books: Vec<Of>,
}

impl Backup {
    /// A file of these books' notes.
    pub fn of(books: Vec<Of>) -> Self {
        Self { format: FORMAT.into(), version: 1, books }
    }

    /// Reads one, and says in plain words why it isn't one.
    pub fn read(bytes: &[u8]) -> Result<Self, String> {
        let b: Self = serde_json::from_slice(bytes).map_err(|_| "This isn't a file of notes from WittyReader.".to_owned())?;
        match (b.format.as_str(), b.version) {
            (FORMAT, 1) => Ok(b),
            (FORMAT, _) => Err("These notes are from a newer WittyReader. Update the app first.".into()),
            _ => Err("This isn't a file of notes from WittyReader.".into()),
        }
    }
}

/// Whether two marks are the same one, on whatever device each was made.
pub fn same(a: &Mark, b: &Mark) -> bool {
    a.kind == b.kind && a.chapter == b.chapter && a.quote == b.quote && a.data == b.data && (a.pos - b.pos).abs() < 1e-3
}

/// When a mark was made. Some modules count in milliseconds.
pub fn made(m: &Mark) -> Option<Timestamp> {
    let seconds = if m.created > 100_000_000_000 { m.created / 1000 } else { m.created };
    (seconds > 0).then(|| Timestamp::from_second(seconds).ok()).flatten()
}

/// A day as people write it, where the person is.
pub fn day(t: Timestamp) -> String {
    t.to_zoned_datetime(TimeZone::system()).strftime("%-d %B %Y").to_string()
}

/// What a mark is called.
pub fn called(m: &Mark) -> &'static str {
    match m.kind.as_str() {
        "bookmark" => "Bookmark",
        "ink" => "Drawing",
        _ if m.note.is_empty() => "Highlight",
        _ => "Note",
    }
}

/// A line's text with nothing in it Markdown would take for its own.
fn plain(words: &str) -> String {
    let mut out = String::with_capacity(words.len());
    for c in words.split_whitespace().collect::<Vec<_>>().join(" ").chars() {
        if matches!(c, '\\' | '`' | '*' | '_' | '[' | ']' | '<' | '>' | '#' | '|' | '~') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// Notes as Markdown, book by book. They have to be in the order of their books.
pub fn markdown(notes: &[Note]) -> String {
    let mut out = String::new();
    let mut last = "";
    for n in notes {
        if n.key != last {
            last = &n.key;
            let _ = write!(out, "{}# {}\n\n", if out.is_empty() { "" } else { "\n" }, plain(&n.title));
            if !n.author.is_empty() {
                let _ = write!(out, "{}\n\n", plain(&n.author));
            }
        }
        let when = made(&n.mark).map(|t| format!(", {}", day(t))).unwrap_or_default();
        let _ = write!(out, "**{}**, part {}{when}\n\n", called(&n.mark), n.mark.chapter + 1);
        if !n.mark.quote.trim().is_empty() {
            let _ = write!(out, "> {}\n\n", plain(&n.mark.quote));
        }
        for line in n.mark.note.lines().filter(|l| !l.trim().is_empty()) {
            let _ = write!(out, "{}\n\n", plain(line));
        }
    }
    out
}

/// A quote with where it is from.
pub fn citation(quote: &str, title: &str, author: &str, place: &str) -> String {
    let from: Vec<&str> = [author, title, place].into_iter().filter(|w| !w.trim().is_empty()).collect();
    format!("“{}” ({})", quote.trim(), from.join(", "))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(kind: &str, quote: &str, words: &str) -> Note {
        let mark = Mark { kind: kind.into(), quote: quote.into(), note: words.into(), ..Mark::default() };
        Note { key: "a".into(), title: "A made-up book".into(), author: "A. Nobody".into(), mark }
    }

    #[test]
    fn markdown_says_each_book_once_and_keeps_words_plain() {
        let out = markdown(&[note("highlight", "a *star*", ""), note("highlight", "b", "mine")]);
        assert_eq!(out.matches("# A made-up book").count(), 1);
        assert!(out.contains("> a \\*star\\*") && out.contains("**Note**, part 1") && out.contains("mine"));
    }

    #[test]
    fn a_backup_reads_back_and_another_file_does_not() {
        let mark = note("highlight", "a", "b").mark;
        let of = Backup::of(vec![Of { title: "T".into(), notes: vec![mark], ..Of::default() }]);
        assert_eq!(Backup::read(&serde_json::to_vec(&of).unwrap()).unwrap(), of);
        assert!(Backup::read(b"{}").is_err());
        assert!(Backup::read(br#"{"format":"wittyreader-notes","version":2}"#).is_err());
    }

    #[test]
    fn a_note_with_other_words_is_still_the_same_mark() {
        assert!(same(&note("highlight", "a", "one").mark, &note("highlight", "a", "two").mark));
        assert!(!same(&note("highlight", "a", "").mark, &note("bookmark", "a", "").mark));
    }
}
