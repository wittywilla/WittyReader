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

    /// Keeps a picture, and lets go of those seen longest ago when there are too many. One that can't be read
    /// stays known, so it isn't asked for on every frame.
    pub fn arrived(&mut self, url: &str, picture: Option<Decoded>) {
        let Some(known) = self.known.get_mut(url) else { return };
        known.waits = false;
        let Some((picture, whole)) = picture else { return };
        known.bytes = usize::from(picture.width()) * usize::from(picture.height()) * 4;
        known.whole = whole;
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
    let rgba = small.into_rgba8();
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
    }
}
