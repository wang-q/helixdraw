//! Construct, decorate and measure paths through the public geometry API.
use helixdraw_geometry::{
    Bounds, P, Seg, Subpath,
    geom::{self, meet},
};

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
