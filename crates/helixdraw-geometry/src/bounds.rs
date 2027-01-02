//! Extents from resolved items and font metrics.

mod pen;

use crate::font::{self, Font};
use crate::ir::{Arrow, Bounds, Item, Join, P, Seg, Style};
use crate::{geom, tips};
use pen::Outline;

pub use crate::ir::{anchor_span, layout::Measure};

/// The box a turned run covers: its four corners swung about its own middle.
///
/// A run turns in place (`rotate` pivots on the middle of the box), so the box
/// is the same box, seen at an angle. The box a reader can draw a frame around
/// is the axis-aligned one that holds it.
pub fn turned(b: Bounds, degrees: f32) -> Bounds {
    if degrees == 0.0 {
        return b;
    }
    let middle = P::new(b.min.x.midpoint(b.max.x), b.min.y.midpoint(b.max.y));
    turned_about(b, degrees, middle)
}

/// Glyph overhangs use the layout frame's pivot, even when asymmetric.
fn turned_about(b: Bounds, degrees: f32, middle: P) -> Bounds {
    if degrees == 0. {
        return b;
    }
    let (sin, cos) = degrees.to_radians().sin_cos();
    let at = |p: P| {
        let (dx, dy) = (p.x - middle.x, p.y - middle.y);
        P::new(
            middle.x + dx * cos - dy * sin,
            middle.y + dx * sin + dy * cos,
        )
    };
    let mut out = Bounds::point(at(b.min));
    for corner in [
        P::new(b.min.x, b.max.y),
        P::new(b.max.x, b.min.y),
        P::new(b.max.x, b.max.y),
    ] {
        out.include(at(corner));
    }
    out
}

/// Measure a slice of resolved items, or return `None` if it has no extent.
///
/// Use the same font as the one used to lay out text. To check untrusted
/// coordinates, call [`checked_item_bounds`] on each top-level item first.
pub fn bounds_of(items: &[Item], font: &Font) -> Option<Bounds> {
    measure(items.iter(), font)
}

/// Combine the extents of an iterator without collecting a slice.
pub fn measure<'a>(
    items: impl Iterator<Item = &'a Item>,
    font: &Font,
) -> Option<Bounds> {
    items
        .filter_map(|item| item_bounds(item, font))
        .reduce(union)
}

/// Smallest axis-aligned rectangle containing both input boxes.
pub fn union(mut a: Bounds, b: Bounds) -> Bounds {
    a.include(b.min);
    a.include(b.max);
    a
}

/// The ink one item puts on the page.
///
/// Two parts: the shape itself, and the arrow tips that hang on its ends. A tip
/// is a shape of its own — it is drawn beyond the end the path gave up, and a
/// path with `stroke="none"` draws nothing but its tips — so the box has to take
/// it in as well.
pub fn item_bounds(item: &Item, font: &Font) -> Option<Bounds> {
    let shape = shape_bounds(item, font);
    let heads = item.style().and_then(|s| arrow_bounds(item, s));
    shape.into_iter().chain(heads).reduce(union)
}

/// Measure a shape with the same arrowheads that will be painted under its mask.
pub fn bounds_with_arrowheads(
    item: &Item,
    font: &Font,
    heads: &[tips::Arrowhead],
) -> Option<Bounds> {
    shape_bounds(item, font)
        .into_iter()
        .chain(heads.iter().filter_map(tip_bounds))
        .reduce(union)
}

/// Non-finite coordinates, drawn extents or arrow path length.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NonFinite;

/// Validate the entire subtree and return its contribution to the page.
/// Hidden or excluded children must still be safe to draw.
pub fn checked_item_bounds(
    item: &Item,
    font: &Font,
) -> Result<Option<Bounds>, NonFinite> {
    if !item.geometry_is_finite() {
        return Err(NonFinite);
    }
    checked_extent(item, font)
}

/// Whether geometry and every drawable extent, including arrow tips inside a
/// clip, remain finite after placement.
pub fn item_drawing_is_finite(item: &Item, font: &Font) -> bool {
    checked_item_bounds(item, font).is_ok()
}

// Raw geometry was checked recursively at the root of this subtree.
fn checked_extent(item: &Item, font: &Font) -> Result<Option<Bounds>, NonFinite> {
    let bounds = match item {
        Item::Opacity {
            items, excluded, ..
        } => {
            let mut extent = None;
            for (i, child) in items.iter().enumerate() {
                if let Some(b) = checked_extent(child, font)?
                    && !excluded.contains(&i)
                {
                    extent = Some(extent.map_or(b, |prev| union(prev, b)));
                }
            }
            extent
        }
        Item::Clip { region, items } => {
            checked_extent(region, font)?;
            for child in items {
                checked_extent(child, font)?;
            }
            geometry_bounds(region, font)
        }
        _ => {
            let shape = shape_bounds(item, font);
            let heads = if let Some(style) = item.style()
                && style.arrow != Arrow::No
                && let Some(path) = geom::resolve(item)
            {
                let (length, heads) = tips::measured_arrowheads(&path, style);
                if !length.unwrap_or_else(|| geom::length(&path)).is_finite() {
                    return Err(NonFinite);
                }
                heads.filter_map(|head| tip_bounds(&head)).reduce(union)
            } else {
                None
            };
            shape.into_iter().chain(heads).reduce(union)
        }
    };
    if bounds.is_some_and(|b| !b.is_finite()) {
        Err(NonFinite)
    } else {
        Ok(bounds)
    }
}

/// Use the same placed, painted outlines as the writers, even for an invisible shaft.
fn arrow_bounds(item: &Item, style: &Style) -> Option<Bounds> {
    if style.arrow == Arrow::No {
        return None;
    }
    let path = geom::resolve(item)?;
    tips::arrowheads(&path, style)
        .filter_map(|head| tip_bounds(&head))
        .reduce(union)
}

/// One tip's own box: its outline, and half the pen that draws it.
fn tip_bounds(tip: &tips::Arrowhead) -> Option<Bounds> {
    let mut pen = Outline::new(
        tip.stroke.map_or(0., |s| s.width * 0.5),
        tip.stroke
            .and_then(|s| (s.join == Join::Miter).then_some(s.miterlimit)),
    );
    let mut at = P::new(0., 0.);
    for &cmd in &tip.commands {
        match cmd {
            tips::Placed::Move(p) => {
                pen.end(false);
                pen.start(p);
                at = p;
            }
            tips::Placed::Line(b) => {
                pen.segment(geom::Seg::Line { a: at, b });
                at = b;
            }
            tips::Placed::Curve(c1, c2, p3) => {
                pen.segment(geom::Seg::Cubic { p0: at, c1, c2, p3 });
                at = p3;
            }
            tips::Placed::Close => pen.end(true),
        }
    }
    pen.end(false);
    pen.bounds()
}

/// The box of one item's ink, without the tips on its ends.
///
/// Unless explicitly included, an unpainted path has no extent. PGF counts
/// a path into the picture's box when it is *used*, so one that is only walked
/// leaves the box where it was (`pgfcorepathusage.code.tex:121-127`). That is
/// what makes a figure whose only ink is a tip as small as the tip.
fn shape_bounds(item: &Item, font: &Font) -> Option<Bounds> {
    if matches!(item, Item::Text { size, .. } | Item::Math { size, .. } if *size <= 0.0)
    {
        return None;
    }
    if matches!(item, Item::Point { .. }) {
        item.dot()?;
    }
    if let Some(style) = item.style()
        && style.fill.is_none()
        && !style.include_geometry
        && style.outer_stroke().is_none()
    {
        return None;
    }
    geometry_bounds(item, font)
}

/// A square cap on a dash can project beyond the ordinary stroke radius.
pub(crate) fn stroke_padding(style: &Style) -> f32 {
    Outline::stroke(style).pad()
}

/// The box of one item's geometry, whether or not anything is painted on it.
///
/// A clip's region is read this way: a window that is not drawn is still a
/// window, and the part of the drawing it shows has to be cut at its edge.
pub fn geometry_bounds(item: &Item, font: &Font) -> Option<Bounds> {
    match item {
        Item::Markers(batch) => bounds_of(&batch.extremes()?, font),
        // A window is as big as the window, not as big as what shows through it:
        // PGF stops counting the picture's size the moment a path is used as a
        // clip (`basiclayer/pgfcorepathusage.code.tex:172`), so everything inside
        // adds nothing and the region's own geometry is what is left. Page 187
        // measures it: that example's clipping circle is 2cm across, is never
        // drawn, and the picture is still 2cm square — while the visible lens is
        // 1cm wide.
        Item::Opacity {
            items, excluded, ..
        } => measure(
            items
                .iter()
                .enumerate()
                .filter(|(i, _)| !excluded.contains(i))
                .map(|(_, item)| item),
            font,
        ),
        Item::Clip { region, .. } => geometry_bounds(region, font),
        Item::Line { pts, closed, style } => {
            let mut pen = Outline::stroke(style);
            pen.start(pts.first().copied().unwrap_or(P::new(0., 0.)));
            for pair in pts.windows(2) {
                pen.segment(geom::Seg::Line {
                    a: pair[0],
                    b: pair[1],
                });
            }
            pen.end(*closed);
            pen.bounds()
        }
        Item::Curve { style, .. }
        | Item::Arc { style, .. }
        | Item::Wedge { style, .. } => {
            let path = geom::resolve(item)?;
            let mut pen = Outline::stroke(style);
            for seg in path.segs {
                pen.segment(seg);
            }
            pen.end(path.closed);
            pen.bounds()
        }
        Item::Rect {
            min,
            max,
            radius,
            style,
        } => Some(
            Bounds {
                min: *min,
                max: *max,
            }
            .grow(if *radius > 0. {
                stroke_padding(style)
            } else {
                style.edge()
            }),
        ),
        Item::Path { subpaths, style } => {
            let mut pen = Outline::stroke(style);
            for sub in subpaths {
                let mut at = sub.start;
                pen.start(at);
                for &seg in &sub.segs {
                    match seg {
                        Seg::Line(b) => {
                            pen.segment(geom::Seg::Line { a: at, b });
                            at = b;
                        }
                        Seg::Curve { c1, c2, to } => {
                            pen.segment(geom::Seg::Cubic {
                                p0: at,
                                c1,
                                c2,
                                p3: to,
                            });
                            at = to;
                        }
                    }
                }
                pen.end(sub.closed);
            }
            pen.bounds()
        }
        Item::Circle {
            center, r, style, ..
        } => Some(
            Bounds {
                min: P::new(center.x - r, center.y - r),
                max: P::new(center.x + r, center.y + r),
            }
            .grow(stroke_padding(style)),
        ),
        Item::Ellipse {
            center,
            rx,
            ry,
            style,
            ..
        } => Some(
            Bounds {
                min: P::new(center.x - rx, center.y - ry),
                max: P::new(center.x + rx, center.y + ry),
            }
            .grow(stroke_padding(style)),
        ),
        Item::Text {
            size,
            face,
            cut,
            rotate,
            ..
        } => {
            let placed = item.text_placement(font)?;
            let layout = placed.bounds;
            let mut ink = turned_about(layout, *rotate, placed.center);
            // The advance controls line breaking. Bearings and descenders
            // outside that advance also need room on the output page.
            let Ok(file) = font::outline_font(*face, font, *cut) else {
                return Some(ink);
            };
            let unit = size / f32::from(file.units_per_em());
            for (ch, pos) in placed.positions() {
                if let Some(rect) = file
                    .glyph_index(ch)
                    .and_then(|id| file.glyph_bounding_box(id))
                {
                    let at = |u: i16, v: i16| {
                        P::new(pos.x + f32::from(u) * unit, pos.y + f32::from(v) * unit)
                    };
                    let glyph = Bounds {
                        min: at(rect.x_min, rect.y_min),
                        max: at(rect.x_max, rect.y_max),
                    };
                    if glyph.min.x < layout.min.x
                        || glyph.min.y < layout.min.y
                        || glyph.max.x > layout.max.x
                        || glyph.max.y > layout.max.y
                    {
                        ink = union(ink, turned_about(glyph, *rotate, placed.center));
                    }
                }
            }
            Some(ink)
        }
        Item::Math {
            pos,
            anchor,
            metrics,
            parts,
            size,
            rotate,
            ..
        } => {
            let placed = metrics.place(*pos, *anchor);
            let (left, right) =
                parts.horizontal_overhang_with(&font::math::Faces::new(font));
            let mut ink = placed.bounds;
            ink.min.x -= left as f32 * size;
            ink.max.x += right as f32 * size;
            Some(turned_about(ink, *rotate, placed.center))
        }
        Item::Point { pos, dot: true, .. } => {
            Some(Bounds::point(*pos).grow(Item::DOT_RADIUS))
        }
        Item::Point { .. } => None,
    }
}

/// The box a run or a formula occupies, before any turn.
///
/// A mark's `outline=true` strokes this box grown by `inset`, and `name` hands the same
/// box out, so the two readers measure the words in one place.
pub fn words_box(item: &Item, font: &Font) -> Option<Bounds> {
    match item {
        Item::Math {
            pos,
            anchor,
            metrics,
            ..
        } => Some(metrics.place(*pos, *anchor).bounds),
        _ => item.text_placement(font).map(|p| p.bounds),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn asymmetric_ink_turns_around_its_baseline_pivot() {
        let b = Bounds {
            min: P::new(2., 1.),
            max: P::new(8., 3.),
        };
        let r = turned_about(b, 90., P::new(1., 1.));
        assert!((r.min.x + 1.).abs() < 1e-5 && (r.min.y - 2.).abs() < 1e-5);
        assert!((r.max.x - 1.).abs() < 1e-5 && (r.max.y - 8.).abs() < 1e-5);
        assert_eq!(turned(b, 0.), b);
    }

    #[test]
    fn a_turn_does_not_overflow_when_both_edges_are_far_from_the_origin() {
        let b = Bounds {
            min: P::new(2e38, 0.),
            max: P::new(2.4e38, 2e37),
        };
        let r = turned(b, 90.);
        assert!(r.is_finite(), "{r:?}");
        assert!((r.min.x / 1e38 - 2.1).abs() < 1e-5);
        assert!((r.max.x / 1e38 - 2.3).abs() < 1e-5);
        assert!((r.min.y / 1e37 + 1.).abs() < 1e-5);
        assert!((r.max.y / 1e37 - 3.).abs() < 1e-5);
    }

    #[test]
    fn italic_overhang_extends_the_ink_without_moving_the_line_box() {
        use crate::ir::{
            Anchor,
            font::{Cut, Face},
        };
        let font = Font::builtin();
        let label = |size, rotate| Item::Text {
            pos: P::new(2., 7.),
            anchor: Anchor::West,
            text: "jf".into(),
            size,
            face: Face::Serif,
            cut: Cut::Italic,
            rotate,
            color: crate::palette::text(),
            text_length: None,
        };
        let straight = label(40., 0.);
        let advance = words_box(&straight, font).unwrap();
        let ink = item_bounds(&straight, font).unwrap();
        assert!(
            ink.min.x < advance.min.x && ink.max.x > advance.max.x,
            "{ink:?} {advance:?}"
        );
        let rotated = label(40., 90.);
        assert_eq!(words_box(&rotated, font), Some(advance));
        let b = checked_item_bounds(&rotated, font).unwrap().unwrap();
        let center = straight.text_placement(font).unwrap().center;
        assert!((b.min.y - center.y - (ink.min.x - center.x)).abs() < 1e-4);
        assert!((b.max.y - center.y - (ink.max.x - center.x)).abs() < 1e-4);
        assert_eq!(item_bounds(&label(0., 90.), font), None);
    }

    #[test]
    fn the_drawing_font_contributes_formula_ink_beyond_the_advance() {
        use crate::ir::{
            Anchor, MathDraw, MathLayout, MathStyle,
            font::math::{FontId, font_data},
        };
        let font = Font::from_bytes(font_data("Math-Italic").unwrap()).unwrap();
        let color = crate::palette::text();
        let item = |font_id| {
            let parts = MathLayout {
                baseline: 0.75,
                axis: 0.25,
                width: 1.,
                height: 0.75,
                depth: 0.25,
                items: vec![MathDraw::Glyph {
                    x: 0.85,
                    y: 0.75,
                    scale: 0.5,
                    color,
                    font: font_id,
                    char_code: 'f' as u32,
                }],
            };
            Item::Math {
                pos: P::new(0., 0.),
                anchor: Anchor::West,
                rotate: 0.,
                latex: String::new(),
                size: 10.,
                color,
                style: MathStyle::Inline,
                metrics: parts.metrics(10.),
                parts,
            }
        };
        let expected = item_bounds(&item(FontId::MathItalic), &font).unwrap();
        assert!(expected.max.x > 10.);
        assert_eq!(
            item_bounds(&item(FontId::CjkRegular), &font),
            Some(expected)
        );
    }

    #[test]
    fn a_formula_turns_overhanging_rules_about_the_advance_center() {
        use crate::ir::{Anchor, MathDraw, MathLayout, MathStyle};
        let font = Font::builtin();
        let color = crate::palette::text();
        let parts = MathLayout {
            baseline: 0.75,
            axis: 0.25,
            width: 2.,
            height: 0.75,
            depth: 0.25,
            items: vec![MathDraw::Rect {
                x: -0.5,
                y: 0.,
                width: 2.75,
                height: 0.5,
                color,
            }],
        };
        let item = Item::Math {
            pos: P::new(3., 1.),
            anchor: Anchor::West,
            rotate: 90.,
            latex: String::new(),
            size: 8.,
            color,
            style: MathStyle::Inline,
            metrics: parts.metrics(8.),
            parts,
        };
        assert_eq!(
            words_box(&item, font),
            Some(Bounds {
                min: P::new(3., -1.),
                max: P::new(19., 7.)
            })
        );
        // The pivot is (11,3), with 4 extra pixels to the left and 2 to the right.
        let b = item_bounds(&item, font).unwrap();
        assert!((b.min.x - 7.).abs() < 1e-5 && (b.max.x - 15.).abs() < 1e-5);
        assert!((b.min.y + 9.).abs() < 1e-5 && (b.max.y - 13.).abs() < 1e-5);
    }

    #[test]
    fn hidden_children_are_measured_for_overflow_but_do_not_expand_the_frame() {
        let font = Font::builtin();
        let region = Item::Rect {
            min: P::new(-3., 2.),
            max: P::new(7., 6.),
            radius: 1.,
            style: Default::default(),
        };
        let clip = |r| Item::Clip {
            region: Box::new(region.clone()),
            items: vec![Item::Ellipse {
                center: P::new(25., 10.),
                rx: r,
                ry: 1.,
                style: Style {
                    include_geometry: true,
                    ..Default::default()
                },
            }],
        };
        let group = |r| Item::Opacity {
            items: vec![clip(2.), clip(r)],
            excluded: vec![1],
            opacity: 0.25,
        };
        assert_eq!(item_bounds(&region, font), None);
        let frame = geometry_bounds(&region, font);
        assert_eq!(checked_item_bounds(&group(8.), font), Ok(frame));
        assert_eq!(item_bounds(&group(8.), font), frame);
        assert!(!item_drawing_is_finite(&group(f32::NAN), font));
        let overflow = group(f32::MAX);
        assert!(overflow.geometry_is_finite());
        assert_eq!(checked_item_bounds(&overflow, font), Err(NonFinite));
    }

    #[test]
    fn temporary_pen_lifts_keep_cubic_extrema_without_joining_separate_runs() {
        use crate::ir::Subpath;
        let font = Font::builtin();
        let style = Style {
            stroke: Some(crate::palette::text()),
            width: 2.,
            ..Default::default()
        };
        let a = P::new(0., 0.);
        let b = P::new(10., 0.);
        let arch = Subpath::new(
            a,
            vec![Seg::Curve {
                c1: P::new(0., 8.),
                c2: P::new(10., 8.),
                to: b,
            }],
            false,
        );
        let line =
            Subpath::new(P::new(20., 0.), vec![Seg::Line(P::new(12., -3.))], false);
        let path = Item::Path {
            subpaths: vec![arch, line],
            style,
        };
        let extent = Bounds {
            min: P::new(-1., -4.),
            max: P::new(21., 7.),
        };
        assert_eq!(checked_item_bounds(&path, font), Ok(Some(extent)));
        assert_eq!(bounds_of(&[path], font), Some(extent));
    }

    #[test]
    fn dot_bounds_require_ink_and_ignore_the_path_stroke_width() {
        let p = P::new(3., -9.);
        let point = |dot, stroke| Item::Point {
            name: String::new(),
            pos: p,
            dot,
            style: Style {
                stroke,
                width: 100.,
                ..Default::default()
            },
        };
        let font = Font::builtin();
        let ink = Some(crate::palette::text());
        assert_eq!(item_bounds(&point(false, ink), font), None);
        assert_eq!(item_bounds(&point(true, None), font), None);
        assert_eq!(
            item_bounds(&point(true, ink), font),
            Some(Bounds::point(p).grow(Item::DOT_RADIUS))
        );
    }

    #[test]
    fn arrow_only_paths_use_the_tip_extent_in_all_measurement_modes() {
        use crate::ir::{Tip, TipKind};
        let font = Font::builtin();
        let mut style = Style {
            arrow: Arrow::End,
            width: 1.5,
            ..Default::default()
        };
        style.heads.nend = 1;
        style.heads.end[0] = Tip {
            kind: TipKind::Circle,
            length: 8.,
            width: 6.,
            ..Tip::head(1.)
        };
        // The resolved shaft has given up two pixels to this tip.
        assert_eq!(
            tips::shortening(&style.heads, style.arrow, style.width),
            (0., 2.)
        );
        let path = Item::Line {
            pts: vec![P::new(-50., 3.), P::new(10., 3.)],
            closed: false,
            style: style.clone(),
        };
        let heads =
            tips::arrowheads(&geom::resolve(&path).unwrap(), &style).collect::<Vec<_>>();
        let expected = Some(Bounds {
            min: P::new(4., 0.),
            max: P::new(12., 6.),
        });
        assert_eq!(shape_bounds(&path, font), None);
        assert_eq!(item_bounds(&path, font), expected);
        assert_eq!(bounds_with_arrowheads(&path, font, &heads), expected);
        assert_eq!(checked_item_bounds(&path, font), Ok(expected));
        let long = Item::Line {
            pts: vec![P::new(-2e38, 0.), P::new(2e38, 0.)],
            closed: false,
            style,
        };
        assert_eq!(checked_item_bounds(&long, font), Err(NonFinite));
    }

    #[test]
    fn mitered_and_rounded_tip_contours_include_their_pen_width() {
        use tips::Placed::*;
        let mut style = Style {
            stroke: Some(crate::palette::text()),
            width: 2.,
            ..Default::default()
        };
        for (join, x) in [(Join::Miter, 26_f32.sqrt()), (Join::Round, 1.)] {
            style.join = join;
            let tip = tips::Arrowhead {
                commands: vec![
                    Move(P::new(-5., -1.)),
                    Line(P::new(0., 0.)),
                    Line(P::new(-5., 1.)),
                    Close,
                ],
                stroke: style.outer_stroke(),
                fill: None,
            };
            let b = tip_bounds(&tip).unwrap();
            assert!((b.max.x - x).abs() < 1e-5, "{join:?} {b:?}");
            assert!(b.min.x <= -6. && b.min.y <= -2. && b.max.y >= 2.);
        }
    }
}
