//! Construct, decorate and measure paths through the public geometry API.
use helixdraw_geometry::{
    Bounds, Font, P, Seg, Subpath, bounds_of,
    geom::{self, meet},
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
    let arc = geom::arc_through(a, b, c).unwrap();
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
    let path = geom::hobby(&[a, b, c], false).unwrap();
    let Seg::Curve { c1, c2, to } = path.segs[0] else {
        panic!()
    };
    assert_eq!(to, b);
    assert!((c1.y - 0.552285).abs() < 1e-4 && (c2.y - 1.).abs() < 1e-4);
    let ring = geom::hobby(&[a, b, c, P::new(0., -1.)], true).unwrap();
    assert!(ring.closed);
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
