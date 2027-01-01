//! Build and move a batch or a row through the public IR interface.
use helixdraw_ir::{
    Anchor, Fading, Item, MarkerKind, MarkerOutline, MarkerRaster, Markers, MathBox,
    MathDraw, MathLayout, MathStyle, OutlineCommand, P, Paint, Rgba, Seg, Style,
    font::{Cut, Face, Font},
    geometry_is_finite,
    layout::{Measure, MeasuredRow, MeasuredRun, map_row_points},
};

const INK: Rgba = Rgba::rgb(0.1, 0.2, 0.3);

fn outline() -> MarkerKind {
    MarkerKind::Outline(Box::new(MarkerOutline {
        cmds: vec![
            OutlineCommand::Move(P::new(-1., 0.)),
            OutlineCommand::Line(P::new(1., 0.)),
        ],
        style: Style {
            stroke: Some(INK),
            ..Style::default()
        },
        lx: 1.,
        ax: 0.,
        slant: 0.,
        ex: (0., 1.),
        ey: (-1., 0.),
    }))
}

#[test]
fn translation_moves_the_shared_outline_extremes_but_keeps_source_and_order() {
    let mut batch = Markers::new(
        vec![P::new(5., -3.), P::new(0., 8.)],
        outline(),
        Some(MarkerRaster {
            scale: 3,
            line: 4,
            col: 5,
        }),
    );
    batch.translate(P::new(1., 2.));
    let request = batch.request().unwrap();
    assert_eq!(
        (batch.raster_scale(), request.line, request.col),
        (Some(3), 4, 5)
    );
    let ends = |item: Item| {
        let Item::Path { subpaths, style } = item else {
            panic!("missing outline")
        };
        assert_eq!(style.stroke, Some(INK));
        let path = &subpaths[0];
        let Seg::Line(end) = path.segs[0] else {
            panic!("missing line")
        };
        (path.start, end)
    };
    assert_eq!(
        batch.paths().map(ends).collect::<Vec<_>>(),
        [
            (P::new(6., -2.), P::new(6., 0.)),
            (P::new(1., 9.), P::new(1., 11.))
        ]
    );
    assert_eq!(
        batch.extremes().unwrap().map(ends),
        [
            (P::new(1., -2.), P::new(1., 0.)),
            (P::new(6., 9.), P::new(6., 11.))
        ]
    );
    assert!(geometry_is_finite(&Item::Markers(Box::new(batch))));
    let empty = Markers::new(vec![], outline(), None);
    assert!(empty.extremes().is_none());
    assert_eq!(empty.paths().len(), 0);
}

#[test]
fn a_trimmed_text_run_and_formula_share_one_translated_baseline() {
    let font = Font::builtin();
    let run = MeasuredRun::new("  AB ", Face::Mono, Cut::Plain, 10., font);
    let mut row = MeasuredRow::default();
    row.push_run(&run, P::new(2., 5.), INK, font, true);
    let metrics = MathBox {
        width: 16.,
        ascent: 14.,
        descent: 4.,
    };
    row.push(
        Item::Math {
            pos: P::new(2. + run.advance, 5.),
            anchor: Anchor::West,
            rotate: 0.,
            latex: "x".into(),
            size: 16.,
            color: INK,
            style: MathStyle::Inline,
            metrics,
            parts: MathLayout {
                width: 1.,
                height: 0.875,
                depth: 0.25,
                baseline: 0.875,
                axis: 0.25,
                items: vec![MathDraw::Glyph {
                    x: 0.,
                    y: 0.875,
                    scale: 1.,
                    font: helixdraw_ir::math_font::FontId::MathItalic,
                    char_code: 'x' as u32,
                    color: INK,
                }],
            },
        },
        Measure::formula(metrics),
    );
    assert_eq!((row.extents.up, row.extents.down), (14., 4.));
    for (item, _) in &mut row.items {
        map_row_points(item, |p| p.shifted(4., -3.));
    }
    let text = row.items[0].0.text_placement(font).unwrap();
    let Item::Math {
        pos,
        anchor,
        metrics,
        ..
    } = row.items[1].0
    else {
        panic!("missing formula")
    };
    let formula = metrics.place(pos, anchor);
    assert_eq!(text.origin, P::new(18., 2.));
    assert_eq!(text.gap, Some(0.));
    assert_eq!(formula.origin, P::new(36., 2.));
    assert_eq!(formula.bounds.min.x - text.bounds.max.x, 6.);
}

#[test]
fn invalid_paint_geometry_is_rejected_inside_a_clip() {
    let circle = |style| Item::Circle {
        center: P::new(5., 0.),
        r: 3.,
        style,
    };
    for style in [
        Style {
            fading: Some(Fading::Ring { solid: f32::NAN }),
            ..Style::default()
        },
        Style {
            fill: Some(Paint::Shade {
                top: INK,
                bottom: INK,
                angle: f32::INFINITY,
            }),
            ..Style::default()
        },
    ] {
        let clip = Item::Clip {
            region: Box::new(circle(Style::default())),
            items: vec![circle(style)],
        };
        assert!(!geometry_is_finite(&clip));
    }
}

#[test]
fn invalid_axes_and_radii_do_not_pass_as_finite_paths() {
    let center = P::new(5., 6.);
    let style = Style::default;
    let bad = f32::INFINITY;
    let items = [
        Item::Rect {
            min: center,
            max: center,
            radius: bad,
            style: style(),
        },
        Item::Wedge {
            center,
            inner: bad,
            outer: 2.,
            from: 0.,
            to: 45.,
            style: style(),
        },
        Item::Arc {
            center,
            r: 1.,
            from: 0.,
            to: bad,
            style: style(),
        },
        Item::Curve {
            p0: center,
            c1: center,
            c2: P::new(bad, 0.),
            p3: center,
            style: style(),
        },
        Item::Line {
            pts: vec![center, P::new(0., bad)],
            closed: true,
            style: style(),
        },
    ];
    for item in items {
        assert!(!geometry_is_finite(&item), "{item:?}");
    }
}

#[test]
fn a_padded_page_keeps_label_frames_and_picture_diagnostics_in_item_order() {
    use helixdraw_ir::{Drawing, PicCall, SourceOrigin, check_text};

    let font = Font::builtin();
    let mut row = MeasuredRow::default();
    let mut origins = Vec::new();
    for (copy, label) in [(1, "A&B"), (2, "Z\u{b}X")] {
        let run = MeasuredRun::new(label, Face::Mono, Cut::Plain, 10., font);
        row.push_run(&run, P::new(8., copy as f32 * 20.), INK, font, false);
        origins.push(SourceOrigin {
            usepic: Some(PicCall {
                line: 25,
                each_copy: Some(copy),
            }),
            ..SourceOrigin::leaf(7, None)
        });
    }
    let items = row
        .items
        .into_iter()
        .map(|(item, _)| item)
        .collect::<Vec<_>>();
    let mut frame = items[0].text_placement(font).unwrap().bounds;
    frame.include(items[1].text_placement(font).unwrap().bounds.max);
    let drawing = Drawing {
        items: &items,
        bounds: frame.grow(2.),
        font,
    };
    let (width, height) = drawing.size();
    assert!((width - 22.).abs() < 1e-5 && (height - 36.).abs() < 1e-5);
    let problems = drawing
        .items
        .iter()
        .zip(&origins)
        .filter_map(|(item, at)| {
            let Item::Text { text, .. } = item else {
                panic!("expected a label")
            };
            check_text(text).err().map(|err| (at, err))
        })
        .collect::<Vec<_>>();
    let [(at, error)] = problems.as_slice() else {
        panic!("{problems:?}")
    };
    assert_eq!((at.line, at.each_copy), (7, None));
    let call = at.usepic.unwrap();
    assert_eq!((call.line, call.each_copy), (25, Some(2)));
    assert!(error.contains("U+000B"));
}

#[test]
fn breaks_keep_punctuation_with_the_formula_in_a_mixed_caption() {
    use helixdraw_ir::layout::break_at;

    // A formula is the neighbor with no edge character in “图（x） 示例”.
    assert!(!break_at(Some('（'), None, true));
    assert!(!break_at(None, Some('）'), true));
    assert!(break_at(Some('）'), Some('示'), true));
    assert!(break_at(Some('示'), Some('例'), false));
    assert!(break_at(Some('图'), None, false));
    assert!(break_at(None, Some('示'), false));
    assert!(break_at(Some('-'), Some('b'), false));
    assert!(!break_at(Some('-'), Some('-'), false));
}

#[test]
fn a_rule_follows_the_visible_run_to_the_next_baseline() {
    use helixdraw_ir::layout::{half_ex, line_gap};

    let font = Font::builtin();
    let size = 20.;
    let run = MeasuredRun::new(" 示例", Face::Ui, Cut::Plain, size, font);
    let blank = MeasuredRun::new(" ", Face::Ui, Cut::Plain, size, font);
    let mut row = MeasuredRow::default();
    let base = P::new(0., 0.);
    row.push_run(&blank, base, INK, font, false);
    row.push_run(&run, base, INK, font, false);
    assert_eq!(row.items.len(), 1);
    let mut rule = Item::Line {
        pts: vec![base, base.shifted(run.width, 0.)],
        closed: false,
        style: Style {
            stroke: Some(INK),
            ..Default::default()
        },
    };
    let shift = |p: P| p.shifted(10., -line_gap(size));
    map_row_points(&mut row.items[0].0, shift);
    map_row_points(&mut rule, |p| {
        shift(p).shifted(run.lead, half_ex(Face::Ui, font, size))
    });
    let placed = row.items[0].0.text_placement(font).unwrap();
    let Item::Line { pts, .. } = rule else {
        panic!()
    };
    assert_eq!(placed.origin.y, -24.);
    assert_eq!(pts[0].x, placed.origin.x);
    assert!((pts[1].x - placed.bounds.max.x).abs() < 1e-4);
    assert!((pts[0].y - placed.origin.y - font.x_height() * size * 0.5).abs() < 1e-5);
}

#[test]
fn a_compound_marker_keeps_its_curve_and_pen_when_translated_as_a_batch() {
    use helixdraw_ir::{Bounds, OutlineCommand::*, outer_width, point_is_finite};
    let MarkerKind::Outline(mut mark) = outline() else {
        unreachable!()
    };
    mark.style.double = Some(Rgba::rgb(1., 1., 1.));
    mark.style.core = Some(2.);
    mark.cmds.extend([
        Move(P::new(0., -2.)),
        Curve(P::new(1., -2.), P::new(1., 2.), P::new(0., 2.)),
        Close,
    ]);
    let mut batch = Markers::new(vec![P::new(1., 0.)], MarkerKind::Outline(mark), None);
    batch.translate(P::new(5., 4.));
    let Item::Path { subpaths, style } = batch.at(0) else {
        panic!()
    };
    let [line, cap] = subpaths.as_slice() else {
        panic!()
    };
    assert!(!line.closed && cap.closed);
    assert_eq!(cap.start, P::new(8., 4.));
    let [Seg::Curve { c1, c2, to }] = cap.segs[..] else {
        panic!()
    };
    assert_eq!(
        [c1, c2, to],
        [P::new(8., 5.), P::new(4., 5.), P::new(4., 4.)]
    );
    let [Seg::Line(end)] = line.segs[..] else {
        panic!()
    };
    let mut hull = Bounds::point(cap.start);
    for p in [line.start, end, c1, c2, to] {
        assert!(point_is_finite(p));
        hull.include(p);
    }
    let padded = hull.grow(outer_width(&style) / 2.);
    assert!(padded.is_finite());
    assert_eq!((padded.min, padded.max), (P::new(2., 1.), P::new(10., 7.)));
}
