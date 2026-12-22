// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 WittyWilla and contributors

//! Handwriting as a picture: the same lines, made the same way, as the modules' own pages draw. A line is a
//! smooth way through where the pen was, as wide everywhere as it was pressed there.

use std::sync::Arc;
use vello_cpu::{
    Pixmap, RenderContext, Resources,
    color::{AlphaColor, Srgb},
    kurbo::{BezPath, Circle, Point, Shape},
};
use witty_app::{Stroke, Tool};
use witty_scene::{Rect, Rgba};

/// How many steps a bend is drawn in.
const STEPS: usize = 6;

/// How much a press widens a pen's line.
fn pressed(p: f32) -> f32 {
    0.3 + 1.4 * p.clamp(0.0, 1.0)
}

/// Where a line goes, with half its width at each place.
fn way(s: &Stroke) -> Vec<(f64, f64, f64)> {
    let mut last = None;
    let points: Vec<(f64, f64, f64)> = s
        .points
        .iter()
        .map(|[x, y, p]| {
            let own = s.width / 2.0 * if s.tool == Tool::Pen { pressed(*p) } else { 1.0 };
            // A hand's press jumps about: half of it is the place before's.
            let half = last.map_or(own, |l: f32| (l + own) / 2.0);
            last = Some(half);
            (f64::from(*x), f64::from(*y), f64::from(half.max(0.25)))
        })
        .collect();
    if points.len() < 3 {
        return points;
    }
    let middle = |a: (f64, f64, f64), b: (f64, f64, f64)| ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0, (a.2 + b.2) / 2.0);
    let mut out = vec![points[0]];
    for w in points.windows(3) {
        let (from, by, to) = (*out.last().expect("it starts with one"), w[1], middle(w[1], w[2]));
        for i in 1..=STEPS {
            let t = i as f64 / STEPS as f64;
            let mix = |a: f64, b: f64, c: f64| (1.0 - t) * (1.0 - t) * a + 2.0 * (1.0 - t) * t * b + t * t * c;
            out.push((mix(from.0, by.0, to.0), mix(from.1, by.1, to.1), mix(from.2, by.2, to.2)));
        }
    }
    out.push(points[points.len() - 1]);
    out
}

/// The outline of a line. All of its parts go round the same way, so where they lie over each other is filled
/// once.
fn outline(s: &Stroke, at: Rect, scale: f64) -> BezPath {
    let way: Vec<(f64, f64, f64)> =
        way(s).into_iter().map(|(x, y, r)| ((x - f64::from(at.x)) * scale, (y - f64::from(at.y)) * scale, r * scale)).collect();
    let mut path = BezPath::new();
    for (x, y, r) in &way {
        path.extend(Circle::new((*x, *y), *r).path_elements(0.1));
    }
    for w in way.windows(2) {
        let ((ax, ay, ar), (bx, by, br)) = (w[0], w[1]);
        let long = (bx - ax).hypot(by - ay);
        if long < 0.01 {
            continue;
        }
        let (nx, ny) = (-(by - ay) / long, (bx - ax) / long);
        let corners = [
            Point::new(ax - nx * ar, ay - ny * ar),
            Point::new(bx - nx * br, by - ny * br),
            Point::new(bx + nx * br, by + ny * br),
            Point::new(ax + nx * ar, ay + ny * ar),
        ];
        path.move_to(corners[0]);
        corners[1..].iter().for_each(|c| path.line_to(*c));
        path.close_path();
    }
    path
}

/// The part of `within` that some lines are on.
pub fn around(strokes: &[Stroke], within: Rect) -> Rect {
    let mut out: Option<(f32, f32, f32, f32)> = None;
    for s in strokes {
        let edge = s.width * 0.9 + 2.0;
        for [x, y, _] in &s.points {
            let (l, t, r, b) = out.unwrap_or((*x, *y, *x, *y));
            out = Some((l.min(x - edge), t.min(y - edge), r.max(x + edge), b.max(y + edge)));
        }
    }
    let (l, t, r, b) = out.unwrap_or_default();
    Rect::new(l.floor(), t.floor(), (r - l).ceil(), (b - t).ceil()).intersect(&within)
}

/// The colour a line has, by its name or its digits.
pub fn colour(name: &str) -> Rgba {
    let named = wittyreader::pages::COLOURS.iter().find(|(id, ..)| *id == name).map(|(.., hex)| *hex);
    Rgba::parse(named.unwrap_or(name)).unwrap_or(Rgba([20, 20, 24, 255]))
}

/// Draws lines as they are in `at`, a part of the window in points. `None`: there is nothing to draw.
pub fn picture(strokes: &[Stroke], at: Rect, scale: f32) -> Option<Arc<Pixmap>> {
    let (w, h) = ((at.w * scale).ceil(), (at.h * scale).ceil());
    if strokes.is_empty() || w < 1.0 || h < 1.0 || w > f32::from(u16::MAX) || h > f32::from(u16::MAX) {
        return None;
    }
    let (w, h) = (w as u16, h as u16);
    let mut context = RenderContext::new(w, h);
    for s in strokes {
        let Rgba([r, g, b, a]) = colour(&s.color);
        let alpha = (f32::from(a) * s.opacity.clamp(0.0, 1.0)).round() as u8;
        context.set_paint(AlphaColor::<Srgb>::from_rgba8(r, g, b, alpha));
        context.fill_path(&outline(s, at, f64::from(scale)));
    }
    context.flush();
    let mut out = Pixmap::new(w, h);
    context.render(&mut out, &mut Resources::new());
    Some(Arc::new(out))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_is_seen_where_it_was_drawn_and_nowhere_else() {
        let s = Stroke {
            width: 6.0,
            opacity: 1.0,
            color: "#ff0000".into(),
            points: vec![[10.0, 10.0, 0.5], [60.0, 10.0, 0.5], [60.0, 60.0, 0.5]],
            ..Stroke::default()
        };
        let at = around(std::slice::from_ref(&s), Rect::new(0.0, 0.0, 100.0, 100.0));
        assert!(at.x < 10.0 && at.right() > 60.0);
        let p = picture(&[s], Rect::new(0.0, 0.0, 100.0, 100.0), 1.0).unwrap();
        let there = |x: usize, y: usize| p.data()[y * 100 + x].a;
        assert!(there(30, 10) > 200 && there(20, 60) == 0);
        assert!(picture(&[], Rect::new(0.0, 0.0, 10.0, 10.0), 1.0).is_none());
    }
}
