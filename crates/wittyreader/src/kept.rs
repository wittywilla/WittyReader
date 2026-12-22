// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 WittyWilla and contributors

//! What the app itself keeps, beside what its modules keep: the files the person opened, what they took out of
//! the library, and how the app looks. It is one JSON file, `reader.json`, written whole.

use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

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
    /// The Look, by its ID.
    pub look: String,
    /// The theme, by its ID. Empty: the Look's own.
    pub theme: String,
    /// Light when the system is, whatever the theme.
    pub matches: bool,
    /// How large the words of a book are. 1 is usual.
    pub text_size: f32,
    /// The first start is done.
    pub welcomed: bool,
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
            look: "lumen".into(),
            theme: String::new(),
            matches: true,
            text_size: 1.0,
            welcomed: false,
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

    /// The file at a path, added when it isn't there.
    pub fn at(&mut self, path: &Path) -> &mut File {
        if let Some(i) = self.files.iter().position(|f| f.path == path) {
            return &mut self.files[i];
        }
        if self.files.len() >= MOST {
            let oldest = self.files.iter().enumerate().min_by_key(|(_, f)| f.opened.or(f.added)).map(|(i, _)| i);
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
    fn a_file_is_there_once_however_often_it_is_opened() {
        let mut kept = Kept::default();
        kept.at(Path::new("/a/one.epub")).reached = 0.5;
        assert_eq!(kept.at(Path::new("/a/one.epub")).reached, 0.5);
        assert_eq!(kept.files.len(), 1);
    }
}
