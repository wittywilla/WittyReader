// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 WittyWilla and contributors

//! Makes the English dictionary that comes with the app from the release `dictionaries/SOURCE` names, which is
//! already on this computer: `cargo run --release -p wittyreader --example dictionary -- <its zip> [<output>]`.
//! It downloads nothing, and takes no other file than the one whose SHA-256 is written there.

use sha2::{Digest, Sha256};
use std::{
    io::{Cursor, Read},
    path::PathBuf,
};
use wittyreader::dictionary::{Head, english, wordnet, write};

/// Where the release is from, and which bytes it is.
const SOURCE: &str = include_str!("../../../dictionaries/SOURCE");
/// Whom it is by, and its terms.
const NOTICE: &str = include_str!("../../../dictionaries/NOTICE");
/// The most one of its files may be.
const MOST: u64 = 32 << 20;

fn said(name: &str) -> Result<&'static str, String> {
    let line = SOURCE.lines().find_map(|l| l.strip_prefix(name)?.strip_prefix(' '));
    line.map(str::trim).ok_or_else(|| format!("dictionaries/SOURCE doesn't say its {name}."))
}

/// The JSON files of the release, each with its name.
fn files(zip: &[u8]) -> Result<Vec<(String, Vec<u8>)>, String> {
    let bad = |e: &dyn std::fmt::Display| format!("The release can't be unpacked: {e}");
    let hash: String = Sha256::digest(zip).iter().map(|b| format!("{b:02x}")).collect();
    if hash != said("sha256")? {
        return Err(format!("That isn't the release dictionaries/SOURCE names: its SHA-256 is {hash}."));
    }
    let mut zip = zip::ZipArchive::new(Cursor::new(zip)).map_err(|e| bad(&e))?;
    let mut out = Vec::new();
    for n in 0..zip.len() {
        let file = zip.by_index(n).map_err(|e| bad(&e))?;
        // Nothing is written to disk: of its path only the name counts.
        let path = file.name().map_err(|e| bad(&e))?;
        let name = path.rsplit('/').next().unwrap_or_default().to_owned();
        if !name.ends_with(".json") {
            continue;
        }
        let mut bytes = Vec::new();
        file.take(MOST).read_to_end(&mut bytes).map_err(|e| bad(&e))?;
        out.push((name, bytes));
    }
    // In the same order every time, so that the same release makes the same file.
    out.sort();
    Ok(out)
}

fn main() -> Result<(), String> {
    let mut given = std::env::args_os().skip(1).map(PathBuf::from);
    let zip = given.next().ok_or("Say where the release's zip is.")?;
    let to = given.next().unwrap_or_else(|| PathBuf::from("dictionaries/en.wittydict"));
    let zip = std::fs::read(&zip).map_err(|e| format!("{}: {e}", zip.display()))?;
    let head = Head {
        language: "en".into(),
        name: "Open English Wordnet".into(),
        version: said("edition")?.into(),
        license: said("licence")?.into(),
        source: said("address")?.into(),
        notice: NOTICE.into(),
        endings: english(),
        doubles: true,
        ..Head::default()
    };
    let words = wordnet(files(&zip)?)?;
    let count = words.len();
    write(head, words, &to)?;
    let size = std::fs::metadata(&to).map_err(|e| e.to_string())?.len();
    println!("{count} words in {} ({size} bytes)", to.display());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn another_file_than_the_release_is_refused() {
        assert!(files(b"not that release").unwrap_err().contains("SHA-256"));
        assert_eq!(said("edition").unwrap(), "2026");
    }
}
