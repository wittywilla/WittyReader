// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 WittyWilla and contributors

//! Opens a comic, a book and a paper this program makes up itself, with no window and no library: draws each,
//! turns a page, bookmarks it, highlights and writes on it where the module takes that, closes everything, starts
//! again and looks whether each is where it was left with all that was written in it.
//!
//! ```bash
//! cargo run --example proof -- <folder of modules> <an empty folder to work in>
//! ```

use std::{
    error::Error,
    path::{Path, PathBuf},
};
use witty_app::{Book, Look, Stroke, Tool, Turn};
use witty_screens::scene::{Paint, Scene};
use witty_screens_text::Text;
use wittyreader::reader::Reader;

type Failed = Box<dyn Error>;

/// A ZIP with its files stored as they are.
fn zip(files: &[(&str, Vec<u8>)]) -> Vec<u8> {
    let (mut out, mut list) = (Vec::new(), Vec::new());
    for (name, data) in files {
        let at = out.len() as u32;
        let (crc, len) = (crc32fast::hash(data), data.len() as u32);
        let mut both = Vec::new();
        both.extend([20u16, 0, 0, 0, 0x21].iter().flat_map(|n| n.to_le_bytes()));
        both.extend([crc, len, len].iter().flat_map(|n| n.to_le_bytes()));
        both.extend([name.len() as u16, 0].iter().flat_map(|n| n.to_le_bytes()));
        out.extend(b"PK\x03\x04");
        out.extend(&both);
        out.extend(name.as_bytes());
        out.extend(data);
        list.extend(b"PK\x01\x02\x14\x00");
        list.extend(&both);
        list.extend([0u16, 0, 0, 0, 0].iter().flat_map(|n| n.to_le_bytes()));
        list.extend(at.to_le_bytes());
        list.extend(name.as_bytes());
    }
    let (at, len, n) = (out.len() as u32, list.len() as u32, files.len() as u16);
    out.extend(list);
    out.extend(b"PK\x05\x06\0\0\0\0");
    out.extend([n, n].iter().flat_map(|n| n.to_le_bytes()));
    out.extend([len, at].iter().flat_map(|n| n.to_le_bytes()));
    out.extend([0, 0]);
    out
}

/// A picture of one colour.
fn png(w: u32, h: u32, rgb: [u8; 3]) -> Vec<u8> {
    let row: Vec<u8> = std::iter::once(0).chain(std::iter::repeat_n(rgb, w as usize).flatten()).collect();
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    let head: Vec<u8> = w.to_be_bytes().into_iter().chain(h.to_be_bytes()).chain([8, 2, 0, 0, 0]).collect();
    let data = miniz_oxide::deflate::compress_to_vec_zlib(&row.repeat(h as usize), 6);
    for (kind, body) in [(b"IHDR", head), (b"IDAT", data), (b"IEND", vec![])] {
        out.extend((body.len() as u32).to_be_bytes());
        let part: Vec<u8> = kind.iter().copied().chain(body).collect();
        out.extend(&part);
        out.extend(crc32fast::hash(&part).to_be_bytes());
    }
    out
}

fn comic() -> Vec<u8> {
    let pages = [[200, 60, 60], [60, 160, 80], [60, 90, 200], [220, 180, 40]].map(|c| png(300, 450, c));
    let names = ["page1.png", "page2.png", "page3.png", "page4.png"];
    zip(&names.into_iter().zip(pages).collect::<Vec<_>>())
}

fn book() -> Vec<u8> {
    let chapter = |title: &str| {
        let words: String = (1..=30)
            .map(|i| format!("<p>Line {i} of {title}: the keeper wrote down <em>every ship</em> that passed the quiet shore that night, and <b>none</b> came back the same way.</p>"))
            .collect();
        format!(r##"<?xml version="1.0"?><html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops"><head><title>{title}</title></head><body><h1>{title}</h1><p>The lamp was lit at dusk.<a href="#n1" epub:type="noteref">1</a></p><aside epub:type="footnote" id="n1"><p>A made-up footnote: the lamp burned fish oil.</p></aside><p><img src="dot.png" alt="A dot"/></p>{words}<p><a href="two.xhtml#end">On</a></p><p id="end">The end of {title}.</p></body></html>"##).into_bytes()
    };
    let opf = r#"<?xml version="1.0"?><package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="id"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:identifier id="id">made-up-1</dc:identifier><dc:title>A made-up book</dc:title><dc:creator>A. Nobody</dc:creator><dc:language>en</dc:language></metadata><manifest><item id="nav" href="nav.xhtml" media-type="application/xhtml+xml" properties="nav"/><item id="a" href="one.xhtml" media-type="application/xhtml+xml"/><item id="b" href="two.xhtml" media-type="application/xhtml+xml"/><item id="p" href="dot.png" media-type="image/png"/></manifest><spine><itemref idref="a"/><itemref idref="b"/></spine></package>"#;
    let nav = r#"<?xml version="1.0"?><html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops"><body><nav epub:type="toc"><ol><li><a href="one.xhtml">The lamp</a></li><li><a href="two.xhtml">The tide</a></li></ol></nav></body></html>"#;
    let container = r#"<?xml version="1.0"?><container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="OEBPS/book.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#;
    zip(&[
        ("mimetype", b"application/epub+zip".to_vec()),
        ("META-INF/container.xml", container.into()),
        ("OEBPS/book.opf", opf.into()),
        ("OEBPS/nav.xhtml", nav.into()),
        ("OEBPS/one.xhtml", chapter("The lamp")),
        ("OEBPS/two.xhtml", chapter("The tide")),
        ("OEBPS/dot.png", png(40, 40, [120, 60, 180])),
    ])
}

fn paper() -> Vec<u8> {
    let mut objects = vec![
        "<< /Type /Catalog /Pages 2 0 R >>".to_owned(),
        "<< /Type /Pages /Kids [4 0 R 6 0 R 8 0 R] /Count 3 >>".to_owned(),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_owned(),
    ];
    for i in 0..3 {
        let words = format!("BT /F1 32 Tf 60 700 Td (A made-up paper, page {}) Tj ET", i + 1);
        objects.push(format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Resources << /Font << /F1 3 0 R >> >> /Contents {} 0 R >>",
            5 + 2 * i
        ));
        objects.push(format!("<< /Length {} >>\nstream\n{words}\nendstream", words.len()));
    }
    let (mut out, mut table) = (String::from("%PDF-1.4\n"), String::new());
    for (i, o) in objects.iter().enumerate() {
        table.push_str(&format!("{:010} 00000 n \n", out.len()));
        out.push_str(&format!("{} 0 obj\n{o}\nendobj\n", i + 1));
    }
    let (at, n) = (out.len(), objects.len() + 1);
    out.push_str(&format!("xref\n0 {n}\n0000000000 65535 f \n{table}trailer\n<< /Size {n} /Root 1 0 R >>\nstartxref\n{at}\n%%EOF\n"));
    out.into_bytes()
}

/// What a scene shows: its words, and its pictures.
fn shows(s: &Scene<'_>) -> (String, Vec<String>) {
    let (mut words, mut pictures) = (String::new(), Vec::new());
    for p in &s.pieces {
        match &p.paint {
            Paint::Text { text, .. } => words = format!("{words} {text}"),
            Paint::Picture { url, .. } => pictures.push((*url).to_owned()),
            _ => {}
        }
    }
    (words.trim().chars().take(90).collect(), pictures)
}

fn said(p: witty_api::Problem) -> String {
    format!("{}: {} ({})", p.title, p.detail, p.code)
}

/// Writes in a book what its module takes.
async fn write_in(book: &Book, text: &mut Text) -> Result<(), Failed> {
    if book.keeps_marks() {
        book.toggle_bookmark().await.map_err(said)?;
    }
    if book.takes_selections() && book.select((40.0, 60.0), (400.0, 160.0), text).is_some() {
        book.highlight("green", "A made-up note").await.map_err(said)?;
    }
    if book.takes_ink() {
        let points = vec![[200.0, 200.0, 0.3], [240.0, 260.0, 0.6], [300.0, 220.0, 0.9]];
        let line = Stroke { id: 0, tool: Tool::Pen, width: 3.0, opacity: 1.0, color: "#0a84ff".into(), points };
        let mark = book.written(&line, text).map_err(said)?;
        book.add_mark(&mark).await.map_err(said)?;
    }
    Ok(())
}

/// What is written in a book.
fn written(book: &Book, text: &mut Text) -> String {
    let mut kinds: Vec<String> =
        book.marks().iter().map(|m| format!("{} {:?} {:?}", m.kind, m.quote.chars().take(30).collect::<String>(), m.note)).collect();
    kinds.sort();
    format!("{kinds:?}, and {} lines on this page", book.strokes(text).len())
}

async fn look_at(r: &Reader, file: &Path, turn: bool, text: &mut Text) -> Result<(f64, String, String), Failed> {
    let look = Look { width: 900.0, height: 700.0, text_scale: 1.0, locale: "en".into(), ..Look::default() };
    let o = r.open(file, &look).await.map_err(said)?;
    println!(
        "  {:?} by {}, {} parts, contents {:?}",
        o.book.title(),
        r.modules()[o.module].name(),
        o.book.len(),
        o.book.contents().iter().map(|c| &c.title).collect::<Vec<_>>()
    );
    for i in 0..if turn { 2 } else { 1 } {
        let (words, pictures) = o.book.draw(&look, text, shows);
        for p in &pictures {
            let a = r.modules()[o.module].get(p, &Default::default()).await.map_err(said)?;
            println!("    a picture: {:?}", a.headers().get("content-type"));
        }
        println!("    at {:?}, page {:?}: {words:?}", o.book.place(), o.book.sheet());
        if turn && i == 0 && !o.book.turn(Turn::Next).await.map_err(said)? {
            return Err("there was no page to turn to".into());
        }
    }
    if turn {
        write_in(&o.book, text).await?;
    }
    let (words, _) = o.book.draw(&look, text, shows);
    let written = written(&o.book, text);
    println!("    written: {written}");
    Ok((o.book.place().0, words, written))
}

async fn run(modules: &Path, work: &Path) -> Result<(), Failed> {
    std::fs::create_dir_all(work)?;
    // What an earlier run left would have the books further on: each run begins with none.
    let data = work.join("data");
    if data.exists() {
        std::fs::remove_dir_all(&data)?;
    }
    let mut failed = 0;
    let files: Vec<PathBuf> = [("made-up.cbz", comic()), ("made-up.epub", book()), ("made-up.pdf", paper())]
        .into_iter()
        .map(|(n, b)| std::fs::write(work.join(n), b).map(|()| work.join(n)))
        .collect::<Result<_, _>>()?;
    let mut text = Text::default();
    let mut left: Vec<Result<(f64, String, String), String>> = Vec::new();
    for again in [false, true] {
        let (r, wrong) = Reader::start(modules, &data)?;
        println!("{} modules, for {:?}. Wrong: {wrong:?}", r.modules().len(), r.endings());
        for (i, f) in files.iter().enumerate() {
            println!("{}{}", f.display(), if again { ", opened again" } else { "" });
            let at = look_at(&r, f, !again, &mut text).await.map_err(|e| e.to_string());
            match (&at, again) {
                (Err(e), _) => {
                    failed += 1;
                    println!("  FAILED: {e}");
                }
                (_, false) => {}
                (now, true) => {
                    let same = *now == left[i];
                    failed += usize::from(!same);
                    println!("  {}", if same { "WHERE IT WAS LEFT" } else { "FAILED: something is not as it was left" });
                }
            }
            if !again {
                left.push(at);
            }
        }
        r.stop().await;
    }
    if failed == 0 { Ok(()) } else { Err(format!("{failed} of the books failed").into()) }
}

fn main() -> Result<(), Failed> {
    let args: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    let [modules, work] = &args[..] else { return Err("give a folder of modules and a folder to work in".into()) };
    tokio::runtime::Runtime::new()?.block_on(run(modules, work))
}
