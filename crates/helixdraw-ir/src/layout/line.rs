//! Shared line breaking, advances and measured rows for text and formulas.
use super::{LineExtents, Measure};
use crate::{
    Anchor, Item, P, Rgba,
    font::{Cut, Face, Font},
};

/// Which edge of a box's ink the lines are set against — TikZ's `align`, without
/// the values that only change how a *broken* right border looks (`flush left`
/// and its two siblings say the same thing here: the breaks are the same, and
/// the border left over is ragged either way).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Align {
    /// Align the start of each line with the left edge.
    Left,
    /// Center each line within the available width.
    Center,
    /// Align the end of each line with the right edge.
    Right,
    /// Both edges flush: the gaps between words grow until the line reaches the
    /// column. TikZ's `justify` — `pgfmanual-en-tikz-shapes.tex:1057-1067`.
    Justify,
}

/// Tolerance in logical pixels for both shape text and mixed captions.
pub const COLUMN_EPSILON: f32 = 1e-3;

/// A non-text neighbor such as a formula has no edge character. Dropping
/// a gap must not strand punctuation at either edge of the line.
pub fn break_at(left: Option<char>, right: Option<char>, space: bool) -> bool {
    if left.is_some_and(|c| NO_BREAK_AFTER.contains(&c))
        || right.is_some_and(|c| NO_BREAK_BEFORE.contains(&c))
    {
        return false;
    }
    space
        || (left == Some('-') && right != Some('-'))
        || left.is_some_and(is_cjk)
        || right.is_some_and(is_cjk)
}

/// A character Chinese type sets without spaces between its neighbours.
fn is_cjk(ch: char) -> bool {
    matches!(
        ch as u32,
        0x2E80..=0x9FFF | 0xF900..=0xFAFF | 0xFE30..=0xFE4F | 0xFF00..=0xFFEF
    )
}

/// Punctuation that may not start a line.
const NO_BREAK_BEFORE: &[char] = &[
    '，', '。', '、', '；', '：', '？', '！', '）', '」', '』', '》', '〉', '】', '”',
    '’', ',', '.', ';', ':', '?', '!', ')', ']', '}', '%',
];

/// Punctuation that may not end a line.
const NO_BREAK_AFTER: &[char] =
    &['（', '「', '『', '《', '〈', '【', '“', '‘', '(', '[', '{'];

/// Distance between the baselines of two lines of one block, in pixels —
/// TeX's `\baselineskip`, 1.2 em.
pub fn line_gap(size: f32) -> f32 {
    size * 1.2
}

/// Half a lower-case `x` at this size, in pixels: how far `mid` sits above the
/// baseline.
///
/// One expression for both readers — a line of type and a shape's box — so the
/// two cannot disagree about what `mid` means.
pub fn half_ex(face: Face, font: &Font, size: f32) -> f32 {
    0.5 * face.x_height(font) * size
}

/// Keep the unrounded advance independent of the visible, pixel-aligned run.
pub struct MeasuredRun<'a> {
    /// Text remaining after trimming whitespace at both ends.
    pub words: &'a str,
    /// Advance of the leading whitespace in logical pixels.
    pub lead: f32,
    /// Advance of `words` alone in logical pixels.
    pub width: f32,
    /// Advance of the original text including leading and trailing whitespace.
    pub advance: f32,
    face: Face,
    cut: Cut,
    size: f32,
}

impl<'a> MeasuredRun<'a> {
    /// Measure the visible text and retain the spacing of the complete run.
    pub fn new(text: &'a str, face: Face, cut: Cut, size: f32, font: &Font) -> Self {
        let words = text.trim();
        let advance = face.width(font, cut, text, size);
        let lead = &text[..text.len() - text.trim_start().len()];
        Self {
            words,
            advance,
            lead: if lead.is_empty() {
                0.
            } else {
                face.width(font, cut, lead, size)
            },
            width: if words.len() == text.len() {
                advance
            } else {
                face.width(font, cut, words, size)
            },
            face,
            cut,
            size,
        }
    }

    /// Place the trimmed text at its left baseline origin. Add [`Self::lead`]
    /// to the starting position first if necessary. `keep_width` records the
    /// measured width on the item for writers that honor it.
    pub fn place(&self, pos: P, color: Rgba, rotate: f32, keep_width: bool) -> Item {
        Item::Text {
            pos,
            anchor: Anchor::West,
            text: self.words.to_owned(),
            size: self.size,
            color,
            face: self.face,
            cut: self.cut,
            rotate,
            text_length: keep_width.then_some(self.width),
        }
    }
}

/// A baseline and its measured pieces before a shared rotation.
#[derive(Default)]
pub struct MeasuredRow {
    // Text and formulas rotate around their own boxes. Table rules and list
    // markers follow the same transform directly in drawing coordinates.
    /// Items in paint order. Rules and list markers placed directly in drawing
    /// coordinates can use `None` for their measurement.
    pub items: Vec<(Item, Option<Measure>)>,
    /// Largest ascent and descent among the measured items, in logical pixels.
    pub extents: LineExtents<f32>,
}

impl MeasuredRow {
    /// Append the visible portion after its leading space. Set `more` to keep
    /// the measured width when another run follows on the same line.
    pub fn push_run(
        &mut self,
        run: &MeasuredRun<'_>,
        start: P,
        color: Rgba,
        font: &Font,
        more: bool,
    ) {
        if !run.words.is_empty() {
            self.push(
                run.place(start.shifted(run.lead, 0.), color, 0., more),
                Measure::text(run.width, run.face, font, run.size),
            );
        }
    }

    /// Append an item with its baseline metrics and expand the row extents.
    pub fn push(&mut self, item: Item, measure: Measure) {
        self.extents.include(measure.up, measure.down);
        self.items.push((item, Some(measure)));
    }
}

/// Transform one of the text, math, rule or bullet items of a measured row.
pub fn map_row_points(item: &mut Item, f: impl Fn(P) -> P) {
    match item {
        Item::Text { pos, .. }
        | Item::Math { pos, .. }
        | Item::Circle { center: pos, .. } => *pos = f(*pos),
        Item::Line { pts, .. } => {
            for p in pts {
                *p = f(*p);
            }
        }
        _ => unreachable!("unexpected item in a measured row"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cjk_punctuation_and_hyphens_override_soft_break_opportunities() {
        for (l, r, space, expected) in [
            ('中', 'A', false, true),
            ('A', '中', false, true),
            ('（', '中', true, false),
            ('中', '。', true, false),
            ('A', '%', true, false),
            ('-', '-', false, false),
            ('-', 'A', false, true),
            ('a', 'b', false, false),
        ] {
            assert_eq!(break_at(Some(l), Some(r), space), expected, "{l}{r}");
        }
        assert!(break_at(None, None, true));
    }

    #[test]
    fn whitespace_advances_without_adding_visible_items_or_extents() {
        let font = Font::builtin();
        let mut row = MeasuredRow::default();
        let run = MeasuredRun::new("  ", Face::Mono, Cut::Plain, 10., font);
        row.push_run(&run, P::new(1., 2.), Rgba::rgb(0., 0., 0.), font, true);
        assert!(run.advance > 0.);
        assert_eq!((run.words, run.lead, run.width), ("", run.advance, 0.));
        assert!(row.items.is_empty());
        assert_eq!(row.extents.up + row.extents.down, 0.);
    }

    #[test]
    fn a_row_advances_over_outer_spaces_but_fits_only_the_visible_run() {
        let font = Font::builtin();
        let run = MeasuredRun::new(" ab  ", Face::Mono, Cut::Italic, 10., font);
        assert_eq!((run.lead, run.width, run.advance), (6., 12., 30.));
        let mut row = MeasuredRow::default();
        let ink = Rgba::rgb(0., 1., 0.);
        row.push_run(&run, P::new(2., 3.), ink, font, true);
        row.push_run(&run, P::new(2. + run.advance, 3.), ink, font, false);
        assert_eq!(row.items.len(), 2);
        for ((item, m), (x, length)) in
            row.items.iter_mut().zip([(8., Some(12.)), (38., None)])
        {
            map_row_points(item, |p| P::new(-p.y, p.x));
            let Item::Text {
                text,
                pos,
                text_length,
                cut,
                ..
            } = item
            else {
                panic!()
            };
            assert_eq!((text.as_str(), *cut), ("ab", Cut::Italic));
            assert_eq!((*pos, *text_length), (P::new(-3., x), length));
            assert_eq!(m.unwrap().width, 12.);
        }
        assert_eq!(row.extents.up, 9.35);
        assert!((row.extents.down - 2.65).abs() < 1e-5);
        assert_eq!(line_gap(10.), 12.);
        assert_eq!(half_ex(Face::Mono, font, 10.), 2.3375);
    }

    #[test]
    fn translating_row_decorations_moves_every_vertex_but_not_the_pen() {
        let style = crate::Style::default();
        let p = P::new(4., 3.);
        let q = P::new(8., -2.);
        let mut bullet = Item::Circle {
            center: p,
            r: 2.,
            style: style.clone(),
        };
        let mut rule = Item::Line {
            pts: vec![p, q],
            closed: false,
            style,
        };
        for item in [&mut bullet, &mut rule] {
            map_row_points(item, |p| p.shifted(5., -1.));
            assert_eq!(item.style().unwrap().width, 1.);
        }
        assert!(
            matches!(bullet, Item::Circle {center,r,..} if center == P::new(9.,2.) && r == 2.)
        );
        assert!(
            matches!(rule, Item::Line {pts,..} if pts == [P::new(9.,2.),P::new(13.,-3.)])
        );
    }
}
