//! Baseline placement of a single run, before rotation.
use crate::{
    Bounds, Item, P,
    font::{self, Face, Font},
    layout::Measure,
};

/// Layout of an ordinary text item in drawing coordinates. The line box
/// excludes ink extending beyond the first or last glyph's advance.
pub struct TextPlacement<'a> {
    /// Left end of the baseline.
    pub origin: P,
    /// Rotation pivot of the line box.
    pub center: P,
    /// Unrotated line box, including ascent and descent.
    pub bounds: Bounds,
    /// Advance in logical pixels, before rounding either edge.
    pub width: f32,
    /// Extra space between adjacent characters when a target width applies.
    pub gap: Option<f32>,
    text: &'a str,
    size: f32,
    file: Option<&'a Font>,
}

impl Item {
    /// Measure a text run using the current drawing font.
    /// Single characters have no gap in which to adjust the width.
    pub fn text_placement<'a>(&'a self, font: &'a Font) -> Option<TextPlacement<'a>> {
        let Item::Text {
            pos,
            anchor,
            ref text,
            size,
            face,
            cut,
            text_length,
            ..
        } = *self
        else {
            return None;
        };
        let natural = face.width(font, cut, text, size);
        let (width, gap) = match text_length {
            Some(target) if text.chars().nth(1).is_some() => {
                let gaps = text.chars().count() - 1;
                (target, Some((target - natural) / gaps as f32))
            }
            _ => (natural, None),
        };
        let measure = Measure::text(width, face, font, size);
        let bounds = measure.bounds(pos, anchor);
        Some(TextPlacement {
            origin: P::new(bounds.min.x, pos.y),
            center: P::new(bounds.min.x.midpoint(bounds.max.x), pos.y + measure.half),
            bounds,
            width,
            gap,
            text,
            size,
            file: font::file(face, font, cut),
        })
    }
}

impl TextPlacement<'_> {
    /// Baseline origins in character order, including spaces. Measurement
    /// uses the usual missing-character estimates. Outline consumers still
    /// check that the selected font actually has each glyph.
    pub fn positions(&self) -> impl Iterator<Item = (char, P)> + '_ {
        let mut em = 0.;
        let metrics = self.file.and_then(font::face);
        self.text.chars().enumerate().map(move |(i, ch)| {
            // Match Face::width: mono uses an index, proportional fonts
            // accumulate advances in em. Never accumulate page coordinates.
            let offset = if let Some(file) = self.file {
                let start = em;
                em += file.advance_in(metrics.as_ref(), ch);
                start
            } else {
                i as f32 * Face::MONO_ADVANCE
            };
            let x =
                self.origin.x + offset * self.size + i as f32 * self.gap.unwrap_or(0.);
            (ch, P::new(x, self.origin.y))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::{Anchor, Rgba, font::Cut};

    fn label(text: &str) -> Item {
        Item::Text {
            pos: P::new(14., -2.),
            anchor: Anchor::East,
            text: text.into(),
            size: 10.,
            color: Rgba::rgb(0., 0., 0.),
            face: Face::Mono,
            cut: Cut::Plain,
            rotate: 0.,
            text_length: Some(12.),
        }
    }

    #[test]
    fn fitting_counts_characters_and_allows_negative_tracking() {
        let item = label("Aβ中");
        let placement = item.text_placement(Font::builtin()).unwrap();
        assert_eq!(placement.origin, P::new(2., -2.));
        let step = 10. * Face::MONO_ADVANCE;
        assert!(placement.gap.unwrap() < 0.);
        let glyphs = placement.positions().collect::<Vec<_>>();
        assert_eq!(glyphs.len(), 3);
        assert_eq!(glyphs[1].0, 'β');
        assert!((glyphs[2].1.x + step - 14.).abs() < 1e-5);
    }

    #[test]
    fn without_an_inter_character_gap_the_natural_advance_wins() {
        for (s, n) in [("", 0), ("🦀", 1)] {
            let item = label(s);
            let placement = item.text_placement(Font::builtin()).unwrap();
            assert_eq!(placement.gap, None);
            assert_eq!(placement.positions().count(), n);
            assert_eq!(placement.width, n as f32 * 10. * Face::MONO_ADVANCE);
        }
        assert!(
            Item::path(P::new(0., 0.), vec![], false, Default::default())
                .text_placement(Font::builtin())
                .is_none()
        );
    }

    #[test]
    fn a_large_finite_text_box_keeps_its_rotation_center() {
        let mut item = label("AB");
        let Item::Text {
            pos, text_length, ..
        } = &mut item
        else {
            unreachable!()
        };
        pos.x = 2.4e38;
        *text_length = Some(4e37);
        let placed = item.text_placement(Font::builtin()).unwrap();
        assert!(placed.bounds.is_finite());
        assert!(placed.center.is_finite());
        assert!((placed.center.x / 1e38 - 2.2).abs() < 1e-5);
    }
}
