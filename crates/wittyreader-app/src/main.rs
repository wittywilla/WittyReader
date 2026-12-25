// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 WittyWilla and contributors

//! WittyReader: the app. `wittyreader [files and folders]` opens its window, or hands them to the one that is
//! open already. `wittyreader --check` opens none: it starts the readers, says how each one is, and ends.

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod artwork;
mod check;
mod ink;
mod logs;
mod parts;
mod reading;
mod voice;
mod window;
mod work;

use std::path::{Path, PathBuf};
use witty_shell::Options;
use wittyreader::kept::Kept;

/// The app's ID on every system.
const ID: &str = "com.wittywilla.wittyreader";
/// What it is called.
const NAME: &str = "WittyReader";

/// The folder of the modules that come with the app: beside the program, or in a Mac app's resources.
fn modules() -> PathBuf {
    if let Some(own) = std::env::var_os("WITTYREADER_MODULES").map(PathBuf::from).filter(|p| p.is_absolute()) {
        return own;
    }
    let program = std::env::current_exe().and_then(|p| p.canonicalize()).unwrap_or_default();
    let beside = program.parent().unwrap_or(Path::new("."));
    let resources = beside.join("../Resources/modules");
    if cfg!(target_os = "macos") && resources.is_dir() { resources } else { beside.join("modules") }
}

fn main() {
    if std::env::args_os().nth(1).is_some_and(|a| a == "--check") {
        std::process::exit(check::run(&modules()));
    }
    let Some(data) = witty_app::paths::data(ID, NAME) else {
        eprintln!("The system doesn't say where your files are, so the app can't keep anything.");
        std::process::exit(1);
    };
    if let Err(e) = std::fs::create_dir_all(&data) {
        eprintln!("The app can't keep its things in {}: {e}", data.display());
        std::process::exit(1);
    }
    let given: Vec<String> = witty_shell::arguments().iter().map(|p| witty_shell::address(p)).collect();
    if witty_shell::handed_over(&data, &given, witty_shell::opened) {
        return;
    }
    logs::keep(&data);
    let window = Kept::read_only(&data).window;
    let options = Options {
        // Shift with Space turns back, which only an app that gets every key is told.
        own_keys: true,
        size: Some(window.map_or((1180.0, 780.0), |w| w.size)),
        position: window.and_then(|w| w.position),
        fullscreen: window.is_some_and(|w| w.fullscreen),
        own_frame: false,
    };
    let modules = modules();
    let ran = witty_shell::run(NAME, options, move |waker| Box::new(window::Window::new(modules, data, waker)));
    if let Err(e) = ran {
        log::error!("The window can't open: {e}");
        eprintln!("The window can't open: {e}");
        std::process::exit(1);
    }
}
