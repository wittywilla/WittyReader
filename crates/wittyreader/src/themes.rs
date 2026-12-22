// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 WittyWilla and contributors

//! How the app looks: its Look, its theme, and the themes the person brought.

use crate::kept::Kept;
use std::path::{Path, PathBuf};
use witty_screens::{
    catalogue,
    scene::Theme,
    themes::{self, ThemePackage},
};

/// The largest theme that is read.
const LARGEST: u64 = 32 << 20;

/// A theme that can be chosen.
#[derive(Debug, Clone, PartialEq)]
pub struct Named {
    /// Its ID.
    pub id: String,
    /// What it is called.
    pub name: String,
}

fn folder(data: &Path) -> PathBuf {
    data.join("themes")
}

fn package(data: &Path, id: &str) -> Option<ThemePackage> {
    if !themes::valid_id(id) {
        return None;
    }
    let file = folder(data).join(format!("{id}.zip"));
    let bytes = std::fs::metadata(&file).ok().filter(|m| m.len() <= LARGEST).and_then(|_| std::fs::read(&file).ok())?;
    ThemePackage::read(&bytes, &format!("{id}.zip")).ok()
}

/// Every theme: those the app has, then those the person brought.
pub fn all(data: &Path) -> Vec<Named> {
    let built = themes::built_in_ids().filter_map(themes::built_in);
    let mut out: Vec<Named> = built.map(|t| Named { id: t.id().to_owned(), name: t.meta(0, 0).name }).collect();
    let mut own: Vec<Named> = std::fs::read_dir(folder(data))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|f| f.path().file_stem().map(|n| n.to_string_lossy().into_owned()))
        .filter_map(|id| package(data, &id).map(|p| Named { name: p.data().meta(0, 0).name, id }))
        .collect();
    own.sort_by(|a, b| a.name.cmp(&b.name));
    out.extend(own);
    out
}

/// Takes in a theme from a ZIP, and gives its ID. Only what sets colours, sizes and letters is in one.
pub fn bring(data: &Path, file: &Path) -> Result<String, String> {
    let big = std::fs::metadata(file).map_err(|e| format!("The theme can't be read: {e}"))?.len() > LARGEST;
    if big {
        return Err("That file is too big to be a theme.".into());
    }
    let bytes = std::fs::read(file).map_err(|e| format!("The theme can't be read: {e}"))?;
    let name = file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let theme = ThemePackage::read(&bytes, &name).map_err(|e| format!("This theme can't be used: {e}"))?;
    let id = theme.data().id().to_owned();
    if themes::is_built_in(&id) || !themes::valid_id(&id) {
        return Err("This theme has the name of one the app comes with. Give it another ID.".into());
    }
    std::fs::create_dir_all(folder(data)).map_err(|e| format!("The theme can't be kept: {e}"))?;
    witty_app::paths::write(&folder(data).join(format!("{id}.zip")), &bytes).map_err(|e| format!("The theme can't be kept: {e}"))?;
    Ok(id)
}

/// Whether a theme is dark.
pub fn dark(theme: &Theme) -> bool {
    let [r, g, b, _] = theme.colour("bg").parts().map(u32::from);
    r * 3 + g * 6 + b < 1280
}

/// The theme the app wears now. `light` is what the system is set to.
pub fn worn(data: &Path, kept: &Kept, light: bool) -> Theme {
    let of_look = || catalogue::experience(&kept.look).map(|l| l.theme.clone()).unwrap_or_default();
    let id = if kept.theme.is_empty() { of_look() } else { kept.theme.clone() };
    let theme = Theme::named(&id).or_else(|| package(data, &id).map(|p| Theme::of(&p.data())));
    let theme = theme.or_else(|| Theme::named("default"));
    match theme {
        Some(theme) if !kept.matches || dark(&theme) != light => theme,
        other => Theme::named(if light { "light" } else { "default" }).or(other).expect("the app comes with its themes"),
    }
}
