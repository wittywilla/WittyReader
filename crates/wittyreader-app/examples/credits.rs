// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 WittyWilla and contributors

//! Writes what the app is made with, and every licence: `cargo run --example credits -- <folder>`. One with no
//! licence text stops it, so the app never ships without.

use std::path::Path;
use witty_credits::{Collect, Credits, Policy, Why};
use wittyreader::dictionary::Dictionaries;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let folder = std::env::args_os().nth(1).ok_or("give the folder to write to")?;
    let manifest_path = concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml").into();
    let mut credits = Credits::collect(&Collect { manifest_path, ..Collect::default() })?;
    let missing: Vec<String> =
        credits.check(&Policy::default()).problems.iter().filter(|p| p.why == Why::NoText).map(ToString::to_string).collect();
    if !missing.is_empty() {
        return Err(missing.join("\n").into());
    }
    // The dictionaries that come with the app aren't crates.
    let dictionaries = Dictionaries::of(&[Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dictionaries")]).credits();
    if dictionaries.is_empty() {
        return Err("the dictionary that comes with the app can't be read".into());
    }
    credits.entries.extend(dictionaries);
    credits.write(folder.as_ref())?;
    Ok(())
}
