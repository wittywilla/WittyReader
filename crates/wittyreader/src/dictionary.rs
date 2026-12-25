// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 WittyWilla and contributors

//! Dictionaries: what a word of a book means, looked up on this device. Each language is a file of its own, with
//! its own licence and notice in it, so another language is another file and nothing else. Only the part of a
//! file that has the word is read, when it is looked up; nothing stays in memory after it.
//!
//! A file begins with [`MAGIC`] and the length of its [`Head`], which is JSON. Then come the words, in the order of
//! their keys, in blocks that are compressed one by one (zlib, which has a checksum): a block is a JSON record on
//! each line. At the end is a compressed list of the blocks (the first key, where it is, how long), and in the last
//! sixteen bytes where that list is and how long. [`write`] makes one, and [`wordnet`] reads the words of an Open
//! English Wordnet. The English one that comes with the app is in `dictionaries`, with where it is from.

use miniz_oxide::{deflate::compress_to_vec_zlib, inflate::decompress_to_vec_zlib_with_limit};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    fs::File,
    io::{Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
};
use witty_credits::{Entry as Credit, Kind};

/// What a dictionary begins with.
pub const MAGIC: &[u8; 8] = b"WITTYDIC";
/// The ending of a dictionary's file.
pub const ENDING: &str = "wittydict";
/// The version of the format.
const FORMAT: u32 = 1;
/// How many bytes of records a block has, before it is compressed. A look-up reads one or two of them.
const BLOCK: usize = 64 << 10;
/// The most that is taken from a file at once, so that a broken one can't fill the memory.
const MOST: usize = 16 << 20;
/// The most words that are looked up together: longer than that isn't a word or a saying.
const LONGEST: usize = 6;
/// The most letters they have together.
const LETTERS: usize = 100;
/// The most entries a look-up gives.
const ENTRIES: usize = 8;

/// What a dictionary says of itself.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Head {
    /// The version of the format: 1.
    pub format: u32,
    /// The language of its words, such as `en`.
    pub language: String,
    /// What it is called.
    pub name: String,
    /// Which one of that name.
    pub version: String,
    /// Its licence, an SPDX expression.
    pub license: String,
    /// Where it comes from.
    pub source: String,
    /// Its licence and notices in full.
    pub notice: String,
    /// The endings words take in this language, what the base form has in their place, and the word classes that
    /// take it, with spaces between them. The words that change in another way are in the dictionary itself.
    pub endings: Vec<(String, String, String)>,
    /// A letter that is doubled before an ending is single in the base form, as in English.
    pub doubles: bool,
}

/// One meaning of a word.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Meaning {
    /// Its word class, in words: `noun`, `verb`.
    #[serde(rename = "c", default)]
    pub class: String,
    /// What it means.
    #[serde(rename = "d", default)]
    pub text: String,
    /// How it is used.
    #[serde(rename = "e", default, skip_serializing_if = "Vec::is_empty")]
    pub examples: Vec<String>,
    /// Other words for it.
    #[serde(rename = "s", default, skip_serializing_if = "Vec::is_empty")]
    pub same: Vec<String>,
}

/// A word and its meanings.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Word {
    /// How it is written.
    #[serde(rename = "w")]
    pub word: String,
    /// Its meanings, the usual one first.
    #[serde(rename = "m", default, skip_serializing_if = "Vec::is_empty")]
    pub meanings: Vec<Meaning>,
    /// Its other forms that no ending explains, such as `went` for `go`. In a file they are records of their own.
    #[serde(skip)]
    pub forms: Vec<String>,
}

/// What a file has under one key.
#[derive(Default, Serialize, Deserialize)]
struct Record {
    #[serde(rename = "k")]
    key: String,
    /// The words that are written like this, but for their capitals.
    #[serde(rename = "w", default, skip_serializing_if = "Vec::is_empty")]
    words: Vec<Word>,
    /// The keys of the words this is a form of.
    #[serde(rename = "f", default, skip_serializing_if = "BTreeSet::is_empty")]
    form_of: BTreeSet<String>,
}

/// What was found.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Found {
    /// The words, the one that was marked first, then its base forms.
    pub words: Vec<Word>,
    /// The dictionary they are from, and its licence.
    pub from: String,
}

/// A word as it is looked up: small letters, straight apostrophes, single spaces, and nothing around it.
fn key(word: &str) -> String {
    let word: String = word.chars().map(|c| if matches!(c, '’' | '‘' | 'ʼ') { '\'' } else { c }).filter(|c| *c != '\u{ad}').collect();
    let word = word.trim_matches(|c: char| !c.is_alphanumeric()).to_lowercase();
    word.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn wrong(e: impl std::fmt::Display) -> String {
    format!("The dictionary can't be read: {e}")
}

fn number(bytes: &[u8]) -> u64 {
    bytes.iter().rev().fold(0, |n, b| n << 8 | u64::from(*b))
}

/// A dictionary that is there. Its file is only open while a word is looked up.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Book {
    file: PathBuf,
    head: Head,
}

impl Book {
    fn of(path: &Path) -> Result<Self, String> {
        let mut file = File::open(path).map_err(wrong)?;
        let mut start = [0; 12];
        file.read_exact(&mut start).map_err(wrong)?;
        let long = number(&start[8..]) as usize;
        if start[..8] != *MAGIC || long > MOST {
            return Err(wrong("it isn't one"));
        }
        let mut head = vec![0; long];
        file.read_exact(&mut head).map_err(wrong)?;
        let head: Head = serde_json::from_slice(&head).map_err(wrong)?;
        if head.format != FORMAT || head.language.is_empty() {
            return Err(wrong("it is made for another version of the app"));
        }
        // The list of blocks ends where the last sixteen bytes begin: a file that was cut short doesn't.
        let (at, list) = Self::end(&mut file)?;
        let long = file.metadata().map_err(wrong)?.len();
        if at.checked_add(list).and_then(|n| n.checked_add(16)) != Some(long) {
            return Err(wrong("it is damaged"));
        }
        Ok(Self { file: path.to_owned(), head })
    }

    fn part(file: &mut File, at: u64, long: u64) -> Result<Vec<u8>, String> {
        let long = usize::try_from(long).ok().filter(|l| *l <= MOST).ok_or_else(|| wrong("it is damaged"))?;
        let mut bytes = vec![0; long];
        file.seek(SeekFrom::Start(at)).and_then(|_| file.read_exact(&mut bytes)).map_err(wrong)?;
        decompress_to_vec_zlib_with_limit(&bytes, MOST).map_err(|_| wrong("it is damaged"))
    }

    /// Where the list of blocks is, and how long.
    fn end(file: &mut File) -> Result<(u64, u64), String> {
        let mut end = [0; 16];
        file.seek(SeekFrom::End(-16)).and_then(|_| file.read_exact(&mut end)).map_err(wrong)?;
        Ok((number(&end[..8]), number(&end[8..])))
    }

    /// Has a dictionary open for a look-up.
    fn open(&self) -> Result<Open, String> {
        let mut file = File::open(&self.file).map_err(wrong)?;
        let (at, long) = Self::end(&mut file)?;
        let list = Self::part(&mut file, at, long)?;
        Ok(Open { file, blocks: serde_json::from_slice(&list).map_err(wrong)?, last: None })
    }

    /// The keys a word may have, the one it is written with first, each with the word classes that make such a
    /// form of it. The one as it is written has none: every class counts.
    fn bases(&self, key: &str) -> Vec<(String, String)> {
        let mut out = vec![(key.to_owned(), String::new())];
        let mut add = |k: String, classes: &str| {
            if k.chars().count() < 2 || k == key {
                return;
            }
            match out.iter_mut().find(|(o, _)| *o == k) {
                Some((_, all)) => *all = format!("{all} {classes}"),
                None => out.push((k, classes.to_owned())),
            }
        };
        for (ending, base, classes) in &self.head.endings {
            // Only what a word ends in changes: a saying is looked up as it is.
            let Some(stem) = key.strip_suffix(ending.as_str()).filter(|s| !s.is_empty() && !key.contains(' ')) else { continue };
            add(format!("{stem}{base}"), classes);
            let mut back = stem.chars().rev();
            if let (true, Some(a), Some(b)) = (self.head.doubles && base.is_empty(), back.next(), back.next())
                && a == b
                && !"aeiou".contains(a)
            {
                add(stem[..stem.len() - a.len_utf8()].to_owned(), classes);
            }
        }
        out
    }

    fn look(&self, word: &str) -> Result<Vec<Word>, String> {
        let mut open = self.open()?;
        let mut out: Vec<Word> = Vec::new();
        let mut add = |words: Vec<Word>| {
            for w in words {
                if out.len() < ENTRIES && !out.iter().any(|o| o.word == w.word) {
                    out.push(w);
                }
            }
        };
        let written = word.trim_matches(|c: char| !c.is_alphanumeric());
        for (k, classes) in self.bases(&key(word)) {
            let Some(mut record) = open.record(&k)? else { continue };
            if classes.is_empty() {
                // As it is written first, then in small letters.
                record.words.sort_by_cached_key(|w| (w.word != written, w.word != w.word.to_lowercase()));
                add(record.words);
                for of in record.form_of {
                    add(open.record(&of)?.map(|r| r.words).unwrap_or_default());
                }
            } else {
                // Only what can end like that: the `er` of `water` doesn't make it more of some noun.
                for w in &mut record.words {
                    w.meanings.retain(|m| classes.split(' ').any(|c| c == m.class));
                }
                record.words.retain(|w| !w.meanings.is_empty());
                add(record.words);
            }
        }
        Ok(out)
    }
}

struct Open {
    file: File,
    blocks: Vec<(String, u64, u64)>,
    /// The block that was read last: a word and its base form are often in the same.
    last: Option<(usize, Vec<u8>)>,
}

impl Open {
    fn record(&mut self, key: &str) -> Result<Option<Record>, String> {
        let Some(at) = self.blocks.partition_point(|(first, ..)| first.as_str() <= key).checked_sub(1) else { return Ok(None) };
        if self.last.as_ref().is_none_or(|(n, _)| *n != at) {
            let (_, from, long) = self.blocks[at];
            self.last = Some((at, Book::part(&mut self.file, from, long)?));
        }
        let block = self.last.as_ref().map(|(_, b)| b.as_slice()).unwrap_or_default();
        for line in block.split(|b| *b == b'\n').filter(|l| !l.is_empty()) {
            let record: Record = serde_json::from_slice(line).map_err(wrong)?;
            match record.key.as_str().cmp(key) {
                std::cmp::Ordering::Less => {}
                std::cmp::Ordering::Equal => return Ok(Some(record)),
                std::cmp::Ordering::Greater => break,
            }
        }
        Ok(None)
    }
}

/// The dictionaries of this device.
#[derive(Debug, Clone, Default)]
pub struct Dictionaries(Vec<Book>);

impl Dictionaries {
    /// Those in some folders. One that can't be read is left out, and the log says why.
    pub fn of(folders: &[PathBuf]) -> Self {
        let mut files: Vec<PathBuf> =
            folders.iter().filter_map(|f| std::fs::read_dir(f).ok()).flatten().flatten().map(|f| f.path()).collect();
        files.retain(|f| f.extension().is_some_and(|e| e == ENDING));
        files.sort();
        let read = |f: &PathBuf| Book::of(f).map_err(|e| log::warn!("{}: {e}", f.display())).ok();
        Self(files.iter().filter_map(read).collect())
    }

    /// Their licences and notices, for the page of credits.
    pub fn credits(&self) -> Vec<Credit> {
        let one = |b: &Book| Credit {
            name: b.head.name.clone(),
            version: b.head.version.clone(),
            license: b.head.license.clone(),
            source: b.head.source.clone(),
            kind: Kind::Native,
            text: b.head.notice.clone(),
            offer: None,
        };
        self.0.iter().map(one).collect()
    }

    /// What words mean in a language, or why that can't be said, in plain words. It reads from the disk.
    pub fn look(&self, language: &str, words: &str) -> Result<Found, String> {
        let words = words.trim();
        if key(words).is_empty() {
            return Err("Mark a word in the book, or type one.".into());
        }
        if words.split_whitespace().count() > LONGEST || words.chars().count() > LETTERS {
            return Err("That is more than a word or a saying. Mark fewer words.".into());
        }
        let language = crate::library::language(language);
        let named = crate::library::language_name(&language);
        let books: Vec<&Book> = self.0.iter().filter(|b| b.head.language == language).collect();
        if books.is_empty() {
            return Err(format!("There is no dictionary for {named} on this device."));
        }
        for b in books {
            let found = b.look(words)?;
            if !found.is_empty() {
                return Ok(Found { words: found, from: format!("{} {}, {}", b.head.name, b.head.version, b.head.license) });
            }
        }
        Err(format!("“{words}” isn't in the {named} dictionary."))
    }
}

/// Writes a dictionary. Its words may be in any order.
pub fn write(mut head: Head, words: Vec<Word>, to: &Path) -> Result<(), String> {
    head.format = FORMAT;
    if [&head.language, &head.name, &head.license, &head.source, &head.notice].iter().any(|s| s.trim().is_empty()) {
        return Err("A dictionary says its language, name, license, source and notice.".into());
    }
    let mut all: BTreeMap<String, Record> = BTreeMap::new();
    for mut w in words {
        let k = key(&w.word);
        if k.is_empty() || w.meanings.is_empty() {
            continue;
        }
        for form in std::mem::take(&mut w.forms).iter().map(|f| key(f)).filter(|f| !f.is_empty() && *f != k) {
            all.entry(form).or_default().form_of.insert(k.clone());
        }
        all.entry(k).or_default().words.push(w);
    }
    let failed = |e: std::io::Error| format!("The dictionary can't be written: {e}");
    let json = |v: serde_json::Result<Vec<u8>>| v.map_err(|e| e.to_string());
    let head = json(serde_json::to_vec(&head))?;
    let mut out = [MAGIC.as_slice(), &(head.len() as u32).to_le_bytes(), &head].concat();
    let mut blocks: Vec<(String, u64, u64)> = Vec::new();
    let (mut block, mut first) = (Vec::new(), String::new());
    let mut close = |block: &mut Vec<u8>, first: &str, out: &mut Vec<u8>| {
        if !block.is_empty() {
            let small = compress_to_vec_zlib(block, 9);
            blocks.push((first.to_owned(), out.len() as u64, small.len() as u64));
            out.extend(small);
            block.clear();
        }
    };
    for (key, mut record) in all {
        record.key.clone_from(&key);
        if block.is_empty() {
            first = key;
        }
        block.extend(json(serde_json::to_vec(&record))?);
        block.push(b'\n');
        if block.len() >= BLOCK {
            close(&mut block, &first, &mut out);
        }
    }
    close(&mut block, &first, &mut out);
    let list = compress_to_vec_zlib(&json(serde_json::to_vec(&blocks))?, 9);
    let at = out.len() as u64;
    out.extend(&list);
    out.extend(at.to_le_bytes());
    out.extend((list.len() as u64).to_le_bytes());
    File::create(to).and_then(|mut f| f.write_all(&out).and_then(|()| f.sync_all())).map_err(failed)
}

/// How English words end, what their base form has there, and which words end like that.
pub fn english() -> Vec<(String, String, String)> {
    const ENDINGS: [(&str, &str, &str); 20] = [
        ("'s", "", "noun"),
        ("s'", "s", "noun"),
        ("ies", "y", "noun verb"),
        ("ves", "f", "noun verb"),
        ("ves", "fe", "noun verb"),
        ("es", "", "noun verb"),
        ("s", "", "noun verb"),
        ("men", "man", "noun"),
        ("ied", "y", "verb"),
        ("ed", "", "verb"),
        ("ed", "e", "verb"),
        ("ying", "ie", "verb"),
        ("ing", "", "verb"),
        ("ing", "e", "verb"),
        ("ier", "y", "adjective adverb"),
        ("er", "", "adjective adverb"),
        ("er", "e", "adjective adverb"),
        ("iest", "y", "adjective adverb"),
        ("est", "", "adjective adverb"),
        ("est", "e", "adjective adverb"),
    ];
    ENDINGS.iter().map(|(a, b, c)| ((*a).to_owned(), (*b).to_owned(), (*c).to_owned())).collect()
}

/// Texts of a list, each of them a string or an object with a `text`.
fn texts(v: &Value) -> Vec<String> {
    let one = |v: &Value| v.as_str().or_else(|| v["text"].as_str()).map(|t| t.trim().trim_matches('"').to_owned());
    v.as_array().into_iter().flatten().filter_map(one).filter(|t| !t.is_empty()).collect()
}

/// Reads the words of an Open English Wordnet from its JSON files, each with its name: `entries-*.json` have the
/// words, by lemma and word class, with the `synset` of each `sense`; every other file has synsets, by id, with a
/// `definition`, an `example` and the `members` that mean the same.
pub fn wordnet(files: impl IntoIterator<Item = (String, Vec<u8>)>) -> Result<Vec<Word>, String> {
    let (mut entries, mut synsets): (Vec<Value>, HashMap<String, Value>) = (Vec::new(), HashMap::new());
    for (name, bytes) in files {
        if name.starts_with("frames") {
            continue;
        }
        let read: Value = serde_json::from_slice(&bytes).map_err(|e| format!("{name}: {e}"))?;
        match read {
            v if name.starts_with("entries") => entries.push(v),
            Value::Object(all) => synsets.extend(all),
            _ => return Err(format!("{name} isn't a file of synsets")),
        }
    }
    let mut out = Vec::new();
    for (lemma, classes) in entries.iter().filter_map(Value::as_object).flatten() {
        let mut word = Word { word: lemma.clone(), ..Word::default() };
        let mut classes: Vec<_> = classes.as_object().into_iter().flatten().collect();
        // Things first, then what is done, then how they are.
        classes.sort_by_key(|(class, _)| "nvasr".find(|c| class.starts_with(c)));
        for (class, of) in classes {
            // A second word of the same class is `n-2`.
            let class = match class.chars().next() {
                Some('n') => "noun",
                Some('v') => "verb",
                Some('a' | 's') => "adjective",
                Some('r') => "adverb",
                Some('e') => "name",
                _ => "",
            };
            word.forms.extend(texts(&of["form"]));
            for sense in of["sense"].as_array().into_iter().flatten() {
                let id = sense["synset"].as_str().unwrap_or_default();
                let Some(s) = synsets.get(id) else { return Err(format!("{lemma} has a meaning, {id}, that no file says")) };
                word.meanings.push(Meaning {
                    class: class.into(),
                    text: texts(&s["definition"]).join("; "),
                    examples: texts(&s["example"]).into_iter().take(3).collect(),
                    same: texts(&s["members"]).into_iter().filter(|m| m != lemma).take(12).collect(),
                });
            }
        }
        word.meanings.retain(|m| !m.text.is_empty());
        out.push(word);
    }
    if out.is_empty() { Err("There are no words in these files.".into()) } else { Ok(out) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// A folder that is gone after the test.
    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let f = std::env::temp_dir().join(format!("wittyreader-{name}-{}", std::process::id()));
            std::fs::create_dir_all(&f).unwrap();
            Self(f)
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            drop(std::fs::remove_dir_all(&self.0));
        }
    }

    fn head() -> Head {
        Head {
            language: "en".into(),
            name: "Made up".into(),
            version: "1".into(),
            license: "CC-BY-4.0".into(),
            source: "https://example.org".into(),
            notice: "Made up for a test.".into(),
            endings: english(),
            doubles: true,
            ..Head::default()
        }
    }

    /// Made-up entries, in the form of the real files.
    fn made(f: &Folder) -> Dictionaries {
        let noun = |id: &str| json!({"n": {"sense": [{"id": "x", "synset": id}]}});
        let entries = json!({
            "wug": noun("1-n"),
            "Wug": noun("2-n"),
            "blick": {"v": {"form": ["blought"], "sense": [{"id": "x", "synset": "3-v"}]}, "a": {"sense": [{"id": "y", "synset": "4-s"}]}},
            "dap": {"v": {"sense": [{"id": "x", "synset": "3-v"}]}},
            "toma": {"v": {"sense": [{"id": "x", "synset": "3-v"}]}},
            "florp": noun("1-n"),
            "wug of the hill": noun("1-n"),
        });
        let synsets = json!({
            "1-n": {"partOfSpeech": "n", "definition": ["a small made-up bird"], "example": ["\"two of them sang\"", {"text": "it flew", "source": "nobody"}], "members": ["wug", "florp"]},
            "2-n": {"partOfSpeech": "n", "definition": ["a made-up town"], "members": ["Wug"]},
            "3-v": {"partOfSpeech": "v", "definition": ["to jump in a made-up way"], "members": ["blick", "dap"]},
            "4-s": {"partOfSpeech": "s", "definition": ["made up and shiny"], "members": ["blick"]},
        });
        let files = [("entries-a.json", entries), ("noun.animal.json", synsets), ("frames.json", json!([]))];
        let files = files.map(|(name, v)| (name.to_owned(), v.to_string().into_bytes()));
        write(head(), wordnet(files).unwrap(), &f.0.join("en.wittydict")).unwrap();
        Dictionaries::of(std::slice::from_ref(&f.0))
    }

    #[test]
    fn a_word_is_found_as_it_is_written_and_by_its_base_form() {
        let f = Folder::new("words");
        let all = made(&f);
        let words = |w: &str| all.look("en-GB", w).map(|f| f.words.into_iter().map(|w| w.word).collect::<Vec<_>>()).unwrap_or_default();
        assert_eq!(words("wug"), ["wug", "Wug"]);
        assert_eq!(words("Wug."), ["Wug", "wug"]);
        for (written, base) in [
            ("“Florps,”", "florp"),
            ("florp’s", "florp"),
            ("BLOUGHT", "blick"),
            ("dapping", "dap"),
            ("dapped", "dap"),
            ("wug of the  hill", "wug of the hill"),
        ] {
            assert_eq!(words(written), [base], "{written}");
        }
        let found = all.look("en", "blick").unwrap();
        assert_eq!(found.words[0].meanings.iter().map(|m| m.class.as_str()).collect::<Vec<_>>(), ["verb", "adjective"]);
        assert_eq!(found.words[0].meanings[0].same, ["dap"]);
        // An ending only leads to the classes that take it.
        assert_eq!(all.look("en", "blicks").unwrap().words[0].meanings.len(), 1);
        assert_eq!(all.look("en", "blicker").unwrap().words[0].meanings[0].class, "adjective");
        assert!(all.look("en", "florper").is_err());
        assert_eq!(all.look("en", "florp").unwrap().words[0].meanings[0].examples, ["two of them sang", "it flew"]);
        assert_eq!(found.from, "Made up 1, CC-BY-4.0");
    }

    #[test]
    fn what_cannot_be_found_is_said_in_words() {
        let f = Folder::new("none");
        let all = made(&f);
        let why = |l: &str, w: &str| all.look(l, w).unwrap_err();
        assert!(why("nl", "wug").contains("no dictionary for Dutch"));
        assert!(why("en", "zzz").contains("isn't in the English dictionary"));
        assert!(why("en", " … ").contains("Mark a word"));
        assert!(why("en", "one two three four five six seven").contains("fewer words"));
        assert!(why("en", &"a".repeat(5000)).contains("fewer words"));
        for odd in ["", "   ", "’’’", "\u{0}\u{7}", "🙂🙂", "--", "\u{ad}"] {
            assert!(why("en", odd).contains("Mark a word"), "{odd:?}");
        }
        for odd in ["s", "ing", "'s", "ß", "İI", "a\u{0}b", "12345", "éééed"] {
            assert!(why("en", odd).contains("isn't in the English dictionary"), "{odd:?}");
        }
        assert!(Dictionaries::default().look("en", "wug").is_err());
    }

    #[test]
    fn every_word_is_found_in_a_file_of_many_blocks() {
        let f = Folder::new("many");
        let meaning = |n: usize| Meaning {
            class: "noun".into(),
            text: format!("made-up thing {n}, {}", "and so on ".repeat(9)),
            ..Meaning::default()
        };
        let words = (0..3000).rev().map(|n| Word { word: format!("thing{n:04}"), meanings: vec![meaning(n)], ..Word::default() });
        let file = f.0.join("en.wittydict");
        write(head(), words.collect(), &file).unwrap();
        let b = Book::of(&file).unwrap();
        assert!(b.open().unwrap().blocks.len() > 5);
        for n in [0, 1, 1499, 2998, 2999] {
            assert_eq!(b.look(&format!("thing{n:04}")).unwrap()[0].meanings, [meaning(n)]);
        }
        assert!(b.look("aaa").unwrap().is_empty() && b.look("zzz").unwrap().is_empty());
    }

    #[test]
    fn a_damaged_file_is_refused() {
        let f = Folder::new("damaged");
        made(&f);
        let file = f.0.join("en.wittydict");
        let good = std::fs::read(&file).unwrap();
        let head = 12 + number(&good[8..12]) as usize;
        let list = number(&good[good.len() - 16..good.len() - 8]) as usize;
        let folder = std::slice::from_ref(&f.0);
        // Cut short, or with something after it: it isn't taken at all.
        for bad in [good[..good.len() - 1].to_vec(), good[..head].to_vec(), [good.as_slice(), b"x"].concat()] {
            std::fs::write(&file, bad).unwrap();
            assert!(Dictionaries::of(folder).credits().is_empty());
        }
        // A changed byte in the words or in the list of them is noticed when a word is looked up.
        for at in [head + 8, list - 1, list + 4] {
            let mut bad = good.clone();
            bad[at] ^= 0x55;
            std::fs::write(&file, bad).unwrap();
            let why = Dictionaries::of(folder).look("en", "wug").unwrap_err();
            assert!(why.contains("can't be read"), "{at}: {why}");
        }
    }

    /// The one that comes with the app.
    #[test]
    fn the_english_dictionary_of_the_app_answers() {
        let all = Dictionaries::of(&[Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dictionaries")]);
        let credit = &all.credits()[0];
        assert_eq!((credit.name.as_str(), credit.version.as_str(), credit.license.as_str()), ("Open English Wordnet", "2026", "CC-BY-4.0"));
        assert!(credit.text.contains("Princeton University"));
        for (written, base) in
            [("house", "house"), ("Houses,", "house"), ("went", "go"), ("mice", "mouse"), ("running", "run"), ("bigger", "big")]
        {
            let found = all.look("en", written).unwrap();
            assert!(found.words.iter().any(|w| w.word == base && !w.meanings.is_empty()), "{written}: {:?}", found.words.len());
        }
        assert_eq!(all.look("en", "water").unwrap().words[0].word, "water");
        assert!(all.look("en", "qqzzxxv").is_err());
    }

    #[test]
    fn a_broken_file_is_left_out_and_one_without_a_licence_is_never_made() {
        let f = Folder::new("broken");
        std::fs::write(f.0.join("a.wittydict"), b"WITTYDIC\xff\xff\xff\xff").unwrap();
        std::fs::write(f.0.join("b.wittydict"), b"something else entirely").unwrap();
        assert!(Dictionaries::of(std::slice::from_ref(&f.0)).credits().is_empty());
        for no in [Head { license: String::new(), ..head() }, Head { notice: " ".into(), ..head() }] {
            assert!(write(no, Vec::new(), &f.0.join("c.wittydict")).is_err());
        }
        write(head(), Vec::new(), &f.0.join("d.wittydict")).unwrap();
        let all = Dictionaries::of(std::slice::from_ref(&f.0));
        assert_eq!(all.credits()[0].text, "Made up for a test.");
        assert!(all.look("en", "wug").is_err());
    }
}
