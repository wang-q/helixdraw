//! Lay out resolved text, formulas and environments relative to the first baseline.
mod environments;
mod flow;

use crate::node::Node;
use crate::resource_limits::MAX_LAYOUT_OUTPUT_ITEMS;
use helixdraw_ir::{
    Anchor, Item, MathStyle, P, Rgba,
    font::{Cut, Face, Font},
    layout::{
        Align, Measure, MeasuredRow as Row, half_ex, line_gap, map_row_points,
        table::Column,
    },
};

/// Host font and column geometry in logical pixels.
#[derive(Clone, Copy)]
pub struct Options<'a> {
    /// Base text font, also used for wide glyphs missing from math faces.
    /// Supply this same font to the output writer.
    pub font: &'a Font,
    /// Default text family, restored by [`FontChange::Normal`].
    pub face: Face,
    /// Initial weight and slant for text runs.
    pub cut: Cut,
    /// Base em size in logical pixels.
    pub size: f32,
    /// Ink for text, formulas, rules and list markers.
    pub color: Rgba,
    /// Available width in logical pixels. Use `None` for natural width.
    pub width: Option<f32>,
    /// Horizontal alignment of lines within the column.
    pub align: Align,
}

/// A change in the surrounding text face, scoped to its children.
#[derive(Clone, Copy)]
pub enum FontChange {
    /// Select bold weight, keeping the current slant.
    Bold,
    /// Select regular weight, keeping the current slant.
    Medium,
    /// Select the italic cut at the current weight.
    Italic,
    /// Select the upright cut at the current weight.
    Upright,
    /// Toggle italic, including inside an already emphasized run.
    Emphasis,
    /// Return to the default family with plain weight and slant.
    Normal,
    /// Switch families without changing weight or slant.
    Family(Face),
}

/// Which baseline of a child box sits on the parent's baseline.
#[derive(Clone, Copy)]
pub enum Baseline {
    /// Align the first row or line with the parent baseline.
    Top,
    /// Place the box center a quarter em above the parent baseline.
    Center,
    /// Align the last row or line with the parent baseline.
    Bottom,
}

/// A resolved fragment. Text is literal and formulas contain layout nodes.
/// Parbox widths and extra line or row gaps are in em.
pub enum Part<'a> {
    /// Literal text, with ordinary spaces providing word boundaries.
    Text(&'a str),
    /// Insert a formula as a single inline box.
    Math {
        /// Label retained in the output item, never parsed during layout.
        source: &'a str,
        /// Initial math style used to lay out this formula.
        style: MathStyle,
        /// Resolved symbols and structures that determine the visible formula.
        body: Vec<Node>,
    },
    /// Apply a local text style to the nested parts.
    Styled(FontChange, Vec<Self>),
    /// Keep the contents on one line. Explicit breaks, paragraph boundaries
    /// and lists directly inside the box cause an error.
    Mbox(Vec<Self>),
    /// Lay out a list on separate lines with room for the markers.
    List {
        /// Use automatic numbering when true, bullets otherwise.
        numbered: bool,
        /// Each entry holds the parts of one list item, in reading order.
        items: Vec<Vec<Self>>,
    },
    /// A text table with optional solid rules and ragged rows.
    Tabular {
        /// Cell padding overrides are in logical pixels. Rules do not take a cell.
        columns: Vec<Column>,
        /// Supply at least one nonempty row and no more cells than data columns per row.
        rows: Vec<TableRow<'a>>,
        /// One count per row boundary, including the top and bottom (rows.len() + 1).
        rules: &'a [usize],
        /// Which part of the table to align with the surrounding text.
        baseline: Baseline,
    },
    /// Wrap a left-aligned paragraph inside an inline box.
    Parbox {
        /// Alignment of the wrapped block with the parent baseline.
        baseline: Baseline,
        /// Positive finite column width in em, independent of [`Options::width`].
        width: f32,
        /// Contents laid out using the surrounding text style.
        body: Vec<Self>,
    },
    /// Start another line with this much extra vertical space in em.
    Break(f32),
    /// End the paragraph without adding extra vertical space.
    Paragraph,
}

/// A ragged row with optional extra space below it, in em.
pub struct TableRow<'a> {
    /// One sequence of parts per cell, starting in the first data column.
    pub cells: Vec<Vec<Part<'a>>>,
    /// Signed change to the gap after this row, in em.
    pub gap: f32,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Typeface {
    face: Face,
    cut: Cut,
}

impl Typeface {
    fn changed(mut self, change: FontChange, default: Face) -> Self {
        let bold = self.cut.bold();
        let italic = self.cut.italic();
        match change {
            FontChange::Bold => self.cut = Cut::new(true, italic),
            FontChange::Medium => self.cut = Cut::new(false, italic),
            FontChange::Italic => self.cut = Cut::new(bold, true),
            FontChange::Upright => self.cut = Cut::new(bold, false),
            FontChange::Emphasis => self.cut = Cut::new(bold, !italic),
            FontChange::Family(face) => self.face = face,
            FontChange::Normal => {
                self.face = default;
                self.cut = Cut::Plain;
            }
        }
        self
    }
}

/// An unplaced block. Positions are relative to the first baseline.
#[derive(Default)]
pub struct Block {
    row: Row,
    last_base: f32,
    width: f32,
    formula: bool,
}

impl Block {
    /// A single formula with no enclosing column has its own native anchor.
    pub fn is_formula(&self) -> bool {
        self.formula
    }

    /// Width, ascent and descent in logical pixels relative to the first baseline.
    pub fn measure(&self) -> Measure {
        let ext = self.row.extents;
        Measure {
            width: self.width,
            up: ext.up,
            down: ext.down,
            half: (ext.up - ext.down) * 0.5,
        }
    }

    fn shift(&mut self, dx: f32, dy: f32) {
        for (item, _) in &mut self.row.items {
            map_row_points(item, |p| p.shifted(dx, dy));
        }
    }

    // A box ending in text can become the prefix of a longer line.
    fn keep_last_width(&mut self) {
        if let Some((Item::Text { text_length, .. }, Some(m))) =
            self.row.items.last_mut()
        {
            *text_length = Some(m.width);
        }
    }

    /// Place the first baseline at `(x, y)` and append items in drawing order.
    /// Row extents remain relative to that baseline. Set `more` when more items
    /// follow on the line so the final text run keeps its measured width.
    pub fn append_to(mut self, row: &mut Row, x: f32, y: f32, more: bool) {
        if more {
            self.keep_last_width();
        }
        row.extents
            .include(self.row.extents.up, self.row.extents.down);
        self.shift(x, y);
        row.items.append(&mut self.row.items);
    }

    fn add(&mut self, mut child: Self, x: f32, y: f32) {
        let ext = child.row.extents;
        self.row.extents.include(ext.up + y, ext.down - y);
        self.width = self.width.max(x + child.width);
        child.shift(x, y);
        self.row.items.append(&mut child.row.items);
    }

    fn stack(&mut self, line: Self, x: f32, first: bool, size: f32, gap: f32) {
        let base = if first {
            0.
        } else {
            (self.last_base - line_gap(size))
                .min(-self.row.extents.down - line.row.extents.up)
                - gap
        };
        self.last_base = base + line.last_base;
        self.add(line, x, base);
    }

    fn rebase(&mut self, baseline: Baseline, size: f32) {
        let dy = match baseline {
            Baseline::Top => return,
            Baseline::Center => size * 0.25 - self.measure().half,
            Baseline::Bottom => -self.last_base,
        };
        self.shift(0., dy);
        self.row.extents.up += dy;
        self.row.extents.down -= dy;
        self.last_base += dy;
    }

    /// Consume the block, keeping local positions and unrounded advances.
    pub fn into_row(self) -> Row {
        self.row
    }
}

struct Typesetter<'a> {
    font: &'a Font,
    face: Face,
    size: f32,
    color: Rgba,
    depth: usize,
    input_budget: usize,
    remaining: usize,
    numbering: usize,
}

impl Typesetter<'_> {
    // Empty cells and groups still cost work even though they emit nothing.
    fn visit(&mut self, count: usize) -> Result<(), String> {
        self.input_budget = self
            .input_budget
            .checked_sub(count)
            .ok_or("LaTeX fragment input limit exceeded")?;
        Ok(())
    }

    fn charge(&mut self, cost: usize) -> Result<(), String> {
        self.remaining = self
            .remaining
            .checked_sub(cost)
            .ok_or("LaTeX fragment layout limit exceeded")?;
        Ok(())
    }

    fn formula(
        &mut self,
        source: &str,
        body: &[Node],
        style: MathStyle,
    ) -> Result<Block, String> {
        let parts = crate::prepare_with_budget(
            body,
            self.color,
            style,
            &mut self.input_budget,
            Some(self.font),
        )?;
        self.charge(parts.items.len().max(1))?;
        let metrics = parts.metrics(self.size);
        let item = Item::Math {
            pos: P::new(0., 0.),
            anchor: Anchor::West,
            rotate: 0.,
            latex: source.to_owned(),
            size: self.size,
            color: self.color,
            style,
            metrics,
            parts,
        };
        let measure = Measure::formula(metrics);
        let mut block = Block {
            width: metrics.width,
            formula: true,
            ..Block::default()
        };
        block.row.extents.up = measure.up;
        block.row.extents.down = measure.down;
        block.row.items.push((item, Some(measure)));
        Ok(block)
    }
}

/// Measure all parts, retaining native text, formulas, table rules and bullets.
/// Returns an error if a wide formula glyph lacks an outline in the base font.
pub fn typeset(parts: &[Part<'_>], options: Options<'_>) -> Result<Block, String> {
    let Options {
        font,
        face,
        cut,
        size,
        color,
        width,
        align,
    } = options;
    if !size.is_finite() || size < 0. || width.is_some_and(|w| !w.is_finite() || w <= 0.)
    {
        return Err(
            "Expected a finite nonnegative size and positive column width".into(),
        );
    }
    let mut setter = Typesetter {
        font,
        face,
        size,
        color,
        depth: 0,
        remaining: MAX_LAYOUT_OUTPUT_ITEMS,
        input_budget: MAX_LAYOUT_OUTPUT_ITEMS,
        numbering: 0,
    };
    let block = if let [
        Part::Math {
            source,
            style,
            body,
        },
    ] = parts
        && width.is_none()
    {
        setter.formula(source, body, *style)?
    } else {
        setter.block(parts, Typeface { face, cut }, width, align)?
    };
    let m = block.measure();
    if ![m.width, m.up, m.down, m.half]
        .iter()
        .all(|n| n.is_finite())
        || block
            .row
            .items
            .iter()
            .any(|(item, _)| !item.geometry_is_finite())
    {
        return Err("LaTeX fragment geometry exceeds the supported range".into());
    }
    Ok(block)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn emphasis_toggles_italic_and_normal_resets_both_cut_and_family() {
        use FontChange::*;
        let plain = Typeface {
            face: Face::Ui,
            cut: Cut::Plain,
        };
        let code = plain.changed(Family(Face::Mono), Face::Ui);
        let bold = code.changed(Bold, Face::Ui);
        let emphasized = bold.changed(Emphasis, Face::Ui);
        assert_eq!(
            (emphasized.face, emphasized.cut),
            (Face::Mono, Cut::BoldItalic)
        );
        assert!(emphasized.changed(Emphasis, Face::Ui) == bold);
        assert!(emphasized.changed(Upright, Face::Ui) == bold);
        assert!(emphasized.changed(Medium, Face::Ui) == code.changed(Italic, Face::Ui));
        assert!(emphasized.changed(Normal, Face::Ui) == plain);
    }

    #[test]
    fn rebasing_preserves_the_total_height_and_the_spacing_of_the_lines() {
        for (baseline, last, half) in [
            (Baseline::Top, -12., -4.),
            (Baseline::Bottom, 0., 8.),
            (Baseline::Center, -5.5, 2.5),
        ] {
            let mut b = Block {
                last_base: -12.,
                ..Block::default()
            };
            b.row.extents.up = 8.;
            b.row.extents.down = 16.;
            b.rebase(baseline, 10.);
            let m = b.measure();
            assert_eq!((m.up + m.down, m.half, b.last_base), (24., half, last));
        }
    }

    #[test]
    fn a_stack_reserves_room_for_tall_content_before_applying_explicit_space() {
        let mut parent = Block::default();
        parent.row.extents.down = 10.;
        let mut child = Block {
            last_base: -4.,
            width: 10.,
            ..Block::default()
        };
        child.row.extents.up = 9.;
        child.row.extents.down = 6.;
        parent.stack(child, 3., false, 10., 2.);
        assert_eq!(parent.last_base, -25.);
        assert_eq!((parent.measure().width, parent.measure().down), (13., 27.));
    }

    #[test]
    fn input_and_output_costs_have_separate_nonwrapping_limits() {
        let mut setter = Typesetter {
            font: Font::builtin(),
            face: Face::Ui,
            size: 10.,
            color: Rgba::rgb(0., 0., 0.),
            depth: 0,
            input_budget: 2,
            remaining: 1,
            numbering: 0,
        };
        setter.visit(2).unwrap();
        assert!(setter.visit(1).unwrap_err().contains("input limit"));
        assert!(
            setter
                .charge(usize::MAX)
                .unwrap_err()
                .contains("layout limit")
        );
        setter.charge(1).unwrap();
        assert!(setter.charge(1).is_err());
    }

    pub(super) fn options() -> Options<'static> {
        Options {
            font: Font::builtin(),
            face: Face::Mono,
            cut: Cut::Plain,
            size: 10.,
            color: Rgba::rgb(0., 0., 1.),
            width: None,
            align: Align::Left,
        }
    }

    pub(super) fn labels(block: &Block) -> Vec<(&str, P)> {
        block
            .row
            .items
            .iter()
            .filter_map(|(item, _)| match item {
                Item::Text { text, pos, .. } => Some((text.as_str(), *pos)),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn a_formula_preserves_its_native_anchor_only_as_a_bare_fragment() {
        use crate::node::{Glyph, Mode};
        let math = [Part::Math {
            source: "x",
            body: vec![Node::Ord {
                glyph: Glyph::new('x'),
                mode: Mode::Math,
            }],
            style: MathStyle::Inline,
        }];
        let bare = typeset(&math, options()).unwrap();
        let column = typeset(
            &math,
            Options {
                width: Some(40.),
                align: Align::Right,
                ..options()
            },
        )
        .unwrap();
        assert!(bare.is_formula() && !column.is_formula());
        let expected = 40. - bare.measure().width;
        assert_eq!(column.measure().width, 40.);
        for (block, x) in [(bare, 0.), (column, expected)] {
            let row = block.into_row();
            let [
                (
                    Item::Math {
                        latex,
                        pos,
                        metrics,
                        parts,
                        ..
                    },
                    Some(m),
                ),
            ] = row.items.as_slice()
            else {
                panic!("missing formula")
            };
            assert_eq!(latex, "x");
            assert_eq!(*pos, P::new(x, 0.));
            assert_eq!((m.up, m.down), (metrics.ascent, metrics.descent));
            assert_eq!(metrics.width, parts.metrics(10.).width);
        }
    }

    #[test]
    fn inserting_a_block_fixes_the_last_advance_only_if_more_items_follow() {
        for more in [true, false] {
            let fragment = typeset(
                &[Part::Text("a"), Part::Break(0.25), Part::Text("bc")],
                options(),
            )
            .unwrap();
            let measure = fragment.measure();
            let mut row = Row::default();
            fragment.append_to(&mut row, 7., 9., more);
            assert_eq!(
                (row.extents.up, row.extents.down),
                (measure.up, measure.down)
            );
            let [
                (Item::Text { pos: first, .. }, _),
                (
                    Item::Text {
                        pos: last,
                        text_length,
                        ..
                    },
                    Some(width),
                ),
            ] = row.items.as_slice()
            else {
                panic!("missing row")
            };
            assert_eq!(*first, P::new(7., 9.));
            assert_eq!(*last, P::new(7., -5.5));
            assert_eq!(width.width, 12.);
            assert_eq!(*text_length, more.then_some(12.));
        }
    }

    #[test]
    fn finite_input_that_overflows_a_measured_line_is_an_error() {
        for (size, width) in [
            (10., Some(f32::NAN)),
            (-1., None),
            (f32::INFINITY, None),
            (10., Some(0.)),
        ] {
            let err = typeset(
                &[],
                Options {
                    size,
                    width,
                    ..options()
                },
            )
            .err()
            .unwrap();
            assert!(err.contains("nonnegative size"));
        }
        let err = typeset(
            &[Part::Text("ABCD")],
            Options {
                size: f32::MAX,
                ..options()
            },
        )
        .err()
        .unwrap();
        assert!(err.contains("geometry"), "{err}");
        assert!(labels(&typeset(&[], options()).unwrap()).is_empty());
    }
}
