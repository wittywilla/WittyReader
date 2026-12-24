// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 WittyWilla and contributors

//! How the person likes to read: the layout of pages, the fit of pages that are pictures, the colours of the
//! page and its light. The colours and the light are the same for every book. The layout, the fit and the side
//! a book is read from can be a book's own, and stay with it when its file is renamed or moved.

use serde::{Deserialize, Serialize};

/// How pages stand in the window.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Layout {
    /// Two beside each other in a wide window, else one.
    #[default]
    Auto,
    /// One page.
    One,
    /// Two pages, as a book lies open.
    Two,
    /// One under the other, to be scrolled.
    Scroll,
}

/// How a page that is a picture fills the window.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Fit {
    /// The whole page is seen.
    #[default]
    Page,
    /// It is as wide as the window.
    Width,
    /// It is as high as the window.
    Height,
}

/// The side a book of pictures is read from.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Side {
    /// As the file says.
    #[default]
    Book,
    /// From the left to the right.
    Left,
    /// From the right to the left.
    Right,
}

/// The colours of a page.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Paper {
    /// The app's own.
    #[default]
    Theme,
    /// Black on white.
    White,
    /// Brown on cream.
    Sepia,
    /// Light on a dark blue grey.
    Night,
    /// Light on black.
    Black,
}

impl Paper {
    /// The ground, the words and the fainter words of it. None: the theme's.
    pub fn colours(self) -> Option<[[u8; 3]; 3]> {
        match self {
            Self::Theme => None,
            Self::White => Some([[255, 255, 255], [26, 26, 28], [90, 90, 96]]),
            Self::Sepia => Some([[244, 234, 213], [67, 52, 34], [112, 93, 68]]),
            Self::Night => Some([[27, 31, 40], [201, 206, 216], [146, 153, 168]]),
            Self::Black => Some([[0, 0, 0], [190, 190, 194], [132, 132, 138]]),
        }
    }

    /// Its words are light on a dark ground.
    pub fn dark(self) -> bool {
        matches!(self, Self::Night | Self::Black)
    }
}

/// What a book, or every book, is read with: none of the three is another.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct How {
    /// The layout.
    pub layout: Layout,
    /// The fit of pictures.
    pub fit: Fit,
    /// The side it is read from.
    pub side: Side,
}

/// The light on the page.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Light {
    /// The colours.
    pub paper: Paper,
    /// How bright, from 0.3 to 1.
    pub brightness: f32,
    /// How warm, from 0 to 1.
    pub warmth: f32,
}

impl Default for Light {
    fn default() -> Self {
        Self { paper: Paper::Theme, brightness: 1.0, warmth: 0.0 }
    }
}

/// The least bright the page is made: darker than this it can't be found again.
pub const DIMMEST: f32 = 0.3;
/// The most of the warm colour that lies over the page.
const WARMEST: f32 = 0.24;

impl Light {
    /// Brings numbers of a file back to what they can be.
    pub fn held(mut self) -> Self {
        self.brightness = if self.brightness.is_finite() { self.brightness.clamp(DIMMEST, 1.0) } else { 1.0 };
        self.warmth = if self.warmth.is_finite() { self.warmth.clamp(0.0, 1.0) } else { 0.0 };
        self
    }

    /// What lies over the page for this light: colours with how much they cover, from 0 to 255.
    pub fn veils(self) -> Vec<[u8; 4]> {
        let all = |part: f32| (part.clamp(0.0, 1.0) * 255.0).round() as u8;
        let mut out = Vec::new();
        if self.warmth > 0.0 {
            out.push([255, 122, 0, all(self.warmth * WARMEST)]);
        }
        if self.brightness < 1.0 {
            out.push([0, 0, 0, all(1.0 - self.brightness)]);
        }
        out
    }
}

/// How fast the person reads, learned as they turn pages.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Pace {
    /// Letters of a book in a second.
    pub letters: f32,
    /// Seconds for a page that is a picture.
    pub page: f32,
}

impl Default for Pace {
    fn default() -> Self {
        // About 200 words a minute, and a page of a paper in three quarters of one.
        Self { letters: 17.0, page: 45.0 }
    }
}

/// A page that was stayed on longer or shorter than this says nothing of how fast someone reads.
const STAYED: std::ops::RangeInclusive<f32> = 3.0..=240.0;
/// How much the newest page counts.
const NEWEST: f32 = 0.15;

impl Pace {
    fn joined(before: f32, now: f32, least: f32, most: f32) -> f32 {
        (before * (1.0 - NEWEST) + now * NEWEST).clamp(least, most)
    }

    /// Learns from a page of words that was read on from.
    pub fn read_letters(&mut self, letters: usize, seconds: f32) {
        if STAYED.contains(&seconds) && letters > 40 {
            self.letters = Self::joined(self.letters, letters as f32 / seconds, 3.0, 60.0);
        }
    }

    /// Learns from a picture that was read on from.
    pub fn read_page(&mut self, seconds: f32) {
        if STAYED.contains(&seconds) {
            self.page = Self::joined(self.page, seconds, 3.0, 240.0);
        }
    }
}

/// A time that is left, in words.
pub fn left(seconds: f32) -> String {
    let minutes = (seconds.max(0.0) / 60.0).round() as u64;
    match (minutes / 60, minutes % 60) {
        (0, 0) => "under a minute".into(),
        (0, m) => format!("{m} min"),
        (h, 0) => format!("{h} h"),
        (h, m) => format!("{h} h {m} min"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dim_warm_page_has_two_veils_and_a_usual_one_none() {
        assert!(Light::default().veils().is_empty());
        let veils = Light { brightness: 0.5, warmth: 1.0, ..Light::default() }.veils();
        assert_eq!((veils.len(), veils[1][3]), (2, 128));
        assert_eq!(Light { brightness: f32::NAN, warmth: 9.0, ..Light::default() }.held().warmth, 1.0);
    }

    #[test]
    fn the_time_left_is_said_shortly_and_the_pace_is_learned_from_real_pages_only() {
        assert_eq!((left(20.0), left(600.0), left(3660.0)), ("under a minute".into(), "10 min".into(), "1 h 1 min".into()));
        let mut pace = Pace::default();
        pace.read_page(1.0);
        pace.read_page(9000.0);
        assert_eq!(pace, Pace::default());
        pace.read_page(20.0);
        assert!(pace.page < 45.0 && pace.page > 40.0);
    }
}
