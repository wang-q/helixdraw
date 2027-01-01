//! Validation must visit hidden ink without expanding the visible box.
use helixdraw_geometry::{
    Font,
    bounds::{checked_item_bounds, item_bounds, item_drawing_is_finite},
};
use helixdraw_ir::{Arrow, Item, P, Paint, Rgba, Style, Tips};

fn disk(x: f32) -> Item {
    Item::Circle {
        center: P::new(x, 0.),
        r: 4.,
        style: Style {
            fill: Some(Paint::Solid(Rgba::rgb(1., 0., 0.))),
            ..Style::default()
        },
    }
}

fn opacity(items: Vec<Item>) -> Item {
    Item::Opacity {
        opacity: 0.5,
        excluded: vec![1],
        items,
    }
}

#[test]
fn opacity_excludes_only_the_frame_contribution() {
    let font = Font::builtin();
    let group = opacity(vec![
        disk(1.),
        disk(100.),
        opacity(vec![disk(4.), disk(-40.)]),
    ]);
    let b = item_bounds(&group, font).unwrap();
    assert_eq!(b.min, P::new(-3., -4.));
    assert_eq!(b.max, P::new(8., 4.));
    assert_eq!(checked_item_bounds(&group, font), Ok(Some(b)));
    let hidden = opacity(vec![disk(1.), disk(f32::NAN)]);
    assert!(!item_drawing_is_finite(&hidden, font));
}

#[test]
fn clip_checks_hidden_ink_and_measures_unpainted_window() {
    let font = Font::builtin();
    let mut region = disk(3.);
    region.style_mut().unwrap().fill = None;
    let clip = |item| Item::Clip {
        region: Box::new(region.clone()),
        items: vec![item],
    };
    let normal = clip(disk(80.));
    assert_eq!(item_bounds(&normal, font), item_bounds(&disk(3.), font));
    assert_eq!(
        checked_item_bounds(&normal, font),
        Ok(item_bounds(&normal, font))
    );
    let mut huge = disk(0.);
    if let Item::Circle { r, .. } = &mut huge {
        *r = 3e38;
    }
    assert!(huge.geometry_is_finite());
    assert!(!item_drawing_is_finite(&clip(huge.clone()), font));
    assert!(!item_drawing_is_finite(
        &opacity(vec![disk(0.), huge]),
        font
    ));
}

#[test]
fn arrow_length_is_checked_even_without_visible_heads() {
    for closed in [false, true] {
        for tips in [Tips::Always, Tips::Never] {
            let item = Item::Line {
                pts: vec![P::new(0., 0.), P::new(3e38, 3e38)],
                closed,
                style: Style {
                    arrow: Arrow::End,
                    tips,
                    ..Style::default()
                },
            };
            assert!(!item_drawing_is_finite(&item, Font::builtin()));
        }
    }
}

#[test]
fn overflowing_union_inside_a_group_is_an_item_error() {
    let group = opacity(vec![disk(-2e38), disk(0.), disk(2e38)]);
    assert!(group.geometry_is_finite());
    assert!(!item_drawing_is_finite(&group, Font::builtin()));
}

#[test]
fn measured_and_painted_arrowheads_use_the_same_box() {
    use helixdraw_geometry::{bounds, geom, tips};
    let font = Font::builtin();
    for arrow in [Arrow::No, Arrow::Start, Arrow::End, Arrow::Both] {
        for stroke in [None, Some(Rgba::rgb(0., 0., 0.))] {
            let item = Item::Curve {
                p0: P::new(0., 0.),
                c1: P::new(10., 70.),
                c2: P::new(25., 20.),
                p3: P::new(50., 12.),
                style: Style {
                    arrow,
                    stroke,
                    width: 3.,
                    ..Style::default()
                },
            };
            let path = geom::resolve(&item).unwrap();
            let heads: Vec<_> = tips::arrowheads(&path, item.style().unwrap()).collect();
            let expected = item_bounds(&item, font);
            assert_eq!(bounds::checked_item_bounds(&item, font), Ok(expected));
            assert_eq!(
                bounds::bounds_with_arrowheads(&item, font, &heads),
                expected
            );
        }
    }
}

#[test]
fn a_formula_and_an_italic_run_share_the_layout_frame_but_not_the_ink() {
    use helixdraw_geometry::{
        bounds::{turned, words_box},
        bounds_of,
    };
    use helixdraw_ir::{
        Anchor, MathDraw, MathLayout, MathStyle,
        font::{Cut, Face},
    };
    let font = Font::builtin();
    let pos = P::new(50., 10.);
    let color = Rgba::rgb(0., 0., 0.);
    let anchor = Anchor::East;
    let size = 20.;
    let label = Item::Text {
        pos,
        anchor,
        color,
        size,
        rotate: -90.,
        face: Face::Serif,
        cut: Cut::Italic,
        text: "jf".into(),
        text_length: Some(40.),
    };
    let placed = label.text_placement(font).unwrap();
    let line = words_box(&label, font).unwrap();
    assert_eq!((line.min.x, line.max.x), (10., 50.));
    let width = 2.;
    let height = f64::from(Face::Serif.ascent(font));
    let depth = f64::from(Face::Serif.descent(font));
    let parts = MathLayout {
        baseline: height,
        axis: 0.25,
        width,
        height,
        depth,
        items: vec![MathDraw::Line {
            x: 0.,
            y: height,
            width,
            thickness: 0.04,
            dashed: false,
            color,
        }],
    };
    let formula = Item::Math {
        pos,
        anchor,
        color,
        size,
        rotate: -90.,
        latex: String::new(),
        style: MathStyle::Inline,
        metrics: parts.metrics(size),
        parts,
    };
    assert_eq!(words_box(&formula, font), Some(line));
    assert_eq!(turned(line, 0.), line);
    let frame = turned(line, -90.);
    let rule = item_bounds(&formula, font).unwrap();
    let ink = item_bounds(&label, font).unwrap();
    assert!(
        (rule.min.y - frame.min.y).abs() < 1e-4
            && (rule.max.y - frame.max.y).abs() < 1e-4
    );
    assert!(ink.min.y < frame.min.y && ink.max.y > frame.max.y);
    assert!(placed.gap.unwrap() > 0.);
    let combined = bounds_of(&[formula, label], font).unwrap();
    assert_eq!((combined.min.y, combined.max.y), (ink.min.y, ink.max.y));
    assert_eq!(words_box(&disk(0.), font), None);
}

#[test]
fn miter_limits_apply_to_the_closing_edge_and_every_other_join() {
    let font = Font::builtin();
    let apex = P::new(0., 4.);
    let triangle = |limit, repeat| {
        let mut pts = vec![apex, P::new(-3., 0.), P::new(3., 0.)];
        if repeat {
            pts.push(apex);
        }
        let item = Item::Line {
            pts,
            closed: true,
            style: Style {
                stroke: Some(Rgba::rgb(0., 0., 0.)),
                width: 4.,
                miterlimit: limit,
                ..Style::default()
            },
        };
        checked_item_bounds(&item, font).unwrap().unwrap()
    };
    // Miter ratios are 5/3 at the apex and sqrt(5) at both base corners.
    for (limit, x, y) in [
        (1.5, 5., 6.),
        (2., 5., 4. + 10. / 3.),
        (3., 7., 4. + 10. / 3.),
    ] {
        let b = triangle(limit, false);
        assert_eq!(b, triangle(limit, true));
        assert_eq!(b.min, P::new(-x, -2.));
        assert_eq!(b.max.x, x);
        assert!((b.max.y - y).abs() < 1e-5);
    }
}

#[test]
fn square_caps_follow_both_arc_directions_and_the_dashes_inside_the_arc() {
    use helixdraw_ir::{Cap, Dash};
    use std::f32::consts::SQRT_2;
    let arc = |from, to, dash| {
        let item = Item::Arc {
            center: P::new(0., 0.),
            r: 10.,
            from,
            to,
            style: Style {
                stroke: Some(Rgba::rgb(0., 0., 0.)),
                width: 2.,
                cap: Cap::Rect,
                dash,
                ..Style::default()
            },
        };
        item_bounds(&item, Font::builtin()).unwrap()
    };
    let b = arc(45., 135., None);
    assert_eq!(b, arc(135., 45., None));
    assert!((b.min.x + 6. * SQRT_2).abs() < 1e-5);
    assert!((b.max.x - 6. * SQRT_2).abs() < 1e-5);
    assert!((b.min.y - 4. * SQRT_2).abs() < 1e-5);
    assert_eq!(b.max.y, 11.);
    let dashed = arc(45., 135., Dash::of(&[1., 2.]));
    assert!((dashed.max.y - 10. - SQRT_2).abs() < 1e-5);
}

#[test]
fn ordinary_east_anchored_labels_keep_the_advance_and_extend_for_descenders() {
    use helixdraw_ir::{
        Anchor,
        font::{self, Cut, Face},
    };
    let bounds = |text: &str, size| {
        let label = Item::Text {
            text: text.into(),
            pos: P::new(100., 50.),
            size,
            anchor: Anchor::East,
            face: Face::Ui,
            cut: Cut::Plain,
            rotate: 0.,
            text_length: None,
            color: Rgba::rgb(0., 0., 0.),
        };
        item_bounds(&label, Font::builtin()).unwrap()
    };
    assert!(!Font::builtin().measured('汉'));
    let missing = bounds("汉", 14.);
    assert_eq!(missing.min.x, 86.);
    assert_eq!(missing.max.x, 100.);

    let name = bounds("Homo", 10.);
    let width = font::text_width("Homo", 10.);
    assert!((name.max.x - 100.).abs() < 1e-3);
    assert!((name.min.x - (100. - width)).abs() < 1e-3);
    assert!(font::ascent() > 0.7 && font::descent() > 0.1);
    let cap = bounds("H", 20.);
    let descender = bounds("Hg", 20.);
    assert!((cap.min.y - (50. - 20. * font::descent())).abs() < 1e-3);
    assert!((descender.max.y - (50. + 20. * font::ascent())).abs() < 1e-3);
    // The built-in g reaches 249 units below the baseline in a 1000-unit em.
    assert!((descender.min.y - (50. - 20. * 0.249)).abs() < 1e-3);
    assert!(descender.min.y < cap.min.y);
}

#[test]
fn bounds_distinguish_empty_input_the_pen_and_the_arrowhead() {
    use helixdraw_geometry::bounds_of;
    let font = Font::builtin();
    assert!(bounds_of(&[], font).is_none());
    let line = |arrow| Item::Line {
        pts: vec![P::new(0., 0.), P::new(100., 0.)],
        closed: false,
        style: Style {
            stroke: Some(Rgba::rgb(0., 0., 0.)),
            width: 6.,
            arrow,
            ..Style::default()
        },
    };
    let plain = bounds_of(&[line(Arrow::No)], font).unwrap();
    let arrow = bounds_of(&[line(Arrow::End)], font).unwrap();
    assert_eq!((plain.min.y, plain.max.y), (-3., 3.));
    assert!(arrow.max.y > plain.max.y);
    assert!(arrow.min.y < plain.min.y);
}
