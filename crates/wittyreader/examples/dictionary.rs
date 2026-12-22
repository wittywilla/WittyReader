// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 WittyWilla and contributors

//! Makes the English dictionary of an Open English Wordnet that is on this computer:
//! `cargo run --release -p wittyreader --example dictionary -- <folder of its JSON files> <file of its licence and notices> <version> <output>`.
//! It downloads nothing. Put the output in `dictionaries` beside the app's modules.

use std::path::Path;
use wittyreader::dictionary::{Head, english, wordnet, write};

fn main() -> Result<(), String> {
    let given: Vec<String> = std::env::args().skip(1).collect();
    let [folder, notice, version, to] = given.as_slice() else {
        return Err("Say the folder of the JSON files, the file of the licence, the version and the output.".into());
    };
    let head = Head {
        language: "en".into(),
        name: "Open English Wordnet".into(),
        version: version.clone(),
        license: "CC-BY-4.0".into(),
        source: "https://en-word.net".into(),
        notice: std::fs::read_to_string(notice).map_err(|e| format!("{notice}: {e}"))?,
        endings: english(),
        doubles: true,
        ..Head::default()
    };
    let words = wordnet(Path::new(folder))?;
    let count = words.len();
    write(head, words, Path::new(to))?;
    println!("{count} words in {to}");
    Ok(())
}
