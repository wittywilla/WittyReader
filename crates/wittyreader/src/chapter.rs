// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 WittyWilla and contributors

//! What the app reads of a chapter beside what is drawn of it: how many letters it has, for the time that is
//! left, and the words of a footnote, to show them over the page. Only words are taken out of it: nothing in
//! it is run, and no address in it is used.

use html5ever::tendril::StrTendril;
use html5ever::tokenizer::{BufferQueue, Tag, TagKind, Token, TokenSink, TokenSinkResult, Tokenizer, TokenizerOpts, states::RawKind};
use std::cell::RefCell;

/// The most of a chapter that is read, in bytes.
const MOST: usize = 8 << 20;
/// The most letters of a footnote that are shown.
const LONGEST: usize = 4000;
/// How deep elements are followed: a chapter that nests further is broken or hostile.
const DEEPEST: usize = 256;

/// The elements that end a line of words.
const BLOCKS: [&str; 16] =
    ["p", "div", "li", "aside", "section", "article", "td", "dd", "dt", "blockquote", "body", "h1", "h2", "h3", "h4", "br"];
/// Those that are never closed.
const VOID: [&str; 8] = ["br", "hr", "img", "meta", "link", "input", "wbr", "source"];

struct Open {
    name: String,
    from: usize,
    wanted: bool,
    note: bool,
}

#[derive(Default)]
struct Read {
    words: String,
    open: Vec<Open>,
    hidden: usize,
    anchor: String,
    /// The words of the element that has the anchor, and of the block around it, and whether either says it is
    /// a note.
    found: Option<(usize, usize, bool)>,
    around: Option<(usize, bool)>,
    block: Option<(usize, usize)>,
}

fn attribute<'t>(tag: &'t Tag, name: &str) -> Option<&'t str> {
    tag.attrs.iter().find(|a| a.name.local.rsplit(':').next() == Some(name)).map(|a| &*a.value)
}

fn noteish(tag: &Tag) -> bool {
    ["type", "role", "class"]
        .iter()
        .filter_map(|n| attribute(tag, n))
        .any(|v| v.split_ascii_whitespace().any(|w| w.to_ascii_lowercase().contains("footnote") || w.to_ascii_lowercase().contains("endnote")))
}

impl Read {
    fn tag(&mut self, tag: &Tag) -> TokenSinkResult<()> {
        let name = &*tag.name;
        let opens = tag.kind == TagKind::StartTag;
        if matches!(name, "style" | "script" | "title") {
            if !opens {
                self.hidden = self.hidden.saturating_sub(1);
            } else if !tag.self_closing {
                self.hidden += 1;
                return TokenSinkResult::RawData(if name == "script" { RawKind::ScriptData } else { RawKind::Rawtext });
            }
        }
        if BLOCKS.contains(&name) && !self.words.ends_with('\n') && !self.words.is_empty() {
            self.words.push('\n');
        }
        if opens {
            let wanted = !self.anchor.is_empty()
                && self.found.is_none()
                && [attribute(tag, "id"), attribute(tag, "name")].contains(&Some(self.anchor.as_str()));
            let open = Open { name: name.to_owned(), from: self.words.len(), wanted, note: noteish(tag) };
            if tag.self_closing || VOID.contains(&name) {
                if open.wanted {
                    self.open.push(open);
                    self.close(self.open.len() - 1);
                }
            } else if self.open.len() < DEEPEST {
                self.open.push(open);
            }
        } else if let Some(at) = self.open.iter().rposition(|o| o.name == name) {
            while self.open.len() > at {
                self.close(self.open.len() - 1);
            }
        }
        TokenSinkResult::Continue
    }

    fn close(&mut self, at: usize) {
        let o = self.open.remove(at);
        let to = self.words.len();
        if o.wanted {
            let note = o.note || self.open.iter().any(|p| p.note);
            self.found = Some((o.from, to, note));
        }
        // The first block that closes after the anchor was found, and that had it in it.
        if let Some((from, _, note)) = self.found
            && self.around.is_none()
            && BLOCKS.contains(&o.name.as_str())
            && o.from <= from
        {
            self.around = Some((o.from, note || o.note));
            self.block = Some((o.from, to));
        }
    }
}

#[derive(Default)]
struct Sink(RefCell<Read>);

impl TokenSink for Sink {
    type Handle = ();

    fn process_token(&self, token: Token, _: u64) -> TokenSinkResult<()> {
        let mut r = self.0.borrow_mut();
        match token {
            Token::CharacterTokens(t) if r.hidden == 0 && r.words.len() < MOST => r.words.push_str(&t),
            Token::TagToken(t) => return r.tag(&t),
            _ => {}
        }
        TokenSinkResult::Continue
    }
}

fn read(html: &str, anchor: &str) -> Read {
    let mut end = html.len().min(MOST);
    while !html.is_char_boundary(end) {
        end -= 1;
    }
    let sink = Sink(RefCell::new(Read { anchor: anchor.to_owned(), ..Read::default() }));
    let tokens = Tokenizer::new(sink, TokenizerOpts::default());
    let input = BufferQueue::default();
    input.push_back(StrTendril::from_slice(&html[..end]));
    let _ = tokens.feed(&input);
    tokens.end();
    let mut read = std::mem::take(&mut *tokens.sink.0.borrow_mut());
    while !read.open.is_empty() {
        read.close(read.open.len() - 1);
    }
    read
}

fn tidy(words: &str) -> String {
    words.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// How many letters of words a chapter has.
pub fn letters(html: &str) -> usize {
    tidy(&read(html, "").words).chars().count()
}

/// A place a link leads to: its words, and whether the book says it is a note.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    /// What is written there.
    pub words: String,
    /// It says it is a footnote or an endnote.
    pub note: bool,
}

/// What is at a place of a chapter, by the name a link gives it. None: there is no such place, or no words.
pub fn at(html: &str, anchor: &str) -> Option<Place> {
    let read = read(html, anchor);
    let (from, to, mut note) = read.found?;
    let mut words = tidy(read.words.get(from..to)?);
    // A mark that only holds the place: what is meant is the line it stands in.
    if words.chars().count() < 4
        && let Some((from, to)) = read.block
    {
        words = tidy(read.words.get(from..to)?);
        note |= read.around.is_some_and(|(_, n)| n);
    }
    let words: String = words.chars().take(LONGEST).collect();
    (!words.is_empty()).then_some(Place { words, note })
}

/// Whether the words of a link are those a note is marked with: a number, a star, a dagger, a letter.
pub fn note_mark(words: &str) -> bool {
    let words = words.trim().trim_start_matches(['[', '(']).trim_end_matches([']', ')']);
    let n = words.chars().count();
    (1..=3).contains(&n) && words.chars().all(|c| c.is_ascii_digit() || matches!(c, '*' | '†' | '‡' | '§' | '¶'))
}

#[cfg(test)]
mod tests {
    use super::*;

    const CHAPTER: &str = "<html><head><title>No</title></head><body><p>The lamp<a href='#n1'>1</a> burned.</p><aside epub:type='footnote' id='n1'><p>A made-up <b>note</b>.</p></aside><p><a id='n2'></a>Held by a mark.</p><script>no()</script></body></html>";

    #[test]
    fn a_note_is_its_words_and_says_what_it_is() {
        assert_eq!(at(CHAPTER, "n1"), Some(Place { words: "A made-up note.".into(), note: true }));
        assert_eq!(at(CHAPTER, "n2"), Some(Place { words: "Held by a mark.".into(), note: false }));
        assert_eq!(at(CHAPTER, "nowhere"), None);
        assert!(note_mark("12") && note_mark("[3]") && note_mark("*") && !note_mark("Chapter 2") && !note_mark(""));
    }

    #[test]
    fn letters_are_those_of_the_words_and_hostile_pages_do_no_harm() {
        assert_eq!(letters("<p>one two</p><style>p{}</style>"), 7);
        let deep = "<div>".repeat(100_000) + "x";
        assert_eq!(letters(&deep), 1);
        assert_eq!(at("<p id=a>", "a"), None);
    }
}
