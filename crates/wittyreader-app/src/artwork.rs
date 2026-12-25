// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 WittyWilla and contributors

//! The pictures that are on the screen, kept within a fixed amount of memory.

use image::{DynamicImage, ImageReader, Limits, imageops::FilterType};
use std::{collections::HashMap, sync::Arc};
use witty_paint::{Pictures, Pixmap};

/// Decoded pictures kept, in bytes.
const KEEP: usize = 96 << 20;
/// The largest side a picture may have.
const LARGEST: u32 = 16384;
/// How much larger than it was decoded a picture is shown before it is read again.
const COARSE: f32 = 1.2;

#[derive(Default)]
struct Known {
    bytes: usize,
    last: u64,
    /// How large it was asked for.
    size: (u32, u32),
    /// It is as large as its file: reading it again gives no more.
    whole: bool,
    /// Its own size, once it was read.
    read: Option<(u16, u16)>,
    waits: bool,
}

/// The pictures.
#[derive(Default)]
pub struct Artwork {
    /// Those the window draws from.
    pub pictures: Pictures,
    known: HashMap<String, Known>,
    clock: u64,
}

/// A picture that was read, and whether it is as large as its file.
pub type Decoded = (Arc<Pixmap>, bool);

impl Artwork {
    /// Notes that a picture is on the screen at a size in pixels, and says whether it has to be read.
    pub fn showing(&mut self, url: &str, size: (u32, u32)) -> bool {
        self.clock += 1;
        let clock = self.clock;
        let there = self.pictures.contains(url);
        let known = self.known.entry(url.to_owned()).or_default();
        let new = known.last == 0;
        known.last = clock;
        if known.waits {
            return false;
        }
        let small = size.0 as f32 > known.size.0 as f32 * COARSE || size.1 as f32 > known.size.1 as f32 * COARSE;
        let again = new || (known.bytes > 0 && (!there || (small && !known.whole)));
        if again {
            (known.waits, known.size) = (true, size);
        }
        again
    }

    /// How large a picture that was read is.
    pub fn size(&self, url: &str) -> Option<(u16, u16)> {
        self.known.get(url).and_then(|k| k.read)
    }

    /// Keeps a picture, and lets go of those seen longest ago when there are too many. One that can't be read
    /// stays known, so it isn't asked for on every frame.
    pub fn arrived(&mut self, url: &str, picture: Option<Decoded>) {
        let Some(known) = self.known.get_mut(url) else { return };
        known.waits = false;
        let Some((picture, whole)) = picture else { return };
        known.bytes = usize::from(picture.width()) * usize::from(picture.height()) * 4;
        known.whole = whole;
        known.read = Some((picture.width(), picture.height()));
        self.pictures.insert(url, picture);
        self.let_go();
    }

    /// Puts a picture the app made itself in place of an older one of its kind.
    pub fn made(&mut self, url: &str, before: Option<&str>, picture: Arc<Pixmap>) {
        self.clock += 1;
        if let Some(before) = before {
            self.known.remove(before);
        }
        let bytes = usize::from(picture.width()) * usize::from(picture.height()) * 4;
        self.known.insert(url.into(), Known { bytes, last: self.clock, whole: true, ..Known::default() });
        self.pictures.insert(url, picture);
        self.let_go();
    }

    fn let_go(&mut self) {
        let mut total: usize = self.known.values().map(|k| k.bytes).sum();
        // What was on the screen just now stays, however large it is.
        while total > KEEP {
            let now = self.clock.saturating_sub(64);
            let oldest = self.known.iter().filter(|(_, k)| k.bytes > 0 && k.last < now).min_by_key(|(_, k)| k.last);
            let Some((url, bytes)) = oldest.map(|(url, k)| (url.clone(), k.bytes)) else { break };
            self.known.remove(&url);
            total -= bytes;
        }
        let known = &self.known;
        self.pictures.retain(|url| known.contains_key(url));
    }
}

/// Reads a picture no larger than it is shown.
pub fn decode(bytes: &[u8], size: (u32, u32)) -> Option<Decoded> {
    decode_in(bytes, size, None)
}

/// Gives a page its paper's colours: what is white becomes the ground, what is black the words, and what is
/// between lies between them by how light it was.
fn recolour(rgba: &mut [u8], (ground, words): ([u8; 3], [u8; 3])) {
    for pixel in rgba.chunks_exact_mut(4) {
        let light = (u32::from(pixel[0]) * 54 + u32::from(pixel[1]) * 183 + u32::from(pixel[2]) * 19) >> 8;
        for (channel, (g, w)) in pixel.iter_mut().zip(ground.into_iter().zip(words)) {
            *channel = ((u32::from(g) * light + u32::from(w) * (255 - light)) / 255) as u8;
        }
    }
}

/// The most bytes of a drawing that is drawn, and the most elements in it.
const MOST_SVG: usize = 2 << 20;
const MOST_ELEMENTS: usize = 4000;
/// The largest side a drawing is drawn at.
const DRAWN: f32 = 2048.0;

/// Whether bytes that are no picture of dots may be a drawing.
fn is_drawing(bytes: &[u8]) -> bool {
    let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
    image::guess_format(bytes).is_err() && bytes.iter().find(|b| !b.is_ascii_whitespace()) == Some(&b'<')
}

/// Whether a drawing is small enough to draw in a moment. What repeats other parts of itself can cost far more
/// than its size says, so it isn't drawn.
fn simple(bytes: &[u8]) -> bool {
    let text = String::from_utf8_lossy(bytes).to_ascii_lowercase();
    bytes.len() <= MOST_SVG
        && text.matches('<').count() <= MOST_ELEMENTS
        && !["use", "filter", "pattern", "mask", "marker", "!entity"]
            .iter()
            .any(|t| text.contains(&format!("<{t}")) || text.contains(&format!(":{t}")))
}

/// Draws a vector drawing on white, as large as it is shown. Nothing in it runs, no file or address it names is
/// read, and its words are left out. It has a thread of its own: one that is nested deeply needs a deep stack,
/// and one that can't be drawn ends only that thread.
fn draw(bytes: &[u8], size: (u32, u32)) -> Option<Decoded> {
    if !simple(bytes) {
        log::warn!("A drawing that is too large to draw");
        return None;
    }
    let bytes = bytes.to_vec();
    let drawn = std::thread::Builder::new().stack_size(16 << 20).spawn(move || {
        use resvg::{tiny_skia, usvg};
        let resolvers = usvg::Resolvers {
            image_href: usvg::ImageHrefResolver { resolve_data: Box::new(|_, _, _, _| None), resolve_string: Box::new(|_, _, _| None) },
            ..usvg::Resolvers::default()
        };
        let tree = usvg::Tree::from_data(&bytes, &usvg::Options::default(), &resolvers)
            .map_err(|e| log::warn!("A drawing that can't be read: {e}"))
            .ok()?;
        let (w, h) = (tree.size().width(), tree.size().height());
        if !(w > 0.0 && h > 0.0 && w.is_finite() && h.is_finite()) {
            return None;
        }
        let by = (size.0.max(1) as f32 / w).max(size.1.max(1) as f32 / h).min(DRAWN / w.max(h));
        let side = |v: f32| (v * by).ceil().clamp(1.0, DRAWN) as u32;
        let mut picture = tiny_skia::Pixmap::new(side(w), side(h))?;
        picture.fill(tiny_skia::Color::WHITE);
        let fit = tiny_skia::Transform::from_scale(picture.width() as f32 / w, picture.height() as f32 / h);
        resvg::render(&tree, fit, &mut picture.as_mut());
        Some((picture.width(), picture.height(), picture.take()))
    });
    let (width, height, rgba) = drawn.ok()?.join().ok()??;
    // It is never as large as it gets: shown larger, it is drawn again.
    Pictures::from_rgba(width, height, &rgba).map(|p| (p, width.max(height) as f32 >= DRAWN))
}

/// Puts white behind what is clear in a picture.
fn on_white(rgba: &mut [u8]) {
    for pixel in rgba.chunks_exact_mut(4) {
        let a = u32::from(pixel[3]);
        for channel in &mut pixel[..3] {
            *channel = ((u32::from(*channel) * a + 255 * (255 - a) + 127) / 255) as u8;
        }
        pixel[3] = 255;
    }
}

/// Reads a picture that stands in the words of a book. It is made for a printed page: black ink with nothing
/// behind it would be lost on a dark one, so it gets white behind it, as drawings do.
pub fn decode_printed(bytes: &[u8], size: (u32, u32)) -> Option<Decoded> {
    decode_with(bytes, size, None, true)
}

/// The same, in the colours of a paper.
pub fn decode_in(bytes: &[u8], size: (u32, u32), paper: Option<([u8; 3], [u8; 3])>) -> Option<Decoded> {
    decode_with(bytes, size, paper, false)
}

fn decode_with(bytes: &[u8], size: (u32, u32), paper: Option<([u8; 3], [u8; 3])>, printed: bool) -> Option<Decoded> {
    if is_drawing(bytes) {
        return draw(bytes, size);
    }
    let mut reader = ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format().ok()?;
    let mut limits = Limits::default();
    (limits.max_image_width, limits.max_image_height) = (Some(LARGEST), Some(LARGEST));
    reader.limits(limits);
    let picture = reader.decode().map_err(|e| log::warn!("A picture that can't be read: {e}")).ok()?;
    let (w, h) = (picture.width() as f32, picture.height() as f32);
    // Whichever of its sides fills its place, so one that is cropped is sharp too.
    let by = (size.0 as f32 / w).max(size.1 as f32 / h).max(1.0 / w.min(h));
    let small: DynamicImage =
        if by < 1.0 { picture.resize_exact((w * by).ceil() as u32, (h * by).ceil() as u32, FilterType::CatmullRom) } else { picture };
    let mut rgba = small.into_rgba8();
    if printed {
        on_white(&mut rgba);
    }
    if let Some(paper) = paper {
        recolour(&mut rgba, paper);
    }
    Pictures::from_rgba(rgba.width(), rgba.height(), &rgba).map(|p| (p, by >= 1.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_is_read_once_and_again_when_it_is_shown_larger() {
        let mut art = Artwork::default();
        assert!(art.showing("a", (100, 100)));
        assert!(!art.showing("a", (100, 100)), "it is on its way");
        art.arrived("a", Some((Pictures::from_rgba(10, 10, &[255; 400]).unwrap(), false)));
        assert!(!art.showing("a", (110, 110)));
        assert!(art.showing("a", (200, 200)));
        art.arrived("a", None);
        assert!(!art.showing("a", (200, 200)), "one that can't be read isn't asked for again");
        assert!(decode(b"no picture", (10, 10)).is_none());
        let mut pixels = [255, 255, 255, 255, 0, 0, 0, 255];
        recolour(&mut pixels, ([0, 0, 0], [200, 200, 200]));
        assert_eq!(pixels, [0, 0, 0, 255, 200, 200, 200, 255]);
    }

    #[test]
    fn a_picture_in_the_words_has_white_behind_its_ink() {
        let mut bytes = Vec::new();
        let ink = image::RgbaImage::from_fn(2, 1, |x, _| image::Rgba([0, 0, 0, if x == 0 { 255 } else { 0 }]));
        ink.write_to(&mut std::io::Cursor::new(&mut bytes), image::ImageFormat::Png).unwrap();
        let (drawn, _) = decode_printed(&bytes, (2, 1)).expect("a picture");
        let at = |x: usize| [drawn.data()[x].r, drawn.data()[x].g, drawn.data()[x].b, drawn.data()[x].a];
        assert_eq!((at(0), at(1)), ([0, 0, 0, 255], [255; 4]));
        assert_eq!(decode(&bytes, (2, 1)).expect("as it is").0.data()[1].a, 0, "a cover stays as it is");
    }

    #[test]
    fn a_drawing_is_drawn_in_its_colours_and_reads_nothing() {
        let file = std::env::temp_dir().join(format!("wittyreader-red-{}.png", std::process::id()));
        image::RgbImage::from_pixel(8, 8, image::Rgb([255, 0, 0])).save(&file).unwrap();
        let svg = format!(
            r##"<?xml version="1.0"?><svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 20 10"><rect width="10" height="10" fill="#0000ff"/><image href="{}" x="10" width="10" height="10"/></svg>"##,
            file.display()
        );
        let (drawn, whole) = decode(svg.as_bytes(), (200, 100)).expect("a drawing");
        std::fs::remove_file(file).unwrap();
        assert_eq!((drawn.width(), drawn.height(), whole), (200, 100, false), "as large as it is shown");
        let at = |x: usize, y: usize| {
            let p = drawn.data()[y * 200 + x];
            [p.r, p.g, p.b, p.a]
        };
        assert_eq!(at(50, 50), [0, 0, 255, 255]);
        assert_eq!(at(150, 50), [255; 4], "the file it names isn't read, and what is clear is white");
    }

    #[test]
    fn a_drawing_that_is_broken_or_too_large_gives_no_picture() {
        let svg = |body: &str, side: u32| {
            format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="{side}" height="{side}">{body}</svg>"#).into_bytes()
        };
        assert!(decode(b"<svg xmlns='http://www.w3.org/2000/svg'", (10, 10)).is_none());
        assert!(decode(b"<p>no drawing</p>", (10, 10)).is_none());
        assert!(decode(&svg("", 0), (10, 10)).is_none());
        // Said to be huge: it is drawn no larger than it is shown, and never past the limit.
        let (drawn, _) = decode(&svg("<rect width='5' height='5'/>", 4_000_000), (100, 100)).expect("drawn small");
        assert_eq!((drawn.width(), drawn.height()), (100, 100));
        let (drawn, whole) = decode(&svg("", 10), (60_000, 60_000)).expect("drawn at the limit");
        assert_eq!((drawn.width(), whole), (2048, true));
        assert!(decode(&svg(&" ".repeat(MOST_SVG), 10), (10, 10)).is_none(), "too many bytes");
        assert!(decode(&svg(&"<g/>".repeat(MOST_ELEMENTS), 10), (10, 10)).is_none(), "too many elements");
        assert!(decode(&svg("<g id='a'/><use href='#a'/>", 10), (10, 10)).is_none(), "nothing repeats itself");
        // Deeply nested ones must end in a picture or in none, never in a crash.
        let deep = format!("{}{}", "<g>".repeat(1900), "</g>".repeat(1900));
        drop(decode(&svg(&deep, 10), (10, 10)));
    }
}
