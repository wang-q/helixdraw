//! Line extents and baseline-relative measurements shared by text and formulas.
mod line;
pub mod table;

pub use line::{
    Align, COLUMN_EPSILON, MeasuredRow, MeasuredRun, break_at, half_ex, line_gap,
    map_row_points,
};

use crate::{
    Anchor, Bounds, MathBox, P, anchor_span,
    font::{self, Cut, Face, Font},
};

/// Width at a possible line break. Keep each run in font units until its
/// last character, matching `Face::width` even when a run spans many words.
pub struct LineWidth<'a> {
    font: &'a Font,
    size: f32,
    start: f32,
    style: Option<(Face, Cut)>,
    metrics: Option<ttf_parser::Face<'a>>,
    em: f32,
    mono_chars: usize,
}

impl<'a> LineWidth<'a> {
    /// Start a line at zero advance. `size` is the em size in logical pixels.
    pub fn new(font: &'a Font, size: f32) -> Self {
        Self {
            font,
            size,
            start: 0.,
            style: None,
            metrics: None,
            em: 0.,
            mono_chars: 0,
        }
    }

    /// Continue the current run or begin one in a different face or cut.
    pub fn text(&mut self, face: Face, cut: Cut, text: &str) {
        let file = font::file(face, self.font, cut);
        if self.style != Some((face, cut)) {
            self.advance(0.);
            self.style = Some((face, cut));
            self.metrics = file.and_then(font::face);
        }
        if let Some(file) = file {
            self.em = file.extend_em(self.metrics.as_ref(), self.em, text);
        } else {
            self.mono_chars += text.chars().count();
            self.em = self.mono_chars as f32 * Face::MONO_ADVANCE;
        }
    }

    /// Finish a run and advance by the width of an inline box.
    pub fn advance(&mut self, width: f32) {
        self.start = self.width() + width;
        self.style = None;
        self.em = 0.;
        self.mono_chars = 0;
    }

    /// Width so far in logical pixels, including the unfinished text run.
    pub fn width(&self) -> f32 {
        self.start + self.em * self.size
    }
}

/// Distances from one baseline. Formula boxes use f64 em, drawings use f32 pixels.
#[derive(Clone, Copy, Default)]
pub struct LineExtents<T> {
    /// Distance from the baseline to the top.
    pub up: T,
    /// Depth measured downward from the baseline.
    pub down: T,
}

impl<T: PartialOrd> LineExtents<T> {
    /// Extend each side independently, keeping any minimum set by the caller.
    pub fn include(&mut self, up: T, down: T) {
        if up > self.up {
            self.up = up;
        }
        if down > self.down {
            self.down = down;
        }
    }
}

/// A measured box relative to its baseline. Keep the font's own order of
/// operations for the center so pixel rounding agrees with the writers.
#[derive(Clone, Copy)]
pub struct Measure {
    /// Horizontal advance in logical pixels.
    pub width: f32,
    /// Ascent above the baseline.
    pub up: f32,
    /// Descent below the baseline.
    pub down: f32,
    /// Signed vertical offset from the baseline to the box center.
    pub half: f32,
}

impl Measure {
    /// Pair an already measured advance with the face metrics at `size`.
    pub fn text(width: f32, face: Face, font: &Font, size: f32) -> Self {
        Self {
            width,
            up: face.ascent(font) * size,
            down: face.descent(font) * size,
            half: face.half(font) * size,
        }
    }

    /// Use a formula's measured ascent and descent to align it with text.
    pub fn formula(m: MathBox) -> Self {
        Self {
            width: m.width,
            up: m.ascent,
            down: m.descent,
            half: (m.ascent - m.descent) * 0.5,
        }
    }

    /// Center relative to the anchor, before rounding either horizontal edge.
    pub fn center(self, pos: P, anchor: Anchor) -> P {
        let shift = match anchor {
            Anchor::West => self.width * 0.5,
            Anchor::Center => 0.0,
            Anchor::East => -self.width * 0.5,
        };
        P::new(pos.x + shift, pos.y + self.half)
    }

    /// Unrotated advance box in logical pixels, excluding glyph overhangs.
    pub fn bounds(self, pos: P, anchor: Anchor) -> Bounds {
        let (left, right) = anchor_span(pos.x, self.width, anchor);
        Bounds {
            min: P::new(left, pos.y - self.down),
            max: P::new(right, pos.y + self.up),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_manual_advance_flushes_both_character_and_font_counters() {
        let font = Font::builtin();
        let mut width = LineWidth::new(font, 10.);
        width.text(Face::Mono, Cut::Plain, "中");
        width.advance(-1.);
        width.text(Face::Mono, Cut::Plain, "AB");
        width.text(Face::Ui, Cut::Bold, "i");
        width.advance(4.);
        let expected = 3. * Face::MONO_ADVANCE * 10.
            + 3.
            + Face::Ui.width(font, Cut::Bold, "i", 10.);
        assert!((width.width() - expected).abs() < 1e-5);
        width.text(Face::Ui, Cut::Bold, "");
        assert!((width.width() - expected).abs() < 1e-5);
    }
}
