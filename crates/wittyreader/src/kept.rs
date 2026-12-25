// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 WittyWilla and contributors

//! What the app itself keeps, beside what its modules keep: the files the person opened, what they took out of
//! the library, and how the app looks. It is one JSON file, `reader.json`, written whole.

use crate::choices::{How, Light, Pace};
use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};
use witty_app::{
    BookStyle,
    server::{Known, Reached},
};

/// The most files that are remembered. The ones opened longest ago go first.
const MOST: usize = 5000;

/// A file the person opened or added by itself.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct File {
    /// Where it is.
    pub path: PathBuf,
    /// Its title when it was last seen, for when it can't be read.
    pub title: String,
    /// Who wrote it, then.
    pub author: String,
    /// When it was added.
    pub added: Option<Timestamp>,
    /// When it was last opened. None: it was only added.
    pub opened: Option<Timestamp>,
    /// How far the person is, from 0 to 1.
    pub reached: f64,
    /// Its print, by which it is found again when it was renamed or moved.
    pub print: String,
    /// How large it is.
    pub size: u64,
}

/// A book that was taken out of the library, by what is in its file.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Away {
    /// Its print.
    pub print: String,
    /// How large it is: only a file of this size is looked into.
    pub size: u64,
}

/// What a book has of its own, by its print.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Own {
    /// Its layout, fit and side, where the person chose them for it.
    pub how: Option<How>,
    /// Where a long page was scrolled to: the place in the book, and how far down, as a part of the page.
    pub scrolled: Option<(f64, f32)>,
}

/// A copy of a book of the person's server.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Copy {
    /// The server it is from, by its id.
    pub server: String,
    /// Its id at the server.
    pub id: String,
    /// Its title there.
    pub title: String,
    /// Who wrote it, there.
    pub author: String,
    /// Its file here.
    pub file: PathBuf,
    /// When the server last said it may stay.
    pub renewed: Option<Timestamp>,
    /// Until when it may be read. None: it may not.
    pub ends: Option<Timestamp>,
    /// Where the person is in it, in thousandths of a page or chapter.
    pub at: u64,
    /// They read it to its end.
    pub done: bool,
    /// Where they were here when both last agreed.
    pub ours: Reached,
    /// Where they were there then.
    pub theirs: Reached,
    /// They read on somewhere else: it opens at `at`.
    pub moved: bool,
}

impl Copy {
    /// Whether it may be read at this moment. A clock that was turned back past the last yes doesn't make it
    /// last longer.
    pub fn may_read(&self, now: Timestamp) -> bool {
        let day = jiff::SignedDuration::from_hours(24);
        self.ends.is_some_and(|ends| now < ends) && self.renewed.is_some_and(|r| r.checked_sub(day).is_ok_and(|r| r <= now))
    }
}

/// How the app reads aloud.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Voice {
    /// How fast. 1 is usual.
    pub speed: f32,
    /// The voice for a language, by the system's name for it. None: the system chooses.
    pub chosen: BTreeMap<String, String>,
    /// The languages of the books that were read aloud.
    pub heard: Vec<String>,
}

impl Default for Voice {
    fn default() -> Self {
        Self { speed: 1.0, chosen: BTreeMap::new(), heard: Vec::new() }
    }
}

/// The app's own file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Kept {
    /// The version of the format: 1.
    pub version: u32,
    /// The files that were opened or added by themselves.
    pub files: Vec<File>,
    /// Books of the folders the person took out of the library.
    pub hidden: Vec<PathBuf>,
    /// The same books by their prints: a copy of one is taken out with it.
    pub away: Vec<Away>,
    /// The Look, by its ID.
    pub look: String,
    /// The theme, by its ID. Empty: the Look's own.
    pub theme: String,
    /// Light when the system is, whatever the theme.
    pub matches: bool,
    /// The screen is a TV, looked at from across the room.
    pub tv: bool,
    /// How large the words of a book are. 1 is usual.
    pub text_size: f32,
    /// The letters, margins and lines of books, whichever module reads them.
    pub books: BookStyle,
    /// How the app reads aloud.
    pub voice: Voice,
    /// The colours and light of pages.
    pub light: Light,
    /// The layout, fit and side of books that have none of their own.
    pub how: How,
    /// What single books have of their own, by their prints.
    pub own: BTreeMap<String, Own>,
    /// How fast the person reads.
    pub pace: Pace,
    /// What the colours of highlights mean to the person, by the colour's name.
    pub meanings: BTreeMap<String, String>,
    /// The person's server in use. What proves the sign-in is in the system's store for secrets, never here.
    pub server: Option<Known>,
    /// The other servers the person connected: one of them is changed to as `server`.
    pub others: Vec<Known>,
    /// The copies of its books.
    pub copies: Vec<Copy>,
    /// How big the window was, and where.
    pub window: Option<Window>,
}

/// Where the window was.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Window {
    /// Its size in points.
    pub size: (f32, f32),
    /// Its top left corner.
    pub position: Option<(i32, i32)>,
    /// It filled the screen.
    pub fullscreen: bool,
}

impl Default for Kept {
    fn default() -> Self {
        Self {
            version: 1,
            files: Vec::new(),
            hidden: Vec::new(),
            away: Vec::new(),
            look: "lumen".into(),
            theme: String::new(),
            matches: true,
            tv: false,
            text_size: 1.0,
            books: BookStyle::default(),
            voice: Voice::default(),
            light: Light::default(),
            how: How::default(),
            own: BTreeMap::new(),
            pace: Pace::default(),
            meanings: BTreeMap::new(),
            server: None,
            others: Vec::new(),
            copies: Vec::new(),
            window: None,
        }
    }
}

impl Kept {
    fn file(data: &Path) -> PathBuf {
        data.join("reader.json")
    }

    /// Reads it. One that can't be read is put aside, never written over, and said in the second answer.
    pub fn read(data: &Path) -> (Self, Option<String>) {
        let file = Self::file(data);
        let bytes = match std::fs::read(&file) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return (Self::default(), None),
            Err(e) => return (Self::default(), Some(format!("What the app kept can't be read: {e}"))),
        };
        match serde_json::from_slice::<Self>(&bytes) {
            Ok(mut kept) => {
                kept.text_size = if kept.text_size.is_finite() { kept.text_size.clamp(0.5, 3.0) } else { 1.0 };
                kept.voice.speed = if kept.voice.speed.is_finite() { kept.voice.speed.clamp(0.5, 2.5) } else { 1.0 };
                kept.light = kept.light.held();
                (kept, None)
            }
            Err(e) => {
                let aside = file.with_extension(format!("broken-{}", Timestamp::now().as_second()));
                let moved = std::fs::rename(&file, &aside).is_ok();
                let at = if moved { format!(" It is now {}.", aside.display()) } else { String::new() };
                (Self::default(), Some(format!("What the app kept was damaged, so the app starts anew: {e}.{at}")))
            }
        }
    }

    /// Reads it without touching it: only the start, which wants to know where the window was.
    pub fn read_only(data: &Path) -> Self {
        std::fs::read(Self::file(data)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    /// Writes it.
    pub fn write(&self, data: &Path) -> Result<(), String> {
        let bytes = serde_json::to_vec_pretty(self).map_err(|e| e.to_string())?;
        witty_app::paths::write(&Self::file(data), &bytes).map_err(|e| format!("The app can't keep its things: {e}"))
    }

    /// A book that was taken out is wanted again.
    pub fn back(&mut self, path: &Path, print: Option<&str>) {
        self.hidden.retain(|p| p != path);
        self.away.retain(|a| Some(a.print.as_str()) != print);
    }

    /// The file at a path, added when it isn't there.
    pub fn at(&mut self, path: &Path) -> &mut File {
        if let Some(i) = self.files.iter().position(|f| f.path == path) {
            return &mut self.files[i];
        }
        if self.files.len() >= MOST {
            // A copy of the server's has to stay known.
            let copy = |f: &File| self.copies.iter().any(|c| c.file == f.path);
            let oldest = self.files.iter().enumerate().filter(|(_, f)| !copy(f)).min_by_key(|(_, f)| f.opened.or(f.added)).map(|(i, _)| i);
            oldest.map(|i| self.files.remove(i));
        }
        self.files.push(File { path: path.to_owned(), added: Some(Timestamp::now()), ..File::default() });
        self.files.last_mut().expect("it was just added")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_damaged_file_is_put_aside_and_never_lost() {
        let data = std::env::temp_dir().join(format!("wittyreader-kept-{}", std::process::id()));
        std::fs::create_dir_all(&data).unwrap();
        std::fs::write(Kept::file(&data), b"{ not json").unwrap();
        let (kept, wrong) = Kept::read(&data);
        assert_eq!(kept, Kept::default());
        assert!(wrong.is_some());
        let aside = std::fs::read_dir(&data).unwrap().flatten().find(|f| f.file_name().to_string_lossy().contains("broken"));
        assert_eq!(std::fs::read(aside.unwrap().path()).unwrap(), b"{ not json");
        std::fs::remove_dir_all(&data).unwrap();
    }

    #[test]
    fn a_copy_is_read_only_while_the_server_lets_it() {
        let at = |s: i64| Timestamp::from_second(s).unwrap();
        let day = 86_400;
        let copy = Copy { renewed: Some(at(10 * day)), ends: Some(at(20 * day)), ..Copy::default() };
        assert!(copy.may_read(at(11 * day)));
        assert!(!copy.may_read(at(20 * day)), "it ran out");
        assert!(!copy.may_read(at(5 * day)), "the clock was turned back");
        assert!(!Copy { ends: None, ..copy.clone() }.may_read(at(11 * day)), "it was taken back");
        assert!(!Copy { renewed: None, ..copy }.may_read(at(11 * day)), "nobody ever said yes");
    }

    #[test]
    fn a_file_is_there_once_however_often_it_is_opened() {
        let mut kept = Kept::default();
        kept.at(Path::new("/a/one.epub")).reached = 0.5;
        assert_eq!(kept.at(Path::new("/a/one.epub")).reached, 0.5);
        assert_eq!(kept.files.len(), 1);
    }
}
