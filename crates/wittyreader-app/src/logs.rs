// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 WittyWilla and contributors

//! The app's log: one file in its folder, `reader.log`, that starts anew when it is large. It never leaves the
//! device.

use std::{fs::File, io::Write, path::Path, sync::Mutex};

/// Past this many bytes the log of the last start is thrown away.
const MOST: u64 = 1 << 20;

struct Log(Mutex<File>);

impl log::Log for Log {
    fn enabled(&self, about: &log::Metadata<'_>) -> bool {
        // The libraries' own chatter is only worth reading when it is a warning.
        about.level() <= if about.target().starts_with("witty") { log::Level::Info } else { log::Level::Warn }
    }

    fn log(&self, record: &log::Record<'_>) {
        if self.enabled(record.metadata()) {
            let mut file = self.0.lock().unwrap_or_else(|p| p.into_inner());
            // A log that can't be written has nobody to tell.
            let _ = writeln!(file, "{} {}: {}", record.level(), record.target(), record.args());
        }
    }

    fn flush(&self) {
        let _ = self.0.lock().unwrap_or_else(|p| p.into_inner()).flush();
    }
}

/// Keeps the log from now on.
pub fn keep(data: &Path) {
    let path = data.join("reader.log");
    let long = std::fs::metadata(&path).is_ok_and(|m| m.len() > MOST);
    let file = File::options().create(true).write(true).append(!long).truncate(long).open(path);
    if let Ok(file) = file
        && log::set_boxed_logger(Box::new(Log(Mutex::new(file)))).is_ok()
    {
        log::set_max_level(log::LevelFilter::Info);
    }
}
