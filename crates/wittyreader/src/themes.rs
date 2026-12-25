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
    /// It is one the person brought or made: it can be saved as a file, and deleted.
    pub own: bool,
    /// What it was made from here, when it was made here.
    pub made: Option<Recipe>,
}

/// What the person chooses for a theme of their own. Everything else is worked out from it.
#[derive(Debug, Clone, PartialEq)]
pub struct Recipe {
    /// The page, as `#rrggbb`.
    pub page: String,
    /// The words on it.
    pub words: String,
    /// Buttons, and what is chosen.
    pub accent: String,
    /// How round corners are, from 0 to 24.
    pub corners: f64,
}

/// What a theme made here has at the start of its ID.
const MADE: &str = "custom-";
const BLACK: &str = "#000000";
const WHITE: &str = "#ffffff";
/// The least two colours have to differ for words to be read.
const READABLE: f64 = 4.5;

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

fn named(p: &ThemePackage, id: String) -> Named {
    let f = &p.theme;
    let recipe = || Recipe { page: f.seeds.bg.clone(), words: f.seeds.fg.clone(), accent: f.seeds.accent.clone(), corners: f.radius };
    Named { name: f.name.clone(), own: true, made: id.starts_with(MADE).then(recipe), id }
}

/// Every theme: those the app has, then those the person brought.
pub fn all(data: &Path) -> Vec<Named> {
    let built = themes::built_in_ids().filter_map(themes::built_in);
    let mut out: Vec<Named> = built.map(|t| Named { id: t.id().to_owned(), name: t.meta(0, 0).name, own: false, made: None }).collect();
    let mut own: Vec<Named> = std::fs::read_dir(folder(data))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|f| f.path().file_stem().map(|n| n.to_string_lossy().into_owned()))
        .filter_map(|id| package(data, &id).map(|p| named(&p, id)))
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

/// The red, green and blue of a colour written `#rrggbb`.
fn parts(hex: &str) -> [f64; 3] {
    let n = u32::from_str_radix(hex.trim_start_matches('#'), 16).unwrap_or_default().to_be_bytes();
    [n[1], n[2], n[3]].map(f64::from)
}

/// A colour with this much of another in it.
fn mixed(a: &str, b: &str, much: f64) -> String {
    let (a, b) = (parts(a), parts(b));
    let one = |i: usize| (a[i] + (b[i] - a[i]) * much).round().clamp(0.0, 255.0) as u8;
    format!("#{:02x}{:02x}{:02x}", one(0), one(1), one(2))
}

fn differ(a: &str, b: &str) -> f64 {
    themes::contrast_ratio(a, b).unwrap_or(1.0)
}

/// Whether a page is dark: white stands out on it more than black does.
fn is_dark(page: &str) -> bool {
    differ(page, WHITE) > differ(page, BLACK)
}

/// A colour that can be read on every one of these: itself, or as little nearer to the words as is needed.
fn readable(colour: &str, words: &str, on: &[&str]) -> String {
    let steps = (0..=20).map(|n| mixed(colour, words, f64::from(n) / 20.0));
    let fits = |c: &String| on.iter().all(|g| differ(c, g) >= READABLE);
    steps.into_iter().find(fits).unwrap_or_else(|| words.to_owned())
}

/// A whole theme from what the person chose. Panels, fields and quieter words lie between the page and its words.
fn cooked(name: &str, r: &Recipe) -> Result<ThemePackage, String> {
    let dark = is_dark(&r.page);
    // Where the words can only just be read on the page, panels move away from them instead.
    let toward = match differ(&r.page, &r.words) {
        plenty if plenty >= 7.0 => r.words.as_str(),
        _ if differ(&r.words, BLACK) > differ(&r.page, BLACK) => BLACK,
        _ => WHITE,
    };
    let [bg2, bg3, bg4] = [0.04, 0.08, 0.15].map(|much| mixed(&r.page, toward, much));
    let on = [r.page.as_str(), &bg2, &bg3];
    let quiet = |much: f64| readable(&mixed(&r.words, &r.page, much), &r.words, &on);
    let [danger, ok, warn] = if dark { ["#ff8a80", "#6fd08c", "#f2c14e"] } else { ["#b3261e", "#1b6e3c", "#7a5200"] };
    let seeds = themes::Seeds {
        bg: r.page.clone(),
        fg: r.words.clone(),
        fg2: quiet(0.25),
        fg3: quiet(0.4),
        accent: r.accent.clone(),
        danger: readable(danger, &r.words, &on),
        ok: readable(ok, &r.words, &on),
        warn: readable(warn, &r.words, &on),
        bg2,
        bg3,
        bg4,
    };
    let scheme = if dark { themes::Scheme::Dark } else { themes::Scheme::Light };
    let made = themes::Made { name: name.to_owned(), scheme, seeds, overrides: Default::default(), radius: r.corners };
    let theme = themes::make(&made).map_err(|e| format!("This theme can't be made: {e}"))?;
    ThemePackage::new(theme, Default::default()).map_err(|e| format!("This theme can't be made: {e}"))
}

fn put(data: &Path, p: &ThemePackage) -> Result<String, String> {
    let bytes = p.write().map_err(|e| format!("The theme can't be kept: {e}"))?;
    std::fs::create_dir_all(folder(data)).map_err(|e| format!("The theme can't be kept: {e}"))?;
    let file = folder(data).join(format!("{}.zip", p.theme.id));
    witty_app::paths::write(&file, &bytes).map_err(|e| format!("The theme can't be kept: {e}"))?;
    Ok(p.theme.id.clone())
}

/// A name no other theme has: this one, or with a number after it.
fn free(data: &Path, name: &str, but: &str) -> Result<String, String> {
    let there: Vec<Named> = all(data).into_iter().filter(|t| t.id != but).collect();
    let taken = |name: &str| {
        let recipe = Recipe { page: "#000000".into(), words: "#ffffff".into(), accent: "#ffffff".into(), corners: 0.0 };
        cooked(name, &recipe).map(|p| there.iter().any(|t| t.id == p.theme.id || t.name.eq_ignore_ascii_case(name)))
    };
    if !taken(name)? {
        return Ok(name.to_owned());
    }
    let short: String = name.chars().take(themes::MADE_NAME - 4).collect();
    for n in 2..1000 {
        let name = format!("{} {n}", short.trim());
        if !taken(&name)? {
            return Ok(name);
        }
    }
    Err("There are too many themes of that name.".into())
}

/// Makes a theme that starts as the one the app wears, and gives its ID.
pub fn begin(data: &Path, worn: &Theme) -> Result<String, String> {
    let hex = |token: &str| {
        let [r, g, b, _] = worn.colour(token).parts();
        format!("#{r:02x}{g:02x}{b:02x}")
    };
    let recipe = Recipe { page: hex("bg"), words: hex("fg"), accent: hex("accent"), corners: 10.0 };
    put(data, &cooked(&free(data, "My theme", "")?, &recipe)?)
}

/// Changes one thing of a theme made here. It gives its ID, which goes with its name, and something to say.
pub fn alter(data: &Path, id: &str, what: &str, value: &str) -> Result<(String, String), String> {
    let there = package(data, id).map(|p| named(&p, id.to_owned())).ok_or("That theme isn't there any more.")?;
    let (Some(mut r), mut name) = (there.made, there.name) else { return Err("This theme wasn't made here.".into()) };
    let mut said = String::new();
    let colour = || Some(value.to_lowercase()).filter(|v| themes::is_plain_hex(v)).ok_or("A color is # and six letters or numbers.");
    match what {
        "name" if value.trim().is_empty() => return Err("A theme needs a name.".into()),
        "name" => name = free(data, value.trim(), id)?,
        "page" => {
            r.page = colour()?;
            // Words nobody could read any more change with the page.
            if differ(&r.page, &r.words) < READABLE {
                // Soft ones first. On every colour either white or black can be read.
                let fits = |w: &&str| differ(&r.page, w) >= READABLE;
                r.words = ["#f4f4f6", "#1b1b1f", WHITE, BLACK].into_iter().find(fits).unwrap_or(BLACK).into();
                said = "The words changed too, so they can be read on this page.".into();
            }
        }
        "words" => {
            r.words = colour()?;
            if differ(&r.page, &r.words) < READABLE {
                return Err("Words of that color can't be read on this page. Choose one that differs more from it.".into());
            }
        }
        "accent" => r.accent = colour()?,
        "corners" => r.corners = value.parse::<f64>().map_err(|e| e.to_string())?.clamp(0.0, themes::MADE_RADIUS),
        _ => return Err(format!("A theme has no {what}.")),
    }
    let new = put(data, &cooked(&name, &r)?)?;
    if new != id {
        remove(data, id)?;
    }
    Ok((new, said))
}

/// A theme of the person's as the ZIP that [`bring`] takes in, and its name.
pub fn packed(data: &Path, id: &str) -> Option<(String, Vec<u8>)> {
    let p = package(data, id)?;
    std::fs::read(folder(data).join(format!("{id}.zip"))).ok().map(|bytes| (p.theme.name, bytes))
}

/// Deletes a theme of the person's.
pub fn remove(data: &Path, id: &str) -> Result<(), String> {
    if !themes::valid_id(id) {
        return Err("That isn't a theme of yours.".into());
    }
    std::fs::remove_file(folder(data).join(format!("{id}.zip"))).map_err(|e| format!("The theme can't be deleted: {e}"))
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_theme_made_here_can_be_read_and_comes_back_from_its_file() {
        let data = std::env::temp_dir().join(format!("wittyreader-themes-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&data);
        let worn = Theme::named("default").expect("the app's own");
        let first = begin(&data, &worn).expect("made");
        let second = begin(&data, &worn).expect("made again");
        assert_ne!(first, second, "one is never written over by the next");
        // Whatever the page is, its words can be read.
        for page in ["#ffffff", "#000000", "#808080", "#ff0000", "#10243f", "#ffe9a8"] {
            let (id, _) = alter(&data, &first, "page", page).expect("a page");
            let p = package(&data, &id).expect("kept");
            let bad = p.data().warnings();
            assert!(!bad.iter().any(|w| matches!(w.text.as_str(), "fg" | "danger" | "ok" | "warn")), "{page}: {bad:?}");
        }
        assert!(alter(&data, &first, "words", "#ffe9a8").is_err(), "words as light as the page are refused");
        assert!(alter(&data, &first, "accent", "red").is_err());
        let (named, _) = alter(&data, &first, "name", "Evening").expect("a name");
        assert_eq!((named.as_str(), package(&data, &first).is_none()), ("custom-evening", true));
        // Out as a file, away, and in again.
        let (name, bytes) = packed(&data, &named).expect("a file");
        remove(&data, &named).expect("deleted");
        let file = data.join("sent.zip");
        std::fs::write(&file, bytes).unwrap();
        assert_eq!((bring(&data, &file), name.as_str()), (Ok(named.clone()), "Evening"));
        let back = all(&data).into_iter().find(|t| t.id == named).expect("it is back");
        assert_eq!(back.made.expect("it can be changed on").page, "#ffe9a8");
        std::fs::remove_dir_all(&data).unwrap();
    }
}
