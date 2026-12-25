// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 WittyWilla and contributors

//! Whether the app as it was built starts, asked without a window: every reader beside it is started and asked
//! for its books. Nothing of the person's is read or written.

use std::path::Path;
use wittyreader::library::Library;

/// Prints how each reader is and gives the program's exit code: 0 when all of them answer.
pub fn run(modules: &Path) -> i32 {
    let data = std::env::temp_dir().join(format!("wittyreader-check-{}", std::process::id()));
    let code = match tokio::runtime::Runtime::new() {
        Ok(runtime) => runtime.block_on(start(modules, &data)),
        Err(e) => {
            println!("It can't start: {e}");
            1
        }
    };
    drop(std::fs::remove_dir_all(data));
    code
}

async fn start(modules: &Path, data: &Path) -> i32 {
    let (library, notes) = match tokio::task::block_in_place(|| Library::start(modules, data)) {
        Ok(started) => started,
        Err(e) => {
            println!("It can't start: {e}");
            return 1;
        }
    };
    let mut wrong = notes.len();
    for note in notes {
        println!("{note}");
    }
    for module in library.reader().modules() {
        match module.entries().await {
            Ok(_) => println!("{} answers", module.name()),
            Err(p) => {
                println!("{} doesn't answer: {}", module.name(), p.detail);
                wrong += 1;
            }
        }
    }
    if library.reader().modules().is_empty() {
        println!("No reader is beside the app.");
        wrong += 1;
    }
    library.stop().await;
    i32::from(wrong > 0)
}
