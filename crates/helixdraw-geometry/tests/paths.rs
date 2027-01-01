//! Construct, decorate and measure paths through the public geometry API.
use helixdraw_geometry::{
    Bounds, Font, P, Seg, Subpath, bounds_of,
    geom::{self, Pattern, PatternKind, Pitch, meet},
    ir::{Item, Style},
    mark::{self, Anchor, Position, Shorten},
};

fn line(len: f32) -> geom::Path {
    geom::Path {
        segs: vec![geom::Seg::Line {
            a: P::new(0., 0.),
            b: P::new(len, 0.),
        }],
        closed: false,
    }
}

#[test]
fn three_knots_constrain_the_arc_and_the_interpolating_curve() {
    let (a, b, c) = (P::new(1., 0.), P::new(0., 1.), P::new(-1., 0.));
    assert_eq!(geom::circle_through(a, b, c).unwrap(), (P::new(0., 0.), 1.));
    assert!(geom::circle_through(a, a, c).is_err());
    let arc = geom::arc_through(a, b, c).unwrap();
    let forward = geom::bezier_through(a, b, c).unwrap();
    let bridged = geom::merge_path(&[arc.clone(), forward], true).unwrap();
    assert_eq!(bridged.segs.len(), 4);
    assert_eq!(bridged.segs[2], Seg::Line(a));
    assert!(bridged.closed);

    // Reversing the second curve removes the need for a connecting line.
    assert!(matches!(arc.segs[0],Seg::Curve{to,..} if to==b));
    let curve = geom::bezier_through(c, b, a).unwrap();
    let Seg::Curve { c1, c2, to } = curve.segs[0] else {
        panic!()
    };
    assert_eq!(to, a);
    assert!((3. * (c1.y + c2.y) / 8. - b.y).abs() < 1e-5);
    let joined = geom::merge_path(&[arc, curve], true).unwrap();
    assert_eq!(joined.segs.len(), 3);
    assert!(geom::merge_path(&[joined], false).is_err());
}

#[test]
fn hobby_closes_smoothly_and_a_two_knot_curve_stays_straight() {
    let a = P::new(1., 0.);
    let b = P::new(0., 1.);
    let c = P::new(-1., 0.);
    assert!(geom::hobby(&[a, a], false).is_err());
    let path = geom::hobby(&[a, b, c], false).unwrap();
    let Seg::Curve { c1, c2, to } = path.segs[0] else {
        panic!()
    };
    assert_eq!(to, b);
    assert!((c1.y - 0.552285).abs() < 1e-4 && (c2.y - 1.).abs() < 1e-4);
    let ring = geom::hobby(&[a, b, c, P::new(0., -1.)], true).unwrap();
    assert!(ring.closed);
    assert_eq!(ring.segs.len(), 4);
    assert!(
        matches!(ring.segs[3],Seg::Curve{to,c2,..} if to==a && (c2.x-1.).abs()<1e-5 && c2.y<0.)
    );
    assert_eq!(geom::hobby(&[a, b], false).unwrap().segs, [Seg::Line(b)]);
}

#[test]
fn project_a_star_and_its_frame_onto_a_page() {
    let o = P::new(0., 0.);
    let data = Bounds::point(o).grow(1.);
    let page = Bounds {
        min: P::new(5., -3.),
        max: P::new(85., 37.),
    };
    let symbol = geom::star(o, 5, 1., 0.5, 0.).unwrap();
    assert!(geom::viewport(Bounds::ORIGIN, page).is_err());
    let mapped =
        geom::transform_path(&symbol, geom::viewport(data, page).unwrap()).unwrap();
    assert_eq!(mapped.start, P::new(85., 17.));
    assert_eq!(mapped.segs.len(), 9);
    assert!(mapped.closed);
    assert!(geom::polygon(P::new(1., 0.), 2, 1., 0.).is_err());
    let hex = geom::polygon(P::new(1., 0.), 6, 1., 0.).unwrap();
    let plane =
        geom::project_plane(&hex, [P::new(10., 10.), P::new(4., 2.), P::new(-4., 2.)])
            .unwrap();
    assert_eq!(plane.start, P::new(18., 14.));
    let paths = geom::merge_path(
        &[
            Subpath::new(o, vec![], false),
            Subpath::new(plane.start, vec![], false),
        ],
        false,
    )
    .unwrap();
    assert_eq!(paths.segs, [Seg::Line(plane.start)]);
}

#[test]
fn reversed_start_and_forward_end_marks_leave_a_measurable_shaft() {
    let path = line(60.);
    let mut first = mark::shape("triangle", Position::Length(0.)).unwrap();
    first.reversed = true;
    first.anchor = Anchor::Tip;
    first.shorten = Some(Shorten::Start);
    let mut last = mark::shape("stealth", Position::Fraction(1.)).unwrap();
    last.anchor = Anchor::Tip;
    last.shorten = Some(Shorten::End);
    let placed = mark::place(&path, &Style::default(), &[first, last], 1.).unwrap();
    assert_eq!((placed.trim_start, placed.trim_end), (10., 10.));
    let shaft = geom::slice(&path, placed.trim_start, 60. - placed.trim_end).unwrap();
    assert_eq!(geom::length(&shaft), 40.);
    let b = bounds_of(&placed.items, Font::builtin()).unwrap();
    assert_eq!((b.min.x, b.max.x), (0., 60.));
}

#[test]
fn every_mark_uses_one_subpath_and_only_open_marks_inherit_a_stroke() {
    let style = Style {
        stroke: Some(helixdraw_geometry::palette::text()),
        ..Style::default()
    };
    for (name, count, closed) in [
        ("circle", 4, true),
        ("box", 3, true),
        ("diamond", 3, true),
        ("|", 1, false),
        ("triangle", 2, true),
        ("stealth", 3, true),
        ("kite", 3, true),
        ("latex", 2, true),
        (">", 2, false),
    ] {
        let spec = mark::shape(name, Position::Fraction(0.5)).unwrap();
        let placed = mark::place(&line(40.), &style, &[spec], 1.).unwrap();
        let [
            Item::Path {
                subpaths,
                style: paint,
            },
        ] = placed.items.as_slice()
        else {
            panic!("{name}")
        };
        assert_eq!(subpaths.len(), 1);
        assert_eq!(
            (subpaths[0].closed, subpaths[0].segs.len()),
            (closed, count),
            "{name}"
        );
        assert_eq!(paint.fill.is_some(), closed);
        assert_eq!(paint.stroke.is_some(), !closed);
    }
    assert!(mark::parse_kind("unknown").is_err());
}

#[test]
fn invalid_mark_placement_identifies_the_offending_member() {
    let mut m = mark::shape("circle", Position::Length(2.)).unwrap();
    m.shorten = Some(Shorten::Start);
    let mut other = m.clone();
    let style = Style::default();
    for (d, reason) in [(21., "past"), (8., "Only one")] {
        other.position = Position::Length(d);
        let e = mark::place(&line(20.), &style, &[m.clone(), other.clone()], 1.)
            .unwrap_err();
        assert!(e.contains(reason) && e.ends_with("item 2"), "{e}");
    }
    let mut path = line(20.);
    path.closed = true;
    for (p, reason) in [
        (path, "closed"),
        (line(0.), "positive length"),
        (line(5.), "leaving no path"),
    ] {
        assert!(
            mark::place(&p, &style, std::slice::from_ref(&m), 1.)
                .unwrap_err()
                .contains(reason)
        );
    }
}

fn pattern(kind: PatternKind, pitch: Pitch) -> Pattern {
    Pattern {
        kind,
        pitch,
        amplitudes: vec![3., 2.],
        start: 0.,
        stop: 1.,
        connect: false,
    }
}

#[test]
fn a_partial_decoration_respects_pitch_phase_and_the_bare_ends() {
    use PatternKind::*;
    for (kind, per_cycle) in [(Wave, 16), (Square, 4), (Zigzag, 4)] {
        let p = Pattern {
            start: 0.25,
            stop: 0.875,
            connect: true,
            ..pattern(kind, Pitch::Length(8.))
        };
        let Item::Line { pts, closed, .. } =
            p.sample(&line(32.), Style::default()).unwrap()
        else {
            panic!()
        };
        assert!(!closed);
        assert_eq!(pts[0], P::new(0., 0.));
        assert_eq!(pts[1], P::new(8., 0.));
        assert_eq!(pts[pts.len() - 2], P::new(24., 0.));
        assert_eq!(pts.last(), Some(&P::new(32., 0.)));
        let peak = if p.kind == Square {
            2
        } else {
            1 + per_cycle / 4
        };
        assert_eq!(pts[peak].y, 3.);
        assert_eq!(pts[peak + per_cycle / 2].y, -2.);
    }
}

#[test]
fn coils_return_on_the_opposite_side_and_close_without_a_spoke() {
    let mut p = pattern(PatternKind::Coil, Pitch::Count(2));
    let mut path = line(40.);
    let Item::Path { subpaths, .. } = p.sample(&path, Style::default()).unwrap() else {
        panic!()
    };
    let [
        Seg::Curve { c1: a, .. },
        Seg::Curve { c1: b, .. },
        Seg::Curve { to, .. },
    ] = subpaths[0].segs.as_slice()
    else {
        panic!()
    };
    assert!(a.y > 0. && b.y < 0.);
    assert_eq!(*to, P::new(40., 0.));
    path.closed = true;
    let Item::Path { subpaths, .. } = p.sample(&path, Style::default()).unwrap() else {
        panic!()
    };
    assert!(subpaths[0].closed && subpaths[0].segs.len() == 4);
    p.pitch = Pitch::Count(1);
    assert!(p.sample(&path, Style::default()).is_err());
}

#[test]
fn decoration_errors_are_reported_before_sampling() {
    let mut p = pattern(PatternKind::Wave, Pitch::Count(usize::MAX));
    let sample = |p: &Pattern| p.sample(&line(40.), Style::default());
    assert!(sample(&p).unwrap_err().contains("100,000"));
    p.pitch = Pitch::Length(41.);
    assert!(sample(&p).unwrap_err().contains("no complete cycle"));
}

#[test]
fn a_decoration_requires_positive_pitch() {
    for pitch in [Pitch::Count(0), Pitch::Length(0.), Pitch::Length(f32::NAN)] {
        let p = pattern(PatternKind::Wave, pitch);
        assert!(p.sample(&line(40.), Style::default()).is_err());
    }
}

#[test]
fn an_empty_amplitude_sequence_cannot_be_cycled() {
    for kind in [
        PatternKind::Wave,
        PatternKind::Coil,
        PatternKind::Square,
        PatternKind::Zigzag,
    ] {
        let mut p = pattern(kind, Pitch::Count(2));
        p.amplitudes.clear();
        assert!(p.sample(&line(40.), Style::default()).is_err());
    }
}

#[test]
fn a_circle_cuts_a_long_diameter_and_a_cubic_in_travel_order() {
    let o = P::new(0., 0.);
    let mut hits = vec![];
    assert_eq!(
        meet::circle_line(o, 1., P::new(-1e8, 0.), P::new(1e8, 0.), |p| hits.push(p)),
        0.
    );
    assert_eq!(hits, [P::new(-1., 0.), P::new(1., 0.)]);
    hits.clear();
    let d = meet::circle_cubic(o, 5., [9., 3., -3., -9.].map(|x| P::new(x, 4.)), |p| {
        hits.push(p)
    });
    assert!((d - 4.).abs() < 1e-5);
    assert_eq!(hits, [P::new(3., 4.), P::new(-3., 4.)]);
}

#[test]
fn tick_fractions_agree_with_lines_projected_into_an_offset_viewport() {
    use helixdraw_geometry::axis::{fraction, nice};

    let data = Bounds {
        min: P::new(-10., 0.),
        max: P::new(30., 1.),
    };
    let page = Bounds {
        min: P::new(5., -3.),
        max: P::new(85., 37.),
    };
    let matrix = geom::viewport(data, page).unwrap();
    let step = nice(40. / 7.);
    assert_eq!(step, 5.);
    for i in 0..=8 {
        let value = -10. + f64::from(i) * step;
        let x = value as f32;
        let grid = Subpath::new(P::new(x, 0.), vec![Seg::Line(P::new(x, 1.))], false);
        let line = geom::transform_path(&grid, matrix).unwrap();
        let tick = page.min.x + page.size().0 * fraction(value, [-10., 30.]) as f32;
        assert_eq!(line.start, P::new(tick, page.min.y));
        assert_eq!(line.segs, [Seg::Line(P::new(tick, page.max.y))]);
    }
}

#[test]
fn a_nonfinite_decoration_interval_cannot_be_shortened_to_a_valid_pitch() {
    for (start, stop) in [
        (f32::NAN, 1.),
        (0., f32::NAN),
        (0., f32::INFINITY),
        (f32::NEG_INFINITY, 1.),
    ] {
        for pitch in [Pitch::Count(2), Pitch::Length(10.)] {
            let p = Pattern {
                start,
                stop,
                ..pattern(PatternKind::Wave, pitch)
            };
            let result = p.sample(&line(40.), Style::default());
            assert!(result.is_err(), "accepted {start}..{stop}");
        }
    }
}
