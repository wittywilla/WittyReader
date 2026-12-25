// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 WittyWilla and contributors

//! WittyReader: books, comics and papers from your own disk, read by the reader modules it is built with. It
//! holds nothing of any one of them: which files it reads, how a book is taken apart, notes and covers are
//! what each module in its folder says and does.

pub mod arrange;
pub mod chapter;
pub mod choices;
pub mod dictionary;
pub mod identity;
pub mod kept;
pub mod library;
pub mod notes;
pub mod pages;
pub mod reader;
pub mod server;
pub mod themes;
