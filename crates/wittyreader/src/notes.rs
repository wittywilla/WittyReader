// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 WittyWilla and contributors

//! What the person wrote in their books: as one list, as Markdown to read elsewhere, and as a file that another
//! device takes in again.

use crate::pages::COLOURS;
use jiff::{Timestamp, tz::TimeZone};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, fmt::Write as _};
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
    /// The heading of the chapter it is in, where the book names its chapters.
    pub heading: String,
    /// The book is made of pictures: it has pages, not parts.
    pub pages: bool,
}

impl Note {
    /// Where in its book it is, in words.
    pub fn place(&self) -> String {
        let n = self.mark.chapter + 1;
        if self.pages { format!("page {n}") } else { format!("part {n}") }
    }

    /// The chapter it is in by name, where the book names one, and with that the page of a book that has pages.
    pub fn named_place(&self) -> String {
        match (self.heading.is_empty(), self.pages) {
            (true, _) => self.place(),
            (false, true) => format!("{}, {}", self.heading, self.place()),
            (false, false) => self.heading.clone(),
        }
    }

    /// The colour of a highlight, by its name.
    pub fn colour(&self) -> &str {
        match self.mark.color.as_str() {
            "" if self.mark.kind == "highlight" => "yellow",
            colour => colour,
        }
    }
}

/// What the colours of highlights mean to the person, by their names.
pub type Meanings = BTreeMap<String, String>;

/// The notes a page shows for what it was asked: the words looked for, the kind, the colour, whether something was
/// written, and the book. A missing or empty value asks nothing.
pub fn filtered<'n>(all: &'n [Note], asked: &BTreeMap<String, String>) -> Vec<&'n Note> {
    let given = |k: &str| asked.get(k).map_or("", String::as_str);
    let (words, what, colour, of, key) = (given("search").to_lowercase(), given("what"), given("colour"), given("of"), given("key"));
    let written = !given("written").is_empty();
    all.iter()
        .filter(|n| (key.is_empty() || n.key == key) && (of.is_empty() || n.key == of))
        .filter(|n| (what.is_empty() || n.mark.kind == what) && (colour.is_empty() || n.colour() == colour))
        .filter(|n| !written || !n.mark.note.trim().is_empty())
        .filter(|n| {
            let text = format!("{} {} {}", n.mark.quote, n.mark.note, n.title).to_lowercase();
            words.split_whitespace().all(|w| text.contains(w))
        })
        .collect()
}

/// Notes as people count them. Each line of a drawing is a mark of its own, so all the lines on one page or in one
/// chapter are one, with how many there are.
pub fn gathered<'n>(notes: impl IntoIterator<Item = &'n Note>) -> Vec<(&'n Note, usize)> {
    let mut out: Vec<(&Note, usize)> = Vec::new();
    let mut drawn: BTreeMap<(&str, usize), usize> = BTreeMap::new();
    for n in notes {
        if n.mark.kind == "ink"
            && let Some(at) = drawn.insert((&n.key, n.mark.chapter), out.len())
        {
            drawn.insert((&n.key, n.mark.chapter), at);
            out[at].1 += 1;
            continue;
        }
        out.push((n, 1));
    }
    out
}

/// What so many lines on one page are called.
pub fn drawing(lines: usize) -> String {
    if lines == 1 { "Drawing, 1 line".into() } else { format!("Drawing, {lines} lines") }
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
    /// The print of its file, by which it is known whatever it is called.
    pub print: String,
    /// How large its file is.
    pub size: u64,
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

/// What becomes of a mark that is brought in.
#[derive(Debug, PartialEq, Eq)]
pub enum Joined {
    /// It isn't here yet.
    New,
    /// It is here already. Words that were written here are never written over.
    There,
    /// The mark with this number is the same one, without the words the other has.
    Fuller(i64),
}

/// Compares a mark that is brought in with those that are here.
pub fn joined(have: &[Mark], m: &Mark) -> Joined {
    match have.iter().find(|h| same(h, m)) {
        None => Joined::New,
        Some(h) if h.note.trim().is_empty() && !m.note.trim().is_empty() => Joined::Fuller(h.id),
        Some(_) => Joined::There,
    }
}

/// When a mark was made. Some modules count in milliseconds.
pub fn made(m: &Mark) -> Option<Timestamp> {
    let seconds = if m.created > 100_000_000_000 { m.created / 1000 } else { m.created };
    (seconds > 0).then(|| Timestamp::from_second(seconds).ok()).flatten()
}

/// A day as people write it, where the person is.
pub fn day(t: Timestamp) -> String {
    t.to_zoned_datetime(TimeZone::system()).strftime("%B %-d, %Y").to_string()
}

/// A piece of a text that was cut out by letters, without the halves of words at its ends.
pub fn whole_words(piece: &str) -> String {
    let piece = piece.trim();
    let inner = piece.trim_start_matches('…').trim_end_matches('…');
    let (mut from, mut to) = (0, inner.len());
    let begins = |c: char| c.is_uppercase() || !c.is_alphabetic();
    if piece.starts_with('…') || inner.chars().next().is_some_and(|c| !begins(c)) {
        from = inner.find(char::is_whitespace).unwrap_or(0);
    }
    if piece.ends_with('…') || inner.chars().next_back().is_some_and(char::is_alphanumeric) {
        to = inner.rfind(char::is_whitespace).unwrap_or(to);
    }
    if from >= to {
        return piece.to_owned();
    }
    let (start, end) = (if from > 0 { "…" } else { "" }, if to < inner.len() { "…" } else { "" });
    format!("{start}{}{end}", inner[from..to].trim())
}

/// The words a mark is known by in a list: what was highlighted, or for a bookmark how its page begins.
pub fn quoted(m: &Mark) -> String {
    match (m.quote.trim(), m.kind.as_str()) {
        ("", _) => called(m).to_owned(),
        (quote, "bookmark") => whole_words(quote),
        (quote, _) => quote.to_owned(),
    }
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

/// What a colour is called, and what it means to the person.
fn coloured(colour: &str, meanings: &Meanings) -> (String, String) {
    let named = COLOURS.iter().find(|(id, ..)| *id == colour).map_or(colour, |(_, label, _)| *label);
    (named.to_owned(), meanings.get(colour).map(|m| m.trim().to_owned()).unwrap_or_default())
}

/// Notes as Markdown: first what the colours mean, then book by book and chapter by chapter. They have to be in the
/// order of their books.
pub fn markdown<'n>(notes: impl IntoIterator<Item = &'n Note>, meanings: &Meanings) -> String {
    let all = gathered(notes);
    let mut out = String::new();
    let used = |colour: &str| all.iter().any(|(n, _)| n.mark.kind == "highlight" && n.colour() == colour);
    let named: Vec<(String, String)> =
        COLOURS.iter().filter(|(id, ..)| used(id)).map(|(id, ..)| coloured(id, meanings)).filter(|(_, m)| !m.is_empty()).collect();
    if !named.is_empty() {
        out += "What the colors mean:\n\n";
        for (label, meaning) in &named {
            let _ = writeln!(out, "- {label}: {}", plain(meaning));
        }
        out.push('\n');
    }
    let (mut book, mut heading) = ("", String::new());
    for (n, lines) in all {
        if n.key != book {
            book = &n.key;
            heading.clear();
            let _ = write!(out, "# {}\n\n", plain(&n.title));
            if !n.author.is_empty() {
                let _ = write!(out, "{}\n\n", plain(&n.author));
            }
        }
        // A book that names no chapters is headed by where its notes are.
        let now = if n.heading.is_empty() { capital(&n.place()) } else { n.heading.clone() };
        if now != heading {
            let _ = write!(out, "## {}\n\n", plain(&now));
            heading = now;
        }
        let mut about = Vec::new();
        if n.mark.kind == "highlight" {
            let (label, meaning) = coloured(n.colour(), meanings);
            about.push(if meaning.is_empty() { label.to_lowercase() } else { format!("{} ({})", label.to_lowercase(), plain(&meaning)) });
        }
        if !n.heading.is_empty() {
            about.push(n.place());
        }
        about.extend(made(&n.mark).map(day));
        let kind = if n.mark.kind == "ink" { drawing(lines) } else { called(&n.mark).to_owned() };
        let about: String = about.iter().map(|w| format!(", {w}")).collect();
        let _ = write!(out, "**{kind}**{about}\n\n");
        if !n.mark.quote.trim().is_empty() && n.mark.kind != "ink" {
            let _ = write!(out, "> {}\n\n", plain(&n.mark.quote));
        }
        for line in n.mark.note.lines().filter(|l| !l.trim().is_empty()) {
            let _ = write!(out, "{}\n\n", plain(line));
        }
    }
    out
}

fn capital(words: &str) -> String {
    let mut letters = words.chars();
    letters.next().map(|c| c.to_uppercase().chain(letters).collect()).unwrap_or_default()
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
        let (heading, pages) = ("The lamp".into(), false);
        Note { key: "a".into(), title: "A made-up book".into(), author: "A. Nobody".into(), mark, heading, pages }
    }

    #[test]
    fn markdown_says_each_book_once_and_keeps_words_plain() {
        let meanings = Meanings::from([("yellow".to_owned(), "To come back to".to_owned())]);
        let out = markdown(&[note("highlight", "a *star*", ""), note("highlight", "b", "mine")], &meanings);
        assert!(out.starts_with("What the colors mean:\n\n- Yellow: To come back to\n\n# A made-up book\n"), "{out}");
        assert_eq!((out.matches("# A made-up book").count(), out.matches("## The lamp").count()), (1, 1));
        assert!(out.contains("> a \\*star\\*") && out.contains("**Note**, yellow (To come back to), part 1") && out.contains("mine"));
    }

    #[test]
    fn the_lines_of_a_drawing_are_one_note_and_pages_have_their_chapter() {
        let on = |page: usize| {
            let mut n = Note { pages: true, ..note("ink", "Page 1", "") };
            n.mark.chapter = page;
            n
        };
        let all = [on(0), on(0), note("highlight", "a", ""), on(0), on(4)];
        assert_eq!(gathered(&all).iter().map(|(_, lines)| *lines).collect::<Vec<_>>(), [3, 1, 1]);
        let out = markdown(&all, &Meanings::new());
        assert!(out.contains("**Drawing, 3 lines**, page 1") && out.contains("**Drawing, 1 line**, page 5"), "{out}");
        assert!(out.contains("**Highlight**, yellow, part 1") && !out.contains("What the colors mean"));
        assert_eq!(on(4).named_place(), "The lamp, page 5");
    }

    #[test]
    fn notes_are_filtered_as_the_page_asks() {
        let all = [note("highlight", "a lamp", ""), note("bookmark", "a door", "there")];
        let ask = |k: &str, v: &str| filtered(&all, &BTreeMap::from([(k.to_owned(), v.to_owned())])).len();
        assert_eq!((ask("what", "bookmark"), ask("colour", "yellow"), ask("written", "1"), ask("search", "LAMP")), (1, 1, 1, 1));
        assert_eq!((ask("key", "b"), ask("what", "")), (0, 2));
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
    fn a_piece_of_a_text_ends_and_begins_with_whole_words() {
        assert_eq!(whole_words("heir ropes allowed. Wren counted them with t"), "…ropes allowed. Wren counted them with…");
        assert_eq!(whole_words("…er because it felt like an ans…"), "…because it felt like an…");
        assert_eq!(whole_words("The tide went out."), "The tide went out.");
        assert_eq!(whole_words("word"), "word");
        assert_eq!(whole_words(""), "");
    }

    #[test]
    fn a_mark_that_is_brought_in_never_writes_over_words_and_fills_empty_ones() {
        let (bare, mine, theirs) =
            (note("highlight", "a", "").mark, note("highlight", "a", "mine").mark, note("highlight", "a", "theirs").mark);
        assert_eq!(joined(&[], &theirs), Joined::New);
        assert_eq!(joined(std::slice::from_ref(&mine), &theirs), Joined::There);
        assert_eq!(joined(&[Mark { id: 4, ..bare.clone() }], &theirs), Joined::Fuller(4));
        assert_eq!(joined(&[mine], &bare), Joined::There);
    }

    #[test]
    fn a_note_with_other_words_is_still_the_same_mark() {
        assert!(same(&note("highlight", "a", "one").mark, &note("highlight", "a", "two").mark));
        assert!(!same(&note("highlight", "a", "").mark, &note("bookmark", "a", "").mark));
    }
}
