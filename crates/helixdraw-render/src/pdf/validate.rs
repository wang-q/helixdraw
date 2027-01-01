use crate::ir::{Fading, Item, MarkerKind, MathDraw, Paint, Rgba, Style, TipFill};

pub(super) fn pdf_values_are_finite(item: &Item) -> bool {
    if !crate::ir::geometry_is_finite(item)
        || item
            .style()
            .is_some_and(|style| !style_values_are_finite(style))
    {
        return false;
    }
    match item {
        Item::Markers(batch) => match batch.kind() {
            MarkerKind::Outline(mark) => style_values_are_finite(&mark.style),
            MarkerKind::Circles(disks) => {
                style_values_are_finite(&disks.style)
                    && disks
                        .colors
                        .as_ref()
                        .is_none_or(|colors| colors.iter().copied().all(rgba_is_finite))
            }
        },
        Item::Text { color, .. } if !rgba_is_finite(*color) => false,
        Item::Math { parts, .. } => parts.items.iter().all(|part| match part {
            MathDraw::Glyph { color, .. }
            | MathDraw::Line { color, .. }
            | MathDraw::Rect { color, .. }
            | MathDraw::Path { color, .. } => rgba_is_finite(*color),
        }),
        Item::Opacity { items, opacity, .. } => {
            (0.0..=1.0).contains(opacity) && items.iter().all(pdf_values_are_finite)
        }
        Item::Clip { region, items } => {
            pdf_values_are_finite(region) && items.iter().all(pdf_values_are_finite)
        }
        _ => true,
    }
}

fn style_values_are_finite(style: &Style) -> bool {
    style.stroke.is_none_or(rgba_is_finite)
        && style.double.is_none_or(rgba_is_finite)
        && style.fill.as_ref().is_none_or(paint_values_are_finite)
        && style.fading.is_none_or(|fade| match fade {
            Fading::Side { angle, .. } => angle.is_finite(),
            Fading::Circle { solid } | Fading::Ring { solid } => solid.is_finite(),
        })
        && style
            .heads
            .start
            .iter()
            .chain(style.heads.end.iter())
            .all(|tip| {
                tip.ink.is_none_or(rgba_is_finite)
                    && match tip.fill {
                        TipFill::Colour(color) => rgba_is_finite(color),
                        TipFill::Open | TipFill::Ink | TipFill::Path => true,
                    }
            })
}

fn paint_values_are_finite(paint: &Paint) -> bool {
    match paint {
        Paint::Solid(color)
        | Paint::Ball(color)
        | Paint::Fade(color)
        | Paint::Pattern { color, .. } => rgba_is_finite(*color),
        Paint::Shade { top, bottom, angle } => {
            rgba_is_finite(*top) && rgba_is_finite(*bottom) && angle.is_finite()
        }
        Paint::Radial { center, edge } => {
            rgba_is_finite(*center) && rgba_is_finite(*edge)
        }
    }
}

fn rgba_is_finite(color: Rgba) -> bool {
    [color.r, color.g, color.b, color.a]
        .into_iter()
        .all(f32::is_finite)
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::ir::{P, Tile};

    #[test]
    fn every_source_of_pigment_must_have_finite_components() {
        let bad = Rgba::with_alpha(0., 0., 0., f32::NAN);
        let ok = Rgba::rgb(1., 1., 1.);
        for paint in [
            Paint::Solid(bad),
            Paint::Fade(bad),
            Paint::Ball(bad),
            Paint::Pattern {
                tile: Tile::Dots,
                color: bad,
            },
            Paint::Shade {
                top: ok,
                bottom: bad,
                angle: 0.,
            },
            Paint::Radial {
                center: bad,
                edge: ok,
            },
        ] {
            assert!(!paint_values_are_finite(&paint));
        }
        let mut style = Style::default();
        style.heads.end[0] = crate::ir::Tip {
            fill: TipFill::Colour(bad),
            ..crate::ir::Tip::head(2.)
        };
        style.heads.nend = 1;
        assert!(!style_values_are_finite(&style));
    }

    #[test]
    fn nested_clips_validate_the_region_and_the_contents() {
        let circle = |c| Item::Circle {
            center: P::new(0., 0.),
            r: 1.,
            style: Style {
                stroke: Some(c),
                ..Style::default()
            },
        };
        let ok = Rgba::rgb(0., 0., 0.);
        let bad = Rgba::rgb(0., f32::INFINITY, 0.);
        for (a, b) in [(ok, bad), (bad, ok)] {
            let clip = Item::Clip {
                region: Box::new(circle(a)),
                items: vec![circle(b)],
            };
            assert!(!pdf_values_are_finite(&Item::Opacity {
                items: vec![clip],
                excluded: vec![],
                opacity: 0.5
            }));
        }
    }

    #[test]
    fn marker_colors_are_validated_before_expansion_or_rasterization() {
        use crate::ir::{Disks, MarkerRaster};
        use helixdraw_geometry::{mark, scatter};
        let centers = vec![P::new(0., 0.); 2];
        let red = Rgba::rgb(1., 0., 0.);
        let request = Some(MarkerRaster {
            scale: 2,
            line: 4,
            col: 1,
        });
        for (ink, valid) in [(red, true), (Rgba::rgb(0., 0., f32::NAN), false)] {
            let mut shape = mark::shape("square", mark::Position::Length(0.)).unwrap();
            shape.fill = Some(Some(ink));
            let squares = scatter::outline(
                centers.clone(),
                &shape,
                &Style::default(),
                (1., 0.),
                request,
            );
            let circles = scatter::circles(
                centers.clone(),
                Box::new(Disks {
                    radius: 1.,
                    radii: None,
                    colors: Some(vec![red, ink]),
                    style: Style::default(),
                }),
                request,
            );
            for batch in [squares, circles] {
                assert!(batch.geometry_is_finite());
                assert_eq!(pdf_values_are_finite(&batch), valid);
            }
        }
    }

    #[test]
    fn formula_ink_is_checked_on_every_part_even_with_a_valid_outer_color() {
        use crate::ir::{Anchor, MathLayout, MathStyle, font::math::FontId};
        let ink = Rgba::rgb(0., 0., 0.);
        let bad = Rgba::with_alpha(1., 0., 0., f32::NAN);
        for (letter, bar, valid) in
            [(ink, ink, true), (bad, ink, false), (ink, bad, false)]
        {
            let parts = MathLayout {
                width: 1.,
                height: 1.,
                depth: 0.,
                baseline: 1.,
                axis: 0.25,
                items: vec![
                    MathDraw::Glyph {
                        x: 0.,
                        y: 1.,
                        scale: 1.,
                        font: FontId::MathItalic,
                        char_code: 'x' as u32,
                        color: letter,
                    },
                    MathDraw::Line {
                        x: 0.,
                        y: 0.2,
                        width: 1.,
                        thickness: 0.04,
                        dashed: false,
                        color: bar,
                    },
                ],
            };
            let item = Item::Math {
                pos: P::new(0., 0.),
                anchor: Anchor::West,
                size: 12.,
                rotate: 0.,
                color: ink,
                style: MathStyle::Inline,
                latex: String::new(),
                metrics: parts.metrics(12.),
                parts,
            };
            assert!(item.geometry_is_finite());
            assert_eq!(pdf_values_are_finite(&item), valid);
        }
    }
}
